use super::{check_kind, kv, replace_span, toks, trim_end, Def, Entry, Format, Item, Preset, Want};
use serde::Serialize;
use std::collections::BTreeMap;

pub(crate) const JOB: u8 = 1;
pub(crate) const AT: u8 = 2;
pub(crate) const ENV: u8 = 3;

const AT_WORDS: &[&str] = &["@reboot", "@yearly", "@annually", "@monthly", "@weekly", "@daily", "@midnight", "@hourly"];
const MONTHS: &[&str] = &["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
const DAYS: &[&str] = &["sun", "mon", "tue", "wed", "thu", "fri", "sat"];
const RANGES: [(u32, u32); 5] = [(0, 59), (0, 23), (1, 31), (1, 12), (0, 7)];

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Sched {
    pub k: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub n: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub m: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub h: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub d: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub day: Option<u32>,
}

fn value(x: &str, i: usize) -> Option<u32> {
    if let Ok(n) = x.parse::<u32>() {
        return (n >= RANGES[i].0 && n <= RANGES[i].1 && x.bytes().all(|c| c.is_ascii_digit())).then_some(n);
    }
    let l = x.to_ascii_lowercase();
    match i {
        3 => MONTHS.iter().position(|m| *m == l).map(|p| p as u32 + 1),
        4 => DAYS.iter().position(|m| *m == l).map(|p| p as u32),
        _ => None,
    }
}

fn valid_field(x: &str, i: usize) -> bool {
    !x.is_empty()
        && x.split(',').all(|part| {
            let (base, step) = match part.split_once('/') {
                Some((b, s)) => (b, Some(s)),
                None => (part, None),
            };
            if let Some(s) = step {
                if s.parse::<u32>().ok().filter(|n| *n > 0 && s.bytes().all(|c| c.is_ascii_digit())).is_none() {
                    return false;
                }
            }
            if base == "*" {
                return true;
            }
            match base.split_once('-') {
                Some((a, b)) => matches!((value(a, i), value(b, i)), (Some(a), Some(b)) if a <= b),
                None => value(base, i).is_some(),
            }
        })
}

pub fn valid_sched(s: &str) -> bool {
    let t: Vec<&str> = s.split_whitespace().collect();
    match t.len() {
        1 => AT_WORDS.contains(&t[0].to_ascii_lowercase().as_str()),
        5 => t.iter().enumerate().all(|(i, x)| valid_field(x, i)),
        _ => false,
    }
}

fn num(x: &str) -> Option<u32> {
    (!x.is_empty() && x.bytes().all(|c| c.is_ascii_digit())).then(|| x.parse().ok()).flatten()
}

pub fn sched_of(s: &str) -> Option<Sched> {
    let t: Vec<&str> = s.split_whitespace().collect();
    let mk = |k, n, m, h, d, day| Some(Sched { k, n, m, h, d, day });
    if t.len() == 1 {
        return match t[0].to_ascii_lowercase().as_str() {
            "@reboot" => mk("reboot", None, None, None, None, None),
            "@hourly" => mk("hourly", None, Some(0), None, None, None),
            "@daily" | "@midnight" => mk("daily", None, Some(0), Some(0), None, None),
            "@weekly" => mk("weekly", None, Some(0), Some(0), Some(0), None),
            "@monthly" => mk("monthly", None, Some(0), Some(0), None, Some(1)),
            "@yearly" | "@annually" => mk("yearly", None, None, None, None, None),
            _ => None,
        };
    }
    if t.len() != 5 || !valid_sched(s) {
        return None;
    }
    let star = |x: &str| x == "*";
    let every = |x: &str| x.strip_prefix("*/").and_then(num);
    let (mi, ho, dom, mon, dow) = (t[0], t[1], t[2], t[3], t[4]);
    if !star(mon) {
        return None;
    }
    if star(dom) && star(dow) {
        if star(ho) {
            if star(mi) {
                return mk("every", Some(1), None, None, None, None);
            }
            if let Some(n) = every(mi) {
                return mk("every", Some(n), None, None, None, None);
            }
            return num(mi).and_then(|m| mk("hourly", None, Some(m), None, None, None));
        }
        let m = num(mi)?;
        if let Some(n) = every(ho) {
            return mk("hours", Some(n), Some(m), None, None, None);
        }
        return num(ho).and_then(|h| mk("daily", None, Some(m), Some(h), None, None));
    }
    let (m, h) = (num(mi)?, num(ho)?);
    if star(dom) {
        let d = value(dow, 4)? % 7;
        return mk("weekly", None, Some(m), Some(h), Some(d), None);
    }
    if star(dow) {
        return num(dom).and_then(|day| mk("monthly", None, Some(m), Some(h), None, Some(day)));
    }
    None
}

pub fn presets(s: &str) -> Vec<Preset> {
    let t: Vec<&str> = s.split_whitespace().collect();
    let pick = |i: usize, d: u32| t.get(i).and_then(|x| num(x)).filter(|_| t.len() == 5).unwrap_or(d);
    let (m, h) = (pick(0, 0), pick(1, 0));
    let dow = t.get(4).filter(|_| t.len() == 5).and_then(|x| value(x, 4)).map(|d| d % 7).unwrap_or(1);
    let day = pick(2, 1);
    vec![
        Preset { k: "hourly", v: format!("{m} * * * *") },
        Preset { k: "daily", v: format!("{m} {h} * * *") },
        Preset { k: "weekly", v: format!("{m} {h} * * {dow}") },
        Preset { k: "monthly", v: format!("{m} {h} {day} * *") },
        Preset { k: "reboot", v: "@reboot".to_string() },
    ]
}

pub(super) fn active(f: Format, line: &str, s: usize, strict: bool) -> Option<Entry> {
    let t = toks(line, s, line.len());
    let ucol = usize::from(f == Format::SysCron);
    let first = t.first()?;
    let w = &line[first.0..first.1];
    let job = |n: usize, sub: u8| -> Option<Entry> {
        if t.len() < n + ucol + 1 {
            return None;
        }
        let mut spans: Vec<(usize, usize)> = t[..n + ucol].to_vec();
        let c = t[n + ucol].0;
        spans.push((c, trim_end(line, c, line.len())));
        Some(Entry { on: true, mark: (0, 0), spans, sub, q: 0 })
    };
    if w.starts_with('@') {
        return AT_WORDS.contains(&w.to_ascii_lowercase().as_str()).then(|| job(1, AT)).flatten();
    }
    if t.len() >= 6 && (0..5).all(|i| valid_field(&line[t[i].0..t[i].1], i)) {
        if strict && (0..5).all(|i| &line[t[i].0..t[i].1] == "*") {
            return None;
        }
        return job(5, JOB);
    }
    let mut e = kv::env_at(line, s, strict)?;
    e.sub = ENV;
    Some(e)
}

fn n_sched(e: &Entry) -> usize {
    if e.sub == AT {
        1
    } else {
        5
    }
}

pub(super) fn fill(f: Format, it: &mut Item, line: &str, e: &Entry) {
    if e.sub == ENV {
        kv::fill(Format::Env, it, line, e);
        it.kind = "env";
        return;
    }
    let ns = n_sched(e);
    let sched: Vec<&str> = e.spans[..ns].iter().map(|s| &line[s.0..s.1]).collect();
    let sched = sched.join(" ");
    it.kind = "job";
    it.name = sched.clone();
    it.value = line[e.spans.last().unwrap().0..e.spans.last().unwrap().1].to_string();
    it.fields.push(super::Field { k: "sched", v: sched.clone() });
    if f == Format::SysCron {
        it.fields.push(super::Field { k: "user", v: line[e.spans[ns].0..e.spans[ns].1].to_string() });
    }
    it.fields.push(super::Field { k: "cmd", v: it.value.clone() });
    it.sched = sched_of(&sched);
    it.presets = presets(&sched);
}

pub(super) fn set(f: Format, line: &str, e: &Entry, k: &str, v: &str) -> Result<String, &'static str> {
    if e.sub == ENV {
        return kv::set(Format::Env, line, e, k, v);
    }
    let ns = n_sched(e);
    match k {
        "sched" => {
            let new: Vec<&str> = v.split_whitespace().collect();
            if !valid_sched(v) {
                return Err("cron");
            }
            if ns == 5 && new.len() == 5 {
                let mut l = line.to_string();
                for i in (0..5).rev() {
                    l = replace_span(&l, e.spans[i], new[i], true);
                }
                Ok(l)
            } else {
                Ok(replace_span(line, (e.spans[0].0, e.spans[ns - 1].1), &new.join(" "), false))
            }
        }
        "user" if f == Format::SysCron => {
            check_kind("user", v.trim())?;
            Ok(replace_span(line, e.spans[ns], v.trim(), true))
        }
        "cmd" => {
            let v = v.trim();
            if v.is_empty() {
                return Err("required");
            }
            Ok(replace_span(line, *e.spans.last().unwrap(), v, false))
        }
        _ => Err("unknown"),
    }
}

const CRON_DEFS: &[Def] = &[
    Def { id: "blank", block: false, top: false, fields: &[("sched", "sched", false, "0 * * * *"), ("cmd", "word", true, "")] },
    Def { id: "every", block: false, top: false, fields: &[("n", "mins", false, "15"), ("cmd", "word", true, "")] },
    Def { id: "hourly", block: false, top: false, fields: &[("min", "min", false, "0"), ("cmd", "word", true, "")] },
    Def { id: "daily", block: false, top: false, fields: &[("time", "time", false, "03:00"), ("cmd", "word", true, "")] },
    Def { id: "weekly", block: false, top: false, fields: &[("dow", "dow", false, "1"), ("time", "time", false, "03:00"), ("cmd", "word", true, "")] },
    Def { id: "monthly", block: false, top: false, fields: &[("day", "day", false, "1"), ("time", "time", false, "03:00"), ("cmd", "word", true, "")] },
    Def { id: "reboot", block: false, top: false, fields: &[("cmd", "word", true, "")] },
    Def { id: "mailto", block: false, top: false, fields: &[("mail", "mail", true, "")] },
    Def { id: "var", block: false, top: false, fields: &[("name", "ename", true, ""), ("value", "text", false, "")] },
];

const SYSCRON_DEFS: &[Def] = &[
    Def { id: "blank", block: false, top: false, fields: &[("sched", "sched", false, "0 * * * *"), ("user", "user", true, ""), ("cmd", "word", true, "")] },
    Def { id: "every", block: false, top: false, fields: &[("n", "mins", false, "15"), ("user", "user", true, ""), ("cmd", "word", true, "")] },
    Def { id: "hourly", block: false, top: false, fields: &[("min", "min", false, "0"), ("user", "user", true, ""), ("cmd", "word", true, "")] },
    Def { id: "daily", block: false, top: false, fields: &[("time", "time", false, "03:00"), ("user", "user", true, ""), ("cmd", "word", true, "")] },
    Def { id: "weekly", block: false, top: false, fields: &[("dow", "dow", false, "1"), ("time", "time", false, "03:00"), ("user", "user", true, ""), ("cmd", "word", true, "")] },
    Def { id: "monthly", block: false, top: false, fields: &[("day", "day", false, "1"), ("time", "time", false, "03:00"), ("user", "user", true, ""), ("cmd", "word", true, "")] },
    Def { id: "reboot", block: false, top: false, fields: &[("user", "user", true, ""), ("cmd", "word", true, "")] },
    Def { id: "mailto", block: false, top: false, fields: &[("mail", "mail", true, "")] },
    Def { id: "var", block: false, top: false, fields: &[("name", "ename", true, ""), ("value", "text", false, "")] },
];

pub(super) fn defs(f: Format) -> &'static [Def] {
    if f == Format::SysCron {
        SYSCRON_DEFS
    } else {
        CRON_DEFS
    }
}

pub(super) fn produce(f: Format, id: &str, v: &BTreeMap<&'static str, String>) -> Vec<Want> {
    let g = |k: &str| v.get(k).cloned().unwrap_or_default();
    let hm = || {
        let t = g("time");
        let (h, m) = t.split_once(':').unwrap_or(("3", "00"));
        (h.parse::<u32>().unwrap_or(3), m.parse::<u32>().unwrap_or(0))
    };
    let sched = match id {
        "mailto" => return vec![Want::Set("MAILTO".into(), g("mail"))],
        "var" => return vec![Want::Set(g("name"), g("value"))],
        "blank" => g("sched"),
        "every" => match g("n").as_str() {
            "1" => "* * * * *".to_string(),
            n => format!("*/{n} * * * *"),
        },
        "hourly" => format!("{} * * * *", g("min")),
        "daily" => {
            let (h, m) = hm();
            format!("{m} {h} * * *")
        }
        "weekly" => {
            let (h, m) = hm();
            format!("{m} {h} * * {}", g("dow"))
        }
        "monthly" => {
            let (h, m) = hm();
            format!("{m} {h} {} * *", g("day"))
        }
        "reboot" => "@reboot".to_string(),
        _ => return Vec::new(),
    };
    let mut t: Vec<String> = sched.split_whitespace().map(str::to_string).collect();
    if f == Format::SysCron {
        t.push(g("user"));
    }
    t.push(g("cmd"));
    vec![Want::Cols(t)]
}
