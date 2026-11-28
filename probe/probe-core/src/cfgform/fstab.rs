use super::{check_kind, replace_span, toks, Def, Entry, Field, Item, Want};
use std::collections::BTreeMap;

const KEYS: [&str; 6] = ["dev", "mnt", "type", "opts", "dump", "pass"];

fn digits(x: &str) -> bool {
    !x.is_empty() && x.bytes().all(|c| c.is_ascii_digit())
}

pub(super) fn active(line: &str, s: usize, strict: bool) -> Option<Entry> {
    let t = toks(line, s, line.len());
    if !(4..=6).contains(&t.len()) {
        return None;
    }
    let w = |i: usize| &line[t[i].0..t[i].1];
    if (4..t.len()).any(|i| !digits(w(i))) {
        return None;
    }
    if strict {
        let mnt = w(1);
        if !(mnt.starts_with('/') || mnt == "none" || mnt == "swap") || !w(2).bytes().all(|c| c.is_ascii_alphanumeric() || b"._+-".contains(&c)) {
            return None;
        }
    }
    Some(Entry { on: true, mark: (0, 0), spans: t, sub: 0, q: 0 })
}

pub(super) fn fill(it: &mut Item, line: &str, e: &Entry) {
    it.kind = "mount";
    let get = |i: usize| e.spans.get(i).map(|s| line[s.0..s.1].to_string()).unwrap_or_else(|| "0".to_string());
    it.name = get(1);
    it.value = get(0);
    it.fields = KEYS.iter().enumerate().map(|(i, k)| Field { k, v: get(i) }).collect();
}

pub(super) fn set(line: &str, e: &Entry, k: &str, v: &str) -> Result<String, &'static str> {
    let v = v.trim();
    let i = KEYS.iter().position(|x| *x == k).ok_or("unknown")?;
    if v.is_empty() {
        return Err("required");
    }
    check_kind(if i >= 4 { "num" } else { "token" }, v)?;
    if i < e.spans.len() {
        return Ok(replace_span(line, e.spans[i], v, i + 1 < e.spans.len()));
    }
    let end = e.spans.last().map(|s| s.1).unwrap_or(line.len());
    let mut add = String::new();
    for j in e.spans.len()..=i {
        add.push(' ');
        add.push_str(if j == i { v } else { "0" });
    }
    Ok(format!("{}{}{}", &line[..end], add, &line[end..]))
}

pub(super) fn key_of(t: &[String]) -> String {
    match t.get(1).map(String::as_str) {
        Some("none") | Some("swap") | None => format!("dev:{}", t.first().cloned().unwrap_or_default()),
        Some(m) => format!("mnt:{}", m.trim_end_matches('/').to_string() + if m == "/" { "/" } else { "" }),
    }
}

pub(super) const DEFS: &[Def] = &[
    Def {
        id: "blank",
        block: false,
        top: false,
        fields: &[("dev", "token", true, ""), ("mnt", "path", true, ""), ("type", "token", true, ""), ("opts", "token", false, "defaults"), ("dump", "num", false, "0"), ("pass", "num", false, "0")],
    },
    Def { id: "uuid", block: false, top: false, fields: &[("uuid", "token", true, ""), ("mnt", "path", true, ""), ("type", "token", false, "ext4")] },
    Def { id: "nfs", block: false, top: false, fields: &[("server", "remote", true, ""), ("export", "path", true, ""), ("mnt", "path", true, "")] },
    Def { id: "tmpfs", block: false, top: false, fields: &[("mnt", "path", true, ""), ("size", "size", false, "512M")] },
    Def { id: "swap", block: false, top: false, fields: &[("file", "path", false, "/swapfile")] },
];

pub(super) fn produce(id: &str, v: &BTreeMap<&'static str, String>) -> Vec<Want> {
    let g = |k: &str| v.get(k).cloned().unwrap_or_default();
    let t: Vec<String> = match id {
        "blank" => KEYS.iter().map(|k| g(k)).collect(),
        "uuid" => {
            let u = g("uuid");
            let u = u.strip_prefix("UUID=").unwrap_or(&u).to_string();
            vec![format!("UUID={u}"), g("mnt"), g("type"), "defaults".into(), "0".into(), if g("mnt") == "/" { "1".into() } else { "2".into() }]
        }
        "nfs" => vec![format!("{}:{}", g("server"), g("export")), g("mnt"), "nfs".into(), "defaults,_netdev".into(), "0".into(), "0".into()],
        "tmpfs" => vec!["tmpfs".into(), g("mnt"), "tmpfs".into(), format!("defaults,size={},mode=1777", g("size")), "0".into(), "0".into()],
        "swap" => vec![g("file"), "none".into(), "swap".into(), "sw".into(), "0".into(), "0".into()],
        _ => return Vec::new(),
    };
    vec![Want::Cols(t)]
}
