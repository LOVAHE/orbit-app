use super::Listener;
use crate::frame::RawFrame;
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct FwRule {
    pub action: String,
    pub dir: String,
    pub proto: String,
    pub port: String,
    pub source: String,
    pub dest: String,
    pub iface: String,
    pub comment: String,
    pub family: String,
    pub chain: String,
    pub public: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub rich: String,
    #[serde(skip)]
    pub priority: i32,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub at: String,
    #[serde(skip_serializing_if = "is_zero")]
    pub n: usize,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub iif: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub oif: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub state: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub sport: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub icmp: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub set: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub setn: Option<usize>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub target: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub to: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub limit: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub raw: String,
    #[serde(skip)]
    pub logged: bool,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct FwChain {
    pub at: String,
    pub family: String,
    pub table: String,
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub hook: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub kind: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub policy: String,
    pub dir: String,
    #[serde(skip)]
    pub prio: i64,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct FirewallReport {
    pub backend: String,
    pub state: String,
    pub readable: bool,
    pub via: String,
    pub default_in: String,
    pub default_out: String,
    pub rules: Vec<FwRule>,
    pub error: String,
    pub command: String,
    pub open: usize,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub zone: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub zones: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub extra: Vec<FwRule>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub chains: Vec<FwChain>,
    #[serde(skip)]
    pub bound: Vec<FwZone>,
    #[serde(skip)]
    pub saved: Option<Box<FirewallReport>>,
    #[serde(skip)]
    pub services: Option<BTreeMap<String, FwService>>,
    #[serde(skip)]
    pub v6_after: bool,
    #[serde(skip)]
    pub boot: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct FwService {
    pub ports: Vec<String>,
    pub protocols: Vec<String>,
    pub includes: Vec<String>,
    pub destination: bool,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct FwZone {
    pub name: String,
    pub ifaces: Vec<String>,
    pub sources: Vec<String>,
    pub target: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Exposed {
    pub proto: String,
    pub port: u16,
    pub addr: String,
    pub process: String,
    pub pid: Option<u32>,
    pub reach: String,
}

fn body(text: &str) -> (String, &str) {
    match text.split_once('\n') {
        Some((first, rest)) if first.starts_with("#@via ") => (first[6..].trim().to_string(), rest),
        _ if text.starts_with("#@via ") => (text[6..].trim().to_string(), ""),
        _ => (String::new(), text),
    }
}

fn policy(word: &str) -> String {
    match word.trim().trim_matches('"').to_ascii_lowercase().as_str() {
        "accept" | "allow" => "allow",
        "drop" | "deny" => "deny",
        "reject" => "reject",
        "limit" => "limit",
        _ => "",
    }
    .to_string()
}

fn any_addr(a: &str) -> bool {
    matches!(a, "" | "0.0.0.0/0" | "::/0" | "any" | "Anywhere" | "0.0.0.0" | "::")
}

fn is_addr(s: &str) -> bool {
    let s = s.trim_start_matches('!');
    let base = s.split('/').next().unwrap_or(s);
    base.parse::<std::net::IpAddr>().is_ok()
}

fn finish(rules: &mut [FwRule]) {
    for r in rules.iter_mut() {
        r.public = (r.action == "allow" || r.action == "limit")
            && (r.dir == "in" || r.dir.is_empty())
            && r.source.is_empty()
            && r.iface.is_empty()
            && !r.proto.starts_with("icmp")
            && !r.proto.starts_with("ipv6-icmp");
    }
}

fn open_count(rules: &[FwRule]) -> usize {
    rules.iter().filter(|r| r.public).map(|r| (r.proto.clone(), r.port.clone())).collect::<BTreeSet<_>>().len()
}

fn ufw_status(text: &str) -> (String, String, String, Vec<FwRule>) {
    let mut state = String::new();
    let (mut din, mut dout) = (String::new(), String::new());
    let mut rules = Vec::new();
    let mut table = false;
    for line in text.lines() {
        if let Some(s) = line.strip_prefix("Status:") {
            state = if s.trim() == "active" { "active".into() } else { "inactive".into() };
            continue;
        }
        if let Some(d) = line.strip_prefix("Default:") {
            for part in d.split(',') {
                let word = part.split_whitespace().next().unwrap_or("");
                if part.contains("(incoming)") {
                    din = policy(word);
                } else if part.contains("(outgoing)") {
                    dout = policy(word);
                }
            }
            continue;
        }
        if line.starts_with("--") {
            table = true;
            continue;
        }
        if !table || line.trim().is_empty() {
            continue;
        }
        if let Some(r) = ufw_line(line) {
            rules.push(r);
        }
    }
    (state, din, dout, rules)
}

fn strip_on(s: &str) -> (String, String) {
    match s.split_once(" on ") {
        Some((a, b)) => (a.trim().to_string(), b.trim().to_string()),
        None => (s.trim().to_string(), String::new()),
    }
}

fn ufw_target(s: &str) -> (String, String, String) {
    let s = s.trim();
    if s == "Anywhere" || s.is_empty() {
        return (String::new(), String::new(), String::new());
    }
    let mut words: Vec<&str> = s.split_whitespace().collect();
    let mut addr = String::new();
    if words.len() > 1 && (is_addr(words[0]) || words[0] == "Anywhere") {
        addr = if words[0] == "Anywhere" { String::new() } else { words[0].to_string() };
        words.remove(0);
    } else if words.len() == 1 && is_addr(words[0]) {
        return (words[0].to_string(), String::new(), String::new());
    }
    let rest = words.join(" ");
    let (port, proto) = match rest.rsplit_once('/') {
        Some((p, pr)) if p.chars().all(|c| c.is_ascii_digit() || c == ',' || c == ':') => (p.replace(':', "-"), pr.to_string()),
        _ if rest.chars().all(|c| c.is_ascii_digit() || c == ',' || c == ':') => (rest.replace(':', "-"), String::new()),
        _ => (rest, String::new()),
    };
    (addr, port, proto)
}

fn ufw_line(line: &str) -> Option<FwRule> {
    let (main, comment) = match line.split_once(" # ") {
        Some((a, b)) => (a, b.trim().to_string()),
        None => (line, String::new()),
    };
    let words: Vec<&str> = main.split_whitespace().collect();
    let i = words.iter().position(|w| matches!(*w, "ALLOW" | "DENY" | "REJECT" | "LIMIT"))?;
    let action = policy(words[i]);
    let (dir, from_at) = match words.get(i + 1).copied() {
        Some("IN") => ("in", i + 2),
        Some("OUT") => ("out", i + 2),
        Some("FWD") => ("fwd", i + 2),
        _ => ("in", i + 1),
    };
    let mut to = words[..i].join(" ");
    let mut from = words[from_at..].join(" ");
    let v6 = to.contains("(v6)") || from.contains("(v6)");
    let logged = from.contains("(log");
    to = to.replace(" (v6)", "").replace("(v6)", "");
    from = from.replace(" (v6)", "").replace("(v6)", "");
    let (to, iface_to) = strip_on(&to);
    let (from, iface_from) = strip_on(&from);
    let (dest, port, proto) = ufw_target(&to);
    let (source, _, _) = ufw_target(&from);
    let source = if source.is_empty() { from.split_whitespace().next().filter(|w| *w != "Anywhere").unwrap_or("").to_string() } else { source };
    let fam = |a: &str| is_addr(a).then(|| if a.contains(':') { "v6" } else { "v4" });
    let family = fam(&source).or_else(|| fam(&dest)).unwrap_or(if v6 { "v6" } else { "v4" });
    Some(FwRule {
        action,
        dir: dir.into(),
        proto,
        port,
        source,
        dest,
        iface: if iface_to.is_empty() { iface_from } else { iface_to },
        comment,
        family: family.into(),
        logged,
        ..Default::default()
    })
}

fn unhex(s: &str) -> String {
    let bytes: Vec<u8> = (0..s.len() / 2).filter_map(|i| u8::from_str_radix(s.get(i * 2..i * 2 + 2)?, 16).ok()).collect();
    String::from_utf8_lossy(&bytes).to_string()
}

fn ufw_tuples(text: &str) -> Vec<FwRule> {
    let mut family = "v4";
    let mut out = Vec::new();
    for line in text.lines() {
        if let Some(f) = line.strip_prefix("#@family ") {
            family = if f.trim() == "v6" { "v6" } else { "v4" };
            continue;
        }
        let Some(rest) = line.strip_prefix("### tuple ###") else { continue };
        let mut words: Vec<&str> = rest.split_whitespace().collect();
        let comment = match words.last() {
            Some(w) if w.starts_with("comment=") => {
                let c = unhex(&w[8..]);
                words.pop();
                c
            }
            _ => String::new(),
        };
        if words.len() < 7 {
            continue;
        }
        let (route, act) = match words[0].strip_prefix("route:") {
            Some(a) => (true, a),
            None => (false, words[0]),
        };
        let act = act.split_once('_').map_or(act, |(a, _)| a);
        let dirw = words[words.len() - 1];
        let (dir, iface) = match dirw.split_once('_') {
            Some((d, i)) => (d, i.to_string()),
            None => (dirw, String::new()),
        };
        let app = if words.len() >= 9 && words[6] != "-" { words[6].replace("%20", " ") } else { String::new() };
        let port = if words[2] == "any" { String::new() } else { words[2].replace(':', "-") };
        out.push(FwRule {
            action: policy(act),
            dir: if route { "fwd".into() } else { dir.to_string() },
            proto: if words[1] == "any" { String::new() } else { words[1].to_string() },
            port,
            source: if any_addr(words[5]) { String::new() } else { words[5].to_string() },
            dest: if any_addr(words[3]) { String::new() } else { words[3].to_string() },
            iface,
            comment: if comment.is_empty() { app } else { comment },
            family: family.into(),
            ..Default::default()
        });
    }
    out
}

fn kv<'a>(sec: &'a BTreeMap<String, String>, key: &str) -> Option<&'a str> {
    sec.get(key).map(String::as_str)
}

fn have(frame: &RawFrame, tool: &str) -> bool {
    frame.sections.get("fw.have").map(|s| s.lines().any(|l| l.trim() == tool)).unwrap_or(false)
}

fn unit(frame: &RawFrame, name: &str) -> String {
    frame
        .sections
        .get("fw.units")
        .and_then(|s| s.lines().find_map(|l| l.strip_prefix(name).and_then(|r| r.strip_prefix(' ')).map(|r| r.trim().to_string())))
        .unwrap_or_default()
}

fn fail(frame: &RawFrame, sec: &str) -> String {
    frame.errors.get(sec).cloned().unwrap_or_else(|| "needs_root".into())
}

fn parse_ufw(frame: &RawFrame) -> FirewallReport {
    let mut r = FirewallReport { backend: "ufw".into(), command: "sudo ufw status verbose".into(), ..Default::default() };
    let conf = frame.sections.get("ufw.conf").and_then(|s| s.lines().find_map(|l| l.strip_prefix("ENABLED="))).map(|v| v.trim().trim_matches('"').eq_ignore_ascii_case("yes"));
    r.boot = conf;
    let mut defaults = BTreeMap::new();
    for line in frame.sections.get("ufw.default").map(String::as_str).unwrap_or("").lines() {
        if let Some((k, v)) = line.split_once('=') {
            defaults.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    if let Some(text) = frame.sections.get("ufw.status") {
        let (via, text) = body(text);
        let (state, din, dout, rules) = ufw_status(text);
        r.via = via;
        r.readable = true;
        r.state = if state.is_empty() { "unknown".into() } else { state };
        r.default_in = din;
        r.default_out = dout;
        r.rules = rules;
        if r.state == "inactive" && r.rules.is_empty() {
            saved_ufw(&mut r, frame, &defaults);
        }
    } else {
        r.state = match conf {
            Some(true) => "active".into(),
            Some(false) => "inactive".into(),
            None => "unknown".into(),
        };
        r.default_in = kv(&defaults, "DEFAULT_INPUT_POLICY").map(policy).unwrap_or_default();
        r.default_out = kv(&defaults, "DEFAULT_OUTPUT_POLICY").map(policy).unwrap_or_default();
        if let Some(text) = frame.sections.get("ufw.user") {
            r.readable = true;
            r.via = "file".into();
            r.rules = ufw_tuples(text);
        } else {
            r.error = fail(frame, "ufw.status");
        }
    }
    r
}

fn saved_ufw(r: &mut FirewallReport, frame: &RawFrame, defaults: &BTreeMap<String, String>) {
    if r.default_in.is_empty() {
        r.default_in = kv(defaults, "DEFAULT_INPUT_POLICY").map(policy).unwrap_or_default();
    }
    if r.default_out.is_empty() {
        r.default_out = kv(defaults, "DEFAULT_OUTPUT_POLICY").map(policy).unwrap_or_default();
    }
    if let Some(text) = frame.sections.get("ufw.user") {
        r.via = "file".into();
        r.rules = ufw_tuples(text);
    } else if let Some(text) = frame.sections.get("ufw.added") {
        let (via, text) = body(text);
        r.via = via;
        r.rules = text.lines().filter_map(|l| l.trim().strip_prefix("ufw ")).filter_map(ufw_command).collect();
        r.v6_after = true;
    } else {
        r.readable = false;
        r.command = "sudo ufw show added".into();
        r.error = fail(frame, "ufw.added");
    }
}

fn ufw_words_of(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let (mut quoted, mut any) = (false, false);
    for c in line.chars() {
        match c {
            '\'' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any {
                    words.push(std::mem::take(&mut cur));
                    any = false;
                }
            }
            c => {
                cur.push(c);
                any = true;
            }
        }
    }
    if any {
        words.push(cur);
    }
    words
}

fn ufw_command(line: &str) -> Option<FwRule> {
    let words = ufw_words_of(line);
    let word = |i: usize| words.get(i).map(String::as_str).unwrap_or("");
    let mut r = FwRule { dir: "in".into(), ..Default::default() };
    let mut i = 0;
    if word(0) == "route" {
        r.dir = "fwd".into();
        i = 1;
    }
    r.action = policy(word(i));
    if r.action.is_empty() || matches!(word(i), "accept" | "drop") {
        return None;
    }
    i += 1;
    while matches!(word(i), "in" | "out") {
        let side = word(i);
        if r.dir != "fwd" {
            r.dir = side.into();
        }
        i += 1;
        if word(i) == "on" {
            if r.iface.is_empty() {
                r.iface = word(i + 1).into();
            }
            i += 2;
        }
    }
    if matches!(word(i), "log" | "log-all") {
        r.logged = true;
        i += 1;
    }
    let numeric = |p: &str| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit() || c == ',' || c == ':');
    if i < words.len() && !matches!(word(i), "from" | "to" | "proto" | "comment") {
        let w = word(i);
        match w.rsplit_once('/') {
            Some((p, pr)) if numeric(p) => {
                r.port = p.replace(':', "-");
                r.proto = pr.into();
            }
            _ if numeric(w) => r.port = w.replace(':', "-"),
            _ => r.port = w.into(),
        }
        i += 1;
    }
    let mut side = "";
    while i < words.len() {
        let v = word(i + 1).to_string();
        match word(i) {
            "from" | "to" => {
                side = if word(i) == "from" { "from" } else { "to" };
                let a = if any_addr(&v) { String::new() } else { v };
                if side == "from" {
                    r.source = a;
                } else {
                    r.dest = a;
                }
            }
            "port" | "app" if side == "to" => r.port = if word(i) == "port" { v.replace(':', "-") } else { v },
            "port" | "app" => {}
            "proto" => r.proto = v,
            "comment" => r.comment = v,
            _ => {
                i += 1;
                continue;
            }
        }
        i += 2;
    }
    let fam = |a: &str| if a.contains(':') { "v6" } else if a.contains('.') { "v4" } else { "" };
    r.family = if !r.source.is_empty() { fam(&r.source) } else { fam(&r.dest) }.into();
    Some(r)
}

fn parse_firewalld(frame: &RawFrame) -> FirewallReport {
    let mut r = FirewallReport { backend: "firewalld".into(), command: "sudo firewall-cmd --list-all-zones".into(), default_out: "allow".into(), ..Default::default() };
    let running = unit(frame, "firewalld") == "active";
    r.boot = match frame.sections.get("fw.boot").and_then(|s| s.lines().find_map(|l| l.strip_prefix("firewalld ")).map(str::trim)) {
        Some("enabled") => Some(true),
        Some("disabled") => Some(false),
        _ => None,
    };
    let offline = if frame.sections.contains_key("firewalld.zones") { None } else { frame.sections.get("firewalld.offline") };
    let Some(text) = frame.sections.get("firewalld.zones").or(offline) else {
        r.state = if running { "active".into() } else if unit(frame, "firewalld").is_empty() { "unknown".into() } else { "inactive".into() };
        r.error = fail(frame, "firewalld.zones");
        r.default_out.clear();
        if r.state == "inactive" {
            r.error.clear();
            r.command.clear();
        }
        return r;
    };
    let (via, text) = body(text);
    r.via = via;
    r.readable = true;
    let hint = frame.sections.get("firewalld.offdef").map(|t| body(t).1.trim().to_string()).unwrap_or_default();
    let any_active = firewalld_zones(&mut r, text, offline.is_some(), &hint, &[]);
    r.services = frame.sections.get("firewalld.svc").map(|t| fw_services(body(t).1));
    r.state = if offline.is_none() && (running || any_active) { "active".into() } else { "inactive".into() };
    if let (None, Some(perm)) = (offline, frame.sections.get("firewalld.perm")) {
        let mut saved = FirewallReport { backend: "firewalld".into(), state: "inactive".into(), readable: true, ..Default::default() };
        let (hint, live) = (r.zone.clone(), r.zones.clone());
        firewalld_zones(&mut saved, body(perm).1, true, &hint, &live);
        saved.services = frame.sections.get("firewalld.psvc").map(|t| fw_services(body(t).1));
        finish(&mut saved.rules);
        r.saved = Some(Box::new(saved));
    }
    r
}

fn firewalld_zones(r: &mut FirewallReport, text: &str, offline: bool, hint: &str, live: &[String]) -> bool {
    struct Zone {
        name: String,
        active: bool,
        default: bool,
        fields: BTreeMap<String, String>,
        rich: Vec<String>,
    }
    let mut zones: Vec<Zone> = Vec::new();
    let mut in_rich = false;
    for line in text.lines() {
        if line.trim().is_empty() {
            in_rich = false;
            continue;
        }
        if !line.starts_with(char::is_whitespace) {
            let name = line.split_whitespace().next().unwrap_or("").to_string();
            let flags = line[name.len()..].to_string();
            zones.push(Zone { name, active: flags.contains("active"), default: flags.contains("default"), fields: BTreeMap::new(), rich: Vec::new() });
            in_rich = false;
            continue;
        }
        let Some(z) = zones.last_mut() else { continue };
        let t = line.trim();
        if in_rich && t.starts_with("rule") {
            z.rich.push(t.to_string());
            continue;
        }
        if let Some((k, v)) = t.split_once(':') {
            let k = k.trim().to_string();
            in_rich = k == "rich rules";
            if in_rich && v.trim().starts_with("rule") {
                z.rich.push(v.trim().to_string());
            }
            z.fields.insert(k, v.trim().to_string());
        }
    }
    if !zones.iter().any(|z| z.default) && !hint.is_empty() {
        for z in zones.iter_mut().filter(|z| z.name == hint) {
            z.default = true;
        }
    }
    let list = |z: &Zone, k: &str| -> Vec<String> { z.fields.get(k).map(|s| s.split_whitespace().map(String::from).collect()).unwrap_or_default() };
    if offline {
        for z in zones.iter_mut() {
            z.active = !list(z, "interfaces").is_empty() || !list(z, "sources").is_empty() || live.contains(&z.name);
        }
    }
    let any_active = zones.iter().any(|z| z.active);
    let used: Vec<&Zone> = zones.iter().filter(|z| z.active || (z.default && (offline || !any_active))).collect();
    let main = used.iter().find(|z| z.default).or(used.first());
    let target = |z: &Zone| -> String {
        match z.fields.get("target").map(String::as_str).unwrap_or("default") {
            "ACCEPT" => "allow",
            "DROP" => "deny",
            _ => "reject",
        }
        .into()
    };
    r.zone = zones.iter().find(|z| z.default).map(|z| z.name.clone()).unwrap_or_default();
    r.zones = used.iter().map(|z| z.name.clone()).collect();
    r.bound = used.iter().map(|z| FwZone { name: z.name.clone(), ifaces: list(z, "interfaces"), sources: list(z, "sources"), target: target(z) }).collect();
    if let Some(z) = main {
        r.default_in = target(z);
    }
    for z in used {
        let sources: Vec<String> = z.fields.get("sources").map(|s| s.split_whitespace().map(String::from).collect()).unwrap_or_default();
        let srcs = if sources.is_empty() { vec![String::new()] } else { sources };
        let base = FwRule { action: "allow".into(), dir: "in".into(), chain: z.name.clone(), ..Default::default() };
        for src in &srcs {
            for s in z.fields.get("services").map(String::as_str).unwrap_or("").split_whitespace() {
                r.rules.push(FwRule { port: s.to_string(), source: src.clone(), ..base.clone() });
            }
            for p in z.fields.get("ports").map(String::as_str).unwrap_or("").split_whitespace() {
                let (port, proto) = p.split_once('/').unwrap_or((p, ""));
                r.rules.push(FwRule { port: port.to_string(), proto: proto.to_string(), source: src.clone(), ..base.clone() });
            }
            for p in z.fields.get("protocols").map(String::as_str).unwrap_or("").split_whitespace() {
                r.rules.push(FwRule { proto: p.to_string(), source: src.clone(), ..base.clone() });
            }
        }
        if z.fields.get("target").map(String::as_str) == Some("ACCEPT") {
            for src in z.fields.get("sources").map(String::as_str).unwrap_or("").split_whitespace() {
                r.rules.push(FwRule { source: src.to_string(), ..base.clone() });
            }
        }
        for rich in &z.rich {
            if let Some(rule) = rich_rule(rich) {
                r.rules.push(FwRule { chain: z.name.clone(), rich: rich.clone(), ..rule });
            }
        }
    }
    any_active
}

fn fw_services(text: &str) -> BTreeMap<String, FwService> {
    let mut out: BTreeMap<String, FwService> = BTreeMap::new();
    let mut cur: Option<String> = None;
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        if !line.starts_with(char::is_whitespace) {
            let name = line.split_whitespace().next().unwrap_or("").to_string();
            out.entry(name.clone()).or_default();
            cur = Some(name);
            continue;
        }
        let (Some(name), Some((k, v))) = (cur.as_ref(), line.trim().split_once(':')) else { continue };
        let list: Vec<String> = v.split_whitespace().map(String::from).collect();
        let s = out.entry(name.clone()).or_default();
        match k.trim() {
            "ports" => s.ports = list,
            "protocols" => s.protocols = list,
            "includes" => s.includes = list,
            "destination" => s.destination = !list.is_empty(),
            _ => {}
        }
    }
    out
}

fn rich_rule(text: &str) -> Option<FwRule> {
    let mut words: Vec<(String, String)> = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() {
        let end = rest.find(|c: char| c.is_whitespace() || c == '=').unwrap_or(rest.len());
        let key = rest[..end].to_string();
        rest = &rest[end..];
        let mut val = String::new();
        if let Some(r) = rest.strip_prefix('=') {
            if let Some(r) = r.strip_prefix('"') {
                let close = r.find('"').unwrap_or(r.len());
                val = r[..close].to_string();
                rest = r.get(close + 1..).unwrap_or("");
            } else {
                let close = r.find(char::is_whitespace).unwrap_or(r.len());
                val = r[..close].to_string();
                rest = &r[close..];
            }
        }
        words.push((key, val));
        rest = rest.trim_start();
    }
    let mut r = FwRule { dir: "in".into(), ..Default::default() };
    let mut ctx = "";
    let mut not = false;
    for (k, v) in &words {
        match k.as_str() {
            "family" => r.family = if v == "ipv6" { "v6".into() } else { "v4".into() },
            "priority" => r.priority = v.parse().unwrap_or(0),
            "port" if !v.is_empty() => r.port = v.clone(),
            "protocol" if !v.is_empty() => r.proto = v.clone(),
            "source" | "destination" | "port" | "service" | "protocol" | "forward-port" | "source-port" | "icmp-block" | "icmp-type" | "masquerade" => ctx = k.as_str(),
            "NOT" | "not" => not = true,
            "mac" if ctx == "source" => {
                r.source = format!("mac:{v}");
                not = false;
            }
            "address" | "ipset" => {
                let val = if not { format!("!{v}") } else { v.clone() };
                if ctx == "destination" {
                    r.dest = val;
                } else {
                    r.source = val;
                }
                not = false;
            }
            "name" if ctx == "service" => r.port = v.clone(),
            "value" if ctx == "protocol" => r.proto = v.clone(),
            "accept" | "reject" | "drop" => r.action = policy(k),
            _ => {}
        }
    }
    if r.action.is_empty() || ctx == "forward-port" || ctx == "source-port" {
        return None;
    }
    Some(r)
}

#[derive(Default)]
struct Nft {
    rules: Vec<FwRule>,
    extra: Vec<FwRule>,
    chains: Vec<FwChain>,
    din: String,
    dout: String,
    native: bool,
    base: bool,
}

fn hook_policy(n: &mut Nft, hook: &str, pol: &str) {
    let p = policy(pol);
    let slot = match hook {
        "input" => &mut n.din,
        "output" => &mut n.dout,
        _ => return,
    };
    if p == "deny" || slot.is_empty() {
        *slot = p;
    }
    if !n.din.is_empty() && n.din != "allow" || !n.dout.is_empty() && n.dout != "allow" {
        n.base = true;
    }
}

fn dir_of(chain: &str, hook: Option<&str>) -> String {
    let c = hook.unwrap_or(chain).to_ascii_lowercase();
    if c.contains("input") || c == "in" {
        "in"
    } else if c.contains("output") || c == "out" {
        "out"
    } else if c.contains("forward") || c == "fwd" {
        "fwd"
    } else {
        ""
    }
    .into()
}

fn jval(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Object(o) => {
            if let Some(set) = o.get("set").and_then(Value::as_array) {
                set.iter().map(jval).collect::<Vec<_>>().join(",")
            } else if let Some(r) = o.get("range").and_then(Value::as_array) {
                r.iter().map(jval).collect::<Vec<_>>().join("-")
            } else if let Some(p) = o.get("prefix") {
                format!("{}/{}", jval(&p["addr"]), jval(&p["len"]))
            } else {
                String::new()
            }
        }
        Value::Array(a) => a.iter().map(jval).collect::<Vec<_>>().join(","),
        _ => String::new(),
    }
}

fn set_ref(v: &str) -> Option<&str> {
    v.trim_start_matches('!').strip_prefix('@')
}

fn verdict_of(r: &mut FwRule, counted: bool, logged: bool) {
    if r.action.is_empty() && r.target.is_empty() {
        r.target = if logged { "log".into() } else if counted { "counter".into() } else { String::new() };
    }
}

fn nat_to(v: &Value) -> String {
    let addr = v.get("addr").map(jval).unwrap_or_default();
    match v.get("port").map(jval).filter(|p| !p.is_empty()) {
        Some(p) => format!("{addr}:{p}"),
        None => addr,
    }
}

fn nft_left(l: &Value) -> String {
    if let Some(p) = l.get("payload") {
        format!("{} {}", p["protocol"].as_str().unwrap_or(""), p["field"].as_str().unwrap_or("")).trim().to_string()
    } else if let Some(m) = l.get("meta") {
        let k = m["key"].as_str().unwrap_or("");
        if matches!(k, "iif" | "oif" | "iifname" | "oifname") {
            k.to_string()
        } else {
            format!("meta {k}")
        }
    } else if let Some(c) = l.get("ct") {
        format!("ct {}", c["key"].as_str().unwrap_or(""))
    } else if let Some(f) = l.get("fib") {
        format!("fib {} {}", jval(&f["flags"]).replace(',', " . "), f["result"].as_str().unwrap_or(""))
    } else if let Some(o) = l.as_object() {
        o.keys().next().cloned().unwrap_or_default()
    } else {
        jval(l)
    }
}

fn nft_stmt(e: &Value) -> String {
    let Some((k, v)) = e.as_object().and_then(|o| o.iter().next()) else { return String::new() };
    match k.as_str() {
        "match" => {
            let op = match v["op"].as_str().unwrap_or("==") {
                "==" | "in" => String::new(),
                op => format!("{op} "),
            };
            let right = match &v["right"] {
                Value::Object(o) if o.contains_key("set") => format!("{{ {} }}", jval(&v["right"]).replace(',', ", ")),
                other => jval(other),
            };
            format!("{} {op}{right}", nft_left(&v["left"]))
        }
        "counter" => String::new(),
        "jump" | "goto" => format!("{k} {}", v["target"].as_str().unwrap_or("")),
        "dnat" | "snat" | "redirect" => format!("{k} to {}", nat_to(v)).trim_end_matches(" to ").to_string(),
        "xt" => format!("xt {} {}", v["type"].as_str().unwrap_or(""), v["name"].as_str().unwrap_or("")),
        "log" => match v["prefix"].as_str() {
            Some(p) => format!("log prefix \"{p}\""),
            None => "log".into(),
        },
        "limit" => format!("limit rate {}/{}", jval(&v["rate"]), v["per"].as_str().unwrap_or("")),
        _ => k.clone(),
    }
}

fn parse_nft_json(text: &str) -> Option<Nft> {
    let v: Value = serde_json::from_str(text.trim()).ok()?;
    let items = v.get("nftables")?.as_array()?;
    let mut n = Nft::default();
    let mut chains: BTreeMap<(String, String, String), (Option<String>, String)> = BTreeMap::new();
    let mut sets: BTreeMap<(String, String, String), usize> = BTreeMap::new();
    for it in items {
        if let Some(t) = it.get("table") {
            let fam = t["family"].as_str().unwrap_or("");
            let name = t["name"].as_str().unwrap_or("");
            if !(matches!(fam, "ip" | "ip6") && matches!(name, "filter" | "nat" | "mangle" | "raw" | "security")) {
                n.native = true;
            }
        }
        if let Some(s) = it.get("set") {
            let key = (s["family"].as_str().unwrap_or("").to_string(), s["table"].as_str().unwrap_or("").to_string(), s["name"].as_str().unwrap_or("").to_string());
            sets.insert(key, s["elem"].as_array().map(Vec::len).unwrap_or(0));
        }
        if let Some(c) = it.get("chain") {
            let key = (c["family"].as_str().unwrap_or("").to_string(), c["table"].as_str().unwrap_or("").to_string(), c["name"].as_str().unwrap_or("").to_string());
            let kind = c["type"].as_str().unwrap_or("").to_string();
            let hook = c["hook"].as_str().map(String::from);
            if let (Some(h), "filter") = (hook.as_deref(), kind.as_str()) {
                hook_policy(&mut n, h, c["policy"].as_str().unwrap_or("accept"));
            }
            n.chains.push(FwChain {
                at: format!("{} {} {}", key.0, key.1, key.2),
                family: key.0.clone(),
                table: key.1.clone(),
                name: key.2.clone(),
                hook: hook.clone().unwrap_or_default(),
                policy: if kind == "filter" && hook.is_some() { policy(c["policy"].as_str().unwrap_or("accept")) } else { String::new() },
                kind: kind.clone(),
                prio: c["prio"].as_i64().unwrap_or(0),
                ..Default::default()
            });
            chains.insert(key, (hook, kind));
        }
    }
    let mut seq = 0;
    for it in items {
        let Some(rule) = it.get("rule") else { continue };
        seq += 1;
        let fam = rule["family"].as_str().unwrap_or("");
        let key = (fam.to_string(), rule["table"].as_str().unwrap_or("").to_string(), rule["chain"].as_str().unwrap_or("").to_string());
        let (hook, kind) = chains.get(&key).cloned().unwrap_or((None, String::new()));
        let mut keep = !(kind == "nat" || kind == "route");
        let mut r = FwRule {
            dir: dir_of(&key.2, hook.as_deref()),
            chain: format!("{} {}", key.1, key.2),
            comment: rule["comment"].as_str().unwrap_or("").to_string(),
            family: match fam {
                "ip" => "v4".into(),
                "ip6" => "v6".into(),
                _ => String::new(),
            },
            at: format!("{} {} {}", key.0, key.1, key.2),
            n: seq,
            ..Default::default()
        };
        let mut skip = false;
        let (mut odd, mut counted, mut logged) = (false, false, false);
        let exprs = rule["expr"].as_array().map(Vec::as_slice).unwrap_or(&[]);
        for e in exprs {
            if let Some(m) = e.get("match") {
                let not = m["op"].as_str() == Some("!=");
                let right = jval(&m["right"]);
                let right = if not { format!("!{right}") } else { right };
                let left = &m["left"];
                if let Some(p) = left.get("payload") {
                    let proto = p["protocol"].as_str().unwrap_or("");
                    match p["field"].as_str().unwrap_or("") {
                        "dport" => {
                            r.proto = proto.to_string();
                            r.port = right;
                        }
                        "saddr" => {
                            if let Some(s) = set_ref(&right) {
                                r.setn = sets.get(&(key.0.clone(), key.1.clone(), s.to_string())).copied();
                                r.set = s.to_string();
                            }
                            r.source = if any_addr(&right) { String::new() } else { right };
                            r.family = if proto == "ip6" { "v6".into() } else { "v4".into() };
                        }
                        "daddr" => {
                            if let Some(s) = set_ref(&right) {
                                r.setn = sets.get(&(key.0.clone(), key.1.clone(), s.to_string())).copied();
                                r.set = s.to_string();
                            }
                            r.dest = right
                        }
                        "protocol" | "nexthdr" => r.proto = right,
                        "sport" => r.sport = right,
                        "type" if proto.starts_with("icmp") => r.icmp = right,
                        _ => odd = true,
                    }
                } else if let Some(meta) = left.get("meta") {
                    match meta["key"].as_str().unwrap_or("") {
                        "l4proto" => r.proto = right,
                        k @ ("iifname" | "iif" | "oifname" | "oif") => {
                            if k.starts_with('i') {
                                r.iif = right.clone();
                            } else {
                                r.oif = right.clone();
                            }
                            r.iface = right;
                        }
                        "nfproto" => r.family = if right == "ipv6" { "v6".into() } else { "v4".into() },
                        _ => odd = true,
                    }
                } else if let Some(c) = left.get("ct") {
                    skip = true;
                    if c["key"].as_str() == Some("state") {
                        r.state = right;
                    } else {
                        odd = true;
                    }
                } else {
                    odd = true;
                }
            } else if let Some(x) = e.get("xt") {
                skip = true;
                odd = true;
                if x["type"].as_str() == Some("target") {
                    r.target = x["name"].as_str().unwrap_or("").to_ascii_lowercase();
                }
            } else if e.get("accept").is_some() {
                r.action = "allow".into();
            } else if e.get("drop").is_some() {
                r.action = "deny".into();
            } else if e.get("reject").is_some() {
                r.action = "reject".into();
            } else if let Some(j) = e.get("jump").or_else(|| e.get("goto")) {
                r.target = if e.get("jump").is_some() { "jump".into() } else { "goto".into() };
                r.to = j["target"].as_str().unwrap_or("").to_string();
            } else if e.get("return").is_some() {
                r.target = "return".into();
            } else if let Some((k, v)) = e.as_object().and_then(|o| o.iter().next()).filter(|(k, _)| matches!(k.as_str(), "masquerade" | "snat" | "dnat" | "redirect")) {
                r.target = k.clone();
                r.to = if v.is_object() { nat_to(v) } else { String::new() };
            } else if e.get("counter").is_some() {
                counted = true;
            } else if e.get("log").is_some() {
                logged = true;
            } else if let Some(l) = e.get("limit") {
                r.limit = format!("{}/{}", jval(&l["rate"]), l["per"].as_str().unwrap_or(""));
            } else {
                odd = true;
            }
        }
        verdict_of(&mut r, counted, logged);
        if odd {
            r.raw = exprs.iter().map(nft_stmt).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
        }
        keep = keep && !skip && !r.action.is_empty();
        if keep {
            n.rules.push(r);
        } else {
            n.extra.push(r);
        }
    }
    Some(n)
}

fn nft_words(line: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let mut rest = line.trim();
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix('{') {
            let close = r.find('}').unwrap_or(r.len());
            words.push(r[..close].split(',').map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(","));
            rest = r.get(close + 1..).unwrap_or("").trim_start();
            continue;
        }
        if let Some(r) = rest.strip_prefix('"') {
            let close = r.find('"').unwrap_or(r.len());
            words.push(r[..close].to_string());
            rest = r.get(close + 1..).unwrap_or("").trim_start();
            continue;
        }
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        words.push(rest[..end].trim_end_matches(';').to_string());
        rest = rest[end..].trim_start();
    }
    let mut out: Vec<String> = Vec::new();
    let mut not = false;
    for w in words {
        if w == "!=" {
            not = true;
            continue;
        }
        out.push(if std::mem::take(&mut not) { format!("!{w}") } else { w });
    }
    out
}

fn nft_rule_line(line: &str, chain: &str, dir: &str) -> (FwRule, bool) {
    let words = nft_words(line);
    let mut comment = String::new();
    let mut r = FwRule { dir: dir.to_string(), chain: chain.to_string(), ..Default::default() };
    let mut keep = true;
    let (mut odd, mut counted, mut logged) = (false, false, false);
    let mut i = 0;
    while i < words.len() {
        let w = words[i].as_str();
        let next = words.get(i + 1).cloned().unwrap_or_default();
        let after = words.get(i + 2).cloned().unwrap_or_default();
        match w {
            "tcp" | "udp" | "sctp" if next == "dport" => {
                r.proto = w.to_string();
                r.port = after.clone();
                i += 3;
                continue;
            }
            "tcp" | "udp" | "sctp" if next == "sport" => {
                r.sport = after.clone();
                i += 3;
                continue;
            }
            "icmp" | "icmpv6" if next == "type" => {
                r.icmp = after.clone();
                i += 3;
                continue;
            }
            "ip" | "ip6" if next == "saddr" || next == "daddr" => {
                if let Some(s) = set_ref(&after) {
                    r.set = s.to_string();
                }
                if next == "saddr" {
                    r.source = if any_addr(&after) { String::new() } else { after.clone() };
                    r.family = if w == "ip6" { "v6".into() } else { "v4".into() };
                } else {
                    r.dest = after.clone();
                }
                i += 3;
                continue;
            }
            "ip" if next == "protocol" => {
                r.proto = after.clone();
                i += 3;
                continue;
            }
            "meta" if next == "l4proto" => {
                r.proto = after.clone();
                i += 3;
                continue;
            }
            "meta" if next == "nfproto" => {
                r.family = if after == "ipv6" { "v6".into() } else { "v4".into() };
                i += 3;
                continue;
            }
            "iif" | "iifname" | "oif" | "oifname" => {
                r.iface = next.clone();
                if w.starts_with('i') {
                    r.iif = next.clone();
                } else {
                    r.oif = next.clone();
                }
                i += 2;
                continue;
            }
            "ct" => {
                keep = false;
                if next == "state" {
                    r.state = after.clone();
                } else {
                    odd = true;
                }
                i += 3;
                continue;
            }
            "comment" => {
                comment = next.clone();
                i += 2;
                continue;
            }
            "counter" => {
                counted = true;
                if next == "packets" {
                    i += 4;
                }
            }
            "packets" | "bytes" => i += 1,
            "log" => {
                logged = true;
                if next == "prefix" {
                    i += 2;
                }
            }
            "limit" if next == "rate" => {
                r.limit = after.trim_start_matches("over ").to_string();
                i += 3;
                continue;
            }
            "accept" => r.action = "allow".into(),
            "drop" => r.action = "deny".into(),
            "reject" => {
                r.action = "reject".into();
                if next == "with" {
                    i += 1;
                    while i + 1 < words.len() && words[i + 1] != "comment" {
                        i += 1;
                    }
                }
            }
            "jump" | "goto" => {
                keep = false;
                r.target = w.to_string();
                r.to = next.clone();
                i += 2;
                continue;
            }
            "return" | "masquerade" | "snat" | "dnat" | "redirect" => {
                keep = false;
                r.target = w.to_string();
                if next == "to" {
                    r.to = after.clone();
                    i += 3;
                    continue;
                }
            }
            _ => odd = true,
        }
        i += 1;
    }
    r.comment = comment;
    verdict_of(&mut r, counted, logged);
    if odd {
        r.raw = line.trim().trim_end_matches(';').to_string();
    }
    let keep = keep && !r.action.is_empty();
    (r, keep)
}

fn named_prio(words: &[&str]) -> i64 {
    let Some(i) = words.iter().position(|w| *w == "priority") else { return 0 };
    let w = words.get(i + 1).map(|w| w.trim_end_matches(';')).unwrap_or("0");
    let base = match w {
        "raw" => -300,
        "mangle" => -150,
        "dstnat" => -100,
        "filter" => 0,
        "security" => 50,
        "srcnat" => 100,
        _ => w.parse().unwrap_or(0),
    };
    let off = words.get(i + 3).and_then(|n| n.trim_end_matches(';').parse::<i64>().ok()).unwrap_or(0);
    match words.get(i + 2) {
        Some(&"+") => base + off,
        Some(&"-") => base - off,
        _ => base,
    }
}

fn parse_nft_conf(text: &str) -> Nft {
    let mut n = Nft { native: true, ..Default::default() };
    let mut chain = String::new();
    let mut dir = String::new();
    let mut kind = String::new();
    let mut hook = String::new();
    let mut depth_chain: Option<usize> = None;
    let mut depth = 0usize;
    let (mut fam, mut table) = (String::from("ip"), String::new());
    let mut sets: BTreeMap<String, usize> = BTreeMap::new();
    let mut in_set: Option<String> = None;
    let mut elems = false;
    let mut seq = 0;
    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        if words.first() == Some(&"table") && line.ends_with('{') {
            let names: Vec<&str> = words[1..words.len() - 1].to_vec();
            (fam, table) = match names.as_slice() {
                [f, t] => (f.to_string(), t.to_string()),
                [t] => ("ip".into(), t.to_string()),
                _ => (fam, table),
            };
        }
        if let Some(name) = in_set.clone() {
            if line == "}" {
                in_set = None;
                depth = depth.saturating_sub(1);
                continue;
            }
            let body = match line.find("elements") {
                Some(p) => {
                    elems = true;
                    &line[p + 8..]
                }
                None if elems => line,
                None => "",
            };
            *sets.entry(name).or_default() += body.split(|c| c == ',' || c == '{' || c == '}' || c == '=').filter(|x| !x.trim().is_empty()).count();
            if body.contains('}') {
                elems = false;
            }
            continue;
        }
        if words.first() == Some(&"set") && line.ends_with('{') && depth_chain.is_none() {
            let name = words.get(1).copied().unwrap_or("").to_string();
            sets.insert(name.clone(), 0);
            in_set = Some(name);
            elems = false;
            depth += 1;
            continue;
        }
        if words.first() == Some(&"chain") && line.ends_with('{') {
            chain = words.get(1).copied().unwrap_or("").to_string();
            dir = dir_of(&chain, None);
            kind.clear();
            hook.clear();
            depth += 1;
            depth_chain = Some(depth);
            n.chains.push(FwChain { at: format!("{fam} {table} {chain}"), family: fam.clone(), table: table.clone(), name: chain.clone(), ..Default::default() });
            continue;
        }
        if line.ends_with('{') {
            depth += 1;
            continue;
        }
        if line == "}" {
            if depth_chain == Some(depth) {
                depth_chain = None;
            }
            depth = depth.saturating_sub(1);
            continue;
        }
        if depth_chain.is_none() {
            continue;
        }
        if words.first() == Some(&"type") {
            kind = words.get(1).copied().unwrap_or("").to_string();
            if let Some(h) = words.iter().position(|w| *w == "hook").and_then(|i| words.get(i + 1)) {
                hook = h.to_string();
                dir = dir_of("", Some(h));
                let pol = words.iter().position(|w| *w == "policy").and_then(|i| words.get(i + 1)).map(|p| p.trim_end_matches(';')).unwrap_or("accept");
                if kind == "filter" {
                    hook_policy(&mut n, h, pol);
                }
                if let Some(c) = n.chains.last_mut() {
                    c.hook = hook.clone();
                    c.prio = named_prio(&words);
                    c.policy = if kind == "filter" { policy(pol) } else { String::new() };
                }
            }
            if let Some(c) = n.chains.last_mut() {
                c.kind = kind.clone();
            }
            continue;
        }
        if words.first() == Some(&"policy") {
            if kind == "filter" && !hook.is_empty() {
                let pol = words.get(1).map(|p| p.trim_end_matches(';')).unwrap_or("accept");
                hook_policy(&mut n, &hook, pol);
                if let Some(c) = n.chains.last_mut() {
                    c.policy = policy(pol);
                }
            }
            continue;
        }
        let (mut r, keep) = nft_rule_line(line, &chain, &dir);
        seq += 1;
        r.at = format!("{fam} {table} {chain}");
        r.n = seq;
        if !r.set.is_empty() {
            r.setn = sets.get(&r.set).copied();
        }
        if keep && !(kind == "nat" || kind == "route") {
            n.rules.push(r);
        } else {
            n.extra.push(r);
        }
    }
    n
}

fn parse_nftables(frame: &RawFrame) -> FirewallReport {
    let mut r = FirewallReport { backend: "nftables".into(), command: "sudo nft list ruleset".into(), ..Default::default() };
    let parsed = match frame.sections.get("nft.json") {
        Some(text) => {
            let (via, text) = body(text);
            r.via = via;
            match parse_nft_json(text) {
                Some(n) => Some(n),
                None => {
                    r.error = "failed".into();
                    None
                }
            }
        }
        None => {
            r.error = fail(frame, "nft.json");
            None
        }
    };
    let parsed = match parsed {
        Some(n) => Some(n),
        None if unit(frame, "nftables") == "active" => frame.sections.get("nft.conf").map(|t| {
            r.via = "file".into();
            r.error.clear();
            parse_nft_conf(t)
        }),
        None => None,
    };
    match parsed {
        Some(n) => {
            r.readable = true;
            r.state = if !n.rules.is_empty() || n.base { "active".into() } else { "inactive".into() };
            r.default_in = n.din;
            r.default_out = n.dout;
            r.rules = n.rules;
            r.extra = n.extra;
            r.chains = n.chains;
        }
        None => {
            r.state = if unit(frame, "nftables") == "active" { "active".into() } else { "unknown".into() };
        }
    }
    r
}

fn nft_native(frame: &RawFrame) -> bool {
    frame.sections.get("nft.json").and_then(|t| parse_nft_json(body(t).1)).map(|n| n.native).unwrap_or(true)
}

fn shell_words(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote = false;
    let mut started = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quote = !quote;
                started = true;
            }
            '\\' if quote => {
                if let Some(n) = chars.next() {
                    cur.push(n);
                }
            }
            c if c.is_whitespace() && !quote => {
                if started {
                    out.push(std::mem::take(&mut cur));
                    started = false;
                }
            }
            c => {
                cur.push(c);
                started = true;
            }
        }
    }
    if started {
        out.push(cur);
    }
    out
}

fn ipt_hook(table: &str, name: &str) -> (String, i64) {
    let hook = match name {
        "INPUT" => "input",
        "FORWARD" => "forward",
        "OUTPUT" => "output",
        "PREROUTING" => "prerouting",
        "POSTROUTING" => "postrouting",
        _ => return (String::new(), 0),
    };
    let prio = match (table, name) {
        ("raw", _) => -300,
        ("mangle", _) => -150,
        ("nat", "POSTROUTING") | ("nat", "INPUT") => 100,
        ("nat", _) => -100,
        ("security", _) => 50,
        _ => 0,
    };
    (hook.into(), prio)
}

fn ipt_chain<'a>(chains: &'a mut Vec<FwChain>, fam: &str, table: &str, name: &str) -> &'a mut FwChain {
    let at = format!("{fam} {table} {name}");
    if let Some(i) = chains.iter().position(|c| c.at == at) {
        return &mut chains[i];
    }
    let (hook, prio) = ipt_hook(table, name);
    let kind = if table == "nat" { "nat" } else { "filter" };
    chains.push(FwChain { at, family: fam.into(), table: table.into(), name: name.into(), hook, kind: kind.into(), prio, ..Default::default() });
    chains.last_mut().unwrap()
}

const IPT_TARGETS: &[&str] = &["RETURN", "LOG", "DNAT", "SNAT", "MASQUERADE", "REDIRECT", "NFLOG", "ULOG"];

fn ipt_lines(text: &str, family: &str, r: &mut FirewallReport, base: &mut bool) {
    let fam = if family == "v6" { "ip6" } else { "ip" };
    let mut table = String::from("filter");
    for line in text.lines() {
        if let Some(t) = line.strip_prefix('*') {
            table = t.trim().to_string();
            continue;
        }
        if let Some(c) = line.strip_prefix(':') {
            let w: Vec<&str> = c.split_whitespace().collect();
            if let Some(name) = w.first() {
                let ch = ipt_chain(&mut r.chains, fam, &table, name);
                if let Some(p) = w.get(1).filter(|p| **p != "-") {
                    if ch.kind == "filter" && !ch.hook.is_empty() {
                        ch.policy = policy(p);
                    }
                }
            }
            continue;
        }
        let w = shell_words(line);
        if w.len() >= 3 && w[0] == "-P" {
            let p = policy(&w[2]);
            if p != "allow" && matches!(w[1].as_str(), "INPUT" | "OUTPUT" | "FORWARD") {
                *base = true;
            }
            match w[1].as_str() {
                "INPUT" if r.default_in.is_empty() || p == "deny" => r.default_in = p.clone(),
                "OUTPUT" if r.default_out.is_empty() || p == "deny" => r.default_out = p.clone(),
                _ => {}
            }
            let ch = ipt_chain(&mut r.chains, fam, &table, &w[1]);
            if ch.kind == "filter" && !ch.hook.is_empty() {
                ch.policy = p;
            }
            continue;
        }
        if w.len() >= 2 && w[0] == "-N" {
            ipt_chain(&mut r.chains, fam, &table, &w[1]);
            continue;
        }
        if w.len() < 2 || w[0] != "-A" {
            continue;
        }
        ipt_chain(&mut r.chains, fam, &table, &w[1]);
        let mut rule = FwRule { dir: dir_of(&w[1], None), chain: w[1].clone(), family: family.into(), ..Default::default() };
        let mut target = String::new();
        let mut goto = false;
        let mut not = false;
        let mut skip = false;
        let mut odd = false;
        let mut i = 2;
        while i < w.len() {
            let opt = w[i].as_str();
            let val = w.get(i + 1).cloned().unwrap_or_default();
            let val = if not { format!("!{val}") } else { val };
            let mut used = true;
            match opt {
                "!" => {
                    not = true;
                    i += 1;
                    continue;
                }
                "-p" | "--protocol" => rule.proto = val,
                "-s" | "--source" => rule.source = if any_addr(&val) { String::new() } else { val },
                "-d" | "--destination" => rule.dest = if any_addr(&val) { String::new() } else { val },
                "-i" | "--in-interface" | "-o" | "--out-interface" => {
                    if opt.starts_with("-i") || opt == "--in-interface" {
                        rule.iif = val.clone();
                    } else {
                        rule.oif = val.clone();
                    }
                    if rule.iface.is_empty() {
                        rule.iface = val;
                    }
                }
                "--dport" | "--dports" | "--destination-port" | "--destination-ports" => rule.port = val.replace(':', "-"),
                "--comment" => rule.comment = val,
                "--ctstate" | "--state" => {
                    skip = true;
                    rule.state = val.to_ascii_lowercase();
                }
                "-j" | "--jump" | "-g" | "--goto" => {
                    goto = opt == "-g" || opt == "--goto";
                    target = val;
                }
                "--sport" | "--sports" | "--source-port" | "--source-ports" => rule.sport = val.replace(':', "-"),
                "--icmp-type" | "--icmpv6-type" => rule.icmp = val,
                "--limit" => rule.limit = val,
                "--match-set" => rule.set = val,
                "--to-destination" | "--to-source" | "--to-ports" | "--to" => rule.to = val,
                "-m" | "--match" | "--reject-with" | "--log-prefix" | "--limit-burst" => {}
                _ => {
                    used = false;
                    if opt.starts_with('-') {
                        odd = true;
                    }
                }
            }
            not = false;
            i += if used { 2 } else { 1 };
        }
        let action = match target.as_str() {
            "ACCEPT" => "allow",
            "DROP" => "deny",
            "REJECT" => "reject",
            _ => "",
        };
        rule.at = format!("{fam} {table} {}", w[1]);
        rule.n = r.rules.len() + r.extra.len() + 1;
        if action.is_empty() {
            let declared = r.chains.iter().any(|c| c.family == fam && c.table == table && c.name == target);
            if target.is_empty() {
                rule.target = "counter".into();
            } else if declared || !IPT_TARGETS.contains(&target.as_str()) && target.chars().any(|c| c.is_ascii_lowercase()) {
                rule.target = if goto { "goto".into() } else { "jump".into() };
                rule.to = target.clone();
            } else {
                rule.target = target.to_ascii_lowercase();
                if !IPT_TARGETS.contains(&target.as_str()) {
                    odd = true;
                }
            }
        }
        if odd {
            rule.raw = w[2..].iter().map(|x| if x.contains(char::is_whitespace) || x.is_empty() { format!("\"{x}\"") } else { x.clone() }).collect::<Vec<_>>().join(" ");
        }
        rule.action = action.into();
        if skip || action.is_empty() {
            r.extra.push(rule);
        } else {
            r.rules.push(rule);
        }
    }
}

fn parse_iptables(frame: &RawFrame) -> FirewallReport {
    let mut r = FirewallReport { backend: "iptables".into(), command: "sudo iptables -S".into(), ..Default::default() };
    let mut base = false;
    let mut any = false;
    for (sec, fam) in [("ipt.v4", "v4"), ("ipt.v6", "v6")] {
        if let Some(text) = frame.sections.get(sec) {
            let (via, text) = body(text);
            if r.via.is_empty() {
                r.via = via;
            }
            any = true;
            ipt_lines(text, fam, &mut r, &mut base);
        }
    }
    if any {
        r.readable = true;
        r.state = if !r.rules.is_empty() || base { "active".into() } else { "inactive".into() };
    } else {
        r.state = "unknown".into();
        r.error = fail(frame, "ipt.v4");
    }
    r
}

fn order_chains(list: Vec<FwChain>, rules: &[FwRule], extra: &[FwRule]) -> Vec<FwChain> {
    let mut kids: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut all: Vec<&FwRule> = rules.iter().chain(extra.iter()).collect();
    all.sort_by_key(|r| r.n);
    for r in all {
        if (r.target == "jump" || r.target == "goto") && !r.at.is_empty() {
            let prefix = r.at.rsplit_once(' ').map(|(p, _)| p).unwrap_or("");
            let to = format!("{prefix} {}", r.to);
            let v = kids.entry(r.at.clone()).or_default();
            if !v.contains(&to) {
                v.push(to);
            }
        }
    }
    let rank = |d: &str| match d {
        "in" => 0,
        "fwd" => 1,
        "out" => 2,
        _ => 3,
    };
    let hook_dir = |c: &FwChain| {
        if c.kind == "nat" {
            return "other".to_string();
        }
        match c.hook.as_str() {
            "input" => "in",
            "forward" => "fwd",
            "output" => "out",
            _ => "other",
        }
        .to_string()
    };
    let mut bases: Vec<(usize, FwChain)> = list.iter().cloned().enumerate().filter(|(_, c)| !c.hook.is_empty()).collect();
    bases.sort_by_key(|(i, c)| (rank(&hook_dir(c)), c.prio, *i));
    let by_at: BTreeMap<String, FwChain> = list.iter().map(|c| (c.at.clone(), c.clone())).collect();
    let mut out: Vec<FwChain> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for (_, b) in bases {
        let dir = hook_dir(&b);
        let mut stack = vec![b.at.clone()];
        while let Some(at) = stack.pop() {
            if !seen.insert(at.clone()) {
                continue;
            }
            let Some(mut c) = by_at.get(&at).cloned() else { continue };
            c.dir = dir.clone();
            out.push(c);
            if let Some(k) = kids.get(&at) {
                for x in k.iter().rev() {
                    if !seen.contains(x) {
                        stack.push(x.clone());
                    }
                }
            }
        }
    }
    for c in list {
        if seen.insert(c.at.clone()) {
            out.push(FwChain { dir: "other".into(), ..c });
        }
    }
    out
}

pub fn parse_firewall(frame: &RawFrame) -> FirewallReport {
    let mut found: Vec<FirewallReport> = Vec::new();
    if have(frame, "ufw") {
        found.push(parse_ufw(frame));
    }
    if have(frame, "firewall-cmd") && (frame.sections.contains_key("firewalld.zones") || unit(frame, "firewalld") == "active" || matches!(unit(frame, "firewalld").as_str(), "inactive" | "failed")) {
        found.push(parse_firewalld(frame));
    }
    let asked = |secs: &[&str]| secs.iter().any(|k| frame.sections.contains_key(*k) || frame.errors.contains_key(*k));
    let nft = (have(frame, "nft") && asked(&["nft.json"])).then(|| parse_nftables(frame));
    let ipt = (have(frame, "iptables") && asked(&["ipt.v4", "ipt.v6"])).then(|| parse_iptables(frame));
    let ipt_first = !nft_native(frame) && ipt.as_ref().map(|r| r.readable && r.state == "active").unwrap_or(false);
    if ipt_first {
        found.extend(ipt);
        found.extend(nft);
    } else {
        found.extend(nft);
        found.extend(ipt);
    }
    let score = |r: &FirewallReport| match (r.state.as_str(), r.readable) {
        ("active", _) => 3,
        ("unknown", _) => 2,
        (_, true) => 1,
        _ => 0,
    };
    let best = found.iter().map(score).max();
    let mut r = match best {
        Some(b) => found.into_iter().find(|r| score(r) == b).unwrap_or_default(),
        None => FirewallReport {
            state: "inactive".into(),
            error: if frame.errors.contains_key("fw.have") { frame.errors["fw.have"].clone() } else { "absent".into() },
            ..Default::default()
        },
    };
    if r.state == "inactive" && r.readable {
        r.error.clear();
    }
    if r.readable {
        r.command.clear();
    }
    finish(&mut r.rules);
    r.open = open_count(&r.rules);
    if !r.chains.is_empty() {
        r.chains = order_chains(std::mem::take(&mut r.chains), &r.rules, &r.extra);
    }
    r
}

fn service_ports(name: &str) -> &'static [(u16, &'static str)] {
    match name.to_ascii_lowercase().as_str() {
        "ssh" | "openssh" => &[(22, "tcp")],
        "http" | "www" | "nginx http" | "apache" => &[(80, "tcp")],
        "https" | "www secure" | "nginx https" | "apache secure" => &[(443, "tcp")],
        "www full" | "nginx full" | "apache full" => &[(80, "tcp"), (443, "tcp")],
        "http3" => &[(443, "udp")],
        "dns" | "bind9" => &[(53, "tcp"), (53, "udp")],
        "smtp" | "postfix" => &[(25, "tcp")],
        "smtps" | "postfix smtps" => &[(465, "tcp")],
        "smtp-submission" | "submission" | "postfix submission" => &[(587, "tcp")],
        "imaps" | "dovecot secure imap" => &[(993, "tcp")],
        "imap" | "dovecot imap" => &[(143, "tcp")],
        "pop3s" | "dovecot pop3s" => &[(995, "tcp")],
        "mysql" => &[(3306, "tcp")],
        "postgresql" => &[(5432, "tcp")],
        "redis" => &[(6379, "tcp")],
        "cockpit" => &[(9090, "tcp")],
        "dhcpv6-client" => &[(546, "udp")],
        "mdns" => &[(5353, "udp")],
        "wireguard" => &[(51820, "udp")],
        "samba" => &[(139, "tcp"), (445, "tcp"), (137, "udp"), (138, "udp")],
        _ => &[],
    }
}

fn port_hits(spec: &str, proto: &str, rproto: &str, port: u16) -> bool {
    let spec = spec.trim_start_matches('!');
    if spec.is_empty() {
        return true;
    }
    for item in spec.split(',').map(str::trim) {
        if let Some((a, b)) = item.split_once('-') {
            if let (Ok(a), Ok(b)) = (a.trim().parse::<u16>(), b.trim().parse::<u16>()) {
                if a <= port && port <= b {
                    return true;
                }
                continue;
            }
        }
        if let Ok(p) = item.parse::<u16>() {
            if p == port {
                return true;
            }
            continue;
        }
        if service_ports(item).iter().any(|(p, pr)| *p == port && (*pr == proto || rproto == "any")) {
            return true;
        }
    }
    false
}

pub fn port_match(rule: &FwRule, proto: &str, port: u16) -> bool {
    if !(rule.dir == "in" || rule.dir.is_empty()) || rule.port.starts_with('!') {
        return false;
    }
    let rp = rule.proto.to_ascii_lowercase();
    let proto_ok = rp.is_empty() || rp == "any" || rp == "all" || rp.split(',').any(|p| p == proto);
    proto_ok && port_hits(&rule.port, proto, &rp, port)
}

pub fn hits(rule: &FwRule, proto: &str, port: u16) -> bool {
    if !(rule.dir == "in" || rule.dir.is_empty()) || !rule.iface.is_empty() || rule.port.starts_with('!') {
        return false;
    }
    let rp = rule.proto.to_ascii_lowercase();
    let proto_ok = rp.is_empty() || rp == "any" || rp == "all" || rp.split(',').any(|p| p == proto);
    proto_ok && port_hits(&rule.port, proto, &rp, port)
}

pub fn reach_of(report: &FirewallReport, proto: &str, port: u16) -> String {
    if !report.readable {
        return if report.state == "inactive" { "open".into() } else { "unknown".into() };
    }
    if report.state != "active" {
        return "open".into();
    }
    let mut limited = false;
    for r in report.rules.iter().filter(|r| hits(r, proto, port)) {
        let everyone = r.source.is_empty();
        match r.action.as_str() {
            "allow" | "limit" if everyone => return if limited { "limited".into() } else { "open".into() },
            "allow" | "limit" => limited = true,
            "deny" | "reject" if everyone => return if limited { "limited".into() } else { "closed".into() },
            _ => {}
        }
    }
    let out = match report.default_in.as_str() {
        "deny" | "reject" if limited => "limited",
        "deny" | "reject" => "closed",
        "allow" => "open",
        _ if limited => "limited",
        _ => "unknown",
    };
    out.into()
}

pub fn exposure(report: &FirewallReport, ports: &[Listener]) -> Vec<Exposed> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for p in ports.iter().filter(|p| p.scope == "all") {
        if !seen.insert((p.proto.clone(), p.port)) {
            continue;
        }
        out.push(Exposed { proto: p.proto.clone(), port: p.port, addr: p.addr.clone(), process: p.process.clone(), pid: p.pid, reach: reach_of(report, &p.proto, p.port) });
    }
    out
}
