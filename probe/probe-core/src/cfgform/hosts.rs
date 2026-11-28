use super::{check_kind, ip_ok, replace_span, toks, Def, Entry, Field, Item, Want};
use std::collections::BTreeMap;

pub(super) fn active(line: &str, s: usize, _strict: bool) -> Option<Entry> {
    let mut t = toks(line, s, line.len());
    if let Some(c) = t.iter().position(|x| line[x.0..].starts_with('#')) {
        t.truncate(c);
    }
    if t.len() < 2 || !ip_ok(&line[t[0].0..t[0].1]) {
        return None;
    }
    Some(Entry { on: true, mark: (0, 0), spans: vec![t[0], (t[1].0, t[t.len() - 1].1)], sub: 0, q: 0 })
}

fn names(v: &str) -> String {
    v.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(super) fn fill(it: &mut Item, line: &str, e: &Entry) {
    it.kind = "host";
    it.name = line[e.spans[0].0..e.spans[0].1].to_string();
    it.value = names(&line[e.spans[1].0..e.spans[1].1]);
    it.fields = vec![Field { k: "addr", v: it.name.clone() }, Field { k: "names", v: it.value.clone() }];
}

pub(super) fn set(line: &str, e: &Entry, k: &str, v: &str) -> Result<String, &'static str> {
    let v = v.trim();
    match k {
        "addr" => {
            check_kind("addr", v)?;
            Ok(replace_span(line, e.spans[0], v, true))
        }
        "names" => {
            check_kind("hosts", v)?;
            if names(&line[e.spans[1].0..e.spans[1].1]) == names(v) {
                return Ok(line.to_string());
            }
            Ok(replace_span(line, e.spans[1], &names(v), false))
        }
        _ => Err("unknown"),
    }
}

pub(super) fn key_of(t: &[String]) -> String {
    t.get(1).map(|n| names(n).to_ascii_lowercase()).unwrap_or_default()
}

pub(super) const DEFS: &[Def] = &[
    Def { id: "blank", block: false, top: false, fields: &[("addr", "addr", true, ""), ("names", "hosts", true, "")] },
    Def { id: "local", block: false, top: false, fields: &[("addr", "addr", true, ""), ("names", "hosts", true, "")] },
    Def { id: "block", block: false, top: false, fields: &[("names", "hosts", true, "")] },
];

pub(super) fn produce(id: &str, v: &BTreeMap<&'static str, String>) -> Vec<Want> {
    let g = |k: &str| v.get(k).cloned().unwrap_or_default();
    match id {
        "blank" | "local" => vec![Want::Cols(vec![g("addr"), names(&g("names"))])],
        "block" => vec![Want::Cols(vec!["0.0.0.0".into(), names(&g("names"))])],
        _ => Vec::new(),
    }
}
