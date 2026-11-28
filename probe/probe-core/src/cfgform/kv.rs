use super::{replace_span, trim_end, Def, Entry, Format, Item, Want};
use std::collections::BTreeMap;

const SYSCTL: &[(&str, &str, &[&str])] = &[
    ("net.ipv4.ip_forward", "bool", &["0", "1"]),
    ("net.ipv6.conf.all.forwarding", "bool", &["0", "1"]),
    ("net.ipv4.tcp_syncookies", "bool", &["0", "1"]),
    ("net.core.default_qdisc", "text", &[]),
    ("net.ipv4.tcp_congestion_control", "text", &[]),
    ("vm.swappiness", "num", &[]),
    ("vm.overcommit_memory", "enum", &["0", "1", "2"]),
    ("net.ipv4.conf.all.rp_filter", "enum", &["0", "1", "2"]),
    ("fs.inotify.max_user_watches", "num", &[]),
    ("fs.inotify.max_user_instances", "num", &[]),
    ("fs.file-max", "num", &[]),
    ("net.core.somaxconn", "num", &[]),
    ("kernel.panic", "num", &[]),
];

fn ws(b: &[u8], mut j: usize) -> usize {
    while j < b.len() && (b[j] == b' ' || b[j] == b'\t') {
        j += 1;
    }
    j
}

pub(super) fn active(f: Format, line: &str, s: usize, strict: bool) -> Option<Entry> {
    if f == Format::Env {
        return env_at(line, s, strict);
    }
    let b = line.as_bytes();
    let mut i = s;
    while i < b.len() && (b[i].is_ascii_alphanumeric() || b"_.-/*".contains(&b[i])) {
        i += 1;
    }
    if i == s {
        return None;
    }
    let key = &line[s..i];
    let j = ws(b, i);
    if j >= b.len() || b[j] != b'=' {
        return None;
    }
    let j = ws(b, j + 1);
    let e = trim_end(line, j, b.len());
    if strict && (!key.as_bytes()[0].is_ascii_alphabetic() || !key.contains(['.', '/']) || e == j) {
        return None;
    }
    Some(Entry { on: true, mark: (0, 0), spans: vec![(s, i), (j, e)], sub: 0, q: 0 })
}

pub(super) fn env_at(line: &str, s: usize, strict: bool) -> Option<Entry> {
    let b = line.as_bytes();
    if s >= b.len() || !(b[s].is_ascii_alphabetic() || b[s] == b'_') {
        return None;
    }
    let mut i = s;
    while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
        i += 1;
    }
    let j = ws(b, i);
    if j >= b.len() || b[j] != b'=' || (strict && j != i) {
        return None;
    }
    let j = ws(b, j + 1);
    if j < b.len() && (b[j] == b'"' || b[j] == b'\'') {
        let qc = b[j];
        let c = line[j + 1..].find(qc as char)? + j + 1;
        let inner = &line[j + 1..c];
        if qc == b'"' && inner.contains(['\\', '`']) {
            return None;
        }
        let rest = ws(b, c + 1);
        if rest < b.len() && b[rest] != b'#' {
            return None;
        }
        if rest < b.len() && rest == c + 1 {
            return None;
        }
        return Some(Entry { on: true, mark: (0, 0), spans: vec![(s, i), (j + 1, c)], sub: 0, q: if qc == b'"' { 1 } else { 2 } });
    }
    let mut e = b.len();
    for k in j..b.len() {
        if b[k] == b'#' && k > j && (b[k - 1] == b' ' || b[k - 1] == b'\t') {
            e = k;
            break;
        }
    }
    let e = trim_end(line, j, e);
    if line[j..e].contains(['"', '\'', '\\', '`']) {
        return None;
    }
    Some(Entry { on: true, mark: (0, 0), spans: vec![(s, i), (j, e)], sub: 0, q: 0 })
}

pub(super) fn fill(f: Format, it: &mut Item, line: &str, e: &Entry) {
    it.kind = "set";
    it.name = line[e.spans[0].0..e.spans[0].1].to_string();
    it.value = line[e.spans[1].0..e.spans[1].1].to_string();
    if f == Format::Sysctl {
        let key = it.name.trim_start_matches('-').replace('/', ".");
        if let Some((k, ctl, opts)) = SYSCTL.iter().find(|x| x.0 == key) {
            it.label = Some(format!("fm.k.{k}"));
            let ok = match *ctl {
                "num" => !it.value.is_empty() && it.value.bytes().all(|c| c.is_ascii_digit()),
                "bool" | "enum" => opts.contains(&it.value.as_str()),
                _ => true,
            };
            if ok {
                it.ctl = ctl;
                it.opts = opts.iter().map(|s| s.to_string()).collect();
            }
        }
    }
}

fn needs_quote(v: &str) -> bool {
    v.contains([' ', '\t', '#', ';', '&', '|', '<', '>', '(', ')', '\'', '$', '*', '?', '[', ']', '{', '}', '~', '!'])
}

fn quoted(v: &str) -> Result<String, &'static str> {
    if v.contains(['"', '\\', '`']) {
        return Err("value");
    }
    Ok(if needs_quote(v) { format!("\"{v}\"") } else { v.to_string() })
}

pub(super) fn set(f: Format, line: &str, e: &Entry, k: &str, v: &str) -> Result<String, &'static str> {
    if k != "value" {
        return Err("unknown");
    }
    if f == Format::Sysctl {
        let v = v.trim();
        if v.is_empty() {
            return Err("required");
        }
        let key = line[e.spans[0].0..e.spans[0].1].trim_start_matches('-').replace('/', ".");
        if let Some((_, "num", _)) = SYSCTL.iter().find(|x| x.0 == key) {
            if !v.bytes().all(|c| c.is_ascii_digit()) {
                return Err("number");
            }
        }
        return Ok(replace_span(line, e.spans[1], v, false));
    }
    match e.q {
        1 if v.contains(['"', '\\', '`']) => Err("value"),
        2 if v.contains('\'') => Err("value"),
        1 | 2 => Ok(replace_span(line, e.spans[1], v, false)),
        _ => Ok(replace_span(line, e.spans[1], &quoted(v)?, false)),
    }
}

pub(super) fn render(f: Format, rf: Option<(&str, &Entry)>, key: &str, val: &str) -> Result<String, &'static str> {
    let val = if f == Format::Sysctl { val.to_string() } else { quoted(val)? };
    let Some((l, e)) = rf else {
        return Ok(if f == Format::Sysctl { format!("{key} = {val}") } else { format!("{key}={val}") });
    };
    let vstart = e.spans[1].0 - usize::from(e.q > 0);
    let sep = &l[e.spans[0].1..vstart];
    let eq = sep.find('=').unwrap_or(0);
    let pre = &sep[..eq];
    let sep = if pre.len() > 1 && pre.bytes().all(|c| c == b' ') {
        let col = l[e.spans[0].0..e.spans[0].1].chars().count() + pre.len();
        format!("{}{}", " ".repeat(col.saturating_sub(key.chars().count()).max(1)), &sep[eq..])
    } else {
        sep.to_string()
    };
    Ok(format!("{}{key}{sep}{val}", &l[..e.spans[0].0]))
}

const SYSCTL_DEFS: &[Def] = &[
    Def { id: "blank", block: false, top: false, fields: &[("name", "sname", true, ""), ("value", "word", true, "")] },
    Def { id: "bbr", block: false, top: false, fields: &[] },
    Def { id: "forward", block: false, top: false, fields: &[] },
    Def { id: "watches", block: false, top: false, fields: &[("watches", "num", false, "524288"), ("files", "num", false, "2097152")] },
    Def { id: "swap", block: false, top: false, fields: &[("swappiness", "num", false, "10")] },
    Def { id: "syn", block: false, top: false, fields: &[] },
];

const ENV_DEFS: &[Def] = &[Def { id: "blank", block: false, top: false, fields: &[("name", "ename", true, ""), ("value", "text", false, "")] }];

pub(super) fn defs(f: Format) -> &'static [Def] {
    if f == Format::Sysctl {
        SYSCTL_DEFS
    } else {
        ENV_DEFS
    }
}

pub(super) fn produce(_f: Format, id: &str, v: &BTreeMap<&'static str, String>) -> Vec<Want> {
    let s = |k: &str, x: &str| Want::Set(k.to_string(), x.to_string());
    let g = |k: &str| v.get(k).cloned().unwrap_or_default();
    match id {
        "blank" => vec![s(&g("name"), &g("value"))],
        "bbr" => vec![s("net.core.default_qdisc", "fq"), s("net.ipv4.tcp_congestion_control", "bbr")],
        "forward" => vec![s("net.ipv4.ip_forward", "1"), s("net.ipv6.conf.all.forwarding", "1")],
        "watches" => vec![s("fs.inotify.max_user_watches", &g("watches")), s("fs.file-max", &g("files"))],
        "swap" => vec![s("vm.swappiness", &g("swappiness"))],
        "syn" => vec![s("net.ipv4.tcp_syncookies", "1"), s("net.ipv4.tcp_max_syn_backlog", "4096"), s("net.ipv4.tcp_synack_retries", "2")],
        _ => Vec::new(),
    }
}
