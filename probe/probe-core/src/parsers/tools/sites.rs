use crate::frame::RawFrame;
use crate::calendar::days_from_civil;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Cert {
    pub name: String,
    pub port: u16,
    pub subject: String,
    pub issuer: String,
    pub not_after: String,
    pub expires: Option<i64>,
    pub days: Option<i64>,
    pub level: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Site {
    pub server: String,
    pub names: Vec<String>,
    pub listen: Vec<String>,
    pub ports: Vec<u16>,
    pub tls: bool,
    pub upstreams: Vec<String>,
    pub root: String,
    pub redirect: String,
    pub file: String,
    pub cert: Option<Cert>,
    pub level: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct SitesReport {
    pub servers: Vec<String>,
    pub sites: Vec<Site>,
    pub error: String,
    pub errors: BTreeMap<String, String>,
    pub unreadable: Vec<String>,
    pub soonest: Option<Cert>,
}

pub const WARN_DAYS: i64 = 14;

struct File {
    path: String,
    text: String,
}

fn split_files(text: &str, unreadable: &mut Vec<String>) -> Vec<File> {
    let mut out: Vec<File> = Vec::new();
    for line in text.lines() {
        if let Some(p) = line.strip_prefix("#@file ") {
            out.push(File { path: p.trim().to_string(), text: String::new() });
        } else if let Some(p) = line.strip_prefix("#@unreadable ") {
            unreadable.push(p.trim().to_string());
        } else if let Some(f) = out.last_mut() {
            let line = line.strip_prefix(" @@").map(|r| format!("@@{r}")).unwrap_or_else(|| line.to_string());
            f.text.push_str(&line);
            f.text.push('\n');
        }
    }
    out
}

fn push_unique<T: PartialEq>(v: &mut Vec<T>, x: T) {
    if !v.contains(&x) {
        v.push(x);
    }
}

pub fn glob_match(pat: &[u8], s: &[u8]) -> bool {
    let (mut p, mut i) = (0, 0);
    let mut back: Option<(usize, usize)> = None;
    while i < s.len() {
        match pat.get(p) {
            Some(b'*') => {
                back = Some((p, i));
                p += 1;
            }
            Some(c) if *c == b'?' || *c == s[i] => {
                p += 1;
                i += 1;
            }
            _ => match back {
                Some((bp, bi)) => {
                    p = bp + 1;
                    i = bi + 1;
                    back = Some((bp, bi + 1));
                }
                None => return false,
            },
        }
    }
    pat[p..].iter().all(|c| *c == b'*')
}

fn resolve<'a>(files: &'a [File], base: &str, pat: &str) -> Vec<&'a File> {
    let full = if pat.starts_with('/') { pat.to_string() } else { format!("{}/{}", base.trim_end_matches('/'), pat) };
    files.iter().filter(|f| glob_match(full.as_bytes(), f.path.as_bytes())).collect()
}

#[derive(Debug, Clone, Default)]
struct Node {
    name: String,
    args: Vec<String>,
    kids: Option<Vec<Node>>,
}

impl Node {
    fn arg(&self, i: usize) -> &str {
        self.args.get(i).map(String::as_str).unwrap_or("")
    }
}

#[derive(Debug, PartialEq)]
enum Tok {
    Word(String),
    Semi,
    Open,
    Close,
}

fn nginx_tokens(src: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut chars = src.chars().peekable();
    let mut word = String::new();
    let mut in_var = false;
    let flush = |word: &mut String, out: &mut Vec<Tok>| {
        if !word.is_empty() {
            out.push(Tok::Word(std::mem::take(word)));
        }
    };
    while let Some(c) = chars.next() {
        if in_var {
            word.push(c);
            if c == '}' {
                in_var = false;
            }
            continue;
        }
        match c {
            '#' if word.is_empty() => {
                for n in chars.by_ref() {
                    if n == '\n' {
                        break;
                    }
                }
            }
            '"' | '\'' if word.is_empty() => {
                let mut quoted = String::new();
                while let Some(n) = chars.next() {
                    if n == '\\' {
                        if let Some(e) = chars.next() {
                            quoted.push(e);
                        }
                    } else if n == c {
                        break;
                    } else {
                        quoted.push(n);
                    }
                }
                out.push(Tok::Word(quoted));
            }
            '{' if word.ends_with('$') => {
                word.push(c);
                in_var = true;
            }
            '{' | '}' | ';' => {
                flush(&mut word, &mut out);
                out.push(match c {
                    '{' => Tok::Open,
                    '}' => Tok::Close,
                    _ => Tok::Semi,
                });
            }
            '\\' => {
                word.push(c);
                if let Some(n) = chars.next() {
                    word.push(n);
                }
            }
            c if c.is_whitespace() => flush(&mut word, &mut out),
            c => word.push(c),
        }
    }
    flush(&mut word, &mut out);
    out
}

fn nginx_nodes(toks: &[Tok], pos: &mut usize, depth: usize) -> Vec<Node> {
    let mut out = Vec::new();
    let mut words: Vec<String> = Vec::new();
    while *pos < toks.len() {
        let t = &toks[*pos];
        *pos += 1;
        match t {
            Tok::Word(w) => words.push(w.clone()),
            Tok::Semi => {
                if !words.is_empty() {
                    let name = words.remove(0);
                    out.push(Node { name, args: std::mem::take(&mut words), kids: None });
                }
            }
            Tok::Open => {
                let kids = if depth < 64 { nginx_nodes(toks, pos, depth + 1) } else { Vec::new() };
                let name = if words.is_empty() { String::new() } else { words.remove(0) };
                out.push(Node { name, args: std::mem::take(&mut words), kids: Some(kids) });
            }
            Tok::Close => return out,
        }
    }
    out
}

fn parse_nginx_text(src: &str) -> Vec<Node> {
    let toks = nginx_tokens(src);
    let mut pos = 0;
    let mut all = Vec::new();
    while pos < toks.len() {
        all.extend(nginx_nodes(&toks, &mut pos, 0));
    }
    all
}

fn expand_includes(nodes: &[Node], files: &[File], parsed: &BTreeMap<String, Vec<Node>>, base: &str, depth: usize) -> Vec<Node> {
    let mut out = Vec::new();
    for n in nodes {
        if n.name == "include" && n.kids.is_none() && depth < 8 {
            for f in resolve(files, base, n.arg(0)) {
                if let Some(inner) = parsed.get(&f.path) {
                    out.extend(expand_includes(inner, files, parsed, base, depth + 1));
                }
            }
        } else if let Some(kids) = &n.kids {
            out.push(Node { name: n.name.clone(), args: n.args.clone(), kids: Some(expand_includes(kids, files, parsed, base, depth + 1)) });
        } else {
            out.push(n.clone());
        }
    }
    out
}

fn nginx_listen(args: &[String]) -> (String, Option<u16>, bool) {
    let a = args.first().map(String::as_str).unwrap_or("80");
    let tls = args.iter().skip(1).any(|f| f == "ssl" || f == "quic");
    if a.starts_with("unix:") {
        return (a.to_string(), None, tls);
    }
    if a.bytes().all(|b| b.is_ascii_digit()) {
        return (format!("*:{a}"), a.parse().ok(), tls);
    }
    if let Some(rest) = a.strip_prefix('[') {
        let (host, tail) = rest.split_once(']').unwrap_or((rest, ""));
        let port = tail.strip_prefix(':').and_then(|p| p.parse().ok()).unwrap_or(80);
        return (format!("[{host}]:{port}"), Some(port), tls);
    }
    match a.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => (format!("{host}:{port}"), port.parse().ok(), tls),
        _ => (format!("{a}:80"), Some(80), tls),
    }
}

fn nginx_targets(nodes: &[Node], upstreams: &BTreeMap<String, Vec<String>>, site: &mut Site, top: bool) {
    for n in nodes {
        match n.name.as_str() {
            "proxy_pass" | "fastcgi_pass" | "uwsgi_pass" | "scgi_pass" | "grpc_pass" | "memcached_pass" => {
                let target = n.arg(0);
                let (scheme, rest) = match target.split_once("://") {
                    Some((s, r)) => (Some(s), r),
                    None => (None, target),
                };
                let host_end = rest.find('/').unwrap_or(rest.len());
                let (host, path) = rest.split_at(host_end);
                match upstreams.get(host) {
                    Some(servers) if !servers.is_empty() => {
                        for s in servers {
                            push_unique(&mut site.upstreams, match scheme {
                                Some(sc) => format!("{sc}://{s}{path}"),
                                None => format!("{s}{path}"),
                            });
                        }
                    }
                    _ => {
                        if !target.is_empty() {
                            push_unique(&mut site.upstreams, target.to_string());
                        }
                    }
                }
            }
            "root" | "alias" if site.root.is_empty() && !top => site.root = n.arg(0).to_string(),
            _ => {}
        }
        if let Some(kids) = &n.kids {
            nginx_targets(kids, upstreams, site, false);
        }
    }
}

fn find_servers<'a>(nodes: &'a [Node], out: &mut Vec<&'a Node>) {
    for n in nodes {
        match (n.name.as_str(), &n.kids) {
            ("server", Some(_)) => out.push(n),
            ("mail" | "upstream" | "events" | "map" | "types" | "geo" | "location", _) => {}
            (_, Some(kids)) => find_servers(kids, out),
            _ => {}
        }
    }
}

fn parse_nginx(files: &[File]) -> Vec<Site> {
    let base = files
        .iter()
        .find(|f| f.path.ends_with("/nginx.conf"))
        .and_then(|f| f.path.rsplit_once('/').map(|(d, _)| d.to_string()))
        .unwrap_or_else(|| "/etc/nginx".to_string());
    let parsed: BTreeMap<String, Vec<Node>> = files.iter().map(|f| (f.path.clone(), parse_nginx_text(&f.text))).collect();
    let mut upstreams: BTreeMap<String, Vec<String>> = BTreeMap::new();
    fn collect(nodes: &[Node], up: &mut BTreeMap<String, Vec<String>>) {
        for n in nodes {
            if n.name == "upstream" {
                if let Some(kids) = &n.kids {
                    let servers = kids.iter().filter(|k| k.name == "server").map(|k| k.arg(0).to_string()).collect();
                    up.insert(n.arg(0).to_string(), servers);
                }
            } else if let Some(kids) = &n.kids {
                collect(kids, up);
            }
        }
    }
    for nodes in parsed.values() {
        collect(nodes, &mut upstreams);
    }
    let mut out = Vec::new();
    for f in files {
        let Some(nodes) = parsed.get(&f.path) else { continue };
        let mut servers = Vec::new();
        find_servers(nodes, &mut servers);
        for s in servers {
            let body = expand_includes(s.kids.as_deref().unwrap_or(&[]), files, &parsed, &base, 0);
            let mut site = Site { server: "nginx".to_string(), file: f.path.clone(), ..Default::default() };
            for d in &body {
                match d.name.as_str() {
                    "listen" => {
                        let (addr, port, tls) = nginx_listen(&d.args);
                        push_unique(&mut site.listen, addr);
                        if let Some(p) = port {
                            push_unique(&mut site.ports, p);
                        }
                        site.tls |= tls;
                    }
                    "server_name" => {
                        for n in &d.args {
                            if !n.is_empty() && n != "_" {
                                push_unique(&mut site.names, n.to_lowercase());
                            }
                        }
                    }
                    "ssl" if d.arg(0) == "on" => site.tls = true,
                    "root" => site.root = d.arg(0).to_string(),
                    "return" => {
                        let url = d.args.iter().find(|a| a.contains("://") || a.starts_with('/'));
                        if let Some(u) = url {
                            site.redirect = u.clone();
                        }
                    }
                    _ => {}
                }
            }
            if site.listen.is_empty() {
                site.listen.push("*:80".to_string());
                site.ports.push(80);
            }
            nginx_targets(&body, &upstreams, &mut site, true);
            out.push(site);
        }
    }
    out
}

fn caddy_lines(src: &str) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let mut cur: Vec<String> = Vec::new();
    let mut pending = false;
    for raw in src.lines() {
        let mut words = Vec::new();
        let mut chars = raw.chars().peekable();
        let mut word = String::new();
        let mut quoted = false;
        while let Some(c) = chars.next() {
            match c {
                '#' if word.is_empty() && !quoted => break,
                '"' if word.is_empty() || quoted => {
                    if quoted {
                        words.push(std::mem::take(&mut word));
                        quoted = false;
                    } else {
                        quoted = true;
                    }
                }
                '`' if word.is_empty() => {
                    for n in chars.by_ref() {
                        if n == '`' {
                            break;
                        }
                        word.push(n);
                    }
                    words.push(std::mem::take(&mut word));
                }
                '\\' if quoted => {
                    if let Some(n) = chars.next() {
                        word.push(n);
                    }
                }
                c if c.is_whitespace() && !quoted => {
                    if !word.is_empty() {
                        words.push(std::mem::take(&mut word));
                    }
                }
                c => word.push(c),
            }
        }
        if !word.is_empty() {
            words.push(word);
        }
        let cont = words.last().map(|w| w == "\\").unwrap_or(false);
        if cont {
            words.pop();
        }
        if pending {
            cur.extend(words);
        } else {
            cur = words;
        }
        pending = cont;
        if !pending && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn caddy_nodes(lines: &[Vec<String>], pos: &mut usize, depth: usize) -> Vec<Node> {
    let mut out = Vec::new();
    while *pos < lines.len() {
        let mut words = lines[*pos].clone();
        *pos += 1;
        if words.len() == 1 && words[0] == "}" {
            return out;
        }
        let close_too = words.last().map(|w| w == "}").unwrap_or(false) && words.iter().any(|w| w == "{");
        if close_too {
            words.pop();
        }
        if words.last().map(|w| w == "{").unwrap_or(false) {
            words.pop();
            let kids = if close_too {
                Vec::new()
            } else if depth < 64 {
                caddy_nodes(lines, pos, depth + 1)
            } else {
                Vec::new()
            };
            let name = if words.is_empty() { String::new() } else { words.remove(0) };
            out.push(Node { name, args: words, kids: Some(kids) });
        } else if !words.is_empty() {
            let name = words.remove(0);
            out.push(Node { name, args: words, kids: None });
        }
    }
    out
}

fn is_matcher(a: &str) -> bool {
    a.starts_with('/') || a.starts_with('*') || a.starts_with('@')
}

fn caddy_body(nodes: &[Node], snippets: &BTreeMap<String, Vec<Node>>, files: &[File], parsed: &BTreeMap<String, Vec<Node>>, dir: &str, site: &mut Site, binds: &mut Vec<String>, depth: usize) {
    for n in nodes {
        match n.name.as_str() {
            "import" if depth < 8 => {
                if let Some(inner) = snippets.get(n.arg(0)) {
                    caddy_body(inner, snippets, files, parsed, dir, site, binds, depth + 1);
                } else {
                    for f in resolve(files, dir, n.arg(0)) {
                        if let Some(inner) = parsed.get(&f.path) {
                            caddy_body(inner, snippets, files, parsed, dir, site, binds, depth + 1);
                        }
                    }
                }
            }
            "reverse_proxy" | "php_fastcgi" => {
                for a in n.args.iter().skip_while(|a| is_matcher(a)) {
                    push_unique(&mut site.upstreams, a.clone());
                }
                for k in n.kids.as_deref().unwrap_or(&[]) {
                    if k.name == "to" {
                        for a in &k.args {
                            push_unique(&mut site.upstreams, a.clone());
                        }
                    }
                }
                continue;
            }
            "root" => {
                if let Some(p) = n.args.last() {
                    if site.root.is_empty() {
                        site.root = p.clone();
                    }
                }
            }
            "redir" => {
                if let Some(t) = n.args.iter().find(|a| !is_matcher(a) || n.args.len() == 1) {
                    if site.redirect.is_empty() {
                        site.redirect = t.clone();
                    }
                }
            }
            "tls" => site.tls = true,
            "bind" => binds.extend(n.args.iter().cloned()),
            _ => {}
        }
        if let Some(kids) = &n.kids {
            caddy_body(kids, snippets, files, parsed, dir, site, binds, depth + 1);
        }
    }
}

fn caddy_address(a: &str) -> (String, u16, bool) {
    let (scheme, rest) = match a.split_once("://") {
        Some((s, r)) => (s.to_ascii_lowercase(), r),
        None => (String::new(), a),
    };
    let rest = rest.split('/').next().unwrap_or("");
    let (host, port) = if let Some(r) = rest.strip_prefix('[') {
        let (h, tail) = r.split_once(']').unwrap_or((r, ""));
        (format!("[{h}]"), tail.strip_prefix(':').and_then(|p| p.parse::<u16>().ok()))
    } else {
        match rest.rsplit_once(':') {
            Some((h, p)) if p.bytes().all(|b| b.is_ascii_digit()) && !p.is_empty() => (h.to_string(), p.parse().ok()),
            _ => (rest.to_string(), None),
        }
    };
    let port = port.unwrap_or(match scheme.as_str() {
        "http" => 80,
        "https" => 443,
        _ if host.is_empty() => 80,
        _ => 443,
    });
    let tls = scheme == "https" || (scheme.is_empty() && !host.is_empty() && port != 80);
    (host.to_lowercase(), port, tls)
}

fn parse_caddy(files: &[File]) -> Vec<Site> {
    let parsed: BTreeMap<String, Vec<Node>> = files
        .iter()
        .map(|f| {
            let lines = caddy_lines(&f.text);
            let mut pos = 0;
            let mut all = Vec::new();
            while pos < lines.len() {
                all.extend(caddy_nodes(&lines, &mut pos, 0));
            }
            (f.path.clone(), all)
        })
        .collect();
    let mut snippets: BTreeMap<String, Vec<Node>> = BTreeMap::new();
    for nodes in parsed.values() {
        for n in nodes {
            if n.name.starts_with('(') && n.name.ends_with(')') && n.args.is_empty() {
                snippets.insert(n.name.trim_matches(|c| c == '(' || c == ')').to_string(), n.kids.clone().unwrap_or_default());
            }
        }
    }
    let mut out = Vec::new();
    for f in files {
        let Some(nodes) = parsed.get(&f.path) else { continue };
        let dir = f.path.rsplit_once('/').map(|(d, _)| d).unwrap_or("/");
        let mut blocks: Vec<(Vec<String>, Vec<Node>)> = Vec::new();
        let has_blocks = nodes.iter().any(|n| n.kids.is_some() && !n.name.is_empty() && !n.name.starts_with('('));
        if has_blocks {
            for n in nodes {
                if n.kids.is_some() && !n.name.is_empty() && !n.name.starts_with('(') {
                    let mut addrs = vec![n.name.clone()];
                    addrs.extend(n.args.iter().cloned());
                    blocks.push((addrs, n.kids.clone().unwrap_or_default()));
                }
            }
        } else if let Some(first) = nodes.iter().find(|n| n.kids.is_none()) {
            if first.name != "import" && (first.name.contains('.') || first.name.contains(':') || first.name == "localhost") {
                let mut addrs = vec![first.name.clone()];
                addrs.extend(first.args.iter().cloned());
                let rest = nodes.iter().skip_while(|n| !std::ptr::eq(*n, first)).skip(1).cloned().collect();
                blocks.push((addrs, rest));
            }
        }
        for (addrs, body) in blocks {
            let mut site = Site { server: "caddy".to_string(), file: f.path.clone(), ..Default::default() };
            let mut binds = Vec::new();
            caddy_body(&body, &snippets, files, &parsed, dir, &mut site, &mut binds, 0);
            let explicit = site.tls;
            let mut ports = Vec::new();
            for a in addrs.iter().flat_map(|a| a.split(',')).map(str::trim).filter(|a| !a.is_empty()) {
                let (host, port, tls) = caddy_address(a);
                site.tls |= tls;
                if !host.is_empty() {
                    push_unique(&mut site.names, host);
                }
                push_unique(&mut ports, port);
            }
            if explicit && ports.iter().all(|p| *p == 80) && addrs.iter().all(|a| !a.starts_with("http://")) {
                ports = vec![443];
            }
            for p in &ports {
                push_unique(&mut site.ports, *p);
                if binds.is_empty() {
                    push_unique(&mut site.listen, format!("*:{p}"));
                }
                for b in &binds {
                    let b = if b.contains(':') && !b.starts_with('[') { format!("[{b}]") } else { b.clone() };
                    push_unique(&mut site.listen, format!("{b}:{p}"));
                }
            }
            out.push(site);
        }
    }
    out
}

fn apache_words(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    for c in line.chars() {
        match c {
            '"' => {
                if quoted {
                    out.push(std::mem::take(&mut word));
                }
                quoted = !quoted;
            }
            c if c.is_whitespace() && !quoted => {
                if !word.is_empty() {
                    out.push(std::mem::take(&mut word));
                }
            }
            c => word.push(c),
        }
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

fn parse_apache(files: &[File]) -> Vec<Site> {
    let mut out = Vec::new();
    for f in files {
        let mut joined: Vec<String> = Vec::new();
        let mut cur = String::new();
        for raw in f.text.lines() {
            let t = raw.trim();
            if cur.is_empty() && t.starts_with('#') {
                continue;
            }
            if let Some(head) = t.strip_suffix('\\') {
                cur.push_str(head);
                cur.push(' ');
                continue;
            }
            cur.push_str(t);
            joined.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            joined.push(cur);
        }
        let mut site: Option<Site> = None;
        for line in joined {
            let w = apache_words(&line);
            let Some(first) = w.first() else { continue };
            let key = first.to_ascii_lowercase();
            if key.starts_with("<virtualhost") {
                let mut s = Site { server: "apache".to_string(), file: f.path.clone(), ..Default::default() };
                let mut addrs: Vec<String> = w[1..].iter().map(|a| a.trim_end_matches('>').to_string()).filter(|a| !a.is_empty()).collect();
                if let Some(rest) = first.get("<virtualhost".len()..).filter(|r| !r.is_empty()) {
                    addrs.insert(0, rest.trim_end_matches('>').to_string());
                }
                for a in addrs {
                    let port = match a.rsplit_once(':') {
                        Some((h, p)) if p.bytes().all(|b| b.is_ascii_digit()) && !p.is_empty() && !h.ends_with(':') => p.parse().unwrap_or(80),
                        _ => 80,
                    };
                    push_unique(&mut s.listen, if a.ends_with(&format!(":{port}")) { a.clone() } else { format!("{a}:{port}") });
                    push_unique(&mut s.ports, port);
                }
                if s.listen.is_empty() {
                    s.listen.push("*:80".to_string());
                    s.ports.push(80);
                }
                site = Some(s);
                continue;
            }
            if key.starts_with("</virtualhost") {
                if let Some(s) = site.take() {
                    out.push(s);
                }
                continue;
            }
            let Some(s) = site.as_mut() else { continue };
            let args = &w[1..];
            match key.as_str() {
                "servername" => {
                    if let Some(a) = args.first() {
                        let a = a.split_once("://").map(|(_, r)| r).unwrap_or(a);
                        let a = match a.rsplit_once(':') {
                            Some((h, p)) if p.bytes().all(|b| b.is_ascii_digit()) => h,
                            _ => a,
                        };
                        if !a.is_empty() {
                            s.names.insert(0, a.to_lowercase());
                            let mut seen = Vec::new();
                            s.names.retain(|n| if seen.contains(n) { false } else { seen.push(n.clone()); true });
                        }
                    }
                }
                "serveralias" => {
                    for a in args {
                        push_unique(&mut s.names, a.to_lowercase());
                    }
                }
                "documentroot" => s.root = args.first().cloned().unwrap_or_default(),
                "sslengine" => s.tls |= args.first().map(|a| a.eq_ignore_ascii_case("on")).unwrap_or(false),
                "proxypass" => {
                    let target = if args.first().map(|a| a.starts_with('/')).unwrap_or(false) { args.get(1) } else { args.first() };
                    if let Some(t) = target.filter(|t| *t != "!") {
                        push_unique(&mut s.upstreams, t.clone());
                    }
                }
                "redirect" | "redirectmatch" | "redirectpermanent" => {
                    if let Some(u) = args.iter().rev().find(|a| a.contains("://")) {
                        if s.redirect.is_empty() {
                            s.redirect = u.clone();
                        }
                    }
                }
                _ => {}
            }
        }
    }
    out
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

pub fn openssl_time(s: &str) -> Option<i64> {
    let f: Vec<&str> = s.split_whitespace().collect();
    if f.len() < 4 {
        return None;
    }
    let m = MONTHS.iter().position(|x| *x == f[0])? as i64 + 1;
    let d: i64 = f[1].parse().ok()?;
    let mut hms = f[2].split(':').map(|x| x.split('.').next().unwrap_or("").parse::<i64>());
    let (h, mi, sec) = (hms.next()?.ok()?, hms.next()?.ok()?, hms.next()?.ok()?);
    let y: i64 = f[3].parse().ok()?;
    Some(days_from_civil(y, m, d) * 86400 + h * 3600 + mi * 60 + sec)
}

fn parse_certs(text: &str, now: f64) -> Vec<Cert> {
    let mut out: Vec<Cert> = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("#@cert ") {
            let mut p = rest.split_whitespace();
            out.push(Cert { name: p.next().unwrap_or("").to_lowercase(), port: p.next().and_then(|x| x.parse().ok()).unwrap_or(0), ..Default::default() });
            continue;
        }
        let Some(c) = out.last_mut() else { continue };
        let line = line.trim();
        if let Some(v) = line.strip_prefix("notAfter=") {
            c.not_after = v.trim().to_string();
            c.expires = openssl_time(v);
            if now > 0.0 {
                c.days = c.expires.map(|e| (e - now as i64).div_euclid(86400));
            }
            c.level = level_of(c.days).to_string();
        } else if let Some(v) = line.strip_prefix("subject=") {
            c.subject = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("issuer=") {
            c.issuer = v.trim().to_string();
        }
    }
    out.retain(|c| c.expires.is_some());
    out
}

pub fn level_of(days: Option<i64>) -> &'static str {
    match days {
        Some(d) if d < 0 => "down",
        Some(d) if d <= WARN_DAYS => "warn",
        _ => "ok",
    }
}

pub fn parse_sites(frame: &RawFrame) -> SitesReport {
    let mut report = SitesReport::default();
    for (key, server) in [("sites.nginx", "nginx"), ("sites.caddy", "caddy"), ("sites.apache", "apache")] {
        let text = frame.sections.get(key);
        let err = frame.errors.get(key);
        if text.is_none() && err.is_none() {
            continue;
        }
        report.servers.push(server.to_string());
        if let Some(e) = err {
            report.errors.insert(server.to_string(), e.clone());
        }
        let Some(text) = text else { continue };
        let files = split_files(text, &mut report.unreadable);
        report.sites.extend(match server {
            "nginx" => parse_nginx(&files),
            "caddy" => parse_caddy(&files),
            _ => parse_apache(&files),
        });
    }
    let certs = parse_certs(frame.sections.get("sites.certs").map(String::as_str).unwrap_or(""), frame.ts);
    for site in &mut report.sites {
        if site.tls {
            site.cert = site.names.iter().find_map(|n| certs.iter().find(|c| &c.name == n && site.ports.contains(&c.port))).cloned();
        }
        site.level = level_of(site.cert.as_ref().and_then(|c| c.days)).to_string();
    }
    report.soonest = report.sites.iter().filter_map(|s| s.cert.as_ref()).filter(|c| c.days.is_some()).min_by_key(|c| c.days).cloned();
    if let Some(e) = frame.errors.get("sites") {
        report.error = e.clone();
    } else if report.servers.is_empty() {
        report.error = "absent".to_string();
    } else if report.sites.is_empty() && !report.errors.is_empty() && report.errors.len() == report.servers.len() {
        report.error = report.errors.values().next().cloned().unwrap_or_default();
    }
    report
}
