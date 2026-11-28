use serde::Serialize;

pub const KINDS: &[&str] = &["file.rm", "file.rename", "file.move", "file.mkdir", "file.touch"];
pub const COUNT_SECS: u32 = 5;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Entry {
    pub kind: String,
    pub target: String,
    pub size: u64,
    pub mtime: u64,
    pub mode: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    pub root: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Listing {
    pub path: String,
    pub entries: Vec<Entry>,
    pub root: bool,
}

struct Me {
    uid: u32,
    gids: Vec<u32>,
}

struct Owned {
    mode: u32,
    uid: u32,
    gid: u32,
}

fn writable(o: &Owned, me: &Me) -> bool {
    if me.uid == 0 {
        return true;
    }
    let bit = if o.uid == me.uid {
        0o200
    } else if me.gids.contains(&o.gid) {
        0o020
    } else {
        0o002
    };
    o.mode & bit != 0
}

pub fn parse_listing(out: &[u8], limit: usize) -> Option<Listing> {
    let split = out.iter().position(|b| *b == b'\n')?;
    let head = String::from_utf8_lossy(&out[..split]);
    let path = head.strip_prefix("DIR\t")?.to_string();
    let rest = &out[split + 1..];
    if !rest.starts_with(b"ID\t") {
        let entries = rest
            .split(|b| *b == 0)
            .filter_map(|rec| {
                let text = String::from_utf8_lossy(rec);
                let mut f = text.splitn(6, '\t');
                let (kind, target, size, mtime, mode, name) = (f.next()?, f.next()?, f.next()?, f.next()?, f.next()?, f.next()?);
                Some(Entry { kind: kind.into(), target: target.into(), size: size.parse().unwrap_or(0), mtime: mtime.parse::<f64>().unwrap_or(0.0) as u64, mode: mode.into(), name: name.into(), owner: None, group: None, root: false })
            })
            .take(limit)
            .collect();
        return Some(Listing { path, entries, root: false });
    }
    let split = rest.iter().position(|b| *b == b'\n')?;
    let id = String::from_utf8_lossy(&rest[..split]);
    let mut idf = id.splitn(3, '\t').skip(1);
    let me = idf.next().and_then(|u| u.trim().parse::<u32>().ok()).map(|uid| Me { uid, gids: idf.next().unwrap_or("").split_whitespace().filter_map(|g| g.parse().ok()).collect() });
    let mut dir: Option<Owned> = None;
    let mut entries = Vec::new();
    for rec in rest[split + 1..].split(|b| *b == 0) {
        let text = String::from_utf8_lossy(rec);
        let f: Vec<&str> = text.splitn(10, '\t').collect();
        if f.len() < 10 {
            continue;
        }
        let owned = Owned { mode: u32::from_str_radix(f[4], 8).unwrap_or(0), uid: f[5].parse().unwrap_or(u32::MAX), gid: f[6].parse().unwrap_or(u32::MAX) };
        if dir.is_none() && f[9] == "." {
            dir = Some(owned);
            continue;
        }
        if entries.len() >= limit {
            continue;
        }
        let root = match (&me, &dir) {
            (Some(me), Some(d)) => me.uid != 0 && (!writable(d, me) || (d.mode & 0o1000 != 0 && owned.uid != me.uid && d.uid != me.uid)),
            _ => false,
        };
        entries.push(Entry { kind: f[0].into(), target: f[1].into(), size: f[2].parse().unwrap_or(0), mtime: f[3].parse::<f64>().unwrap_or(0.0) as u64, mode: f[4].into(), name: f[9].into(), owner: Some(f[7].into()), group: Some(f[8].into()), root });
    }
    let root = match (&me, &dir) {
        (Some(me), Some(d)) => !writable(d, me),
        _ => false,
    };
    Some(Listing { path, entries, root })
}

pub fn clean_path(p: &str) -> Option<String> {
    if p.is_empty() || p.len() > 4096 || !p.starts_with('/') || p.contains(['\0', '\n', '\r']) {
        return None;
    }
    let body = p.trim_end_matches('/');
    let mut parts = Vec::new();
    for c in body.split('/').skip(1) {
        if c.is_empty() || c == "." || c == ".." || c.len() > 255 {
            return None;
        }
        parts.push(c);
    }
    Some(format!("/{}", parts.join("/")))
}

pub fn clean_name(n: &str) -> Option<&str> {
    let fine = !n.is_empty() && n.len() <= 255 && n != "." && n != ".." && !n.contains(['/', '\0', '\n', '\r']);
    fine.then_some(n)
}

pub fn depth(p: &str) -> usize {
    p.split('/').filter(|c| !c.is_empty()).count()
}

pub fn parent(p: &str) -> &str {
    match p.rfind('/') {
        Some(0) | None => "/",
        Some(i) => &p[..i],
    }
}

pub fn base(p: &str) -> &str {
    p.rsplit('/').next().unwrap_or("")
}

pub fn join(dir: &str, name: &str) -> String {
    if dir == "/" {
        format!("/{}", name)
    } else {
        format!("{}/{}", dir, name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inspect {
    pub target: String,
    pub dest: Option<String>,
    pub count: bool,
}

impl Inspect {
    pub fn args(&self) -> Vec<String> {
        vec!["check".into(), self.target.clone(), self.dest.clone().unwrap_or_default(), if self.count { "1" } else { "0" }.into()]
    }
}

fn movable(p: &str) -> Result<(), &'static str> {
    if depth(p) < 2 {
        Err("protected")
    } else {
        Ok(())
    }
}

pub fn inspect(kind: &str, a: &str, b: &str) -> Result<Inspect, &'static str> {
    let target = clean_path(a).ok_or("bad_path")?;
    match kind {
        "file.rm" => {
            movable(&target)?;
            if !matches!(b, "" | "file" | "dir" | "tree") {
                return Err("bad_action");
            }
            Ok(Inspect { target, dest: None, count: true })
        }
        "file.rename" => {
            movable(&target)?;
            let dest = join(parent(&target), clean_name(b).ok_or("bad_name")?);
            Ok(Inspect { target, dest: Some(dest), count: false })
        }
        "file.move" => {
            movable(&target)?;
            let dir = clean_path(b).ok_or("bad_path")?;
            if dir == target || dir.starts_with(&format!("{}/", target)) {
                return Err("bad_dest");
            }
            let dest = join(&dir, base(&target));
            Ok(Inspect { target, dest: Some(dest), count: false })
        }
        "file.mkdir" | "file.touch" => {
            let dest = join(&target, clean_name(b).ok_or("bad_name")?);
            Ok(Inspect { target, dest: Some(dest), count: false })
        }
        _ => Err("bad_action"),
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Check {
    pub homes: Vec<String>,
    #[serde(rename = "type")]
    pub kind: String,
    pub count: Option<u64>,
    pub partial: bool,
    pub dest: Option<bool>,
}

pub fn parse_check(text: &str) -> Check {
    let mut c = Check::default();
    for line in text.lines() {
        let mut f = line.split('\t');
        match (f.next(), f.next()) {
            (Some("HOME"), Some(h)) if !h.is_empty() => {
                if let Some(h) = clean_path(h) {
                    if !c.homes.contains(&h) {
                        c.homes.push(h);
                    }
                }
            }
            (Some("TYPE"), Some(t)) if c.kind.is_empty() => c.kind = t.chars().take(1).collect(),
            (Some("COUNT"), Some(n)) => {
                c.count = n.parse().ok();
                c.partial = c.count.is_none() || f.next().map_or(true, |r| r != "0");
            }
            (Some("DEST"), Some(d)) => c.dest = Some(d != "0"),
            _ => {}
        }
    }
    c
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileAct {
    pub words: Vec<String>,
    pub b: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub count: Option<u64>,
    pub partial: bool,
}

pub fn sign_in_file(p: &str, homes: &[String]) -> bool {
    let under = |root: &str| p == root || p.starts_with(&format!("{}/", root)) || root.starts_with(&format!("{}/", p));
    under("/etc/ssh") || homes.iter().any(|h| under(&format!("{}/.ssh", h.trim_end_matches('/'))))
}

pub fn decide(kind: &str, a: &str, b: &str, sudo: bool, check: &Check) -> Result<FileAct, &'static str> {
    let ins = inspect(kind, a, b)?;
    let p = ins.target.clone();
    let source = matches!(kind, "file.rm" | "file.rename" | "file.move");
    if source && check.homes.iter().any(|h| *h == p || h.starts_with(&format!("{}/", p))) {
        return Err("protected");
    }
    if source && sign_in_file(&p, &check.homes) {
        return Err("ssh_lockout");
    }
    match check.kind.as_str() {
        "" | "n" => return Err(if source { "no_file" } else { "no_dir" }),
        "d" => {}
        _ if !source => return Err("no_dir"),
        _ => {}
    }
    if ins.dest.is_some() && check.dest != Some(false) {
        return Err("dest_exists");
    }
    let mut chosen = String::new();
    let words: Vec<String> = match kind {
        "file.rm" => {
            chosen = match b {
                "" if check.kind == "d" => if check.count == Some(0) && !check.partial { "dir" } else { "tree" }.to_string(),
                "" => "file".to_string(),
                _ => b.to_string(),
            };
            let mut w = match chosen.as_str() {
                "dir" => vec!["rmdir", "--"],
                "tree" => vec!["rm", "-r", "--"],
                _ => vec!["rm", "--"],
            };
            w.push(&p);
            w.into_iter().map(String::from).collect()
        }
        "file.rename" | "file.move" => vec!["mv".into(), "-n".into(), "--".into(), p.clone(), ins.dest.clone().unwrap_or_default()],
        "file.mkdir" => vec!["mkdir".into(), "--".into(), ins.dest.clone().unwrap_or_default()],
        "file.touch" => vec!["touch".into(), "--".into(), ins.dest.clone().unwrap_or_default()],
        _ => return Err("bad_action"),
    };
    let mut out: Vec<String> = if sudo { vec!["sudo".into(), "-n".into()] } else { Vec::new() };
    out.extend(words);
    Ok(FileAct { words: out, b: chosen, kind: check.kind.clone(), count: check.count, partial: check.partial })
}
