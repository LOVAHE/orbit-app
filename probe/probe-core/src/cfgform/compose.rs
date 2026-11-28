use super::span::{blank, ind, Ed, Lines};
use super::{changed, clean, Applied, Edit, Group, Item, Model, Problem, Template, TplField};
use std::collections::BTreeMap;
use yaml_rust2::parser::{Event, MarkedEventReceiver, Parser};
use yaml_rust2::scanner::{Marker, TScalarStyle};

#[derive(Clone, Debug)]
pub(crate) enum Y {
    Null,
    S(String),
    Seq(Vec<Y>),
    Map(Vec<(String, Y)>),
}

impl PartialEq for Y {
    fn eq(&self, o: &Y) -> bool {
        match (self, o) {
            (Y::Null, Y::Null) => true,
            (Y::S(a), Y::S(b)) => a == b,
            (Y::Seq(a), Y::Seq(b)) => a == b,
            (Y::Map(a), Y::Map(b)) => {
                if a.len() != b.len() {
                    return false;
                }
                let mut index: std::collections::HashMap<&str, &Y> = std::collections::HashMap::with_capacity(b.len());
                for (k, w) in b {
                    index.entry(k.as_str()).or_insert(w);
                }
                a.iter().all(|(k, v)| index.get(k.as_str()).is_some_and(|w| v == *w))
            }
            _ => false,
        }
    }
}

#[derive(Clone, Debug)]
enum Pk {
    Sc { v: String, style: TScalarStyle, null: bool },
    Seq { items: Vec<Pn>, flow: bool },
    Map { ents: Vec<(Pn, Pn)>, flow: bool },
}

#[derive(Clone, Debug)]
struct Pn {
    line: usize,
    col: usize,
    k: Pk,
    odd: bool,
}

struct Rx {
    ev: Vec<(Event, usize, usize)>,
}

impl MarkedEventReceiver for Rx {
    fn on_event(&mut self, ev: Event, m: Marker) {
        self.ev.push((ev, m.line().saturating_sub(1), m.col()));
    }
}

const NODE_MAX: usize = 50_000;
const INDENT_MAX: usize = 64;
const FLOW_MAX: usize = 32;

fn shallow(lines: &[String]) -> bool {
    let mut flow = 0usize;
    for line in lines {
        if line.bytes().take_while(|b| matches!(b, b' ' | b'\t' | b'-' | b'?' | b':')).count() > INDENT_MAX {
            return false;
        }
        for b in line.bytes() {
            match b {
                b'[' | b'{' => flow += 1,
                b']' | b'}' => flow = flow.saturating_sub(1),
                _ => {}
            }
            if flow > FLOW_MAX {
                return false;
            }
        }
    }
    true
}

struct Bd<'a> {
    ev: &'a [(Event, usize, usize)],
    i: usize,
    anchors: BTreeMap<usize, (Pn, usize)>,
    lines: &'a [String],
    count: usize,
}

impl Bd<'_> {
    fn ch(&self, l: usize, c: usize) -> Option<char> {
        self.lines.get(l)?.chars().nth(c)
    }

    fn node(&mut self) -> Option<Pn> {
        let (ev, l, c) = self.ev.get(self.i)?.clone();
        self.i += 1;
        let before = self.count;
        self.count += 1;
        if self.count > NODE_MAX {
            return None;
        }
        let (n, anchor) = match ev {
            Event::Scalar(v, style, a, tag) => {
                let null = style == TScalarStyle::Plain && (v.is_empty() || v == "~" || v == "null" || v == "Null" || v == "NULL");
                (Pn { line: l, col: c, k: Pk::Sc { v, style, null }, odd: tag.is_some() || a > 0 }, a)
            }
            Event::Alias(a) => {
                let size = self.anchors.get(&a)?.1;
                self.count += size;
                if self.count > NODE_MAX {
                    return None;
                }
                let mut n = self.anchors.get(&a)?.0.clone();
                n.odd = true;
                n.line = l;
                n.col = c;
                (n, 0)
            }
            Event::SequenceStart(a, tag) => {
                let flow = self.ch(l, c) == Some('[');
                let mut items = Vec::new();
                loop {
                    if matches!(self.ev.get(self.i)?.0, Event::SequenceEnd) {
                        self.i += 1;
                        break;
                    }
                    items.push(self.node()?);
                }
                (Pn { line: l, col: c, k: Pk::Seq { items, flow }, odd: tag.is_some() || a > 0 }, a)
            }
            Event::MappingStart(a, tag) => {
                let flow = self.ch(l, c) == Some('{');
                let mut ents = Vec::new();
                loop {
                    if matches!(self.ev.get(self.i)?.0, Event::MappingEnd) {
                        self.i += 1;
                        break;
                    }
                    let k = self.node()?;
                    let v = self.node()?;
                    ents.push((k, v));
                }
                let (line, col) = if flow { (l, c) } else { ents.first().map(|(k, _)| (k.line, k.col)).unwrap_or((l, c)) };
                (Pn { line, col, k: Pk::Map { ents, flow }, odd: tag.is_some() || a > 0 }, a)
            }
            _ => return None,
        };
        if anchor > 0 {
            self.anchors.insert(anchor, (n.clone(), self.count - before));
        }
        Some(n)
    }
}

type Loaded = Option<Option<Pn>>;

thread_local! {
    static MEMO: std::cell::RefCell<Option<(String, Loaded)>> = const { std::cell::RefCell::new(None) };
    static MEMO_ON: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

struct Memo;

impl Memo {
    fn on() -> Memo {
        MEMO_ON.with(|o| o.set(true));
        Memo
    }
}

impl Drop for Memo {
    fn drop(&mut self) {
        MEMO_ON.with(|o| o.set(false));
        MEMO.with(|m| m.borrow_mut().take());
    }
}

fn load(lines: &[String]) -> Loaded {
    if !shallow(lines) {
        return None;
    }
    let mut text = lines.join("\n");
    text.push('\n');
    if !MEMO_ON.with(|o| o.get()) {
        return parse_loaded(lines, &text);
    }
    if let Some(hit) = MEMO.with(|m| m.borrow().as_ref().filter(|(t, _)| *t == text).map(|(_, r)| r.clone())) {
        return hit;
    }
    let got = parse_loaded(lines, &text);
    MEMO.with(|m| *m.borrow_mut() = Some((text, got.clone())));
    got
}

fn parse_loaded(lines: &[String], text: &str) -> Loaded {
    let mut rx = Rx { ev: Vec::new() };
    Parser::new_from_str(text).load(&mut rx, true).ok()?;
    let docs = rx.ev.iter().filter(|e| matches!(e.0, Event::DocumentStart)).count();
    if docs > 1 {
        return None;
    }
    let start = rx.ev.iter().position(|e| matches!(e.0, Event::DocumentStart));
    let Some(s) = start else { return Some(None) };
    let mut b = Bd { ev: &rx.ev, i: s + 1, anchors: BTreeMap::new(), lines, count: 0 };
    let n = b.node()?;
    if !matches!(b.ev.get(b.i)?.0, Event::DocumentEnd) {
        return None;
    }
    Some(Some(n))
}

fn key_of(n: &Pn) -> String {
    match &n.k {
        Pk::Sc { v, .. } => v.clone(),
        _ => "?".into(),
    }
}

fn to_y(n: &Pn) -> Y {
    match &n.k {
        Pk::Sc { null: true, .. } => Y::Null,
        Pk::Sc { v, .. } => Y::S(v.clone()),
        Pk::Seq { items, .. } => Y::Seq(items.iter().map(to_y).collect()),
        Pk::Map { ents, .. } => Y::Map(ents.iter().map(|(k, v)| (key_of(k), to_y(v))).collect()),
    }
}

pub(crate) fn tree(lines: &[String]) -> Option<Y> {
    Some(load(lines)?.map(|n| to_y(&n)).unwrap_or(Y::Null))
}

fn byte_at(line: &str, col: usize) -> usize {
    line.char_indices().nth(col).map(|(b, _)| b).unwrap_or(line.len())
}

fn tail_ok(s: &str) -> bool {
    let t = s.trim_start_matches([' ', '\t']);
    t.is_empty() || (t.starts_with('#') && t.len() < s.len())
}

fn span(lines: &[String], n: &Pn) -> Option<(usize, usize)> {
    let Pk::Sc { v, style, null } = &n.k else { return None };
    if *null || n.odd {
        return None;
    }
    let line = lines.get(n.line)?;
    let a = byte_at(line, n.col);
    let b = line.as_bytes();
    let end = match style {
        TScalarStyle::DoubleQuoted => {
            if b.get(a) != Some(&b'"') {
                return None;
            }
            let mut j = a + 1;
            loop {
                match b.get(j)? {
                    b'\\' => j += 2,
                    b'"' => break j + 1,
                    _ => j += 1,
                }
            }
        }
        TScalarStyle::SingleQuoted => {
            if b.get(a) != Some(&b'\'') {
                return None;
            }
            let mut j = a + 1;
            loop {
                match b.get(j)? {
                    b'\'' if b.get(j + 1) == Some(&b'\'') => j += 2,
                    b'\'' => break j + 1,
                    _ => j += 1,
                }
            }
        }
        TScalarStyle::Plain => {
            let rest = &line[a..];
            let mut e = rest.len();
            for (i, _) in rest.match_indices('#') {
                if i > 0 && matches!(rest.as_bytes()[i - 1], b' ' | b'\t') {
                    e = i;
                    break;
                }
            }
            let e = a + rest[..e].trim_end_matches([' ', '\t']).len();
            if &line[a..e] != v {
                return None;
            }
            e
        }
        _ => return None,
    };
    tail_ok(&line[end..]).then_some((a, end))
}

fn plain_ok(v: &str) -> bool {
    let low = v.to_ascii_lowercase();
    !v.is_empty()
        && v.trim() == v
        && !v.starts_with(['-', '?', ':', ',', '[', ']', '{', '}', '#', '&', '*', '!', '|', '>', '\'', '"', '%', '@', '`'])
        && !v.contains(": ")
        && !v.contains(" #")
        && !v.ends_with(':')
        && !v.contains(['\t', '\n', '\r'])
        && !["y", "n", "yes", "no", "on", "off", "true", "false", "null", "~"].contains(&low.as_str())
}

fn quote(v: &str, style: TScalarStyle) -> String {
    match style {
        TScalarStyle::Plain if plain_ok(v) => v.to_string(),
        TScalarStyle::SingleQuoted => format!("'{}'", v.replace('\'', "''")),
        _ => format!("\"{}\"", v.replace('\\', "\\\\").replace('"', "\\\"")),
    }
}

fn style_of(n: &Pn) -> TScalarStyle {
    match &n.k {
        Pk::Sc { style, .. } => *style,
        _ => TScalarStyle::Plain,
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Seg {
    K(String),
    I(usize),
}

fn get_mut<'a>(y: &'a mut Y, p: &[Seg]) -> Option<&'a mut Y> {
    let Some((f, rest)) = p.split_first() else { return Some(y) };
    let n = match (y, f) {
        (Y::Map(m), Seg::K(k)) => &mut m.iter_mut().find(|(x, _)| x == k)?.1,
        (Y::Seq(s), Seg::I(i)) => s.get_mut(*i)?,
        _ => return None,
    };
    get_mut(n, rest)
}

fn remove(y: &mut Y, p: &[Seg], nullify: bool) -> bool {
    let Some((last, par)) = p.split_last() else { return false };
    let Some(c) = get_mut(y, par) else { return false };
    let ok = match (&mut *c, last) {
        (Y::Map(m), Seg::K(k)) => match m.iter().position(|(x, _)| x == k) {
            Some(i) => {
                m.remove(i);
                true
            }
            None => false,
        },
        (Y::Seq(s), Seg::I(i)) if *i < s.len() => {
            s.remove(*i);
            true
        }
        _ => false,
    };
    if ok && nullify && (matches!(c, Y::Seq(v) if v.is_empty()) || matches!(c, Y::Map(v) if v.is_empty())) {
        *c = Y::Null;
    }
    ok
}

fn put(y: &mut Y, p: &[Seg], v: Y) -> bool {
    let Some((last, par)) = p.split_last() else {
        *y = v;
        return true;
    };
    let Some(c) = get_mut(y, par) else { return false };
    if matches!(c, Y::Null) {
        if let Seg::K(_) = last {
            *c = Y::Map(Vec::new());
        }
    }
    match (c, last) {
        (Y::Map(m), Seg::K(k)) => {
            match m.iter_mut().find(|(x, _)| x == k) {
                Some(e) => e.1 = v,
                None => m.push((k.clone(), v)),
            }
            true
        }
        (Y::Seq(s), Seg::I(i)) if *i < s.len() => {
            s[*i] = v;
            true
        }
        (Y::Seq(s), Seg::I(i)) if *i == s.len() => {
            s.push(v);
            true
        }
        _ => false,
    }
}

fn ins(y: &mut Y, p: &[Seg], v: Y) -> bool {
    let Some((last, par)) = p.split_last() else { return false };
    let Some(c) = get_mut(y, par) else { return false };
    if matches!(c, Y::Null) {
        *c = if matches!(last, Seg::I(_)) { Y::Seq(Vec::new()) } else { Y::Map(Vec::new()) };
    }
    match (c, last) {
        (Y::Seq(s), Seg::I(i)) if *i <= s.len() => {
            s.insert(*i, v);
            true
        }
        (Y::Map(m), Seg::K(k)) if !m.iter().any(|(x, _)| x == k) => {
            m.push((k.clone(), v));
            true
        }
        _ => false,
    }
}

enum Op {
    Put(Vec<Seg>, Y),
    Del(Vec<Seg>, bool),
    Ins(Vec<Seg>, Option<Y>),
    Same,
}

fn expect(old: &Y, new: &Y, op: &Op) -> bool {
    let mut e = old.clone();
    match op {
        Op::Same => old == new,
        Op::Put(p, v) => put(&mut e, p, v.clone()) && &e == new,
        Op::Del(p, n) => remove(&mut e, p, *n) && &e == new,
        Op::Ins(p, Some(v)) => ins(&mut e, p, v.clone()) && &e == new,
        Op::Ins(p, None) => {
            let mut nn = new.clone();
            remove(&mut nn, p, true) && &nn == old
        }
    }
}

fn step(d: &mut Lines, eds: Vec<Ed>, op: Op) -> Result<(), &'static str> {
    let old = tree(&d.l).ok_or("unsafe")?;
    let mut nd = d.clone();
    nd.apply(eds);
    let new = tree(&nd.l).ok_or("unsafe")?;
    if !expect(&old, &new, &op) {
        return Err("unsafe");
    }
    *d = nd;
    Ok(())
}

fn col_byte(lines: &[String], n: &Pn) -> usize {
    byte_at(&lines[n.line], n.col)
}

fn end_of(lines: &[String], from: usize, next: usize, col: usize) -> usize {
    let mut e = next;
    while e > from + 1 {
        let l = &lines[e - 1];
        let t = l.trim_start_matches([' ', '\t']);
        if t.is_empty() || (t.starts_with('#') && ind(l).len() <= col) {
            e -= 1;
        } else {
            break;
        }
    }
    e
}

#[derive(Clone, Debug)]
struct Ent {
    key: String,
    kn: Pn,
    v: Pn,
    a: usize,
    b: usize,
}

fn entries(lines: &[String], n: &Pn, end: usize) -> Vec<Ent> {
    let Pk::Map { ents, flow: false } = &n.k else { return Vec::new() };
    let mut out = Vec::new();
    for (i, (k, v)) in ents.iter().enumerate() {
        let next = ents.get(i + 1).map(|(x, _)| x.line).unwrap_or(end);
        let b = end_of(lines, k.line, next, col_byte(lines, k));
        out.push(Ent { key: key_of(k), kn: k.clone(), v: v.clone(), a: k.line, b });
    }
    out
}

fn items_of(lines: &[String], n: &Pn, end: usize) -> Vec<(Pn, usize, usize)> {
    let Pk::Seq { items, flow: false } = &n.k else { return Vec::new() };
    let mut out = Vec::new();
    for (i, it) in items.iter().enumerate() {
        let next = items.get(i + 1).map(|x| x.line).unwrap_or(end);
        let dash = dash_of(lines, it).unwrap_or(0);
        out.push((it.clone(), it.line, end_of(lines, it.line, next, dash)));
    }
    out
}

fn dash_of(lines: &[String], it: &Pn) -> Option<usize> {
    let line = &lines[it.line];
    let a = byte_at(line, it.col);
    let pre = &line[..a];
    let t = pre.trim_end_matches([' ', '\t']);
    if t.ends_with('-') && t[..t.len() - 1].trim_start_matches([' ', '\t']).is_empty() {
        Some(t.len() - 1)
    } else {
        None
    }
}

const SIMPLE: &[&str] = &["image", "container_name", "restart", "command"];
const LISTS: &[&str] = &["ports", "environment", "volumes", "depends_on", "networks", "extra_hosts", "labels"];
const RESTART: &[&str] = &["no", "always", "unless-stopped", "on-failure"];

#[derive(Clone, Debug)]
struct Row {
    line: usize,
    kind: &'static str,
    name: String,
    value: String,
    on: bool,
    ro: bool,
    path: Vec<Seg>,
    span: Option<(usize, usize)>,
    style: TScalarStyle,
    env: bool,
    list: Option<(Vec<Seg>, usize)>,
    a: usize,
    b: usize,
}

struct Svc {
    name: String,
    line: usize,
    a: usize,
    b: usize,
    rows: Vec<Row>,
}

struct Doc {
    root: Option<Pn>,
    svcs: Vec<Svc>,
    top: Vec<Ent>,
    services: Option<Ent>,
}

fn summary(y: &Y) -> String {
    match y {
        Y::Null => String::new(),
        Y::S(s) => s.clone(),
        Y::Seq(v) => v.iter().map(summary).collect::<Vec<_>>().join(" "),
        Y::Map(m) => m.iter().map(|(k, v)| if matches!(v, Y::Null) { k.clone() } else { format!("{k}={}", summary(v)) }).collect::<Vec<_>>().join(" "),
    }
}

fn uncomment(line: &str) -> Option<(usize, String)> {
    let i = ind(line).len();
    let r = line[i..].strip_prefix('#')?;
    let r = r.strip_prefix(' ').unwrap_or(r);
    Some((i, r.to_string()))
}

fn env_name(k: &str) -> bool {
    k.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
}

fn off_one(text: &str) -> Option<Y> {
    let lines = vec![text.to_string()];
    let y = tree(&lines)?;
    Some(y)
}

fn analyse(lines: &[String]) -> Option<Doc> {
    let root = load(lines)?;
    let n = lines.len();
    let mut doc = Doc { root: root.clone(), svcs: Vec::new(), top: Vec::new(), services: None };
    let Some(root) = root else { return Some(doc) };
    match &root.k {
        Pk::Map { flow: false, .. } => {}
        Pk::Sc { null: true, .. } => return Some(doc),
        _ => return None,
    }
    doc.top = entries(lines, &root, n);
    let Some(se) = doc.top.iter().find(|e| e.key == "services").cloned() else { return Some(doc) };
    doc.services = Some(se.clone());
    match &se.v.k {
        Pk::Map { flow: false, .. } => {}
        Pk::Sc { null: true, .. } => return Some(doc),
        _ => return Some(doc),
    }
    for s in entries(lines, &se.v, se.b) {
        let sp = vec![Seg::K("services".into()), Seg::K(s.key.clone())];
        let mut svc = Svc { name: s.key.clone(), line: s.a, a: s.a, b: s.b, rows: Vec::new() };
        let kids = entries(lines, &s.v, s.b);
        let ccol = kids.first().map(|k| col_byte(lines, &k.kn));
        let odd = s.v.odd || matches!(&s.v.k, Pk::Map { flow: true, .. });
        for e in &kids {
            let p = [sp.clone(), vec![Seg::K(e.key.clone())]].concat();
            let ro_row = |name: &str, y: &Y, line: usize| Row {
                line,
                kind: "set",
                name: name.into(),
                value: summary(y).trim_end().to_string(),
                on: true,
                ro: true,
                path: Vec::new(),
                span: None,
                style: TScalarStyle::Plain,
                env: false,
                list: None,
                a: line,
                b: line + 1,
            };
            if SIMPLE.contains(&e.key.as_str()) {
                let sp = if odd { None } else { span(lines, &e.v) }.filter(|_| e.b == e.a + 1 && e.v.line == e.a);
                let mut r = ro_row(&e.key, &to_y(&e.v), e.a);
                if let Some(x) = sp {
                    r.ro = false;
                    r.span = Some(x);
                    r.style = style_of(&e.v);
                    r.path = p.clone();
                }
                svc.rows.push(r);
                continue;
            }
            if LISTS.contains(&e.key.as_str()) && !odd && !e.v.odd {
                let env = e.key == "environment" || e.key == "labels";
                match &e.v.k {
                    Pk::Seq { flow: false, .. } => {
                        let its = items_of(lines, &e.v, e.b);
                        let dcol = its.first().and_then(|(it, _, _)| dash_of(lines, it));
                        for (k, (it, a, b)) in its.iter().enumerate() {
                            let ip = [p.clone(), vec![Seg::I(k)]].concat();
                            let sp = span(lines, it).filter(|_| *b == a + 1 && dash_of(lines, it).is_some());
                            let y = to_y(it);
                            let mut r = ro_row(&e.key, &y, *a);
                            r.list = Some((p.clone(), e.a));
                            if let (Some(x), Y::S(v)) = (sp, &y) {
                                r.ro = false;
                                r.span = Some(x);
                                r.style = style_of(it);
                                r.path = ip;
                                r.kind = "entry";
                                r.a = *a;
                                r.b = *b;
                                if env {
                                    if let Some((nm, val)) = v.split_once('=') {
                                        r.kind = "env";
                                        r.env = true;
                                        r.name = nm.to_string();
                                        r.value = val.to_string();
                                    }
                                }
                            }
                            svc.rows.push(r);
                        }
                        if let Some(dc) = dcol {
                            for i in e.a + 1..e.b {
                                if its.iter().any(|(_, a, b)| i >= *a && i < *b) || ind(&lines[i]).len() != dc {
                                    continue;
                                }
                                let Some((_, rest)) = uncomment(&lines[i]) else { continue };
                                let Some(Y::Seq(v)) = rest.starts_with("- ").then(|| off_one(&rest)).flatten() else { continue };
                                let [Y::S(v)] = v.as_slice() else { continue };
                                let mut r = ro_row(&e.key, &Y::S(v.clone()), i);
                                r.ro = false;
                                r.on = false;
                                r.kind = "entry";
                                r.list = Some((p.clone(), e.a));
                                if env {
                                    if let Some((nm, val)) = v.split_once('=') {
                                        r.kind = "env";
                                        r.env = true;
                                        r.name = nm.to_string();
                                        r.value = val.to_string();
                                    }
                                }
                                svc.rows.push(r);
                            }
                        }
                        continue;
                    }
                    Pk::Map { flow: false, .. } => {
                        let es = entries(lines, &e.v, e.b);
                        let kcol = es.first().map(|x| col_byte(lines, &x.kn));
                        for x in &es {
                            let y = to_y(&x.v);
                            let mut r = ro_row(&e.key, &Y::S(x.key.clone()), x.a);
                            r.list = Some((p.clone(), e.a));
                            r.a = x.a;
                            r.b = x.b;
                            if env {
                                r.name = x.key.clone();
                                r.value = summary(&y);
                                r.kind = "env";
                                let one = x.b == x.a + 1 && x.v.line == x.a;
                                let null = matches!(&x.v.k, Pk::Sc { null: true, v, .. } if v.is_empty()) && x.b == x.a + 1;
                                if let (true, Some(s)) = (one, span(lines, &x.v)) {
                                    r.ro = false;
                                    r.span = Some(s);
                                    r.style = style_of(&x.v);
                                    r.path = [p.clone(), vec![Seg::K(x.key.clone())]].concat();
                                } else if null && !x.kn.odd {
                                    r.ro = false;
                                    r.path = [p.clone(), vec![Seg::K(x.key.clone())]].concat();
                                }
                            } else {
                                r.kind = "entry";
                                r.path = [p.clone(), vec![Seg::K(x.key.clone())]].concat();
                            }
                            svc.rows.push(r);
                        }
                        if let (true, Some(kc)) = (env, kcol) {
                            for i in e.a + 1..e.b {
                                if es.iter().any(|x| i >= x.a && i < x.b) || ind(&lines[i]).len() != kc {
                                    continue;
                                }
                                let Some((_, rest)) = uncomment(&lines[i]) else { continue };
                                let Some(Y::Map(m)) = off_one(&rest) else { continue };
                                let [(k, v)] = m.as_slice() else { continue };
                                if !env_name(k) || matches!(v, Y::Seq(_) | Y::Map(_)) {
                                    continue;
                                }
                                let mut r = ro_row(k, v, i);
                                r.name = k.clone();
                                r.ro = false;
                                r.on = false;
                                r.kind = "env";
                                r.list = Some((p.clone(), e.a));
                                svc.rows.push(r);
                            }
                        }
                        continue;
                    }
                    Pk::Sc { null: true, .. } => continue,
                    _ => {}
                }
            }
            let y = to_y(&e.v);
            if LISTS.contains(&e.key.as_str()) || e.key == "<<" {
                let env = e.key == "environment" || e.key == "labels";
                let mut ro = Vec::new();
                match (&y, e.key.as_str()) {
                    (Y::Seq(v), _) => {
                        for x in v {
                            let mut r = ro_row(&e.key, x, e.a);
                            if let (true, Y::S(sv)) = (env, x) {
                                if let Some((n, val)) = sv.split_once('=') {
                                    r.kind = "env";
                                    r.name = n.into();
                                    r.value = val.into();
                                }
                            }
                            ro.push(r);
                        }
                    }
                    (Y::Map(m), "<<") => {
                        for (k, v) in m.iter().filter(|(k, _)| SIMPLE.contains(&k.as_str()) || LISTS.contains(&k.as_str())) {
                            ro.push(ro_row(k, v, e.a));
                        }
                    }
                    (Y::Map(m), _) => {
                        for (k, v) in m {
                            let mut r = ro_row(&e.key, &Y::S(k.clone()), e.a);
                            if env {
                                r = ro_row(k, v, e.a);
                                r.kind = "env";
                            }
                            ro.push(r);
                        }
                    }
                    _ => {}
                }
                if !ro.is_empty() {
                    for (k, mut r) in ro.into_iter().enumerate() {
                        r.b = k;
                        svc.rows.push(r);
                    }
                    continue;
                }
            }
            for i in e.a..e.b {
                if blank(&lines[i]) {
                    continue;
                }
                let mut r = ro_row("", &Y::Null, i);
                r.kind = "raw";
                r.value = lines[i].clone();
                svc.rows.push(r);
            }
        }
        if let (Some(cc), false) = (ccol, odd) {
            for i in s.a + 1..s.b {
                if kids.iter().any(|k| i >= k.a && i < k.b) || ind(&lines[i]).len() != cc {
                    continue;
                }
                let Some((_, rest)) = uncomment(&lines[i]) else { continue };
                let Some(Y::Map(m)) = off_one(&rest) else { continue };
                let [(k, Y::S(v))] = m.as_slice() else { continue };
                if !SIMPLE.contains(&k.as_str()) {
                    continue;
                }
                let mut r = Row { line: i, kind: "set", name: k.clone(), value: v.clone(), on: false, ro: false, path: Vec::new(), span: None, style: TScalarStyle::Plain, env: false, list: None, a: i, b: i + 1 };
                r.path = [sp.clone(), vec![Seg::K(k.clone())]].concat();
                svc.rows.push(r);
            }
        }
        if odd {
            for r in svc.rows.iter_mut() {
                r.ro = true;
            }
        }
        svc.rows.sort_by_key(|r| r.line);
        doc.svcs.push(svc);
    }
    Some(doc)
}

pub(crate) fn named(name: &str) -> bool {
    let y = name.ends_with(".yml") || name.ends_with(".yaml");
    y && (name.starts_with("docker-compose") || name.starts_with("compose.") || name.starts_with("compose-") || name == "compose.yml" || name == "compose.yaml")
}

pub(crate) fn services_line(text: &str) -> bool {
    text.lines().any(|l| l.trim_end() == "services:" || l.starts_with("services:"))
}

pub(crate) fn ok(text: &str) -> bool {
    let d = Lines::new(text);
    match analyse(&d.l) {
        Some(doc) => doc.services.as_ref().is_none_or(|s| matches!(s.v.k, Pk::Map { flow: false, .. } | Pk::Sc { null: true, .. })),
        None => false,
    }
}

fn item_of(r: &Row, chg: &[bool]) -> Item {
    let mut it = Item { id: if r.kind == "raw" { format!("R{}", r.line) } else if r.ro { format!("R{}_{}", r.line, r.b) } else { format!("L{}", r.line) }, line: r.line, kind: r.kind, on: r.on, name: r.name.clone(), value: r.value.clone(), ctl: if r.kind == "raw" { "none" } else { "text" }, ro: r.ro && r.kind != "raw", chg: chg.get(r.line).copied().unwrap_or(false), ..Default::default() };
    if r.kind != "env" && r.kind != "raw" && (SIMPLE.contains(&r.name.as_str()) || LISTS.contains(&r.name.as_str())) {
        it.label = Some(format!("fm.y.{}", r.name));
    }
    if r.name == "restart" && r.kind == "set" && !r.ro {
        it.ctl = "enum";
        it.opts = RESTART.iter().map(|s| s.to_string()).collect();
    }
    it
}

pub(crate) fn model(text: &str, base: Option<&str>) -> Model {
    let d = Lines::new(text);
    let chg = base.map(|b| changed(&Lines::new(b).lf(), &d.lf())).unwrap_or_else(|| vec![false; d.l.len()]);
    let mut groups = Vec::new();
    if let Some(doc) = analyse(&d.l) {
        let raw = |g: &mut Group, a: usize, b: usize| {
            for i in a..b {
                if !blank(&d.l[i]) {
                    g.items.push(Item { id: format!("R{i}"), line: i, kind: "raw", on: true, value: d.l[i].clone(), ctl: "none", chg: chg[i], ..Default::default() });
                }
            }
        };
        let mut p0 = Group { id: "P0".into(), kind: "part", tag: Some("main"), ..Default::default() };
        for e in &doc.top {
            match e.key.as_str() {
                "services" => {
                    if !matches!(e.v.k, Pk::Map { flow: false, .. } | Pk::Sc { null: true, .. }) {
                        raw(&mut p0, e.a, e.b);
                    }
                }
                "volumes" | "networks" | "secrets" | "configs" => {
                    let mut g = Group { id: format!("C{}", e.a), kind: "ctx", tag: Some("top"), title: e.key.clone(), ..Default::default() };
                    raw(&mut g, e.a + 1, e.b);
                    g.chg = chg[e.a];
                    groups.push(g);
                }
                _ => raw(&mut p0, e.a, e.b),
            }
        }
        if !p0.items.is_empty() {
            groups.insert(0, p0);
        }
        let at = groups.iter().position(|g| g.kind == "ctx").unwrap_or(groups.len());
        let svcs: Vec<Group> = doc
            .svcs
            .iter()
            .map(|s| Group { id: format!("B{}", s.line), kind: "block", tag: Some("service"), title: s.name.clone(), chg: chg[s.line], items: s.rows.iter().map(|r| item_of(r, &chg)).collect(), ..Default::default() })
            .collect();
        groups.splice(at..at, svcs);
    }
    Model { format: "compose", groups, templates: templates(), blocks: true }
}

struct TDef {
    id: &'static str,
    block: bool,
    fields: &'static [(&'static str, &'static str, bool, &'static str)],
}

struct Img {
    id: &'static str,
    image: &'static str,
    ports: &'static [&'static str],
    vols: &'static [(&'static str, &'static str)],
    binds: &'static [&'static str],
    env: &'static [(&'static str, &'static str)],
    command: &'static [&'static str],
}

const IMGS: &[Img] = &[
    Img { id: "nginx", image: "nginx", ports: &["80"], vols: &[("html", "/usr/share/nginx/html")], binds: &[], env: &[], command: &[] },
    Img { id: "caddy", image: "caddy", ports: &["80", "443", "443/udp"], vols: &[("data", "/data"), ("config", "/config")], binds: &[], env: &[], command: &[] },
    Img { id: "traefik", image: "traefik:v3.8", ports: &["80"], vols: &[], binds: &["/var/run/docker.sock:/var/run/docker.sock:ro"], env: &[], command: &["--providers.docker=true", "--entrypoints.web.address=:80"] },
    Img { id: "postgres", image: "postgres", ports: &["5432"], vols: &[("data", "/var/lib/postgresql")], binds: &[], env: &[("dbpass", "POSTGRES_PASSWORD"), ("dbuser", "POSTGRES_USER"), ("dbname", "POSTGRES_DB")], command: &[] },
    Img { id: "mysql", image: "mysql", ports: &["3306"], vols: &[("data", "/var/lib/mysql")], binds: &[], env: &[("rootpw", "MYSQL_ROOT_PASSWORD"), ("dbname", "MYSQL_DATABASE")], command: &[] },
    Img { id: "mariadb", image: "mariadb", ports: &["3306"], vols: &[("data", "/var/lib/mysql")], binds: &[], env: &[("rootpw", "MARIADB_ROOT_PASSWORD"), ("dbname", "MARIADB_DATABASE")], command: &[] },
    Img { id: "redis", image: "redis", ports: &["6379"], vols: &[("data", "/data")], binds: &[], env: &[], command: &[] },
    Img { id: "mongodb", image: "mongo", ports: &["27017"], vols: &[("data", "/data/db")], binds: &[], env: &[("dbuser", "MONGO_INITDB_ROOT_USERNAME"), ("dbpass", "MONGO_INITDB_ROOT_PASSWORD")], command: &[] },
    Img { id: "adminer", image: "adminer", ports: &["8080"], vols: &[], binds: &[], env: &[], command: &[] },
    Img { id: "portainer", image: "portainer/portainer-ce:lts", ports: &["9443"], vols: &[("data", "/data")], binds: &["/var/run/docker.sock:/var/run/docker.sock"], env: &[], command: &[] },
    Img { id: "uptime-kuma", image: "louislam/uptime-kuma:2", ports: &["3001"], vols: &[("data", "/app/data")], binds: &[], env: &[], command: &[] },
];

const DEFS: &[TDef] = &[
    TDef { id: "port", block: false, fields: &[("map", "pmap", true, "")] },
    TDef { id: "env", block: false, fields: &[("name", "ename", true, ""), ("value", "text", false, "")] },
    TDef { id: "volume", block: false, fields: &[("mount", "mount", true, "")] },
    TDef { id: "depends", block: false, fields: &[("service", "svc", true, "")] },
    TDef { id: "network", block: false, fields: &[("network", "svc", true, "")] },
    TDef { id: "health", block: false, fields: &[("cmd", "word", true, ""), ("interval", "dur", true, "30s")] },
    TDef { id: "logs", block: false, fields: &[("size", "size", true, "10m"), ("files", "count", true, "3")] },
    TDef { id: "limits", block: false, fields: &[("mem", "size", true, "512m"), ("cpus", "cpus", true, "1.0")] },
    TDef { id: "hosts", block: false, fields: &[("host", "xhost", true, "host.docker.internal:host-gateway")] },
    TDef { id: "label", block: false, fields: &[("name", "lname", true, ""), ("value", "text", false, "")] },
    TDef { id: "blank", block: true, fields: &[("name", "svc", true, ""), ("image", "image", true, "")] },
];

fn img_fields(m: &Img) -> Vec<(&'static str, &'static str, bool, String)> {
    let mut f = vec![("name", "svc", true, m.id.to_string()), ("port", "port", true, m.ports[0].to_string())];
    for (k, var) in m.env {
        let req = *k != "dbname" && !(*k == "dbuser" && var.starts_with("POSTGRES"));
        f.push((k, if k.ends_with("pass") || k.ends_with("pw") { "secret" } else { "svc" }, req, String::new()));
    }
    f
}

pub(crate) fn templates() -> Vec<Template> {
    let tf = |k: &'static str, kind: &'static str, req: bool, def: String| TplField { k, label: format!("fm.f.{k}"), kind, req, def, opts: Vec::new() };
    let mut out: Vec<Template> = DEFS
        .iter()
        .map(|d| Template {
            id: d.id,
            label: format!("fm.t.compose.{}", d.id),
            desc: format!("fm.t.compose.{}.d", d.id),
            block: d.block,
            top: false,
            on: if d.block { Vec::new() } else { vec!["service"] },
            fields: d.fields.iter().map(|(k, kind, req, def)| tf(k, kind, *req, def.to_string())).collect(),
        })
        .collect();
    for m in IMGS {
        out.push(Template {
            id: m.id,
            label: format!("fm.t.compose.{}", m.id),
            desc: format!("fm.t.compose.{}.d", m.id),
            block: true,
            top: false,
            on: Vec::new(),
            fields: img_fields(m).into_iter().map(|(k, kind, req, def)| tf(k, kind, req, def)).collect(),
        });
    }
    out
}

fn check(kind: &str, v: &str) -> Result<(), &'static str> {
    if !clean(v) {
        return Err("newline");
    }
    let ok = match kind {
        "svc" => !v.is_empty() && v.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_' || c == b'-' || c == b'.') && v.as_bytes()[0].is_ascii_alphanumeric(),
        "image" => !v.is_empty() && !v.contains([' ', '\t', '#', '"', '\'']),
        "pmap" => !v.is_empty() && v.bytes().all(|c| c.is_ascii_digit() || b".:-/[]abcdefABCDEFtcpudp".contains(&c)) && v.bytes().any(|c| c.is_ascii_digit()),
        "mount" => !v.is_empty() && !v.contains([' ', '\t', '#', '"']),
        "ename" | "lname" => env_name(v) || (kind == "lname" && !v.is_empty() && v.bytes().all(|c| c.is_ascii_alphanumeric() || b"._-/".contains(&c))),
        "dur" => !v.is_empty() && v.bytes().all(|c| c.is_ascii_digit() || b"hmsu".contains(&c)) && v.as_bytes()[0].is_ascii_digit(),
        "count" => v.parse::<u32>().ok().is_some_and(|n| (1..=1000).contains(&n)),
        "cpus" => v.parse::<f64>().ok().is_some_and(|n| n > 0.0 && n <= 1024.0),
        "xhost" => v.split_once(':').is_some_and(|(h, a)| !h.is_empty() && !a.is_empty() && !v.contains([' ', '\t', '#', '"'])),
        "secret" => !v.is_empty(),
        "port" => v.parse::<u32>().ok().is_some_and(|n| (1..=65535).contains(&n)),
        "restart" => RESTART.contains(&v),
        _ => return super::check_kind(kind, v),
    };
    ok.then_some(()).ok_or(match kind {
        "svc" | "ename" | "lname" => "name",
        "count" | "port" | "cpus" => "number",
        _ => "value",
    })
}

fn id_line(d: &Lines, id: &str) -> Option<(char, usize)> {
    let mut chars = id.chars();
    let c = chars.next()?;
    let n: usize = chars.as_str().parse().ok()?;
    Some((c, d.at(n)?))
}

fn row_at(doc: &Doc, l: usize) -> Option<(usize, Row)> {
    doc.svcs.iter().enumerate().find_map(|(si, s)| s.rows.iter().find(|r| r.line == l && r.kind != "raw").map(|r| (si, r.clone())))
}

fn unit_of(lines: &[String], doc: &Doc) -> (String, usize) {
    for s in &doc.svcs {
        let sc = ind(&lines[s.line]).len();
        let ent = doc.services.as_ref().map(|e| ind(&lines[e.a]).len()).unwrap_or(0);
        if sc > ent {
            let u = sc - ent;
            let mut dash = u;
            for r in &s.rows {
                if let Some((_, kl)) = r.list {
                    if r.kind != "raw" && r.on {
                        let kc = ind(&lines[kl]).len();
                        dash = ind(&lines[r.line]).len().saturating_sub(kc);
                        return (" ".repeat(u), dash);
                    }
                }
            }
            return (" ".repeat(u), dash);
        }
    }
    ("  ".into(), 2)
}

fn svc_child(lines: &[String], doc: &Doc, si: usize) -> String {
    let s = &doc.svcs[si];
    for i in s.a + 1..s.b {
        let l = &lines[i];
        if !blank(l) && !l.trim_start().starts_with('#') {
            return ind(l).to_string();
        }
    }
    format!("{}{}", ind(&lines[s.line]), unit_of(lines, doc).0)
}

fn sp(k: &str) -> Seg {
    Seg::K(k.to_string())
}

fn emit(y: &Y, at: &str, u: &str, dash: usize, out: &mut Vec<String>) {
    emit_q(y, at, u, dash, out, TScalarStyle::Plain)
}

fn emit_q(y: &Y, at: &str, u: &str, dash: usize, out: &mut Vec<String>, q: TScalarStyle) {
    if let Y::Map(m) = y {
        for (k, v) in m {
            match v {
                Y::Null => out.push(format!("{at}{k}:")),
                Y::S(s) => out.push(format!("{at}{k}: {}", quote(s, q))),
                Y::Seq(items) => {
                    out.push(format!("{at}{k}:"));
                    for it in items {
                        if let Y::S(s) = it {
                            out.push(format!("{at}{}- {}", " ".repeat(dash), quote(s, TScalarStyle::DoubleQuoted)));
                        }
                    }
                }
                Y::Map(_) => {
                    out.push(format!("{at}{k}:"));
                    let q = if k == "environment" { TScalarStyle::DoubleQuoted } else { q };
                    emit_q(v, &format!("{at}{u}"), u, dash, out, q);
                }
            }
        }
    }
}

fn s(v: &str) -> Y {
    Y::S(v.to_string())
}

fn svc_index(doc: &Doc, l: usize) -> Option<usize> {
    doc.svcs.iter().position(|s| s.line == l)
}

fn insert_gap(lines: &[String], at: usize, out: &mut Vec<String>) {
    if at > 0 && !blank(&lines[at - 1]) {
        out.insert(0, String::new());
    }
}

fn add_key(d: &mut Lines, si: usize, key: &str, v: Y) -> Result<(), &'static str> {
    let doc = analyse(&d.l).ok_or("unsafe")?;
    let s = &doc.svcs[si];
    let mut cur = tree(&d.l).ok_or("unsafe")?;
    if get_mut(&mut cur, &[sp("services"), sp(&s.name), sp(key)]).is_some() {
        if let Y::S(val) = &v {
            if let Some(r) = s.rows.iter().find(|r| r.path.last() == Some(&sp(key)) && r.on && !r.ro && r.span.is_some()) {
                return set_row(d, &r.clone(), val);
            }
        }
        return Err("exists");
    }
    let (u, dash) = unit_of(&d.l, &doc);
    let mut out = Vec::new();
    emit(&Y::Map(vec![(key.to_string(), v.clone())]), &svc_child(&d.l, &doc, si), &u, dash, &mut out);
    let at = s.b;
    let p = vec![sp("services"), sp(&s.name), sp(key)];
    step(d, vec![Ed::Ins(at, out)], Op::Put(p, v))
}

fn set_row(d: &mut Lines, r: &Row, v: &str) -> Result<(), &'static str> {
    if r.ro {
        return Err("unsafe");
    }
    let l = r.line;
    let line = d.l[l].clone();
    let full = if r.env && r.kind == "env" && r.span.is_some() && r.list.as_ref().is_some_and(|_| r.path.last().is_some_and(|x| matches!(x, Seg::I(_)))) { format!("{}={v}", r.name) } else { v.to_string() };
    if !r.on {
        let (i, rest) = uncomment(&line).ok_or("unknown")?;
        let mut tmp = Lines::new(&format!("{rest}\n"));
        let one = analyse_one(&tmp.l).ok_or("unknown")?;
        let (a, b, style) = one;
        let newtok = quote(&full_off(r, v, &rest), style);
        tmp.l[0].replace_range(a..b, &newtok);
        let prefix = &line[..line.len() - rest.len()];
        let _ = i;
        let nl = format!("{prefix}{}", tmp.l[0]);
        return step(d, vec![Ed::Rep(l, nl)], Op::Same);
    }
    let nl = match r.span {
        Some((a, b)) => format!("{}{}{}", &line[..a], quote(&full, r.style), &line[b..]),
        None => {
            let c = line.find(':').ok_or("unsafe")?;
            let rest = &line[c + 1..];
            if !tail_ok(rest) {
                return Err("unsafe");
            }
            format!("{}: {}{}", &line[..c], quote(&full, TScalarStyle::Plain), if rest.trim().is_empty() { "" } else { rest })
        }
    };
    step(d, vec![Ed::Rep(l, nl)], Op::Put(r.path.clone(), s(&full)))
}

fn full_off(r: &Row, v: &str, rest: &str) -> String {
    if r.kind == "env" && rest.starts_with("- ") {
        format!("{}={v}", r.name)
    } else {
        v.to_string()
    }
}

fn analyse_one(l: &[String]) -> Option<(usize, usize, TScalarStyle)> {
    let root = load(l)??;
    let n = match &root.k {
        Pk::Seq { items, flow: false } if items.len() == 1 => items[0].clone(),
        Pk::Map { ents, flow: false } if ents.len() == 1 => ents[0].1.clone(),
        _ => return None,
    };
    let (a, b) = span(l, &n)?;
    Some((a, b, style_of(&n)))
}

fn add_item(d: &mut Lines, si: usize, key: &str, v: &str, as_map: Option<&str>) -> Result<(), &'static str> {
    let doc = analyse(&d.l).ok_or("unsafe")?;
    let sv = &doc.svcs[si];
    let (u, dash) = unit_of(&d.l, &doc);
    let base = vec![sp("services"), sp(&sv.name), sp(key)];
    let ent = doc.root.as_ref().and_then(|r| {
        let top = entries(&d.l, r, d.l.len());
        let se = top.into_iter().find(|e| e.key == "services")?;
        let sv = entries(&d.l, &se.v, se.b).into_iter().find(|e| e.key == sv.name)?;
        entries(&d.l, &sv.v, sv.b).into_iter().find(|e| e.key == key)
    });
    let Some(e) = ent else {
        let y = match as_map {
            Some(name) => Y::Map(vec![(name.to_string(), s_or_null(v))]),
            None => Y::Seq(vec![s(v)]),
        };
        let mut out = Vec::new();
        emit(&Y::Map(vec![(key.to_string(), y.clone())]), &svc_child(&d.l, &doc, si), &u, dash, &mut out);
        if as_map.is_some() {
            restyle(&mut out, v);
        }
        return step(d, vec![Ed::Ins(sv.b, out)], Op::Put(base, y));
    };
    if e.v.odd {
        return Err("unsafe");
    }
    let kc = ind(&d.l[e.a]).to_string();
    match (&e.v.k, as_map) {
        (Pk::Seq { flow: false, items }, None) => {
            let its = items_of(&d.l, &e.v, e.b);
            let last = its.last().ok_or("unsafe")?;
            let line = &d.l[last.0.line];
            let dc = dash_of(&d.l, &last.0).ok_or("unsafe")?;
            let pre = &line[..byte_at(line, last.0.col)];
            let pre = if pre.len() > dc + 2 { format!("{}- ", &line[..dc]) } else { pre.to_string() };
            let mut count: Vec<(TScalarStyle, usize)> = Vec::new();
            for (it, _, _) in &its {
                if let Pk::Sc { style, null: false, .. } = &it.k {
                    match count.iter_mut().find(|(s, _)| s == style) {
                        Some(c) => c.1 += 1,
                        None => count.push((*style, 1)),
                    }
                }
            }
            let best = count.iter().map(|c| c.1).max().unwrap_or(0);
            let st = its.iter().rev().find_map(|(it, _, _)| count.iter().find(|(s, n)| *n == best && *s == style_of(it)).map(|c| c.0)).unwrap_or(TScalarStyle::DoubleQuoted);
            let nl = format!("{pre}{}", quote(v, if matches!(st, TScalarStyle::Plain | TScalarStyle::SingleQuoted | TScalarStyle::DoubleQuoted) { st } else { TScalarStyle::DoubleQuoted }));
            let mut p = base;
            p.push(Seg::I(items.len()));
            step(d, vec![Ed::Ins(e.b, vec![nl])], Op::Ins(p, Some(s(v))))
        }
        (Pk::Map { flow: false, ents }, Some(name)) => {
            if ents.iter().any(|(k, _)| key_of(k) == name) {
                return Err("exists");
            }
            let es = entries(&d.l, &e.v, e.b);
            let last = es.last().ok_or("unsafe")?;
            let st = if matches!(last.v.k, Pk::Sc { null: false, .. }) { style_of(&last.v) } else { TScalarStyle::Plain };
            let at = ind(&d.l[last.a]).to_string();
            let nl = if v.is_empty() { format!("{at}{name}:") } else { format!("{at}{name}: {}", quote(v, st)) };
            let mut p = base;
            p.push(sp(name));
            step(d, vec![Ed::Ins(e.b, vec![nl])], Op::Ins(p, Some(s_or_null(v))))
        }
        (Pk::Seq { flow: false, items }, Some(name)) if key == "environment" || key == "labels" => {
            let _ = items;
            add_item(d, si, key, &format!("{name}={v}"), None)
        }
        (Pk::Map { flow: false, .. }, None) if key == "networks" => add_item(d, si, key, "", Some(v)),
        (Pk::Sc { null: true, .. }, _) => {
            let y = match as_map {
                Some(name) => Y::Map(vec![(name.to_string(), s_or_null(v))]),
                None => Y::Seq(vec![s(v)]),
            };
            let mut out = Vec::new();
            emit(&Y::Map(vec![(key.to_string(), y.clone())]), &kc, &u, dash, &mut out);
            out.remove(0);
            if as_map.is_some() {
                restyle(&mut out, v);
            }
            step(d, vec![Ed::Ins(e.b, out)], Op::Put(base, y))
        }
        _ => Err("unsafe"),
    }
}

fn restyle(out: &mut [String], v: &str) {
    if let Some(l) = out.last_mut() {
        if v.is_empty() {
            return;
        }
        if plain_ok(v) {
            let q = quote(v, TScalarStyle::DoubleQuoted);
            if let Some(p) = l.rfind(&q) {
                l.replace_range(p.., v);
            }
        }
    }
}

fn s_or_null(v: &str) -> Y {
    if v.is_empty() {
        Y::Null
    } else {
        s(v)
    }
}

fn add_top_volume(d: &mut Lines, name: &str) -> Result<(), &'static str> {
    let doc = analyse(&d.l).ok_or("unsafe")?;
    let (u, _) = unit_of(&d.l, &doc);
    let p = vec![sp("volumes"), sp(name)];
    match doc.top.iter().find(|e| e.key == "volumes") {
        Some(e) => match &e.v.k {
            Pk::Map { flow: false, ents } if !e.v.odd => {
                if ents.iter().any(|(k, _)| key_of(k) == name) {
                    return Ok(());
                }
                let at = ind(&d.l[ents[0].0.line]).to_string();
                step(d, vec![Ed::Ins(e.b, vec![format!("{at}{name}:")])], Op::Ins(p, Some(Y::Null)))
            }
            Pk::Sc { null: true, .. } => step(d, vec![Ed::Ins(e.b, vec![format!("{u}{name}:")])], Op::Put(p, Y::Null)),
            _ => Err("unsafe"),
        },
        None => {
            let mut out = vec!["volumes:".to_string(), format!("{u}{name}:")];
            insert_gap(&d.l, d.l.len(), &mut out);
            step(d, vec![Ed::Ins(d.l.len(), out)], Op::Put(vec![sp("volumes")], Y::Map(vec![(name.to_string(), Y::Null)])))
        }
    }
}

fn add_service(d: &mut Lines, name: &str, y: Y) -> Result<(), &'static str> {
    let doc = analyse(&d.l).ok_or("unsafe")?;
    let (u, dash) = unit_of(&d.l, &doc);
    let p = vec![sp("services"), sp(name)];
    match &doc.services {
        Some(se) => {
            if doc.svcs.iter().any(|x| x.name == name) {
                return Err("exists");
            }
            match &se.v.k {
                Pk::Map { flow: false, .. } if !se.v.odd => {
                    let last = doc.svcs.last().ok_or("unsafe")?;
                    let at = ind(&d.l[last.line]).to_string();
                    let mut out = vec![format!("{at}{name}:")];
                    emit(&y, &format!("{at}{u}"), &u, dash, &mut out);
                    let gapped = doc.svcs.len() > 1 && blank(&d.l[doc.svcs[1].line - 1]);
                    if gapped {
                        out.insert(0, String::new());
                    }
                    step(d, vec![Ed::Ins(se.b, out)], Op::Put(p, y))
                }
                Pk::Sc { null: true, .. } => {
                    let mut out = vec![format!("{u}{name}:")];
                    emit(&y, &format!("{u}{u}"), &u, dash, &mut out);
                    step(d, vec![Ed::Ins(se.b, out)], Op::Put(p, y))
                }
                _ => Err("unsafe"),
            }
        }
        None => {
            let mut out = vec!["services:".to_string(), format!("{u}{name}:")];
            emit(&y, &format!("{u}{u}"), &u, dash, &mut out);
            insert_gap(&d.l, d.l.len(), &mut out);
            step(d, vec![Ed::Ins(d.l.len(), out)], Op::Put(vec![sp("services")], Y::Map(vec![(name.to_string(), y)])))
        }
    }
}

fn add(d: &mut Lines, group: &str, tpl: &str, fields: &BTreeMap<String, String>) -> Result<(), (String, &'static str)> {
    let img = IMGS.iter().find(|m| m.id == tpl);
    let def = DEFS.iter().find(|x| x.id == tpl);
    let flds: Vec<(&str, &str, bool, String)> = match (img, def) {
        (Some(m), _) => img_fields(m),
        (None, Some(t)) => t.fields.iter().map(|(k, kind, req, dv)| (*k, *kind, *req, dv.to_string())).collect(),
        _ => return Err((String::new(), "tpl")),
    };
    let mut v = BTreeMap::new();
    for (k, kind, req, dv) in &flds {
        let x = fields.get(*k).map(|s| if *kind == "secret" { s.clone() } else { s.trim().to_string() }).unwrap_or_default();
        let x = if x.is_empty() { dv.clone() } else { x };
        if x.is_empty() {
            if *req {
                return Err((k.to_string(), "required"));
            }
        } else {
            check(kind, &x).map_err(|c| (k.to_string(), c))?;
        }
        v.insert(k.to_string(), x);
    }
    let g = |k: &str| v.get(k).cloned().unwrap_or_default();
    let e = |c: &'static str| (String::new(), c);
    if let Some(m) = img {
        let name = g("name");
        let mut ents = vec![("image".to_string(), s(m.image)), ("restart".to_string(), s("unless-stopped"))];
        if !m.command.is_empty() {
            ents.push(("command".into(), Y::Seq(m.command.iter().map(|x| s(x)).collect())));
        }
        let env: Vec<(String, Y)> = m.env.iter().filter(|(k, _)| !g(k).is_empty()).map(|(k, var)| (var.to_string(), s(&g(k).replace('$', "$$")))).collect();
        if !env.is_empty() {
            ents.push(("environment".into(), Y::Map(env)));
        }
        let ports: Vec<Y> = m.ports.iter().enumerate().map(|(i, p)| if i == 0 { s(&format!("{}:{}", g("port"), p)) } else { s(&p.split_once('/').map(|(n, pr)| format!("{n}:{n}/{pr}")).unwrap_or_else(|| format!("{p}:{p}"))) }).collect();
        ents.push(("ports".into(), Y::Seq(ports)));
        let mut vols: Vec<Y> = m.vols.iter().map(|(n, path)| s(&format!("{name}_{n}:{path}"))).collect();
        vols.extend(m.binds.iter().map(|b| s(b)));
        if !vols.is_empty() {
            ents.push(("volumes".into(), Y::Seq(vols)));
        }
        add_service(d, &name, Y::Map(ents)).map_err(|c| if c == "exists" { ("name".to_string(), "exists") } else { e(c) })?;
        for (n, _) in m.vols {
            add_top_volume(d, &format!("{name}_{n}")).map_err(e)?;
        }
        return Ok(());
    }
    if tpl == "blank" {
        let y = Y::Map(vec![("image".into(), s(&g("image")))]);
        return add_service(d, &g("name"), y).map_err(|c| if c == "exists" { ("name".to_string(), "exists") } else { e(c) });
    }
    let doc = analyse(&d.l).ok_or(e("unsafe"))?;
    let (c, l) = id_line(d, group).ok_or(e("unknown"))?;
    let si = if c == 'B' { svc_index(&doc, l) } else { None }.ok_or(e("unknown"))?;
    if doc.svcs[si].rows.iter().all(|r| r.ro) && !doc.svcs[si].rows.is_empty() {
        return Err(e("unsafe"));
    }
    let r = match tpl {
        "port" => add_item(d, si, "ports", &g("map"), None),
        "volume" => add_item(d, si, "volumes", &g("mount"), None),
        "depends" => add_item(d, si, "depends_on", &g("service"), None),
        "network" => add_item(d, si, "networks", &g("network"), None),
        "hosts" => add_item(d, si, "extra_hosts", &g("host"), None),
        "env" => {
            let list = doc.svcs[si].rows.iter().any(|r| r.kind == "env" && r.path.last().is_some_and(|x| matches!(x, Seg::I(_))) && r.list.as_ref().is_some_and(|(p, _)| p.last() == Some(&sp("environment"))));
            let other_list = !doc.svcs[si].rows.iter().any(|r| r.list.as_ref().is_some_and(|(p, _)| p.last() == Some(&sp("environment")))) && doc.svcs.iter().any(|s| s.rows.iter().any(|r| r.kind == "env" && r.path.last().is_some_and(|x| matches!(x, Seg::I(_))) && r.list.as_ref().is_some_and(|(p, _)| p.last() == Some(&sp("environment")))));
            if list || other_list {
                add_item(d, si, "environment", &format!("{}={}", g("name"), g("value")), None)
            } else {
                add_item(d, si, "environment", &g("value"), Some(&g("name")))
            }
        }
        "label" => add_item(d, si, "labels", &g("value"), Some(&g("name"))),
        "health" => add_key(
            d,
            si,
            "healthcheck",
            Y::Map(vec![("test".into(), Y::Seq(vec![s("CMD-SHELL"), s(&g("cmd"))])), ("interval".into(), s(&g("interval"))), ("timeout".into(), s("5s")), ("retries".into(), s("3"))]),
        ),
        "logs" => add_key(d, si, "logging", Y::Map(vec![("driver".into(), s("json-file")), ("options".into(), Y::Map(vec![("max-size".into(), s(&g("size"))), ("max-file".into(), s(&g("files")))]))])),
        "limits" => add_key(d, si, "mem_limit", s(&g("mem"))).and_then(|_| add_key(d, si, "cpus", s(&g("cpus")))),
        _ => Err("tpl"),
    };
    r.map_err(|c| if c == "exists" { (String::new(), "exists") } else { e(c) })
}

fn remove_range(d: &mut Lines, a: usize, b: usize, op: Op) -> Result<(), &'static str> {
    let (mut a, mut b) = (a, b);
    if a > 0 && blank(&d.l[a - 1]) && (b >= d.l.len() || blank(&d.l[b])) {
        a -= 1;
    } else if a == 0 && b < d.l.len() && blank(&d.l[b]) {
        b += 1;
    }
    step(d, vec![Ed::Del(a, b)], op)
}

fn one(d: &mut Lines, ed: &Edit) -> Result<(), (String, &'static str)> {
    let e = |k: &str, c: &'static str| (k.to_string(), c);
    let doc = analyse(&d.l).ok_or(e("", "unsafe"))?;
    match ed {
        Edit::On { id, on } => {
            let (_, l) = id_line(d, id).ok_or(e("on", "unknown"))?;
            let (si, r) = row_at(&doc, l).ok_or(e("on", "unknown"))?;
            if r.ro || r.kind == "raw" || r.b != r.a + 1 && r.on {
                return Err(e("on", "unsafe"));
            }
            if r.on == *on {
                return Ok(());
            }
            let line = d.l[l].clone();
            if !*on {
                let i = ind(&line).len();
                let nl = format!("{}# {}", &line[..i], &line[i..]);
                return step(d, vec![Ed::Rep(l, nl)], Op::Del(r.path.clone(), true)).map_err(|c| e("on", c));
            }
            let (i, rest) = uncomment(&line).ok_or(e("on", "unknown"))?;
            let nl = format!("{}{}", &line[..i], rest);
            let p = match &r.list {
                Some((lp, _)) if rest.starts_with("- ") => {
                    let n = doc.svcs[si].rows.iter().filter(|x| x.on && x.line < l && x.list.as_ref().is_some_and(|(q, _)| q == lp)).count();
                    [lp.clone(), vec![Seg::I(n)]].concat()
                }
                Some((lp, _)) => [lp.clone(), vec![sp(&r.name)]].concat(),
                None => r.path.clone(),
            };
            step(d, vec![Ed::Rep(l, nl)], Op::Ins(p, None)).map_err(|c| e("on", c))
        }
        Edit::Set { id, v } | Edit::Field { id, v, .. } => {
            let (_, l) = id_line(d, id).ok_or(e("value", "unknown"))?;
            let (_, r) = row_at(&doc, l).ok_or(e("value", "unknown"))?;
            if r.ro {
                return Err(e("value", "unsafe"));
            }
            let kind = match r.name.as_str() {
                "restart" if r.kind == "set" => "restart",
                "image" if r.kind == "set" => "image",
                _ if r.kind == "env" => "text",
                "ports" => "pmap",
                "volumes" => "mount",
                "depends_on" | "networks" => "svc",
                _ => "word",
            };
            check(kind, v).map_err(|c| e("value", c))?;
            set_row(d, &r, v).map_err(|c| e("value", c))
        }
        Edit::Remove { id } => {
            let (c, l) = id_line(d, id).ok_or(e("", "unknown"))?;
            if c == 'B' {
                let si = svc_index(&doc, l).ok_or(e("", "unknown"))?;
                let s = &doc.svcs[si];
                return remove_range(d, s.a, s.b, Op::Del(vec![sp("services"), sp(&s.name)], false)).map_err(|c| e("", c));
            }
            let (si, r) = row_at(&doc, l).ok_or(e("", "unknown"))?;
            if !r.on {
                return step(d, vec![Ed::Del(l, l + 1)], Op::Same).map_err(|c| e("", c));
            }
            if r.ro || r.path.is_empty() {
                return Err(e("", "unsafe"));
            }
            if let Some((lp, kl)) = &r.list {
                let others = doc.svcs[si].rows.iter().filter(|x| x.on && x.line != l && x.list.as_ref().is_some_and(|(q, _)| q == lp)).count();
                if others == 0 {
                    let s = &doc.svcs[si];
                    let ent = s.rows.iter().filter(|x| x.list.as_ref().is_some_and(|(q, _)| q == lp)).map(|x| x.b).max().unwrap_or(r.b);
                    let kc = ind(&d.l[*kl]).len();
                    let mut b = ent;
                    while b < s.b && !blank(&d.l[b]) && ind(&d.l[b]).len() > kc {
                        b += 1;
                    }
                    return step(d, vec![Ed::Del(*kl, b)], Op::Del(lp.clone(), false)).map_err(|c| e("", c));
                }
            }
            step(d, vec![Ed::Del(r.a, r.b)], Op::Del(r.path.clone(), false)).map_err(|c| e("", c))
        }
        Edit::Add { group, tpl, fields, .. } => add(d, group, tpl, fields),
    }
}

pub(crate) fn apply(text: &str, edits: &[Edit]) -> Applied {
    let _memo = Memo::on();
    let mut d = Lines::new(text);
    let mut errors = Vec::new();
    for ed in edits {
        let snap = d.clone();
        if let Err((k, code)) = one(&mut d, ed) {
            d = snap;
            let id = match ed {
                Edit::On { id, .. } | Edit::Set { id, .. } | Edit::Field { id, .. } | Edit::Remove { id } => id.clone(),
                Edit::Add { key, .. } => key.clone(),
            };
            errors.push(Problem { id, k, code });
        }
    }
    Applied { text: d.text(), errors }
}

#[cfg(test)]
pub(crate) fn guard(old: &str, new: &str, op: &str, path: &[&str], v: Option<&str>) -> bool {
    let (Some(a), Some(b)) = (tree(&Lines::new(old).l), tree(&Lines::new(new).l)) else { return false };
    let p: Vec<Seg> = path.iter().map(|x| x.parse::<usize>().map(Seg::I).unwrap_or_else(|_| sp(x))).collect();
    let op = match op {
        "put" => Op::Put(p, v.map(s).unwrap_or(Y::Null)),
        "del" => Op::Del(p, false),
        "ins" => Op::Ins(p, None),
        _ => Op::Same,
    };
    expect(&a, &b, &op)
}
