use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};

pub const CONFIG_MAX_PATHS: usize = 60;
pub const CONFIG_MAX_BYTES: u64 = 262_144;
pub const CONFIG_LIST_MAX: usize = 20_000;
pub const CONFIG_MAX_PATH: usize = 1024;
pub const CRONTAB: &str = "crontab";

pub const SYSTEM_ROOTS: &[&str] = &["/etc", "/usr/local/etc"];
pub const KNOWN_FILES: &[&str] = &["/etc/fstab", "/etc/hosts", "/etc/hostname", "/etc/ssh/sshd_config", "/etc/nginx/nginx.conf", "/etc/caddy/Caddyfile"];
pub const KNOWN_DIRS: &[&str] = &["/etc/ssh/sshd_config.d", "/etc/nginx/sites-enabled", "/etc/apache2/sites-enabled", "/etc/systemd/system"];
const UNITS: &str = "/etc/systemd/system";

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct ListedFile {
    pub path: String,
    pub kind: String,
    pub size: u64,
    pub mode: String,
    pub uid: u32,
    pub gid: u32,
    pub owner: String,
    pub group: String,
    pub mtime: u64,
    pub state: String,
    pub user: bool,
    pub known: bool,
    pub src: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct ConfigTree {
    pub files: Vec<ListedFile>,
    pub locked: Vec<String>,
    pub more: bool,
    pub bound: usize,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct ConfigFile {
    pub path: String,
    pub state: String,
    pub size: u64,
    pub mtime: u64,
    pub mode: String,
    pub hash: String,
    pub text: String,
}

pub fn normalize_path(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if !raw.starts_with('/') || raw.len() > CONFIG_MAX_PATH || raw.chars().any(char::is_control) {
        return None;
    }
    let parts: Vec<&str> = raw.split('/').filter(|p| !p.is_empty() && *p != ".").collect();
    if parts.is_empty() || parts.iter().any(|p| *p == "..") {
        return None;
    }
    Some(format!("/{}", parts.join("/")))
}

pub fn normalize_paths(input: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    input.lines().filter_map(normalize_path).filter(|p| seen.insert(p.clone())).take(CONFIG_MAX_PATHS).collect()
}

fn under(path: &str, root: &str) -> bool {
    path == root || (path.len() > root.len() && path.starts_with(root) && path.as_bytes()[root.len()] == b'/')
}

pub fn list_args(user: &[String]) -> Vec<String> {
    let mut roots: Vec<String> = Vec::new();
    for p in SYSTEM_ROOTS.iter().copied().chain(user.iter().map(String::as_str)) {
        if normalize_path(p).as_deref() != Some(p) || roots.iter().any(|r| under(p, r)) {
            continue;
        }
        roots.retain(|r| !under(r, p));
        roots.push(p.to_string());
    }
    std::iter::once(CONFIG_LIST_MAX.to_string()).chain(roots).collect()
}

const S_IFMT: u32 = 0o170000;
const S_IFREG: u32 = 0o100000;
const S_IFDIR: u32 = 0o040000;

struct Me {
    uid: u32,
    groups: Vec<u32>,
}

fn can(me: &Option<Me>, perm: u32, uid: u32, gid: u32, need: u32) -> bool {
    let Some(me) = me else { return true };
    if me.uid == 0 {
        return true;
    }
    let bits = if uid == me.uid {
        perm >> 6
    } else if me.groups.contains(&gid) {
        perm >> 3
    } else {
        perm
    };
    bits & need == need
}

fn known(path: &str, kind: &str) -> bool {
    if KNOWN_FILES.contains(&path) {
        return true;
    }
    let Some(i) = path.rfind('/') else { return false };
    let dir = &path[..i];
    KNOWN_DIRS.contains(&dir) && (dir != UNITS || (kind == "f" && path.ends_with(".service")))
}

struct Line<'a> {
    tag: &'a str,
    raw: u32,
    size: u64,
    uid: u32,
    gid: u32,
    mtime: u64,
    owner: &'a str,
    group: &'a str,
    path: String,
}

fn parse_line<'a>(line: &'a str) -> Option<Line<'a>> {
    let (meta, path) = line.split_once('\t')?;
    let path = normalize_path(path).filter(|p| p == path)?;
    let f: Vec<&str> = meta.split(' ').collect();
    if f.len() != 8 {
        return None;
    }
    let num = |i: usize| f[i].parse::<u64>().ok();
    let id = |i: usize| f[i].parse::<u32>().ok();
    let raw = u32::from_str_radix(f[1].trim_start_matches("0x"), 16).ok()?;
    let name = |v: &'a str| -> &'a str { if v.bytes().all(|b| b.is_ascii_graphic()) { v } else { "" } };
    Some(Line { tag: f[0], raw, size: num(2)?, uid: id(3)?, gid: id(4)?, mtime: num(5).unwrap_or(0), owner: name(f[6]), group: name(f[7]), path })
}

pub fn parse_list(out: &str, user: &[String]) -> ConfigTree {
    let mut me: Option<Me> = None;
    let mut files: Vec<ListedFile> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut dirs: HashSet<String> = HashSet::new();
    let mut locked: Vec<String> = Vec::new();
    let mut walked = 0usize;
    let mut more = false;
    let mut crontab = false;
    for line in out.lines() {
        if let Some(rest) = line.strip_prefix("@@me ") {
            let (u, g) = rest.split_once(' ').unwrap_or((rest, ""));
            if let Ok(uid) = u.parse() {
                me = Some(Me { uid, groups: g.split(',').filter_map(|x| x.parse().ok()).collect() });
            }
            continue;
        }
        if line == "t\tcrontab" {
            crontab = true;
            continue;
        }
        let tag = line.split(' ').next().unwrap_or("");
        if matches!(tag, "f" | "l" | "d") {
            walked += 1;
            if walked > CONFIG_LIST_MAX {
                more = true;
                continue;
            }
        }
        let Some(l) = parse_line(line) else { continue };
        let perm = l.raw & 0o7777;
        let ty = l.raw & S_IFMT;
        match l.tag {
            "d" if ty == S_IFDIR => {
                if !can(&me, perm, l.uid, l.gid, 5) {
                    locked.push(l.path.clone());
                }
                dirs.insert(l.path);
                continue;
            }
            "f" | "l" | "c" if ty == S_IFREG => {}
            _ => continue,
        }
        if l.tag == "l" && perm & 0o111 != 0 {
            continue;
        }
        let state = if !can(&me, perm, l.uid, l.gid, 4) {
            "unreadable"
        } else if l.size > CONFIG_MAX_BYTES {
            "too_big"
        } else {
            "ok"
        };
        let kind = if l.tag == "l" { "l" } else { "f" };
        let is_user = user.iter().any(|u| under(&l.path, u));
        let is_known = l.tag == "c" || known(&l.path, kind);
        if let Some(&i) = index.get(&l.path) {
            files[i].user |= is_user;
            files[i].known |= is_known;
            if l.tag == "c" {
                files[i].src = "compose".to_string();
            }
            continue;
        }
        index.insert(l.path.clone(), files.len());
        files.push(ListedFile {
            path: l.path,
            kind: kind.to_string(),
            size: l.size,
            mode: format!("{perm:o}"),
            uid: l.uid,
            gid: l.gid,
            owner: l.owner.to_string(),
            group: l.group.to_string(),
            mtime: l.mtime,
            state: state.to_string(),
            user: is_user,
            known: is_known,
            src: if l.tag == "c" { "compose" } else { "" }.to_string(),
        });
    }
    for u in user {
        if !dirs.contains(u) && !index.contains_key(u) {
            let state = if locked.iter().any(|d| under(u, d)) { "unreadable" } else { "absent" };
            index.insert(u.clone(), files.len());
            files.push(ListedFile { path: u.clone(), state: state.to_string(), user: true, ..Default::default() });
        }
    }
    if crontab {
        files.push(ListedFile { path: CRONTAB.to_string(), kind: "f".to_string(), state: "ok".to_string(), known: true, src: "crontab".to_string(), ..Default::default() });
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    locked.sort();
    let mut top: Vec<String> = Vec::new();
    for d in locked {
        if !top.iter().any(|t| under(&d, t)) {
            top.push(d);
        }
    }
    ConfigTree { files, locked: top, more, bound: CONFIG_LIST_MAX }
}

pub fn content_hash(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().take(10).map(|b| format!("{b:02x}")).collect()
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if from >= hay.len() {
        return None;
    }
    hay[from..].windows(needle.len()).position(|w| w == needle).map(|i| i + from)
}

pub fn parse_take(out: &[u8]) -> Vec<ConfigFile> {
    const MARK: &[u8] = b"@@cfg ";
    let mut files = Vec::new();
    let mut pos = if out.starts_with(MARK) { 0 } else { match find(out, b"\n@@cfg ", 0) { Some(i) => i + 1, None => return files } };
    while pos < out.len() {
        let Some(end) = out[pos..].iter().position(|b| *b == b'\n').map(|i| i + pos) else { break };
        let head = String::from_utf8_lossy(&out[pos + MARK.len()..end]).to_string();
        let (meta, path) = head.split_once('\t').unwrap_or((head.as_str(), ""));
        let f: Vec<&str> = meta.split(' ').collect();
        let num = |i: usize| f.get(i).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        let state = f.first().copied().unwrap_or("failed");
        let state = if ["ok", "unreadable", "too_big", "binary", "absent", "failed"].contains(&state) { state } else { "failed" };
        let len = usize::try_from(num(4)).unwrap_or(usize::MAX);
        let body = end + 1;
        let mut file = ConfigFile { path: path.to_string(), state: state.to_string(), size: num(1), mtime: num(2), mode: f.get(3).filter(|m| m.bytes().all(|b| b.is_ascii_digit())).map(|m| m.to_string()).unwrap_or_default(), ..Default::default() };
        let framed = state == "ok" && body.checked_add(len).is_some_and(|stop| out.get(stop) == Some(&b'\n') && (stop + 1 == out.len() || out[stop + 1..].starts_with(MARK)));
        if state == "ok" && !framed {
            file.state = "failed".to_string();
            file.size = 0;
            if !path.is_empty() {
                files.push(file);
            }
            match find(out, b"\n@@cfg ", body) {
                Some(i) => pos = i + 1,
                None => break,
            }
            continue;
        }
        if state == "ok" {
            let bytes = &out[body..body + len];
            if bytes.contains(&0) {
                file.state = "binary".to_string();
            } else {
                file.hash = content_hash(bytes);
                file.text = String::from_utf8_lossy(bytes).into_owned();
                file.size = len as u64;
            }
            pos = body + len + 1;
        } else {
            pos = body;
        }
        if !path.is_empty() {
            files.push(file);
        }
    }
    files
}
