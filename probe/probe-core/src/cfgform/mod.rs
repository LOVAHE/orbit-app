mod compose;
mod cron;
mod fstab;
mod hosts;
mod kv;
mod nginx;
mod span;
mod sshd;

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub use cron::{presets, sched_of, valid_sched, Sched};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Sshd,
    Ssh,
    Sysctl,
    Env,
    Cron,
    SysCron,
    Hosts,
    Fstab,
    Nginx,
    Compose,
}

impl Format {
    pub const ALL: [Format; 10] = [Format::Sshd, Format::Ssh, Format::Sysctl, Format::Env, Format::Cron, Format::SysCron, Format::Hosts, Format::Fstab, Format::Nginx, Format::Compose];

    pub fn id(self) -> &'static str {
        match self {
            Format::Sshd => "sshd",
            Format::Ssh => "ssh",
            Format::Sysctl => "sysctl",
            Format::Env => "env",
            Format::Cron => "crontab",
            Format::SysCron => "syscron",
            Format::Hosts => "hosts",
            Format::Fstab => "fstab",
            Format::Nginx => "nginx",
            Format::Compose => "compose",
        }
    }

    pub fn from_id(s: &str) -> Option<Format> {
        Format::ALL.into_iter().find(|f| f.id() == s)
    }

    pub fn blocks(self) -> bool {
        matches!(self, Format::Sshd | Format::Ssh)
    }

    fn comment(self, c: u8) -> bool {
        c == b'#' || (self == Format::Sysctl && c == b';')
    }
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Field {
    pub k: &'static str,
    pub v: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Preset {
    pub k: &'static str,
    pub v: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Item {
    pub id: String,
    pub line: usize,
    pub kind: &'static str,
    pub on: bool,
    pub name: String,
    pub value: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<Field>,
    pub ctl: &'static str,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub opts: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sched: Option<Sched>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub presets: Vec<Preset>,
    pub chg: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ro: bool,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Group {
    pub id: String,
    pub kind: &'static str,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head: Option<Item>,
    pub items: Vec<Item>,
    pub chg: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    #[serde(skip)]
    at: usize,
    #[serde(skip)]
    scope: (usize, usize),
    #[serde(skip)]
    span: (usize, usize),
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct TplField {
    pub k: &'static str,
    pub label: String,
    pub kind: &'static str,
    pub req: bool,
    pub def: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub opts: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Template {
    pub id: &'static str,
    pub label: String,
    pub desc: String,
    pub block: bool,
    pub top: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub on: Vec<&'static str>,
    pub fields: Vec<TplField>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Model {
    pub format: &'static str,
    pub groups: Vec<Group>,
    pub templates: Vec<Template>,
    pub blocks: bool,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum Edit {
    On { id: String, on: bool },
    Set { id: String, v: String },
    Field { id: String, k: String, v: String },
    Remove { id: String },
    Add {
        #[serde(default)]
        key: String,
        #[serde(default)]
        group: String,
        tpl: String,
        #[serde(default)]
        fields: BTreeMap<String, String>,
    },
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Problem {
    pub id: String,
    pub k: String,
    pub code: &'static str,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Applied {
    pub text: String,
    pub errors: Vec<Problem>,
}

pub(crate) const HEAD: u8 = 9;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Entry {
    pub on: bool,
    pub mark: (usize, usize),
    pub spans: Vec<(usize, usize)>,
    pub sub: u8,
    pub q: u8,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Kind {
    Blank,
    Prose(bool),
    Raw,
    Item(Entry),
    Head(Entry),
}

pub(crate) enum Want {
    Set(String, String),
    Cols(Vec<String>),
    Block(String, String, Vec<(String, String)>),
}

pub(crate) struct Def {
    pub id: &'static str,
    pub block: bool,
    pub top: bool,
    pub fields: &'static [(&'static str, &'static str, bool, &'static str)],
}

struct Doc {
    lines: Vec<String>,
    nl: bool,
}

impl Doc {
    fn new(text: &str) -> Doc {
        if text.is_empty() {
            return Doc { lines: Vec::new(), nl: true };
        }
        let nl = text.ends_with('\n');
        let body = if nl { &text[..text.len() - 1] } else { text };
        Doc { lines: body.split('\n').map(str::to_string).collect(), nl }
    }
}

fn join(lines: &[String], nl: bool) -> String {
    let mut s = lines.join("\n");
    if nl && !lines.is_empty() {
        s.push('\n');
    }
    s
}

pub(crate) fn toks(line: &str, from: usize, to: usize) -> Vec<(usize, usize)> {
    let b = line.as_bytes();
    let mut v = Vec::new();
    let mut i = from;
    while i < to {
        while i < to && (b[i] == b' ' || b[i] == b'\t') {
            i += 1;
        }
        if i >= to {
            break;
        }
        let s = i;
        while i < to && b[i] != b' ' && b[i] != b'\t' {
            i += 1;
        }
        v.push((s, i));
    }
    v
}

pub(crate) fn indent(line: &str) -> usize {
    line.bytes().take_while(|c| *c == b' ' || *c == b'\t').count()
}

pub(crate) fn trim_end(line: &str, from: usize, to: usize) -> usize {
    let b = line.as_bytes();
    let mut e = to;
    while e > from && (b[e - 1] == b' ' || b[e - 1] == b'\t') {
        e -= 1;
    }
    e
}

pub(crate) fn clean(v: &str) -> bool {
    !v.contains(['\n', '\r', '\0'])
}

fn by_path(path: &str) -> Option<Format> {
    let (dir, name) = match path.rfind('/') {
        Some(i) => (&path[..i], &path[i + 1..]),
        None => ("", path),
    };
    let conf = name.ends_with(".conf");
    if name == "sshd_config" || (dir.ends_with("/sshd_config.d") && conf) {
        return Some(Format::Sshd);
    }
    if name == "ssh_config" || (dir.ends_with("/ssh_config.d") && conf) || (dir.ends_with("/.ssh") && name == "config") {
        return Some(Format::Ssh);
    }
    if name == "sysctl.conf" || (dir.ends_with("/sysctl.d") && conf) {
        return Some(Format::Sysctl);
    }
    if path == "/etc/crontab" || dir.ends_with("/cron.d") {
        return Some(Format::SysCron);
    }
    if name == "crontab" || name.ends_with(".crontab") || name.ends_with(".cron") || dir.starts_with("/var/spool/cron") {
        return Some(Format::Cron);
    }
    if name == "hosts" {
        return Some(Format::Hosts);
    }
    if name == "fstab" {
        return Some(Format::Fstab);
    }
    if name == "nginx.conf" || (dir.starts_with("/etc/nginx/") || dir.contains("/nginx/") || dir.ends_with("/nginx")) && (conf || dir.ends_with("/sites-enabled") || dir.ends_with("/sites-available")) {
        return Some(Format::Nginx);
    }
    if compose::named(name) {
        return Some(Format::Compose);
    }
    if name == ".env" || name.starts_with(".env.") || name.ends_with(".env") || path == "/etc/environment" || dir == "/etc/default" {
        return Some(Format::Env);
    }
    None
}

pub fn detect(path: &str, text: &str) -> Option<Format> {
    if text.contains(['\r', '\0']) {
        return None;
    }
    let f = match by_path(path) {
        Some(f) => f,
        None if (path.ends_with(".yml") || path.ends_with(".yaml")) && compose::services_line(text) => Format::Compose,
        None => return None,
    };
    match f {
        Format::Nginx => return nginx::ok(text).then_some(f),
        Format::Compose => return compose::ok(text).then_some(f),
        _ => {}
    }
    let kinds = classify_all(f, &Doc::new(text).lines);
    let content = kinds.iter().filter(|k| matches!(k, Kind::Item(_) | Kind::Head(_) | Kind::Raw)).count();
    let raw = kinds.iter().filter(|k| matches!(k, Kind::Raw)).count();
    (raw * 2 <= content || content == 0 && raw == 0).then_some(f)
}

fn active(f: Format, line: &str, s: usize, strict: bool) -> Option<Entry> {
    match f {
        Format::Sshd | Format::Ssh => sshd::active(f, line, s, strict),
        Format::Sysctl | Format::Env => kv::active(f, line, s, strict),
        Format::Cron | Format::SysCron => cron::active(f, line, s, strict),
        Format::Hosts => hosts::active(line, s, strict),
        Format::Fstab => fstab::active(line, s, strict),
        Format::Nginx | Format::Compose => None,
    }
}

fn classify(f: Format, line: &str) -> Kind {
    let ind = indent(line);
    let b = line.as_bytes();
    if ind == b.len() {
        return Kind::Blank;
    }
    if f.comment(b[ind]) {
        let mut s = ind + 1;
        let ws = line[s..].bytes().take_while(|c| *c == b' ' || *c == b'\t').count();
        let one = ws == 1 && b[s] == b' ';
        s += ws;
        if s >= b.len() || f.comment(b[s]) {
            return Kind::Prose(false);
        }
        if let Some(mut e) = active(f, line, s, true) {
            if e.sub == HEAD {
                return Kind::Prose(true);
            }
            e.on = false;
            e.mark = (ind, ind + 1 + usize::from(one));
            return Kind::Item(e);
        }
        return Kind::Prose(false);
    }
    match active(f, line, ind, false) {
        Some(e) if e.sub == HEAD => Kind::Head(e),
        Some(e) => Kind::Item(e),
        None => Kind::Raw,
    }
}

fn classify_all(f: Format, lines: &[String]) -> Vec<Kind> {
    let mut kinds: Vec<Kind> = lines.iter().map(|l| classify(f, l)).collect();
    let prose = |k: Option<&Kind>| matches!(k, Some(Kind::Prose(_)));
    let mut demote = vec![false; kinds.len()];
    let mut in_head = false;
    for i in 0..kinds.len() {
        match &kinds[i] {
            Kind::Prose(true) => in_head = true,
            Kind::Item(e) if !e.on => {
                if in_head || (matches!(kinds.get(i.wrapping_sub(1)), Some(Kind::Prose(_))) && prose(kinds.get(i + 1)) && i > 0) {
                    demote[i] = true;
                }
            }
            _ => in_head = false,
        }
    }
    for (i, d) in demote.into_iter().enumerate() {
        if d {
            kinds[i] = Kind::Prose(false);
        }
    }
    kinds
}

fn title_of(f: Format, line: &str) -> String {
    let t = line.trim_matches([' ', '\t']);
    let t = t.trim_start_matches(|c: char| f.comment(c as u8) && c.is_ascii());
    t.trim_matches([' ', '\t']).trim_end_matches(':').trim_end().to_string()
}

fn build_groups(f: Format, lines: &[String], kinds: &[Kind]) -> Vec<Group> {
    let n = lines.len();
    let mut cuts: Vec<usize> = (0..n).filter(|i| matches!(kinds[*i], Kind::Head(_))).collect();
    cuts.insert(0, 0);
    let mut groups = Vec::new();
    for (si, a) in cuts.iter().enumerate() {
        let a = *a;
        let b = cuts.get(si + 1).copied().unwrap_or(n);
        let block = si > 0;
        if block {
            let mut g = Group { id: format!("B{a}"), kind: "block", title: lines[a].trim().to_string(), scope: (a, b), span: (a + 1, b), ..Default::default() };
            g.at = a + 1;
            if let Some(i) = (a + 1..b).rev().find(|i| matches!(kinds[*i], Kind::Item(_) | Kind::Raw)) {
                g.at = i + 1;
            }
            groups.push(g);
            continue;
        }
        let mut starts = vec![(a, String::new())];
        for p in a..b {
            if !matches!(kinds[p], Kind::Prose(false)) || (p > a && !matches!(kinds[p - 1], Kind::Blank)) {
                continue;
            }
            if matches!(kinds.get(p + 1), Some(Kind::Prose(_))) {
                continue;
            }
            let t = title_of(f, &lines[p]);
            if t.is_empty() || t.chars().count() > 60 {
                continue;
            }
            let next = (p + 1..b).find(|i| !matches!(kinds[*i], Kind::Blank));
            if !matches!(next.map(|i| &kinds[i]), Some(Kind::Item(_) | Kind::Raw)) {
                continue;
            }
            if p == a {
                starts[0].1 = t;
            } else {
                starts.push((p, t));
            }
        }
        for (k, (s, t)) in starts.iter().enumerate() {
            let e = starts.get(k + 1).map(|x| x.0).unwrap_or(b);
            let mut g = Group { id: format!("P{s}"), kind: "part", title: t.clone(), scope: (a, b), span: (*s, e), ..Default::default() };
            let last = (*s..e).rev().find(|i| matches!(kinds[*i], Kind::Item(_) | Kind::Raw));
            g.at = match last {
                Some(i) => i + 1,
                None if !t.is_empty() => s + 1,
                None => {
                    let mut at = e;
                    if e < n {
                        while at > *s && matches!(kinds[at - 1], Kind::Blank) {
                            at -= 1;
                        }
                    }
                    at
                }
            };
            if last.is_none() && starts.len() > 1 {
                continue;
            }
            groups.push(g);
        }
    }
    groups
}

fn item_of(f: Format, i: usize, line: &str, e: &Entry) -> Item {
    let mut it = Item { id: format!("L{i}"), line: i, on: e.on, ctl: "text", ..Default::default() };
    match f {
        Format::Sshd | Format::Ssh => sshd::fill(f, &mut it, line, e),
        Format::Sysctl | Format::Env => kv::fill(f, &mut it, line, e),
        Format::Cron | Format::SysCron => cron::fill(f, &mut it, line, e),
        Format::Hosts => hosts::fill(&mut it, line, e),
        Format::Fstab => fstab::fill(&mut it, line, e),
        Format::Nginx | Format::Compose => {}
    }
    it
}

pub fn changed(base: &str, text: &str) -> Vec<bool> {
    let a = Doc::new(base).lines;
    let b = Doc::new(text).lines;
    let mut out = vec![true; b.len()];
    let mut p = 0;
    while p < a.len() && p < b.len() && a[p] == b[p] {
        out[p] = false;
        p += 1;
    }
    let mut s = 0;
    while s < a.len() - p && s < b.len() - p && a[a.len() - 1 - s] == b[b.len() - 1 - s] {
        out[b.len() - 1 - s] = false;
        s += 1;
    }
    let am = &a[p..a.len() - s];
    let bm = &b[p..b.len() - s];
    if am.is_empty() || bm.is_empty() || am.len() * bm.len() > 4_000_000 {
        return out;
    }
    let w = bm.len() + 1;
    let mut t = vec![0u32; (am.len() + 1) * w];
    for i in (0..am.len()).rev() {
        for j in (0..bm.len()).rev() {
            t[i * w + j] = if am[i] == bm[j] { t[(i + 1) * w + j + 1] + 1 } else { t[(i + 1) * w + j].max(t[i * w + j + 1]) };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < am.len() && j < bm.len() {
        if am[i] == bm[j] {
            out[p + j] = false;
            i += 1;
            j += 1;
        } else if t[(i + 1) * w + j] >= t[i * w + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

pub fn model(f: Format, text: &str, base: Option<&str>) -> Model {
    match f {
        Format::Nginx => return nginx::model(text, base),
        Format::Compose => return compose::model(text, base),
        _ => {}
    }
    let doc = Doc::new(text);
    let kinds = classify_all(f, &doc.lines);
    let chg = base.map(|b| changed(b, text)).unwrap_or_else(|| vec![false; doc.lines.len()]);
    let mut groups = build_groups(f, &doc.lines, &kinds);
    for g in groups.iter_mut() {
        let a = g.scope.0;
        if let (true, Kind::Head(e)) = (g.kind == "block", &kinds[a]) {
            let mut h = item_of(f, a, &doc.lines[a], e);
            h.kind = "head";
            h.chg = chg[a];
            g.chg = h.chg;
            g.head = Some(h);
        }
        for i in g.span.0..g.span.1 {
            let mut it = match &kinds[i] {
                Kind::Item(e) => item_of(f, i, &doc.lines[i], e),
                Kind::Raw => Item { id: format!("L{i}"), line: i, kind: "raw", on: true, value: doc.lines[i].clone(), ctl: "none", ..Default::default() },
                _ => continue,
            };
            it.chg = chg[i];
            g.items.push(it);
        }
    }
    Model { format: f.id(), groups, templates: templates(f), blocks: f.blocks() }
}

fn label(f: Format, kind: &str, id: &str) -> String {
    let fam = if f == Format::SysCron { Format::Cron } else { f };
    format!("fm.t.{}.{}{}", fam.id(), id, kind)
}

pub fn templates(f: Format) -> Vec<Template> {
    match f {
        Format::Nginx => return nginx::templates(),
        Format::Compose => return compose::templates(),
        _ => {}
    }
    defs(f)
        .iter()
        .map(|d| Template {
            id: d.id,
            label: label(f, "", d.id),
            desc: label(f, ".d", d.id),
            block: d.block,
            top: d.top,
            on: Vec::new(),
            fields: d
                .fields
                .iter()
                .map(|(k, kind, req, def)| TplField { k, label: format!("fm.f.{k}"), kind, req: *req, def: def.to_string(), opts: opts_of(kind) })
                .collect(),
        })
        .collect()
}

fn opts_of(kind: &str) -> Vec<String> {
    match kind {
        "dow" => (0..7).map(|d| d.to_string()).collect(),
        _ => Vec::new(),
    }
}

fn defs(f: Format) -> &'static [Def] {
    match f {
        Format::Sshd | Format::Ssh => sshd::defs(f),
        Format::Sysctl | Format::Env => kv::defs(f),
        Format::Cron | Format::SysCron => cron::defs(f),
        Format::Hosts => hosts::DEFS,
        Format::Fstab => fstab::DEFS,
        Format::Nginx | Format::Compose => &[],
    }
}

pub(crate) fn check_kind(kind: &str, v: &str) -> Result<(), &'static str> {
    if !clean(v) {
        return Err("newline");
    }
    let num = |lo: u32, hi: u32| v.parse::<u32>().ok().filter(|n| *n >= lo && *n <= hi).map(|_| ()).ok_or("number");
    let word = |extra: &str| {
        (!v.is_empty() && v.chars().all(|c| c.is_ascii_alphanumeric() || extra.contains(c))).then_some(()).ok_or("name")
    };
    match kind {
        "text" => Ok(()),
        "word" => (!v.trim().is_empty()).then_some(()).ok_or("required"),
        "num" => num(0, u32::MAX),
        "port" => num(1, 65535),
        "mins" => num(1, 59),
        "min" => num(0, 59),
        "day" => num(1, 31),
        "dow" => num(0, 7),
        "time" => {
            let (h, m) = v.split_once(':').ok_or("time")?;
            (h.parse::<u32>().ok().filter(|x| *x < 24).is_some() && m.len() == 2 && m.parse::<u32>().ok().filter(|x| *x < 60).is_some()).then_some(()).ok_or("time")
        }
        "sched" => valid_sched(v).then_some(()).ok_or("cron"),
        "addr" => ip_ok(v).then_some(()).ok_or("addr"),
        "user" => word("._-"),
        "users" => (!v.trim().is_empty() && v.split_whitespace().all(|u| u.chars().all(|c| c.is_ascii_alphanumeric() || "._-@*?!,%".contains(c)))).then_some(()).ok_or("name"),
        "host" => word(".-"),
        "hosts" => (!v.trim().is_empty() && v.split_whitespace().all(|u| u.chars().all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c)))).then_some(()).ok_or("name"),
        "remote" => word(".-:[]"),
        "path" => (v.starts_with('/') && !v.contains([' ', '\t'])).then_some(()).ok_or("path"),
        "chroot" => ((v.starts_with('/') || v.starts_with('%')) && !v.contains([' ', '\t'])).then_some(()).ok_or("path"),
        "token" => (!v.is_empty() && !v.contains([' ', '\t'])).then_some(()).ok_or("value"),
        "mail" => (!v.is_empty() && !v.contains([' ', '\t', '"', '\''])).then_some(()).ok_or("value"),
        "size" => {
            let d = v.trim_end_matches(['k', 'K', 'm', 'M', 'g', 'G', '%']);
            (!d.is_empty() && d.len() + 1 >= v.len() && d.bytes().all(|c| c.is_ascii_digit())).then_some(()).ok_or("value")
        }
        "sname" => word("_.-/*"),
        "ename" => (v.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).then_some(()).ok_or("name"),
        "kname" => word(""),
        "crit" => {
            let t: Vec<&str> = v.split_whitespace().collect();
            (t.len() >= 2 || t.first().is_some_and(|w| w.eq_ignore_ascii_case("all"))).then_some(()).ok_or("value")
        }
        "pat" => (!v.trim().is_empty()).then_some(()).ok_or("required"),
        _ => Ok(()),
    }
}

pub fn ip_ok(v: &str) -> bool {
    let a = v.split('%').next().unwrap_or("");
    a.parse::<std::net::IpAddr>().is_ok() && (a.len() == v.len() || a.contains(':'))
}

fn fill_fields(d: &Def, given: &BTreeMap<String, String>) -> Result<BTreeMap<&'static str, String>, (String, &'static str)> {
    let mut out = BTreeMap::new();
    for (k, kind, req, def) in d.fields {
        let v = given.get(*k).map(|s| s.trim().to_string()).unwrap_or_default();
        let v = if v.is_empty() && !req { def.to_string() } else { v };
        if v.is_empty() {
            if *req {
                return Err((k.to_string(), "required"));
            }
        } else {
            check_kind(kind, &v).map_err(|c| (k.to_string(), c))?;
        }
        out.insert(*k, v);
    }
    Ok(out)
}

fn produce(f: Format, id: &str, v: &BTreeMap<&'static str, String>) -> Vec<Want> {
    match f {
        Format::Sshd | Format::Ssh => sshd::produce(f, id, v),
        Format::Sysctl | Format::Env => kv::produce(f, id, v),
        Format::Cron | Format::SysCron => cron::produce(f, id, v),
        Format::Hosts => hosts::produce(id, v),
        Format::Fstab => fstab::produce(id, v),
        Format::Nginx | Format::Compose => Vec::new(),
    }
}

pub(crate) fn replace_span(line: &str, sp: (usize, usize), new: &str, pad: bool) -> String {
    let mut out = String::with_capacity(line.len() + new.len());
    out.push_str(&line[..sp.0]);
    out.push_str(new);
    let rest = &line[sp.1..];
    let run = rest.bytes().take_while(|c| *c == b' ').count();
    let after = rest.as_bytes().get(run).copied();
    if pad && run > 1 && after.is_some() && after != Some(b'\t') {
        let old = line[sp.0..sp.1].chars().count() as isize;
        let nw = new.chars().count() as isize;
        let k = (run as isize + old - nw).max(1) as usize;
        out.push_str(&" ".repeat(k));
        out.push_str(&rest[run..]);
    } else {
        out.push_str(rest);
    }
    out
}

pub(crate) fn render_cols(rf: Option<(&str, &[(usize, usize)])>, toks: &[String]) -> String {
    let mut out = String::new();
    if let Some((l, sp)) = rf {
        if let Some(first) = sp.first() {
            out.push_str(&l[..first.0]);
        }
    }
    for (i, t) in toks.iter().enumerate() {
        out.push_str(t);
        if i + 1 == toks.len() {
            break;
        }
        let mut sep = " ".to_string();
        if let Some((l, sp)) = rf {
            if sp.len() > i + 1 {
                let s = &l[sp[i].1..sp[i + 1].0];
                if s.contains('\t') {
                    sep = s.to_string();
                } else {
                    let target = l[..sp[i + 1].0].chars().count();
                    let cur = out.chars().count();
                    sep = " ".repeat(target.saturating_sub(cur).max(1));
                }
            }
        }
        out.push_str(&sep);
    }
    out
}

fn parse_id(id: &str, p: char) -> Option<usize> {
    id.strip_prefix(p)?.parse().ok()
}

fn set_on(f: Format, line: &str, on: bool) -> Option<String> {
    let Kind::Item(e) = classify(f, line) else { return None };
    if e.on == on {
        return Some(line.to_string());
    }
    if on {
        Some(format!("{}{}", &line[..e.mark.0], &line[e.mark.1..]))
    } else {
        Some(format!("#{line}"))
    }
}

pub(crate) fn set_field(f: Format, line: &str, k: &str, v: &str) -> Result<String, &'static str> {
    if !clean(v) {
        return Err("newline");
    }
    let e = match classify(f, line) {
        Kind::Item(e) | Kind::Head(e) => e,
        _ => return Err("unknown"),
    };
    match f {
        Format::Sshd | Format::Ssh => sshd::set(f, line, &e, k, v),
        Format::Sysctl | Format::Env => kv::set(f, line, &e, k, v),
        Format::Cron | Format::SysCron => cron::set(f, line, &e, k, v),
        Format::Hosts => hosts::set(line, &e, k, v),
        Format::Fstab => fstab::set(line, &e, k, v),
        Format::Nginx | Format::Compose => Err("unknown"),
    }
}

struct Work {
    f: Format,
    lines: Vec<String>,
    dead: Vec<bool>,
    ins: BTreeMap<usize, Vec<String>>,
    tail: Vec<String>,
    groups: Vec<Group>,
    near: (usize, usize),
}

impl Work {
    fn kind(&self, i: usize) -> Kind {
        if self.dead[i] {
            return Kind::Blank;
        }
        classify(self.f, &self.lines[i])
    }

    fn entries(&self, a: usize, b: usize) -> Vec<(usize, Entry)> {
        (a..b).filter_map(|i| if let Kind::Item(e) = self.kind(i) { Some((i, e)) } else { None }).collect()
    }

    fn style_ref(&self, a: usize, b: usize, sub: &dyn Fn(&Entry) -> bool) -> Option<(String, Entry)> {
        let pick = |a: usize, b: usize| {
            let all: Vec<(usize, Entry)> = self.entries(a, b).into_iter().filter(|(_, e)| e.on && sub(e) && e.spans.len() > 1).collect();
            let class = |(i, e): &(usize, Entry)| {
                let s = &self.lines[*i][e.spans[0].1..e.spans[1].0];
                if s.contains('\t') {
                    "\t".to_string()
                } else if s.len() > 1 && s.bytes().all(|c| c == b' ') {
                    "  ".to_string()
                } else {
                    s.to_string()
                }
            };
            let mut count: BTreeMap<String, usize> = BTreeMap::new();
            for x in &all {
                *count.entry(class(x)).or_default() += 1;
            }
            let best = count.values().copied().max()?;
            all.iter().rev().find(|x| count[&class(x)] == best).map(|(i, e)| (self.lines[*i].clone(), e.clone()))
        };
        pick(self.near.0.max(a), self.near.1.min(b)).or_else(|| pick(a, b)).or_else(|| pick(0, self.lines.len()))
    }

    fn insert(&mut self, at: usize, line: String) {
        self.ins.entry(at).or_default().push(line);
    }

    fn set_key(&mut self, scope: (usize, usize), at: usize, key: &str, val: &str, indent: Option<&str>) -> Result<(), &'static str> {
        let f = self.f;
        if f.blocks() && !sshd::known(f, key) {
            return Err("name");
        }
        let last = !matches!(f, Format::Sshd | Format::Ssh);
        let found: Vec<(usize, Entry)> = self.entries(scope.0, scope.1).into_iter().filter(|(i, e)| e.sub != cron::JOB && e.sub != cron::AT && key_eq(f, &self.lines[*i][e.spans[0].0..e.spans[0].1], key)).collect();
        let on: Vec<&(usize, Entry)> = found.iter().filter(|(_, e)| e.on).collect();
        let hit = if last { on.last().copied() } else { on.first().copied() }.or_else(|| found.first());
        if let Some((i, _)) = hit {
            let i = *i;
            let l = set_on(f, &self.lines[i], true).ok_or("unknown")?;
            let l = set_field(f, &l, "value", val)?;
            self.lines[i] = l;
            return Ok(());
        }
        let rf = self.style_ref(scope.0, scope.1, &|e: &Entry| e.sub != cron::JOB && e.sub != cron::AT);
        let block = self.groups.iter().any(|g| g.kind == "block" && g.scope == scope);
        let ind = match indent {
            Some(i) => Some(i.to_string()),
            None if f.blocks() => Some(if block { self.block_indent() } else { String::new() }),
            None => None,
        };
        let line = render_set(f, rf.as_ref().map(|(l, e)| (l.as_str(), e)), key, val, ind.as_deref())?;
        let at = if matches!(f, Format::Cron | Format::SysCron) {
            self.entries(0, self.lines.len()).iter().find(|(_, e)| e.sub == cron::JOB || e.sub == cron::AT).map(|(i, _)| *i).unwrap_or(at)
        } else {
            at
        };
        self.insert(at, line);
        Ok(())
    }

    fn add_cols(&mut self, scope: (usize, usize), at: usize, toks: Vec<String>) -> Result<(), &'static str> {
        let f = self.f;
        let key = match f {
            Format::Hosts => Some(hosts::key_of(&toks)),
            Format::Fstab => Some(fstab::key_of(&toks)),
            _ => None,
        };
        if let Some(key) = key {
            let hit = self.entries(0, self.lines.len()).into_iter().find(|(i, e)| {
                let l = &self.lines[*i];
                let cur: Vec<String> = e.spans.iter().map(|s| l[s.0..s.1].to_string()).collect();
                match f {
                    Format::Hosts => hosts::key_of(&cur) == key,
                    _ => fstab::key_of(&cur) == key,
                }
            });
            if let Some((i, _)) = hit {
                let mut l = set_on(f, &self.lines[i], true).ok_or("unknown")?;
                for (k, v) in field_names(f).iter().zip(toks.iter()) {
                    l = set_field(f, &l, k, v)?;
                }
                self.lines[i] = l;
                return Ok(());
            }
        }
        let sub = if f == Format::Cron || f == Format::SysCron { if toks.len() > 3 && !toks[0].starts_with('@') { cron::JOB } else { cron::AT } } else { 0 };
        let rf = self.style_ref(scope.0, scope.1, &|e: &Entry| e.sub == sub);
        let line = render_cols(rf.as_ref().map(|(l, e)| (l.as_str(), e.spans.as_slice())), &toks);
        self.insert(at, line);
        Ok(())
    }

    fn add_block(&mut self, kw: &str, crit: &str, sets: &[(String, String)]) -> Result<(), &'static str> {
        let f = self.f;
        let norm = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
        let hit = self.groups.iter().find(|g| {
            g.kind == "block" && !self.dead[g.scope.0] && {
                let l = &self.lines[g.scope.0];
                matches!(classify(f, l), Kind::Head(e) if l[e.spans[0].0..e.spans[0].1].eq_ignore_ascii_case(kw) && norm(&l[e.spans[1].0..e.spans[1].1]) == norm(crit))
            }
        });
        if let Some(g) = hit {
            let (scope, at) = (g.scope, g.at);
            let ind = self.block_indent();
            for (k, v) in sets {
                self.set_key(scope, at, k, v, Some(&ind))?;
            }
            return Ok(());
        }
        let ind = self.block_indent();
        let rf = self.style_ref(0, self.lines.len(), &|_| true);
        let mut out = vec![format!("{kw} {crit}")];
        for (k, v) in sets {
            out.push(render_set(f, rf.as_ref().map(|(l, e)| (l.as_str(), e)), k, v, Some(&ind))?);
        }
        let n = self.lines.len();
        let last_blank = self.tail.last().map(|l| l.is_empty()).unwrap_or_else(|| (0..n).rev().find(|i| !self.dead[*i]).map(|i| self.lines[i].trim().is_empty()).unwrap_or(true));
        if !last_blank || !self.tail.is_empty() {
            self.tail.push(String::new());
        }
        self.tail.extend(out);
        Ok(())
    }

    fn block_indent(&self) -> String {
        for g in self.groups.iter().filter(|g| g.kind == "block") {
            for (i, e) in self.entries(g.scope.0 + 1, g.scope.1) {
                if e.on {
                    return self.lines[i][..e.spans[0].0].to_string();
                }
            }
        }
        "    ".to_string()
    }
}

fn key_eq(f: Format, a: &str, b: &str) -> bool {
    match f {
        Format::Sshd | Format::Ssh => sshd::canon(a) == sshd::canon(b),
        _ => a == b,
    }
}

fn field_names(f: Format) -> &'static [&'static str] {
    match f {
        Format::Hosts => &["addr", "names"],
        Format::Fstab => &["dev", "mnt", "type", "opts", "dump", "pass"],
        _ => &[],
    }
}

fn render_set(f: Format, rf: Option<(&str, &Entry)>, key: &str, val: &str, indent: Option<&str>) -> Result<String, &'static str> {
    match f {
        Format::Sshd | Format::Ssh => Ok(sshd::render(rf, key, val, indent)),
        _ => kv::render(f, rf, key, val),
    }
}

#[cfg(test)]
fn guard(f: Format, old: &str, new: &str, op: &str, path: &[&str], v: Option<&str>) -> bool {
    match f {
        Format::Nginx => nginx::guard(old, new, op, path, v),
        Format::Compose => compose::guard(old, new, op, path, v),
        _ => false,
    }
}

pub const EDITS_MAX: usize = 64;

pub fn apply(f: Format, text: &str, edits: &[Edit]) -> Applied {
    match f {
        Format::Nginx => return nginx::apply(text, edits),
        Format::Compose => return compose::apply(text, edits),
        _ => {}
    }
    let doc = Doc::new(text);
    let kinds = classify_all(f, &doc.lines);
    let groups = build_groups(f, &doc.lines, &kinds);
    let n = doc.lines.len();
    let mut w = Work { f, lines: doc.lines.clone(), dead: vec![false; n], ins: BTreeMap::new(), tail: Vec::new(), groups, near: (0, 0) };
    let mut errors = Vec::new();
    let mut err = |id: &str, k: &str, code: &'static str| errors.push(Problem { id: id.to_string(), k: k.to_string(), code });
    for ed in edits {
        match ed {
            Edit::On { id, on } => match parse_id(id, 'L').filter(|i| *i < n && !w.dead[*i]).and_then(|i| set_on(f, &w.lines[i], *on).map(|l| (i, l))) {
                Some((i, l)) => w.lines[i] = l,
                None => err(id, "on", "unknown"),
            },
            Edit::Set { id, v } | Edit::Field { id, v, .. } => {
                let k = if let Edit::Field { k, .. } = ed { k.as_str() } else { "value" };
                match parse_id(id, 'L').filter(|i| *i < n && !w.dead[*i]) {
                    Some(i) => match set_field(f, &w.lines[i], k, v) {
                        Ok(l) => w.lines[i] = l,
                        Err(c) => err(id, k, c),
                    },
                    None => err(id, k, "unknown"),
                }
            }
            Edit::Remove { id } => {
                if let Some(i) = parse_id(id, 'L').filter(|i| *i < n && matches!(kinds[*i], Kind::Item(_) | Kind::Raw)) {
                    w.dead[i] = true;
                } else if let Some(g) = w.groups.iter().find(|g| g.kind == "block" && &g.id == id) {
                    let (a, b) = g.scope;
                    let last = (a..b).rev().find(|i| matches!(kinds[*i], Kind::Item(_) | Kind::Raw | Kind::Head(_))).unwrap_or(a);
                    for i in a..=last {
                        w.dead[i] = true;
                    }
                } else {
                    err(id, "", "unknown");
                }
            }
            Edit::Add { key, group, tpl, fields } => {
                let Some(d) = defs(f).iter().find(|d| d.id == tpl) else {
                    err(key, "", "tpl");
                    continue;
                };
                let vals = match fill_fields(d, fields) {
                    Ok(v) => v,
                    Err((k, c)) => {
                        err(key, &k, c);
                        continue;
                    }
                };
                let g = w.groups.iter().find(|g| &g.id == group).or_else(|| w.groups.first()).cloned();
                w.near = g.as_ref().map(|g| g.span).unwrap_or((0, 0));
                let (scope, at) = g.map(|g| (g.scope, g.at)).unwrap_or(((0, n), n));
                let top = w.groups.iter().find(|g| g.kind == "part").map(|g| (g.scope, last_at(&w.groups, g.scope))).unwrap_or(((0, n), n));
                let (scope, at) = if d.top && w.groups.iter().any(|g| &g.id == group && g.kind == "block") { top } else { (scope, at) };
                let mut fail = None;
                for want in produce(f, d.id, &vals) {
                    let r = match want {
                        Want::Set(k, v) => w.set_key(scope, at, &k, &v, None),
                        Want::Cols(t) => w.add_cols(scope, at, t),
                        Want::Block(kw, c, s) => w.add_block(&kw, &c, &s),
                    };
                    if let Err(c) = r {
                        fail = Some(c);
                    }
                }
                if let Some(c) = fail {
                    err(key, if c == "name" { "name" } else { "" }, c);
                }
            }
        }
    }
    let mut out = Vec::with_capacity(n + 8);
    for i in 0..n {
        if let Some(v) = w.ins.remove(&i) {
            out.extend(v);
        }
        if !w.dead[i] {
            out.push(w.lines[i].clone());
        }
    }
    if let Some(v) = w.ins.remove(&n) {
        out.extend(v);
    }
    out.extend(w.tail);
    Applied { text: join(&out, doc.nl), errors }
}

fn last_at(groups: &[Group], scope: (usize, usize)) -> usize {
    groups.iter().filter(|g| g.kind == "part" && g.scope == scope).map(|g| g.at).max().unwrap_or(scope.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guard_refuses_any_other_change() {
        let c = "x: &a\n  k: 1\nservices:\n  web:\n    image: nginx\n    ports:\n      - \"80:80\"\n    env: *a\n";
        let ok_new = c.replace("nginx\n", "caddy\n");
        assert!(guard(Format::Compose, c, &ok_new, "put", &["services", "web", "image"], Some("caddy")));
        assert!(!guard(Format::Compose, c, &ok_new.replace("80:80", "81:80"), "put", &["services", "web", "image"], Some("caddy")));
        assert!(!guard(Format::Compose, c, &c.replace("k: 1", "k: 2").replace("nginx\n", "caddy\n"), "put", &["services", "web", "image"], Some("caddy")));
        assert!(!guard(Format::Compose, c, &c.replace("nginx\n", "caddy # x\n    other: 1\n"), "put", &["services", "web", "image"], Some("caddy")));
        assert!(!guard(Format::Compose, c, &c.replace("nginx\n", "*a\n"), "put", &["services", "web", "image"], Some("*a")));
        assert!(!guard(Format::Compose, c, &c.replace("    image: nginx\n", "    image: nginx\n  image2: x\n"), "same", &[], None));
        assert!(!guard(Format::Compose, c, &c.replace("\"80:80\"", "\"80:80\n"), "same", &[], None));
        assert!(guard(Format::Compose, c, &c.replace("      - \"80:80\"\n", "      # - \"80:80\"\n"), "del", &["services", "web", "ports", "0"], None) == false);
        assert!(guard(Format::Compose, c, &c.replace("    ports:\n      - \"80:80\"\n", ""), "del", &["services", "web", "ports"], None));
        assert!(guard(Format::Compose, c, &c.replace("# keep\n", ""), "same", &[], None));
        assert!(!guard(Format::Compose, c, &format!("{c}---\nb: 1\n"), "same", &[], None));
        let n = "server {\n    listen 80;\n    server_name a;\n}\n";
        assert!(guard(Format::Nginx, n, &n.replace("server_name a", "server_name b"), "set", &["0", "1"], Some("b")));
        assert!(!guard(Format::Nginx, n, &n.replace("server_name a", "server_name b; listen 81"), "set", &["0", "1"], Some("b")));
        assert!(!guard(Format::Nginx, n, &n.replace("server_name a;", "server_name b {"), "set", &["0", "1"], Some("b")));
        assert!(!guard(Format::Nginx, n, &n.replace("80", "81").replace("server_name a", "server_name b"), "set", &["0", "1"], Some("b")));
        assert!(guard(Format::Nginx, n, &n.replace("    listen 80;\n", "    #listen 80;\n"), "del", &["0", "0"], None));
        assert!(!guard(Format::Nginx, n, &n.replace("    listen 80;\n", "    #listen 80;\n    # }\n"), "same", &[], None));
    }
}
