use super::span::{blank, ind, Ed, Lines};
use super::{changed, clean, Applied, Edit, Field, Group, Item, Model, Problem, Template, TplField};
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
struct Tok {
    l0: usize,
    s: usize,
    l1: usize,
    e: usize,
    k: u8,
    v: String,
}

#[derive(Clone, Debug)]
struct Stmt {
    name: String,
    args: Vec<String>,
    t0: usize,
    te: usize,
    close: Option<usize>,
    kids: Vec<Stmt>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Node {
    name: String,
    args: Vec<String>,
    kids: Option<Vec<Node>>,
}

fn lex(lines: &[String]) -> Option<Vec<Tok>> {
    let mut out = Vec::new();
    let mut li = 0;
    let mut i = 0;
    while li < lines.len() {
        let b = lines[li].as_bytes();
        if i >= b.len() {
            li += 1;
            i = 0;
            continue;
        }
        let c = b[i];
        if c == b' ' || c == b'\t' {
            i += 1;
            continue;
        }
        if c == b'#' {
            li += 1;
            i = 0;
            continue;
        }
        if c == b';' || c == b'{' || c == b'}' {
            out.push(Tok { l0: li, s: i, l1: li, e: i + 1, k: c, v: String::new() });
            i += 1;
            let lua = c == b'{' && out.len() > 1 && out[out.len() - 2].k == b'w' && out[out.len() - 2].v.ends_with("_lua_block");
            if lua {
                let (mut depth, mut q) = (1usize, 0u8);
                loop {
                    let bb = lines[li].as_bytes();
                    if i >= bb.len() {
                        li += 1;
                        i = 0;
                        if li >= lines.len() {
                            return None;
                        }
                        continue;
                    }
                    let ch = bb[i];
                    if q != 0 {
                        if ch == b'\\' {
                            i += 1;
                        } else if ch == q {
                            q = 0;
                        }
                    } else if ch == b'"' || ch == b'\'' {
                        q = ch;
                    } else if ch == b'-' && bb.get(i + 1) == Some(&b'-') {
                        i = bb.len();
                        continue;
                    } else if ch == b'{' {
                        depth += 1;
                    } else if ch == b'}' {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    i += 1;
                }
            }
            continue;
        }
        if c == b'"' || c == b'\'' {
            let (l0, s) = (li, i);
            let mut v = String::new();
            let mut j = i + 1;
            let mut cl = li;
            loop {
                let bb = lines[cl].as_bytes();
                if j >= bb.len() {
                    cl += 1;
                    if cl >= lines.len() {
                        return None;
                    }
                    v.push('\n');
                    j = 0;
                    continue;
                }
                let ch = bb[j];
                if ch == b'\\' && j + 1 < bb.len() {
                    let n = bb[j + 1];
                    if n != c && n != b'\\' {
                        v.push('\\');
                    }
                    let w = utf8_len(n);
                    v.push_str(&lines[cl][j + 1..j + 1 + w]);
                    j += 1 + w;
                    continue;
                }
                if ch == c {
                    break;
                }
                let w = utf8_len(ch);
                v.push_str(&lines[cl][j..j + w]);
                j += w;
            }
            out.push(Tok { l0, s, l1: cl, e: j + 1, k: b'w', v });
            li = cl;
            i = j + 1;
            continue;
        }
        let s = i;
        while i < b.len() {
            let ch = b[i];
            if ch == b' ' || ch == b'\t' || ch == b';' || ch == b'{' || ch == b'}' {
                break;
            }
            if ch == b'$' && b.get(i + 1) == Some(&b'{') {
                match b[i..].iter().position(|x| *x == b'}') {
                    Some(p) => {
                        i += p + 1;
                        continue;
                    }
                    None => return None,
                }
            }
            i += 1;
        }
        out.push(Tok { l0: li, s, l1: li, e: i, k: b'w', v: lines[li][s..i].to_string() });
    }
    Some(out)
}

fn utf8_len(b: u8) -> usize {
    match b {
        0xF0..=0xFF => 4,
        0xE0..=0xEF => 3,
        0xC0..=0xDF => 2,
        _ => 1,
    }
}

const DEPTH_MAX: usize = 48;

fn parse_list(t: &[Tok], i: &mut usize, depth: usize) -> Option<Vec<Stmt>> {
    if depth > DEPTH_MAX {
        return None;
    }
    let mut out = Vec::new();
    loop {
        if *i >= t.len() {
            return (depth == 0).then_some(out);
        }
        if t[*i].k == b'}' {
            return (depth > 0).then_some(out);
        }
        if t[*i].k != b'w' {
            return None;
        }
        let t0 = *i;
        let mut args = Vec::new();
        *i += 1;
        while *i < t.len() && t[*i].k == b'w' {
            args.push(t[*i].v.clone());
            *i += 1;
        }
        if *i >= t.len() {
            return None;
        }
        let te = *i;
        let name = t[t0].v.clone();
        match t[te].k {
            b';' => {
                *i += 1;
                out.push(Stmt { name, args, t0, te, close: None, kids: Vec::new() });
            }
            b'{' => {
                *i += 1;
                let kids = parse_list(t, i, depth + 1)?;
                if *i >= t.len() || t[*i].k != b'}' {
                    return None;
                }
                let close = Some(*i);
                *i += 1;
                out.push(Stmt { name, args, t0, te, close, kids });
            }
            _ => return None,
        }
    }
}

struct Parsed {
    toks: Vec<Tok>,
    top: Vec<Stmt>,
    cnt: Vec<usize>,
}

fn parse(lines: &[String]) -> Option<Parsed> {
    let toks = lex(lines)?;
    let mut i = 0;
    let top = parse_list(&toks, &mut i, 0)?;
    let mut cnt = vec![0; lines.len()];
    for t in &toks {
        cnt[t.l0] += 1;
        if t.l1 != t.l0 {
            cnt[t.l1] += 100;
        }
    }
    Some(Parsed { toks, top, cnt })
}

fn shape(list: &[Stmt]) -> Vec<Node> {
    list.iter().map(|s| Node { name: s.name.clone(), args: s.args.clone(), kids: s.close.map(|_| shape(&s.kids)) }).collect()
}

pub(crate) fn tree(lines: &[String]) -> Option<Vec<Node>> {
    parse(lines).map(|p| shape(&p.top))
}

impl Parsed {
    fn line(&self, s: &Stmt) -> usize {
        self.toks[s.t0].l0
    }

    fn end(&self, s: &Stmt) -> usize {
        match s.close {
            Some(c) => self.toks[c].l0,
            None => self.toks[s.te].l1,
        }
    }

    fn simple(&self, s: &Stmt) -> bool {
        let l = self.line(s);
        s.close.is_none() && (s.t0..=s.te).all(|k| self.toks[k].l0 == l && self.toks[k].l1 == l) && self.cnt[l] == s.te - s.t0 + 1
    }

    fn block(&self, s: &Stmt) -> bool {
        let Some(c) = s.close else { return false };
        let l = self.line(s);
        (s.t0..=s.te).all(|k| self.toks[k].l0 == l && self.toks[k].l1 == l) && self.cnt[l] == s.te - s.t0 + 1 && self.cnt[self.toks[c].l0] == 1 && self.toks[c].l0 > l
    }
}

fn find_path(p: &Parsed, list: &[Stmt], line: usize, path: &mut Vec<usize>) -> bool {
    for (k, s) in list.iter().enumerate() {
        if p.line(s) == line {
            path.push(k);
            return true;
        }
        if s.close.is_some() && p.line(s) < line && p.end(s) >= line {
            path.push(k);
            if find_path(p, &s.kids, line, path) {
                return true;
            }
            path.pop();
        }
    }
    false
}

fn stmt_at<'a>(list: &'a [Stmt], path: &[usize]) -> Option<&'a Stmt> {
    let (f, rest) = path.split_first()?;
    let s = list.get(*f)?;
    if rest.is_empty() {
        Some(s)
    } else {
        stmt_at(&s.kids, rest)
    }
}

fn container(p: &Parsed, list: &[Stmt], line: usize, path: &mut Vec<usize>) {
    for (k, s) in list.iter().enumerate() {
        if s.close.is_some() && p.line(s) < line && p.end(s) > line {
            path.push(k);
            container(p, &s.kids, line, path);
            return;
        }
    }
}

fn kids_of<'a>(p: &'a Parsed, path: &[usize]) -> Option<&'a [Stmt]> {
    if path.is_empty() {
        Some(&p.top)
    } else {
        stmt_at(&p.top, path).filter(|s| s.close.is_some()).map(|s| s.kids.as_slice())
    }
}

fn node_mut<'a>(list: &'a mut Vec<Node>, path: &[usize]) -> Option<&'a mut Node> {
    let (f, rest) = path.split_first()?;
    let n = list.get_mut(*f)?;
    if rest.is_empty() {
        Some(n)
    } else {
        node_mut(n.kids.as_mut()?, rest)
    }
}

fn list_mut<'a>(list: &'a mut Vec<Node>, path: &[usize]) -> Option<&'a mut Vec<Node>> {
    if path.is_empty() {
        Some(list)
    } else {
        node_mut(list, path)?.kids.as_mut()
    }
}

pub(crate) enum Op {
    Set(Vec<usize>, Vec<String>),
    Del(Vec<usize>),
    Ins(Vec<usize>, Option<Node>),
    Same,
}

fn expect(old: &[Node], new: &[Node], op: &Op) -> bool {
    let mut e = old.to_vec();
    match op {
        Op::Same => old == new,
        Op::Set(p, a) => node_mut(&mut e, p).map(|n| n.args = a.clone()).is_some() && e == new,
        Op::Del(p) => {
            let Some((last, par)) = p.split_last() else { return false };
            match list_mut(&mut e, par) {
                Some(l) if *last < l.len() => {
                    l.remove(*last);
                    e == new
                }
                _ => false,
            }
        }
        Op::Ins(p, n) => {
            let Some((last, par)) = p.split_last() else { return false };
            match n {
                Some(n) => match list_mut(&mut e, par) {
                    Some(l) if *last <= l.len() => {
                        l.insert(*last, n.clone());
                        e == new
                    }
                    _ => false,
                },
                None => {
                    let mut nn = new.to_vec();
                    match list_mut(&mut nn, par) {
                        Some(l) if *last < l.len() => {
                            l.remove(*last);
                            nn == old
                        }
                        _ => false,
                    }
                }
            }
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

const KNOWN: &[&str] = &[
    "listen", "server_name", "root", "index", "client_max_body_size", "ssl_certificate", "ssl_certificate_key", "return", "rewrite", "proxy_pass", "try_files",
    "proxy_set_header", "proxy_http_version", "proxy_read_timeout", "proxy_connect_timeout", "proxy_send_timeout", "proxy_buffering", "proxy_redirect", "add_header",
    "access_log", "error_log", "gzip", "gzip_types", "gzip_vary", "gzip_proxied", "gzip_comp_level", "gzip_min_length", "ssl_protocols", "ssl_ciphers",
    "ssl_prefer_server_ciphers", "ssl_session_cache", "ssl_session_timeout", "ssl_stapling", "ssl_dhparam", "http2", "alias", "autoindex", "expires", "deny",
    "allow", "auth_basic", "auth_basic_user_file", "include", "fastcgi_pass", "fastcgi_param", "fastcgi_index", "charset", "keepalive_timeout", "sendfile",
    "tcp_nopush", "tcp_nodelay", "server_tokens", "user", "worker_processes", "worker_connections", "pid", "error_page", "limit_req", "default_type",
    "uwsgi_pass", "grpc_pass", "keepalive", "ip_hash", "least_conn", "resolver", "large_client_header_buffers", "client_body_timeout", "send_timeout",
];

const LABELLED: &[&str] = &["listen", "server_name", "root", "index", "client_max_body_size", "ssl_certificate", "ssl_certificate_key", "return", "proxy_pass", "try_files"];

fn words_of(line: &str, from: usize) -> Option<Vec<Tok>> {
    let t = lex(&[line[from..].to_string()])?;
    if t.len() < 2 || t.last()?.k != b';' || t[..t.len() - 1].iter().any(|x| x.k != b'w') {
        return None;
    }
    Some(t[..t.len() - 1].iter().map(|x| Tok { s: x.s + from, e: x.e + from, ..x.clone() }).collect())
}

fn off_at(line: &str) -> Option<usize> {
    let i = ind(line).len();
    let b = line.as_bytes();
    if b.get(i) != Some(&b'#') {
        return None;
    }
    let mut s = i + 1;
    while s < b.len() && (b[s] == b' ' || b[s] == b'\t') {
        s += 1;
    }
    let w = words_of(line, s)?;
    KNOWN.contains(&w[0].v.as_str()).then_some(s)
}

fn split_addr(w: &str) -> (String, String) {
    if w.bytes().all(|c| c.is_ascii_digit()) {
        return (String::new(), w.to_string());
    }
    if let Some(r) = w.strip_prefix('[') {
        if let Some(p) = r.find(']') {
            let rest = &r[p + 1..];
            return (w[..p + 2].to_string(), rest.strip_prefix(':').unwrap_or("").to_string());
        }
    }
    if w.starts_with("unix:") {
        return (w.to_string(), String::new());
    }
    match w.rsplit_once(':') {
        Some((a, p)) if p.bytes().all(|c| c.is_ascii_digit()) && !p.is_empty() => (a.to_string(), p.to_string()),
        _ => (w.to_string(), String::new()),
    }
}

const FLAGS: &[&str] = &["ssl", "http2", "default_server"];
const UFLAGS: &[&str] = &["backup", "down"];

fn flag_on(w: &[Tok], f: &str) -> bool {
    w.iter().skip(2).any(|t| t.v == f || (f == "default_server" && t.v == "default"))
}

fn row(n: usize, line: &str, from: usize, on: bool, tag: &str) -> Option<Item> {
    let w = words_of(line, from)?;
    let name = w[0].v.clone();
    let value = if w.len() > 1 { line[w[1].s..w[w.len() - 1].e].to_string() } else { String::new() };
    let mut it = Item { id: format!("L{n}"), line: n, kind: "set", on, name: name.clone(), value, ctl: "text", ..Default::default() };
    if LABELLED.contains(&name.as_str()) {
        it.label = Some(format!("fm.n.{name}"));
    }
    if name == "listen" && tag == "server" && w.len() > 1 && !w[1].v.starts_with("unix:") {
        let (a, p) = split_addr(&w[1].v);
        it.kind = "listen";
        it.fields = vec![Field { k: "addr", v: a }, Field { k: "port", v: p }];
        for f in FLAGS {
            it.fields.push(Field { k: f, v: if flag_on(&w, f) { "on" } else { "off" }.into() });
        }
    } else if name == "server" && tag == "upstream" && w.len() > 1 {
        it.kind = "upsrv";
        let weight = w.iter().skip(2).find_map(|t| t.v.strip_prefix("weight=")).unwrap_or("").to_string();
        it.fields = vec![Field { k: "addr", v: w[1].v.clone() }, Field { k: "weight", v: weight }];
        for f in UFLAGS {
            it.fields.push(Field { k: f, v: if flag_on(&w, f) { "on" } else { "off" }.into() });
        }
    }
    Some(it)
}

struct Mb<'a> {
    lines: &'a [String],
    p: &'a Parsed,
    chg: Vec<bool>,
    groups: Vec<Group>,
    seen: Vec<bool>,
}

impl Mb<'_> {
    fn group(&mut self, id: String, kind: &'static str, tag: &'static str, title: String, parent: Option<String>) -> usize {
        self.groups.push(Group { id, kind, title, tag: Some(tag), parent, ..Default::default() });
        self.groups.len() - 1
    }

    fn main(&mut self) -> usize {
        if let Some(i) = self.groups.iter().position(|g| g.id == "P0") {
            return i;
        }
        self.groups.insert(0, Group { id: "P0".into(), kind: "part", tag: Some("main"), ..Default::default() });
        0
    }

    fn push(&mut self, g: usize, mut it: Item) {
        it.chg = self.chg[it.line];
        self.seen[it.line] = true;
        self.groups[g].items.push(it);
    }

    fn raw(&mut self, g: usize, a: usize, b: usize) {
        for i in a..=b {
            if self.seen[i] || blank(&self.lines[i]) {
                continue;
            }
            let it = Item { id: format!("L{i}"), line: i, kind: "raw", on: true, value: self.lines[i].clone(), ctl: "none", ..Default::default() };
            self.push(g, it);
        }
    }

    fn offs(&mut self, g: usize, a: usize, b: usize, kids: &[Stmt], tag: &str) {
        for i in a..b {
            if self.seen[i] || kids.iter().any(|s| self.p.line(s) <= i && self.p.end(s) >= i) {
                continue;
            }
            if let Some(s) = off_at(&self.lines[i]) {
                if let Some(it) = row(i, &self.lines[i], s, false, tag) {
                    self.push(g, it);
                }
            }
        }
    }

    fn walk(&mut self, list: &[Stmt], g: Option<usize>, tag: &'static str) {
        for s in list {
            let l = self.p.line(s);
            let e = self.p.end(s);
            let safe = self.p.block(s);
            let card = |me: &mut Self| match g {
                Some(g) => g,
                None => me.main(),
            };
            if s.close.is_some() && safe {
                let gid = format!("B{l}");
                let sub = match (tag, s.name.as_str()) {
                    ("main" | "http", "server") => Some(("block", "server", server_title(s))),
                    ("main" | "http", "upstream") if s.args.len() == 1 => Some(("block", "upstream", format!("upstream {}", s.args[0]))),
                    ("main", "http") => Some(("ctx", "http", "http".to_string())),
                    ("main", "events") => Some(("ctx", "events", "events".to_string())),
                    ("server", "location") => Some(("sub", "location", String::new())),
                    _ => None,
                };
                if let Some((kind, t, title)) = sub {
                    let parent = if kind == "sub" { g.map(|x| self.groups[x].id.clone()) } else { None };
                    let ng = self.group(gid.clone(), kind, t, title, parent);
                    self.seen[l] = true;
                    self.seen[e] = true;
                    let w = &self.p.toks;
                    let head = Item {
                        id: gid,
                        line: l,
                        kind: "head",
                        on: true,
                        name: s.name.clone(),
                        value: if s.args.is_empty() { String::new() } else { self.lines[l][w[s.t0 + 1].s..w[s.te - 1].e].to_string() },
                        ctl: "text",
                        chg: self.chg[l],
                        ..Default::default()
                    };
                    let mut head = head;
                    if t == "location" {
                        head.fields = vec![Field { k: "path", v: head.value.clone() }];
                    }
                    self.groups[ng].chg = head.chg;
                    self.groups[ng].head = Some(head);
                    self.walk(&s.kids, Some(ng), t);
                    self.offs(ng, l + 1, e, &s.kids, t);
                    self.groups[ng].items.sort_by_key(|i| i.line);
                    continue;
                }
            }
            if s.close.is_none() && self.p.simple(s) && tag != "raw" {
                let gi = card(self);
                if let Some(it) = row(l, &self.lines[l], ind(&self.lines[l]).len(), true, tag) {
                    self.push(gi, it);
                    continue;
                }
            }
            let gi = card(self);
            self.raw(gi, l, e);
        }
    }
}

fn server_title(s: &Stmt) -> String {
    s.kids.iter().find(|k| k.name == "server_name" && k.close.is_none()).map(|k| k.args.join(" ")).filter(|t| !t.is_empty()).unwrap_or_else(|| "server".into())
}

pub(crate) fn ok(text: &str) -> bool {
    let d = Lines::new(text);
    let Some(p) = parse(&d.l) else { return false };
    let m = build(&d.l, &p, vec![false; d.l.len()]);
    let rows = m.iter().flat_map(|g| g.items.iter()).filter(|i| i.kind != "raw").count() + m.iter().filter(|g| g.head.is_some()).count();
    let raw = m.iter().flat_map(|g| g.items.iter()).filter(|i| i.kind == "raw").count();
    raw <= rows
}

fn build(lines: &[String], p: &Parsed, chg: Vec<bool>) -> Vec<Group> {
    let mut mb = Mb { lines, p, chg, groups: Vec::new(), seen: vec![false; lines.len()] };
    mb.walk(&p.top, None, "main");
    if let Some(g) = mb.groups.iter().position(|g| g.id == "P0") {
        mb.offs(g, 0, lines.len(), &p.top, "main");
        mb.groups[g].items.sort_by_key(|i| i.line);
    }
    mb.groups
}

pub(crate) fn model(text: &str, base: Option<&str>) -> Model {
    let d = Lines::new(text);
    let chg = base.map(|b| changed(&Lines::new(b).lf(), &d.lf())).unwrap_or_else(|| vec![false; d.l.len()]);
    let groups = match parse(&d.l) {
        Some(p) => build(&d.l, &p, chg),
        None => Vec::new(),
    };
    Model { format: "nginx", groups, templates: templates(), blocks: true }
}

struct TDef {
    id: &'static str,
    block: bool,
    on: &'static [&'static str],
    fields: &'static [(&'static str, &'static str, bool, &'static str)],
}

const ALLC: &[&str] = &["server", "location", "http", "main", "events"];
const BODY: &[&str] = &["server", "location", "http"];

const DEFS: &[TDef] = &[
    TDef { id: "set", block: false, on: ALLC, fields: &[("name", "dname", true, ""), ("value", "args", true, "")] },
    TDef { id: "location", block: false, on: &["server"], fields: &[("path", "uri", true, "/")] },
    TDef { id: "ws", block: false, on: &["server"], fields: &[("path", "uri", true, "/ws/"), ("to", "url", true, "")] },
    TDef { id: "pass", block: false, on: &["location"], fields: &[("to", "url", true, "")] },
    TDef { id: "upgrade", block: false, on: &["location"], fields: &[] },
    TDef { id: "upload", block: false, on: BODY, fields: &[("size", "size", true, "100m")] },
    TDef { id: "gzip", block: false, on: &["server", "http", "location"], fields: &[] },
    TDef { id: "headers", block: false, on: BODY, fields: &[] },
    TDef { id: "ssl", block: false, on: &["server"], fields: &[("cert", "path", true, ""), ("key", "path", true, "")] },
    TDef { id: "upsrv", block: false, on: &["upstream"], fields: &[("addr", "uaddr", true, ""), ("weight", "weight", false, "")] },
    TDef { id: "server", block: true, on: &[], fields: &[("names", "names", true, ""), ("port", "port", true, "80")] },
    TDef { id: "proxy", block: true, on: &[], fields: &[("names", "names", true, ""), ("port", "port", true, "80"), ("to", "url", true, "")] },
    TDef { id: "static", block: true, on: &[], fields: &[("names", "names", true, ""), ("port", "port", true, "80"), ("root", "path", true, "")] },
    TDef { id: "redirect", block: true, on: &[], fields: &[("names", "names", true, "")] },
    TDef { id: "upstream", block: true, on: &[], fields: &[("name", "uname", true, ""), ("addr", "uaddr", true, "")] },
];

pub(crate) fn templates() -> Vec<Template> {
    DEFS.iter()
        .map(|d| Template {
            id: d.id,
            label: format!("fm.t.nginx.{}", d.id),
            desc: format!("fm.t.nginx.{}.d", d.id),
            block: d.block,
            top: false,
            on: d.on.to_vec(),
            fields: d.fields.iter().map(|(k, kind, req, def)| TplField { k, label: format!("fm.f.{k}"), kind, req: *req, def: def.to_string(), opts: Vec::new() }).collect(),
        })
        .collect()
}

fn bare(v: &str) -> bool {
    !v.is_empty() && !v.contains([' ', '\t', ';', '{', '}', '"', '\'', '#', '\\']) && clean(v)
}

fn check(kind: &str, v: &str) -> Result<(), &'static str> {
    if !clean(v) {
        return Err("newline");
    }
    match kind {
        "dname" => (!v.is_empty() && v.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')).then_some(()).ok_or("name"),
        "args" => args_of(v).map(|_| ()).ok_or("value"),
        "names" => (!v.trim().is_empty() && v.split_whitespace().all(bare)).then_some(()).ok_or("name"),
        "uri" => bare(v).then_some(()).ok_or("value"),
        "url" => ((v.starts_with("http://") || v.starts_with("https://")) && v.len() > 8 && bare(v)).then_some(()).ok_or("value"),
        "uname" => (!v.is_empty() && v.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-' || c == b'.')).then_some(()).ok_or("name"),
        "uaddr" => (bare(v) && !v.contains('=')).then_some(()).ok_or("addr"),
        "weight" => v.parse::<u32>().ok().filter(|n| *n >= 1 && *n <= 1000).map(|_| ()).ok_or("number"),
        "port" => v.parse::<u32>().ok().filter(|n| *n >= 1 && *n <= 65535).map(|_| ()).ok_or("number"),
        "host" => (bare(v) && v.bytes().all(|c| c.is_ascii_alphanumeric() || b".:[]*-_".contains(&c))).then_some(()).ok_or("addr"),
        _ => super::check_kind(kind, v),
    }
}

fn args_of(v: &str) -> Option<Vec<String>> {
    if !clean(v) || v.trim().is_empty() {
        return None;
    }
    let t = lex(&[v.to_string()])?;
    if t.iter().any(|x| x.k != b'w') || v.trim_start().starts_with('#') || v.contains('#') && t.last().map(|x| x.e) != Some(v.trim_end().len()) {
        return None;
    }
    Some(t.into_iter().map(|x| x.v).collect())
}

fn id_line(d: &Lines, id: &str) -> Option<(char, usize)> {
    let mut chars = id.chars();
    let c = chars.next()?;
    let n: usize = chars.as_str().parse().ok()?;
    Some((c, d.at(n)?))
}

fn unit(p: &Parsed, lines: &[String]) -> String {
    fn find(p: &Parsed, lines: &[String], list: &[Stmt]) -> Option<String> {
        for s in list.iter().filter(|s| s.close.is_some()) {
            let hi = ind(&lines[p.line(s)]);
            if let Some(k) = s.kids.first() {
                let ki = ind(&lines[p.line(k)]);
                if ki.len() > hi.len() && ki.starts_with(hi) {
                    return Some(ki[hi.len()..].to_string());
                }
            }
            if let Some(u) = find(p, lines, &s.kids) {
                return Some(u);
            }
        }
        None
    }
    find(p, lines, &p.top).unwrap_or_else(|| "    ".into())
}

fn child_indent(p: &Parsed, lines: &[String], path: &[usize]) -> String {
    let kids = kids_of(p, path).unwrap_or(&[]);
    if let Some(k) = kids.first() {
        return ind(&lines[p.line(k)]).to_string();
    }
    match stmt_at(&p.top, path) {
        Some(s) => format!("{}{}", ind(&lines[p.line(s)]), unit(p, lines)),
        None => String::new(),
    }
}

#[derive(Clone)]
enum Want {
    Dir(String, Vec<String>, bool),
    Blk(String, Vec<Want>),
}

fn node_of(w: &Want) -> Node {
    match w {
        Want::Dir(n, a, _) => Node { name: n.clone(), args: a.iter().map(|x| unq(x)).collect(), kids: None },
        Want::Blk(h, k) => {
            let mut it = h.split_whitespace();
            Node { name: it.next().unwrap_or("").into(), args: it.map(String::from).collect(), kids: Some(k.iter().map(node_of).collect()) }
        }
    }
}

fn unq(x: &str) -> String {
    if x.len() >= 2 && x.starts_with('"') && x.ends_with('"') {
        x[1..x.len() - 1].to_string()
    } else {
        x.to_string()
    }
}

fn render(w: &Want, at: &str, u: &str, out: &mut Vec<String>) {
    match w {
        Want::Dir(n, a, _) => out.push(if a.is_empty() { format!("{at}{n};") } else { format!("{at}{n} {};", a.join(" ")) }),
        Want::Blk(h, k) => {
            out.push(format!("{at}{h} {{"));
            let inner = format!("{at}{u}");
            for x in k {
                render(x, &inner, u, out);
            }
            out.push(format!("{at}}}"));
        }
    }
}

#[allow(non_snake_case)]
fn S(v: &str) -> String {
    v.to_string()
}

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

fn produce(id: &str, v: &BTreeMap<&'static str, String>) -> Vec<Want> {
    let g = |k: &str| v.get(k).cloned().unwrap_or_default();
    let names: Vec<String> = g("names").split_whitespace().map(String::from).collect();
    let listen = |p: String| vec![Want::Dir(S("listen"), vec![p.clone()], false), Want::Dir(S("listen"), vec![format!("[::]:{p}")], false)];
    let fwd = || {
        vec![
            Want::Dir(S("proxy_set_header"), s(&["Host", "$host"]), true),
            Want::Dir(S("proxy_set_header"), s(&["X-Real-IP", "$remote_addr"]), true),
            Want::Dir(S("proxy_set_header"), s(&["X-Forwarded-For", "$proxy_add_x_forwarded_for"]), true),
            Want::Dir(S("proxy_set_header"), s(&["X-Forwarded-Proto", "$scheme"]), true),
        ]
    };
    let upgrade = || {
        vec![
            Want::Dir(S("proxy_http_version"), s(&["1.1"]), false),
            Want::Dir(S("proxy_set_header"), s(&["Upgrade", "$http_upgrade"]), true),
            Want::Dir(S("proxy_set_header"), s(&["Connection", "\"upgrade\""]), true),
            Want::Dir(S("proxy_set_header"), s(&["Host", "$host"]), true),
        ]
    };
    match id {
        "set" => vec![Want::Dir(g("name"), args_of(&g("value")).map(|_| vec![g("value")]).unwrap_or_default(), false)],
        "location" => vec![Want::Blk(format!("location {}", g("path")), Vec::new())],
        "ws" => {
            let mut k = vec![Want::Dir(S("proxy_pass"), vec![g("to")], false)];
            k.extend(upgrade());
            k.push(Want::Dir(S("proxy_read_timeout"), s(&["3600s"]), false));
            vec![Want::Blk(format!("location {}", g("path")), k)]
        }
        "pass" => {
            let mut k = vec![Want::Dir(S("proxy_pass"), vec![g("to")], false)];
            k.extend(fwd());
            k
        }
        "upgrade" => upgrade(),
        "upload" => vec![Want::Dir(S("client_max_body_size"), vec![g("size")], false)],
        "gzip" => vec![
            Want::Dir(S("gzip"), s(&["on"]), false),
            Want::Dir(S("gzip_vary"), s(&["on"]), false),
            Want::Dir(S("gzip_proxied"), s(&["any"]), false),
            Want::Dir(S("gzip_comp_level"), s(&["6"]), false),
            Want::Dir(S("gzip_types"), s(&["text/plain", "text/css", "application/json", "application/javascript", "text/xml", "application/xml", "image/svg+xml"]), false),
        ],
        "headers" => vec![
            Want::Dir(S("add_header"), s(&["X-Content-Type-Options", "\"nosniff\"", "always"]), true),
            Want::Dir(S("add_header"), s(&["X-Frame-Options", "\"SAMEORIGIN\"", "always"]), true),
            Want::Dir(S("add_header"), s(&["Referrer-Policy", "\"strict-origin-when-cross-origin\"", "always"]), true),
        ],
        "ssl" => vec![Want::Dir(S("ssl_certificate"), vec![g("cert")], false), Want::Dir(S("ssl_certificate_key"), vec![g("key")], false)],
        "upsrv" => {
            let mut a = vec![g("addr")];
            if !g("weight").is_empty() {
                a.push(format!("weight={}", g("weight")));
            }
            vec![Want::Dir(S("server"), a, false)]
        }
        "server" => {
            let mut k = listen(g("port"));
            k.push(Want::Dir(S("server_name"), names, false));
            vec![Want::Blk("server".into(), k)]
        }
        "proxy" => {
            let mut k = listen(g("port"));
            k.push(Want::Dir(S("server_name"), names, false));
            let mut loc = vec![Want::Dir(S("proxy_pass"), vec![g("to")], false)];
            loc.extend(fwd());
            k.push(Want::Blk("location /".into(), loc));
            vec![Want::Blk("server".into(), k)]
        }
        "static" => {
            let mut k = listen(g("port"));
            k.push(Want::Dir(S("server_name"), names, false));
            k.push(Want::Dir(S("root"), vec![g("root")], false));
            k.push(Want::Dir(S("index"), s(&["index.html", "index.htm"]), false));
            k.push(Want::Blk("location /".into(), vec![Want::Dir(S("try_files"), s(&["$uri", "$uri/", "=404"]), false)]));
            vec![Want::Blk("server".into(), k)]
        }
        "redirect" => {
            let mut k = listen("80".into());
            k.push(Want::Dir(S("server_name"), names, false));
            k.push(Want::Dir(S("return"), s(&["301", "https://$host$request_uri"]), false));
            vec![Want::Blk("server".into(), k)]
        }
        "upstream" => vec![Want::Blk(format!("upstream {}", g("name")), vec![Want::Dir(S("server"), vec![g("addr")], false)])],
        _ => Vec::new(),
    }
}

fn top_path(p: &Parsed) -> Vec<usize> {
    let has = p.top.iter().any(|s| s.name == "server" || s.name == "upstream");
    match p.top.iter().position(|s| s.name == "http" && p.block(s)) {
        Some(i) if !has => vec![i],
        _ => Vec::new(),
    }
}

fn put_dir(d: &mut Lines, path: &[usize], w: &Want) -> Result<(), &'static str> {
    let Want::Dir(name, args, first) = w else { return Err("unknown") };
    let p = parse(&d.l).ok_or("unsafe")?;
    let kids = kids_of(&p, path).ok_or("unknown")?;
    let want: Vec<String> = args.iter().map(|x| unq(x)).collect();
    let same = |s: &Stmt| s.name == *name && (!first || s.args.first().map(|a| a.to_ascii_lowercase()) == want.first().map(|a| a.to_ascii_lowercase()));
    let multi = matches!(name.as_str(), "listen" | "server" | "server_name");
    if !multi {
        if let Some((k, s)) = kids.iter().enumerate().find(|(_, s)| s.close.is_none() && same(s)) {
            if s.args == want {
                return Ok(());
            }
            if !p.simple(s) {
                return Err("unsafe");
            }
            let l = p.line(s);
            let line = d.l[l].clone();
            let nl = format!("{}{} {};", ind(&line), name, args.join(" "));
            let rest = &line[p.toks[s.te].e..];
            let mut pp = path.to_vec();
            pp.push(k);
            return step(d, vec![Ed::Rep(l, format!("{nl}{rest}"))], Op::Set(pp, want));
        }
        let (a, b) = match stmt_at(&p.top, path) {
            Some(s) => (p.line(s) + 1, p.end(s)),
            None => (0, d.l.len()),
        };
        for i in a..b {
            if kids.iter().any(|s| p.line(s) <= i && p.end(s) >= i) {
                continue;
            }
            let line = d.l[i].clone();
            let Some(st) = off_at(&line) else { continue };
            let Some(wd) = words_of(&line, st) else { continue };
            let cur: Vec<String> = wd[1..].iter().map(|t| t.v.clone()).collect();
            if wd[0].v != *name || (*first && cur.first().map(|x| x.to_ascii_lowercase()) != want.first().map(|x| x.to_ascii_lowercase())) {
                continue;
            }
            let idx = kids.iter().filter(|s| p.line(s) < i).count();
            let mut pp = path.to_vec();
            pp.push(idx);
            let nl = format!("{}{} {};", ind(&line), name, args.join(" "));
            return step(d, vec![Ed::Rep(i, nl)], Op::Ins(pp, Some(node_of(w))));
        }
    } else if kids.iter().any(|s| s.close.is_none() && s.name == *name && s.args == want) {
        return Ok(());
    }
    let simple: Vec<(usize, &Stmt)> = kids.iter().enumerate().filter(|(_, s)| s.close.is_none()).collect();
    let fb = kids.iter().position(|s| s.close.is_some());
    let before: Vec<&(usize, &Stmt)> = simple.iter().filter(|(k, _)| fb.map_or(true, |f| *k < f)).collect();
    let (at, idx) = match (before.last(), fb, stmt_at(&p.top, path)) {
        (Some((k, s)), _, _) => (p.end(s) + 1, k + 1),
        (None, Some(f), _) => (p.line(&kids[f]), f),
        (None, None, Some(s)) => (p.end(s), 0),
        (None, None, None) => (d.l.len(), 0),
    };
    let at = if before.is_empty() && fb.is_some() {
        match stmt_at(&p.top, path) {
            Some(s) => p.line(s) + 1,
            None => at,
        }
    } else {
        at
    };
    let mut out = Vec::new();
    render(w, &child_indent(&p, &d.l, path), &unit(&p, &d.l), &mut out);
    let mut pp = path.to_vec();
    pp.push(idx);
    step(d, vec![Ed::Ins(at, out)], Op::Ins(pp, Some(node_of(w))))
}

fn put_blk(d: &mut Lines, path: &[usize], w: &Want, gap: bool) -> Result<(), &'static str> {
    let p = parse(&d.l).ok_or("unsafe")?;
    let kids = kids_of(&p, path).ok_or("unknown")?;
    let at = match stmt_at(&p.top, path) {
        Some(s) => p.end(s),
        None => d.l.len(),
    };
    let mut out = Vec::new();
    if gap && at > 0 && !blank(&d.l[at - 1]) && (kids.iter().any(|s| s.close.is_some()) || path.is_empty()) {
        out.push(String::new());
    }
    render(w, &child_indent(&p, &d.l, path), &unit(&p, &d.l), &mut out);
    let mut pp = path.to_vec();
    pp.push(kids.len());
    step(d, vec![Ed::Ins(at, out)], Op::Ins(pp, Some(node_of(w))))
}

fn path_of(d: &Lines, id: &str) -> Option<Vec<usize>> {
    let (c, l) = id_line(d, id)?;
    if c != 'B' && c != 'L' {
        return None;
    }
    let p = parse(&d.l)?;
    let mut path = Vec::new();
    find_path(&p, &p.top, l, &mut path).then_some(path)
}

fn group_path(d: &Lines, group: &str) -> Option<(Vec<usize>, String)> {
    let p = parse(&d.l)?;
    if group.starts_with('B') {
        let path = path_of(d, group)?;
        let s = stmt_at(&p.top, &path)?;
        let tag = match s.name.as_str() {
            "server" | "upstream" | "location" | "http" | "events" => s.name.clone(),
            _ => return None,
        };
        return Some((path, tag));
    }
    Some((Vec::new(), "main".into()))
}

fn add(d: &mut Lines, group: &str, tpl: &str, fields: &BTreeMap<String, String>) -> Result<(), (String, &'static str)> {
    let def = DEFS.iter().find(|x| x.id == tpl).ok_or((String::new(), "tpl"))?;
    let mut vals = BTreeMap::new();
    for (k, kind, req, dv) in def.fields {
        let v = fields.get(*k).map(|s| s.trim().to_string()).unwrap_or_default();
        let v = if v.is_empty() { dv.to_string() } else { v };
        if v.is_empty() {
            if *req {
                return Err((k.to_string(), "required"));
            }
        } else {
            check(kind, &v).map_err(|c| (k.to_string(), c))?;
        }
        vals.insert(*k, v);
    }
    let wants = produce(tpl, &vals);
    let e = |c: &'static str| (String::new(), c);
    if def.block {
        let p = parse(&d.l).ok_or(e("unsafe"))?;
        let path = top_path(&p);
        for w in &wants {
            put_blk(d, &path, w, true).map_err(e)?;
        }
        return Ok(());
    }
    let (path, tag) = group_path(d, group).ok_or(e("unknown"))?;
    if !def.on.contains(&tag.as_str()) {
        return Err(e("tpl"));
    }
    for w in &wants {
        match w {
            Want::Dir(..) => put_dir(d, &path, w).map_err(e)?,
            Want::Blk(..) => put_blk(d, &path, w, false).map_err(e)?,
        }
    }
    Ok(())
}

fn rewrite(d: &mut Lines, l: usize, path: Vec<usize>, k: &str, v: &str) -> Result<(), &'static str> {
    let line = d.l[l].clone();
    let w = words_of(&line, ind(&line).len()).ok_or("unknown")?;
    let mut vals: Vec<String> = w[1..].iter().map(|t| t.v.clone()).collect();
    let mut nl = line.clone();
    let rep = |nl: &mut String, i: usize, t: &str| nl.replace_range(w[i].s..w[i].e, t);
    let del = |nl: &mut String, i: usize| nl.replace_range(w[i - 1].e..w[i].e, "");
    let app = |nl: &mut String, t: &str| nl.insert_str(w[w.len() - 1].e, &format!(" {t}"));
    match (w[0].v.as_str(), k) {
        ("listen", "addr" | "port") if w.len() > 1 => {
            let (mut a, mut p) = split_addr(&w[1].v);
            if k == "addr" {
                if !v.is_empty() {
                    check("host", v)?;
                }
                a = v.to_string();
            } else {
                if !v.is_empty() {
                    check("port", v)?;
                }
                p = v.to_string();
            }
            let t = match (a.is_empty(), p.is_empty()) {
                (true, true) => return Err("required"),
                (true, false) => p,
                (false, true) => a,
                (false, false) => format!("{a}:{p}"),
            };
            rep(&mut nl, 1, &t);
            vals[0] = t;
        }
        ("listen", f) | ("server", f) if FLAGS.contains(&f) || UFLAGS.contains(&f) => {
            let on = match v {
                "on" => true,
                "off" => false,
                _ => return Err("value"),
            };
            let hit = (2..w.len()).find(|i| w[*i].v == f || (f == "default_server" && w[*i].v == "default"));
            match (hit, on) {
                (Some(_), true) | (None, false) => return Ok(()),
                (Some(i), false) => {
                    del(&mut nl, i);
                    vals.remove(i - 1);
                }
                (None, true) => {
                    app(&mut nl, f);
                    vals.push(f.to_string());
                }
            }
        }
        ("server", "addr") if w.len() > 1 => {
            check("uaddr", v)?;
            rep(&mut nl, 1, v);
            vals[0] = v.to_string();
        }
        ("server", "weight") if w.len() > 1 => {
            if !v.is_empty() {
                check("weight", v)?;
            }
            let hit = (2..w.len()).find(|i| w[*i].v.starts_with("weight="));
            match (hit, v.is_empty()) {
                (None, true) => return Ok(()),
                (Some(i), true) => {
                    del(&mut nl, i);
                    vals.remove(i - 1);
                }
                (Some(i), false) => {
                    rep(&mut nl, i, &format!("weight={v}"));
                    vals[i - 1] = format!("weight={v}");
                }
                (None, false) => {
                    app(&mut nl, &format!("weight={v}"));
                    vals.push(format!("weight={v}"));
                }
            }
        }
        _ => return Err("unknown"),
    }
    let on = !line.trim_start().starts_with('#');
    step(d, vec![Ed::Rep(l, nl)], if on { Op::Set(path, vals) } else { Op::Same })
}

fn one(d: &mut Lines, ed: &Edit) -> Result<(), (String, &'static str)> {
    let e = |k: &str, c: &'static str| (k.to_string(), c);
    match ed {
        Edit::On { id, on } => {
            let (_, l) = id_line(d, id).ok_or(e("on", "unknown"))?;
            let line = d.l[l].clone();
            let p = parse(&d.l).ok_or(e("on", "unsafe"))?;
            if let Some(s) = off_at(&line) {
                if !*on {
                    return Ok(());
                }
                let mut par = Vec::new();
                container(&p, &p.top, l, &mut par);
                let kids = kids_of(&p, &par).ok_or(e("on", "unknown"))?;
                let idx = kids.iter().filter(|k| p.line(k) < l).count();
                par.push(idx);
                let nl = format!("{}{}", ind(&line), &line[s..]);
                return step(d, vec![Ed::Rep(l, nl)], Op::Ins(par, None)).map_err(|c| e("on", c));
            }
            let path = path_of(d, id).ok_or(e("on", "unknown"))?;
            let s = stmt_at(&p.top, &path).ok_or(e("on", "unknown"))?;
            if !p.simple(s) || p.line(s) != l {
                return Err(e("on", "unknown"));
            }
            if *on {
                return Ok(());
            }
            let i = ind(&line).len();
            let nl = format!("{}#{}", &line[..i], &line[i..]);
            step(d, vec![Ed::Rep(l, nl)], Op::Del(path)).map_err(|c| e("on", c))
        }
        Edit::Set { id, v } => {
            let (_, l) = id_line(d, id).ok_or(e("value", "unknown"))?;
            let line = d.l[l].clone();
            let args = args_of(v).ok_or(e("value", if clean(v) { "value" } else { "newline" }))?;
            if let Some(s) = off_at(&line) {
                let w = words_of(&line, s).ok_or(e("value", "unknown"))?;
                let (a, b) = if w.len() > 1 { (w[1].s, w[w.len() - 1].e) } else { (w[0].e, w[0].e) };
                let sep = if w.len() > 1 { "" } else { " " };
                let nl = format!("{}{sep}{}{}", &line[..a], v.trim(), &line[b..]);
                return step(d, vec![Ed::Rep(l, nl)], Op::Same).map_err(|c| e("value", c));
            }
            let path = path_of(d, id).ok_or(e("value", "unknown"))?;
            let p = parse(&d.l).ok_or(e("value", "unsafe"))?;
            let s = stmt_at(&p.top, &path).ok_or(e("value", "unknown"))?;
            if !p.simple(s) || p.line(s) != l {
                return Err(e("value", "unknown"));
            }
            let t = &p.toks;
            let (a, b, sep) = if s.te > s.t0 + 1 { (t[s.t0 + 1].s, t[s.te - 1].e, "") } else { (t[s.t0].e, t[s.t0].e, " ") };
            let nl = format!("{}{sep}{}{}", &line[..a], v.trim(), &line[b..]);
            step(d, vec![Ed::Rep(l, nl)], Op::Set(path, args)).map_err(|c| e("value", c))
        }
        Edit::Field { id, k, v } => {
            let (c, l) = id_line(d, id).ok_or(e(k, "unknown"))?;
            if !clean(v) {
                return Err(e(k, "newline"));
            }
            let line = d.l[l].clone();
            if c == 'B' && k == "path" {
                let path = path_of(d, id).ok_or(e(k, "unknown"))?;
                let p = parse(&d.l).ok_or(e(k, "unsafe"))?;
                let s = stmt_at(&p.top, &path).ok_or(e(k, "unknown"))?;
                if s.name != "location" || !p.block(s) || s.te == s.t0 + 1 {
                    return Err(e(k, "unknown"));
                }
                let args = args_of(v).ok_or(e(k, "value"))?;
                let t = &p.toks;
                let nl = format!("{}{}{}", &line[..t[s.t0 + 1].s], v.trim(), &line[t[s.te - 1].e..]);
                return step(d, vec![Ed::Rep(l, nl)], Op::Set(path, args)).map_err(|c| e(k, c));
            }
            if let Some(s) = off_at(&line) {
                let mut nd = d.clone();
                let i = ind(&line).len();
                nd.l[l] = format!("{}{}", &line[..i], &line[s..]);
                rewrite(&mut nd, l, Vec::new(), k, v).map_err(|c| e(k, c))?;
                let now = nd.l[l].clone();
                let nl = format!("{}{}", &line[..s], &now[i..]);
                return step(d, vec![Ed::Rep(l, nl)], Op::Same).map_err(|c| e(k, c));
            }
            let path = path_of(d, id).ok_or(e(k, "unknown"))?;
            let p = parse(&d.l).ok_or(e(k, "unsafe"))?;
            let s = stmt_at(&p.top, &path).ok_or(e(k, "unknown"))?;
            if !p.simple(s) || p.line(s) != l {
                return Err(e(k, "unknown"));
            }
            rewrite(d, l, path, k, v).map_err(|c| e(k, c))
        }
        Edit::Remove { id } => {
            let (c, l) = id_line(d, id).ok_or(e("", "unknown"))?;
            let line = d.l[l].clone();
            if c == 'L' && off_at(&line).is_some() {
                return step(d, vec![Ed::Del(l, l + 1)], Op::Same).map_err(|c| e("", c));
            }
            let path = path_of(d, id).ok_or(e("", "unknown"))?;
            let p = parse(&d.l).ok_or(e("", "unsafe"))?;
            let s = stmt_at(&p.top, &path).ok_or(e("", "unknown"))?;
            if p.line(s) != l {
                return Err(e("", "unknown"));
            }
            if c == 'L' && p.simple(s) {
                return step(d, vec![Ed::Del(l, l + 1)], Op::Del(path)).map_err(|c| e("", c));
            }
            if c == 'B' && p.block(s) {
                let end = p.end(s) + 1;
                let (mut a, mut end) = (l, end);
                if a > 0 && blank(&d.l[a - 1]) && (end >= d.l.len() || blank(&d.l[end]) || d.l[end].trim() == "}") {
                    a -= 1;
                } else if a == 0 && end < d.l.len() && blank(&d.l[end]) {
                    end += 1;
                }
                return step(d, vec![Ed::Del(a, end)], Op::Del(path)).map_err(|c| e("", c));
            }
            Err(e("", "unknown"))
        }
        Edit::Add { group, tpl, fields, .. } => add(d, group, tpl, fields),
    }
}

pub(crate) fn apply(text: &str, edits: &[Edit]) -> Applied {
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
    let Some(p) = path.iter().map(|x| x.parse::<usize>().ok()).collect::<Option<Vec<usize>>>() else { return false };
    let op = match op {
        "set" => Op::Set(p, v.unwrap_or("").split_whitespace().map(String::from).collect()),
        "del" => Op::Del(p),
        "ins" => Op::Ins(p, None),
        _ => Op::Same,
    };
    expect(&a, &b, &op)
}
