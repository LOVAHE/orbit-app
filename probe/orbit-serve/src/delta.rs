use serde_json::{Map, Number, Value};

pub fn round(v: &mut Value) {
    match v {
        Value::Number(n) if n.is_f64() => {
            let x = n.as_f64().unwrap_or(0.0);
            let r = (x * 1000.0).round() / 1000.0;
            if r.fract() == 0.0 && r.abs() < 9.0e15 {
                *n = Number::from(r as i64);
            } else if let Some(f) = Number::from_f64(r) {
                *n = f;
            }
        }
        Value::Array(a) => a.iter_mut().for_each(round),
        Value::Object(o) => o.values_mut().for_each(round),
        _ => {}
    }
}

fn size(v: &Value) -> usize {
    serde_json::to_string(v).map(|s| s.len()).unwrap_or(usize::MAX)
}

fn walk(old: &Value, new: &Value, path: &mut Vec<Value>, gone: &mut Vec<Value>) -> Option<Value> {
    if old == new {
        return None;
    }
    match (old, new) {
        (Value::Object(a), Value::Object(b)) => {
            let mut out = Map::new();
            for k in a.keys() {
                if !b.contains_key(k) {
                    let mut p = path.clone();
                    p.push(Value::String(k.clone()));
                    gone.push(Value::Array(p));
                }
            }
            for (k, v) in b {
                match a.get(k) {
                    None => {
                        out.insert(k.clone(), v.clone());
                    }
                    Some(prev) => {
                        path.push(Value::String(k.clone()));
                        if let Some(d) = walk(prev, v, path, gone) {
                            out.insert(k.clone(), d);
                        }
                        path.pop();
                    }
                }
            }
            Some(Value::Object(out))
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            let mark = gone.len();
            let mut out = Map::new();
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                path.push(Value::from(i));
                if let Some(d) = walk(x, y, path, gone) {
                    out.insert(i.to_string(), d);
                }
                path.pop();
            }
            let part = Value::Object(out);
            if size(&part) + gone[mark..].iter().map(size).sum::<usize>() < size(new) {
                Some(part)
            } else {
                gone.truncate(mark);
                Some(new.clone())
            }
        }
        (Value::Array(_), Value::Object(_)) => {
            gone.push(Value::Array(path.clone()));
            Some(new.clone())
        }
        _ => Some(new.clone()),
    }
}

pub fn diff(old: &Value, new: &Value) -> (Value, Vec<Value>) {
    let mut gone = Vec::new();
    let patch = walk(old, new, &mut Vec::new(), &mut gone).unwrap_or_else(|| Value::Object(Map::new()));
    (patch, gone)
}

pub fn full(seq: u64, snap: &Value) -> String {
    format!("{{\"seq\":{},\"snap\":{}}}", seq, snap)
}

pub fn step(seq: u64, old: &Value, new: &Value) -> String {
    let (patch, gone) = diff(old, new);
    if gone.is_empty() {
        format!("{{\"seq\":{},\"p\":{}}}", seq, patch)
    } else {
        format!("{{\"seq\":{},\"p\":{},\"x\":{}}}", seq, patch, Value::Array(gone))
    }
}

#[cfg(test)]
pub fn apply(old: &Value, patch: &Value) -> Value {
    match (old, patch) {
        (Value::Object(a), Value::Object(p)) => {
            let mut out = a.clone();
            for (k, v) in p {
                let next = match a.get(k) {
                    Some(prev) => apply(prev, v),
                    None => v.clone(),
                };
                out.insert(k.clone(), next);
            }
            Value::Object(out)
        }
        (Value::Array(a), Value::Object(p)) => {
            let mut out = a.clone();
            for (k, v) in p {
                let i: usize = k.parse().unwrap();
                out[i] = apply(&a[i], v);
            }
            Value::Array(out)
        }
        _ => patch.clone(),
    }
}

#[cfg(test)]
pub fn remove(v: &mut Value, path: &[Value]) {
    let (last, head) = path.split_last().unwrap();
    let mut cur = v;
    for p in head {
        cur = match p {
            Value::String(k) => cur.get_mut(k.as_str()).unwrap(),
            other => cur.get_mut(other.as_u64().unwrap() as usize).unwrap(),
        };
    }
    match (cur, last) {
        (Value::Object(o), Value::String(k)) => {
            o.remove(k);
        }
        (Value::Array(a), n) => a[n.as_u64().unwrap() as usize] = Value::Null,
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn check(old: Value, new: Value) -> Value {
        let (patch, gone) = diff(&old, &new);
        let mut base = old.clone();
        for g in &gone {
            let p = g.as_array().unwrap();
            if p.is_empty() {
                base = Value::Null;
            } else {
                remove(&mut base, p);
            }
        }
        assert_eq!(apply(&base, &patch), new, "patch {} gone {:?}", patch, gone);
        patch
    }

    #[test]
    fn rounds_and_keeps_integers() {
        let mut v = json!({ "a": 16.954022988505745, "b": [12.0, 0.0004, 3], "c": 1795662238.3494 });
        round(&mut v);
        assert_eq!(v.to_string(), r#"{"a":16.954,"b":[12,0,3],"c":1795662238.349}"#);
    }

    #[test]
    fn only_changes_travel() {
        let old = json!({ "cpu": { "total": 3, "cores": [{ "pct": 1, "f": 2 }, { "pct": 5, "f": 2 }] }, "host": { "name": "a" }, "n": null });
        let new = json!({ "cpu": { "total": 4, "cores": [{ "pct": 1, "f": 2 }, { "pct": 9, "f": 2 }] }, "host": { "name": "a" }, "n": null });
        let patch = check(old, new);
        assert_eq!(patch, json!({ "cpu": { "total": 4, "cores": { "1": { "pct": 9 } } } }));
    }

    #[test]
    fn shapes_that_change() {
        check(json!({ "a": [1, 2, 3] }), json!({ "a": [1, 2] }));
        check(json!({ "a": [1, 2, 3] }), json!({ "a": { "0": 9 } }));
        check(json!({ "a": { "b": 1, "c": 2 } }), json!({ "a": { "c": 2 } }));
        check(json!({ "a": { "b": 1 } }), json!({ "a": [1] }));
        check(json!({ "a": { "b": 1 } }), json!({ "a": {} }));
        check(json!({ "a": null }), json!({ "a": { "b": 1 } }));
        check(json!({ "a": { "b": 1 } }), json!({ "a": null }));
        check(json!({ "a": [{ "k": 1, "z": 1 }, { "k": 2 }] }), json!({ "a": [{ "k": 1 }, { "k": 2 }] }));
        check(json!({ "a": [[1, 2], [3]] }), json!({ "a": [[1, 5], [3]] }));
        check(json!({ "a": [[1, 2], [3]] }), json!({ "a": [{ "0": 9 }, [3]] }));
        check(json!([1, 2]), json!({ "0": 9 }));
        check(json!({ "a": 1 }), json!({ "a": 1 }));
    }

    #[test]
    fn real_samples_survive() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/pve9-real");
        let detect = std::fs::read_to_string(dir.join("detect.txt")).unwrap();
        let mut engine = probe_core::ProbeEngine::new(Default::default());
        if let Some(f) = probe_core::parse_frames(&detect).into_iter().next() {
            engine.set_caps(probe_core::parse_detect(&f));
        }
        let mut prev: Option<Value> = None;
        let mut sizes = Vec::new();
        for i in 1..=9 {
            let raw = std::fs::read_to_string(dir.join(format!("sample-{:02}.txt", i))).unwrap();
            for f in probe_core::parse_frames(&raw) {
                let mut v = serde_json::to_value(engine.ingest(&f)).unwrap();
                round(&mut v);
                if let Some(p) = &prev {
                    check(p.clone(), v.clone());
                    sizes.push((step(1, p, &v).len(), full(1, &v).len()));
                }
                prev = Some(v);
            }
        }
        assert!(sizes.len() >= 5);
        let (small, big) = sizes.iter().skip(3).fold((0, 0), |a, s| (a.0 + s.0, a.1 + s.1));
        assert!(small * 8 < big, "steady patches should be far smaller: {} vs {}", small, big);
    }
}
