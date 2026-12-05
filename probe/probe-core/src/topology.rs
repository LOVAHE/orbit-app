use crate::frame::RawFrame;
use crate::model::{FsEntry, StorageMetrics, ZPool, ZfsDataset, ZfsVdev};
use crate::parsers::storage::is_physical_disk;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Blk {
    pub kname: String,
    pub name: String,
    pub kind: String,
    pub size: u64,
    pub fstype: Option<String>,
    pub mount: Option<String>,
    pub model: Option<String>,
    pub rota: Option<bool>,
    pub tran: Option<String>,
    pub label: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct BlockTree {
    pub devs: Vec<Blk>,
    pub edges: Vec<(String, String)>,
    pub links: BTreeMap<String, String>,
    pub swaps: BTreeSet<String>,
    pub vgs: Vec<(String, u64, u64)>,
    pub pvs: Vec<(String, String)>,
    pub lvs: Vec<(String, String, u64, String)>,
    pub source: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct TopoNode {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub size: Option<u64>,
    pub used: Option<u64>,
    pub cap: Option<u64>,
    pub fs: Option<String>,
    pub mount: Option<String>,
    pub model: Option<String>,
    pub media: Option<String>,
    pub tran: Option<String>,
    pub level: Option<String>,
    pub health: String,
    pub state: Option<String>,
    pub progress: Option<f64>,
    pub task: Option<String>,
    pub temp: Option<f64>,
    pub link: bool,
    pub children: Vec<TopoNode>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Topology {
    pub nodes: Vec<TopoNode>,
    pub disks: u32,
    pub problems: u32,
    pub source: String,
    pub error: Option<String>,
}

pub fn parse_topology(frame: &RawFrame, storage: &StorageMetrics) -> Topology {
    build_topology(&parse_block_tree(frame), storage)
}

fn clean(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

pub(crate) fn jstr(v: &Value, k: &str) -> Option<String> {
    match v.get(k)? {
        Value::String(s) => clean(s),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

pub(crate) fn ju64(v: &Value, k: &str) -> u64 {
    match v.get(k) {
        Some(Value::Number(n)) => n.as_u64().or_else(|| n.as_f64().map(|f| f.max(0.0) as u64)).unwrap_or(0),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(0),
        _ => 0,
    }
}

fn flag(s: &str) -> Option<bool> {
    match s.trim() {
        "1" | "true" => Some(true),
        "0" | "false" => Some(false),
        _ => None,
    }
}

fn jbool(v: &Value, k: &str) -> Option<bool> {
    match v.get(k)? {
        Value::Bool(b) => Some(*b),
        Value::Number(n) => n.as_u64().map(|x| x != 0),
        Value::String(s) => flag(s),
        _ => None,
    }
}

fn add_edge(edges: &mut Vec<(String, String)>, parent: &str, child: &str) {
    if parent.is_empty() || child.is_empty() || parent == child {
        return;
    }
    if !edges.iter().any(|(p, c)| p == parent && c == child) {
        edges.push((parent.to_string(), child.to_string()));
    }
}

fn put_dev(tree: &mut BlockTree, b: Blk) {
    if let Some(old) = tree.devs.iter_mut().find(|d| d.kname == b.kname) {
        if old.model.is_none() {
            old.model = b.model;
        }
        if old.rota.is_none() {
            old.rota = b.rota;
        }
        if old.fstype.is_none() {
            old.fstype = b.fstype;
        }
        if old.mount.is_none() {
            old.mount = b.mount;
        }
        if old.size == 0 {
            old.size = b.size;
        }
        if old.name == old.kname && b.name != b.kname {
            old.name = b.name;
        }
        return;
    }
    tree.devs.push(b);
}

fn walk_json(v: &Value, parent: Option<&str>, tree: &mut BlockTree) {
    let Some(name) = jstr(v, "name") else { return };
    let kname = jstr(v, "kname").unwrap_or_else(|| name.clone());
    let blk = Blk {
        kname: kname.clone(),
        name,
        kind: jstr(v, "type").unwrap_or_else(|| "disk".to_string()),
        size: ju64(v, "size"),
        fstype: jstr(v, "fstype"),
        mount: jstr(v, "mountpoint"),
        model: jstr(v, "model"),
        rota: jbool(v, "rota"),
        tran: jstr(v, "tran"),
        label: jstr(v, "label"),
    };
    put_dev(tree, blk);
    if let Some(p) = parent {
        add_edge(&mut tree.edges, p, &kname);
    }
    if let Some(p) = jstr(v, "pkname") {
        add_edge(&mut tree.edges, &p, &kname);
    }
    if let Some(kids) = v.get("children").and_then(|c| c.as_array()) {
        for c in kids {
            walk_json(c, Some(&kname), tree);
        }
    }
}

fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 3 < b.len() && b[i + 1] == b'x' && b[i + 2].is_ascii_hexdigit() && b[i + 3].is_ascii_hexdigit() {
            if let Ok(x) = u8::from_str_radix(&s[i + 2..i + 4], 16) {
                out.push(x);
                i += 4;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn pairs(line: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let b = line.as_bytes();
    let mut i = 0;
    while i < b.len() {
        while i < b.len() && b[i] == b' ' {
            i += 1;
        }
        let ks = i;
        while i < b.len() && b[i] != b'=' && b[i] != b' ' {
            i += 1;
        }
        if i + 1 >= b.len() || b[i] != b'=' || b[i + 1] != b'"' {
            break;
        }
        let key = line[ks..i].to_ascii_uppercase();
        i += 2;
        let vs = i;
        while i < b.len() && b[i] != b'"' {
            if b[i] == b'\\' {
                i += 1;
            }
            i += 1;
        }
        let raw = &line[vs..i.min(b.len())];
        out.insert(key, unescape(raw));
        i += 1;
    }
    out
}

fn parse_pairs(text: &str, tree: &mut BlockTree) {
    for line in text.lines() {
        let m = pairs(line);
        let Some(name) = m.get("NAME").and_then(|s| clean(s)) else { continue };
        let kname = m.get("KNAME").and_then(|s| clean(s)).unwrap_or_else(|| name.clone());
        let get = |k: &str| m.get(k).and_then(|s| clean(s));
        put_dev(
            tree,
            Blk {
                kname: kname.clone(),
                name,
                kind: get("TYPE").unwrap_or_else(|| "disk".to_string()),
                size: get("SIZE").and_then(|s| s.parse().ok()).unwrap_or(0),
                fstype: get("FSTYPE"),
                mount: get("MOUNTPOINT"),
                model: get("MODEL"),
                rota: get("ROTA").and_then(|s| flag(&s)),
                tran: get("TRAN"),
                label: get("LABEL"),
            },
        );
        if let Some(p) = get("PKNAME") {
            add_edge(&mut tree.edges, &p, &kname);
        }
    }
}

fn parse_sys(text: &str, tree: &mut BlockTree) {
    let mut devs: Vec<Blk> = Vec::new();
    let mut dm_kind: BTreeMap<String, String> = BTreeMap::new();
    let mut level: BTreeMap<String, String> = BTreeMap::new();
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    let mut models: BTreeMap<String, String> = BTreeMap::new();
    let mut edges = Vec::new();
    for line in text.lines() {
        let mut it = line.splitn(3, ' ');
        let (Some(tag), Some(a)) = (it.next(), it.next()) else { continue };
        let rest = it.next().unwrap_or("").trim();
        match tag {
            "d" => {
                let mut f = rest.split_whitespace();
                let size = f.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0) * 512;
                let rota = f.next().and_then(flag);
                devs.push(Blk { kname: a.to_string(), name: a.to_string(), kind: String::new(), size, rota, ..Default::default() });
            }
            "p" => {
                let mut f = rest.split_whitespace();
                let parent = f.next().unwrap_or("").to_string();
                let size = f.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0) * 512;
                let rota = devs.iter().find(|d| d.kname == parent).and_then(|d| d.rota);
                devs.push(Blk { kname: a.to_string(), name: a.to_string(), kind: "part".to_string(), size, rota, ..Default::default() });
                edges.push((parent, a.to_string()));
            }
            "m" => {
                if let Some(m) = clean(rest) {
                    models.insert(a.to_string(), m);
                }
            }
            "n" => {
                if let Some(m) = clean(rest) {
                    names.insert(a.to_string(), m);
                }
            }
            "t" => {
                dm_kind.insert(a.to_string(), rest.to_string());
            }
            "l" => {
                level.insert(a.to_string(), rest.to_string());
            }
            "h" => edges.push((rest.to_string(), a.to_string())),
            _ => {}
        }
    }
    for mut d in devs {
        if d.kind.is_empty() {
            d.kind = if let Some(t) = dm_kind.get(&d.kname) {
                match t.as_str() {
                    "LVM" => "lvm",
                    "CRYPT" => "crypt",
                    "mpath" => "mpath",
                    "part" => "part",
                    _ => "dm",
                }
                .to_string()
            } else if let Some(l) = level.get(&d.kname) {
                l.clone()
            } else if d.kname.starts_with("dm-") {
                "dm".to_string()
            } else if d.kname.starts_with("loop") {
                "loop".to_string()
            } else if d.kname.starts_with("sr") {
                "rom".to_string()
            } else {
                "disk".to_string()
            };
        }
        if let Some(n) = names.get(&d.kname) {
            d.name = n.clone();
        }
        d.model = models.get(&d.kname).cloned();
        put_dev(tree, d);
    }
    for (p, c) in edges {
        add_edge(&mut tree.edges, &p, &c);
    }
}

fn parse_links(text: &str, tree: &mut BlockTree) {
    for line in text.lines() {
        let Some((left, right)) = line.split_once(" -> ") else { continue };
        let Some(name) = left.split_whitespace().last() else { continue };
        let target = right.trim().rsplit('/').next().unwrap_or("").to_string();
        if !target.is_empty() {
            tree.links.insert(unescape(name), target);
        }
    }
}

pub(crate) fn report<'a>(v: &'a Value, key: &str) -> Vec<&'a Value> {
    v.get("report")
        .and_then(|r| r.as_array())
        .map(|r| r.iter().filter_map(|x| x.get(key).and_then(|a| a.as_array())).flatten().collect())
        .unwrap_or_default()
}

fn parse_lvm(frame: &RawFrame, tree: &mut BlockTree) {
    let get = |k: &str| frame.sections.get(k).and_then(|t| serde_json::from_str::<Value>(t).ok());
    if let Some(v) = get("topo.vgs") {
        for g in report(&v, "vg") {
            if let Some(n) = jstr(g, "vg_name") {
                tree.vgs.push((n, ju64(g, "vg_size"), ju64(g, "vg_free")));
            }
        }
    }
    if let Some(v) = get("topo.pvs") {
        for p in report(&v, "pv") {
            if let (Some(pv), Some(vg)) = (jstr(p, "pv_name"), jstr(p, "vg_name")) {
                tree.pvs.push((pv, vg));
            }
        }
    }
    if let Some(v) = get("topo.lvs") {
        for l in report(&v, "lv") {
            if let (Some(lv), Some(vg)) = (jstr(l, "lv_name"), jstr(l, "vg_name")) {
                tree.lvs.push((lv, vg, ju64(l, "lv_size"), jstr(l, "lv_dm_path").unwrap_or_default()));
            }
        }
    }
}

pub fn parse_block_tree(frame: &RawFrame) -> BlockTree {
    let mut tree = BlockTree::default();
    if let Some(text) = frame.sections.get("topo.lsblk") {
        if let Ok(v) = serde_json::from_str::<Value>(text) {
            if let Some(list) = v.get("blockdevices").and_then(|b| b.as_array()) {
                for d in list {
                    walk_json(d, None, &mut tree);
                }
                tree.source = "lsblk".to_string();
            }
        }
    }
    if let Some(text) = frame.sections.get("topo.pairs") {
        parse_pairs(text, &mut tree);
        if !tree.devs.is_empty() && tree.source.is_empty() {
            tree.source = "lsblk".to_string();
        }
    }
    if let Some(text) = frame.sections.get("topo.sys") {
        parse_sys(text, &mut tree);
        if tree.source.is_empty() && !tree.devs.is_empty() {
            tree.source = "sys".to_string();
        }
    }
    if let Some(text) = frame.sections.get("topo.swaps") {
        for l in text.lines() {
            if let Some(n) = clean(l) {
                tree.swaps.insert(n.trim_start_matches("/dev/").to_string());
            }
        }
    }
    if let Some(text) = frame.sections.get("topo.links") {
        parse_links(text, &mut tree);
    }
    parse_lvm(frame, &mut tree);
    tree.error = frame.errors.get("topo.blk").cloned();
    if tree.devs.is_empty() && tree.error.is_none() {
        tree.error = Some("absent".to_string());
    }
    tree
}

fn dm_escape(s: &str) -> String {
    s.replace('-', "--")
}

fn split_dm(name: &str) -> Option<(String, String)> {
    let b = name.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'-' {
            if i + 1 < b.len() && b[i + 1] == b'-' {
                i += 2;
                continue;
            }
            if i == 0 || i + 1 >= b.len() {
                return None;
            }
            return Some((name[..i].replace("--", "-"), name[i + 1..].replace("--", "-")));
        }
        i += 1;
    }
    None
}

fn rank(h: &str) -> u8 {
    match h {
        "failed" => 3,
        "degraded" => 2,
        "ok" => 1,
        _ => 0,
    }
}

fn worst(a: &str, b: &str) -> String {
    if rank(b) > rank(a) {
        b.to_string()
    } else {
        a.to_string()
    }
}

fn zfs_health(state: &str) -> &'static str {
    match state.to_ascii_uppercase().as_str() {
        "ONLINE" | "AVAIL" | "INUSE" => "ok",
        "DEGRADED" => "degraded",
        "" => "",
        _ => "failed",
    }
}

#[derive(Debug, Clone)]
struct ZAttach {
    pool: String,
    group: Option<(String, String, String)>,
    health: String,
}

struct Ctx<'a> {
    t: &'a BlockTree,
    s: &'a StorageMetrics,
    by: BTreeMap<String, usize>,
    alias: BTreeMap<String, String>,
    kids: BTreeMap<String, Vec<String>>,
    parents: BTreeMap<String, Vec<String>>,
    placed: BTreeSet<String>,
    zfs_at: BTreeMap<String, Vec<ZAttach>>,
    vg_of: BTreeMap<String, String>,
    lv_name: BTreeMap<String, String>,
    top_lvs: BTreeMap<String, Vec<String>>,
    pv_vg: BTreeMap<String, String>,
    fs_by_src: BTreeMap<String, &'a FsEntry>,
}

fn src_key(src: &str) -> Option<String> {
    let rest = src.strip_prefix("/dev/")?;
    if rest.starts_with("mapper/") {
        return Some(rest.to_string());
    }
    let parts: Vec<&str> = rest.split('/').collect();
    if parts.len() == 2 && !matches!(parts[0], "disk" | "md" | "zvol" | "block") {
        return Some(format!("mapper/{}-{}", dm_escape(parts[0]), dm_escape(parts[1])));
    }
    if parts.len() == 2 && parts[0] == "md" {
        return Some(format!("md/{}", parts[1]));
    }
    Some(rest.to_string())
}

impl<'a> Ctx<'a> {
    fn new(t: &'a BlockTree, s: &'a StorageMetrics) -> Self {
        let mut c = Ctx {
            t,
            s,
            by: BTreeMap::new(),
            alias: BTreeMap::new(),
            kids: BTreeMap::new(),
            parents: BTreeMap::new(),
            placed: BTreeSet::new(),
            zfs_at: BTreeMap::new(),
            vg_of: BTreeMap::new(),
            lv_name: BTreeMap::new(),
            top_lvs: BTreeMap::new(),
            pv_vg: BTreeMap::new(),
            fs_by_src: BTreeMap::new(),
        };
        for (i, d) in t.devs.iter().enumerate() {
            c.by.insert(d.kname.clone(), i);
        }
        for d in &t.devs {
            c.alias.entry(d.name.clone()).or_insert_with(|| d.kname.clone());
            if d.kname.starts_with("dm-") {
                c.alias.insert(format!("mapper/{}", d.name), d.kname.clone());
            }
            if d.kname.starts_with("md") {
                c.alias.insert(format!("md/{}", d.name), d.kname.clone());
            }
        }
        for (p, k) in &t.edges {
            if c.by.contains_key(p) && c.by.contains_key(k) {
                c.kids.entry(p.clone()).or_default().push(k.clone());
                c.parents.entry(k.clone()).or_default().push(p.clone());
            }
        }
        for f in &s.fs {
            if let Some(k) = src_key(&f.source).and_then(|k| c.resolve(&k)) {
                c.fs_by_src.entry(k).or_insert(f);
            }
        }
        c.index_lvm();
        c.index_zfs();
        c
    }

    fn dev(&self, k: &str) -> Option<&'a Blk> {
        let t: &'a BlockTree = self.t;
        self.by.get(k).map(|&i| &t.devs[i])
    }

    fn resolve(&self, name: &str) -> Option<String> {
        let name = name.strip_prefix("/dev/").unwrap_or(name);
        if self.by.contains_key(name) {
            return Some(name.to_string());
        }
        if let Some(k) = self.alias.get(name) {
            return Some(k.clone());
        }
        let base = name.rsplit('/').next().unwrap_or(name);
        if self.by.contains_key(base) {
            return Some(base.to_string());
        }
        if let Some(t) = self.t.links.get(base) {
            if self.by.contains_key(t) {
                return Some(t.clone());
            }
        }
        if let Some(k) = self.alias.get(base) {
            return Some(k.clone());
        }
        None
    }

    fn kind_of(b: &Blk) -> String {
        let t = b.kind.to_ascii_lowercase();
        if b.kname.starts_with("bcache") {
            return "bcache".to_string();
        }
        if t.starts_with("raid") || t == "linear" || t == "md" {
            return "raid".to_string();
        }
        match t.as_str() {
            "lvm" => "lv".to_string(),
            "disk" | "part" | "crypt" | "mpath" | "dm" => t,
            _ => t,
        }
    }

    fn index_lvm(&mut self) {
        let t = self.t;
        for (pv, vg) in &t.pvs {
            if let Some(k) = self.resolve(pv) {
                self.pv_vg.insert(k, vg.clone());
            }
        }
        for d in &t.devs {
            if Self::kind_of(d) != "lv" {
                continue;
            }
            let from_report = t.lvs.iter().find(|(lv, vg, _, path)| {
                path.rsplit('/').next() == Some(d.name.as_str()) || format!("{}-{}", dm_escape(vg), dm_escape(lv)) == d.name
            });
            let pair = match from_report {
                Some((lv, vg, _, _)) => Some((vg.clone(), lv.clone())),
                None => split_dm(&d.name),
            };
            if let Some((vg, lv)) = pair {
                self.vg_of.insert(d.kname.clone(), vg);
                self.lv_name.insert(d.kname.clone(), lv);
            }
        }
        for d in &t.devs {
            let Some(vg) = self.vg_of.get(&d.kname) else { continue };
            let nested = self.parents.get(&d.kname).is_some_and(|ps| ps.iter().any(|p| self.vg_of.get(p) == Some(vg)));
            if !nested {
                self.top_lvs.entry(vg.clone()).or_default().push(d.kname.clone());
            }
        }
    }

    fn index_zfs(&mut self) {
        let Some(z) = &self.s.zfs else { return };
        for pool in &z.pools {
            for top in &pool.vdevs {
                let group = if top.children.is_empty() { None } else { Some((top.name.clone(), top.kind.clone(), zfs_health(&top.state).to_string())) };
                let mut leaves = Vec::new();
                collect_leaves(top, &mut leaves);
                for leaf in leaves {
                    let Some(mut k) = self.resolve(&leaf.name) else { continue };
                    if let Some(d) = self.dev(&k) {
                        if d.kind == "disk" {
                            if let Some(p) = self
                                .kids
                                .get(&k)
                                .and_then(|ks| ks.iter().filter(|c| self.dev(c).is_some_and(|b| b.kind == "part")).max_by_key(|c| self.dev(c).map_or(0, |b| b.size)))
                            {
                                k = p.clone();
                            }
                        }
                    }
                    let mut health = zfs_health(&leaf.state).to_string();
                    if leaf.read_errors + leaf.write_errors + leaf.cksum_errors > 0 {
                        health = worst(&health, "degraded");
                    }
                    self.zfs_at.entry(k).or_default().push(ZAttach { pool: pool.name.clone(), group: group.clone(), health });
                }
            }
        }
    }

    fn leaf_health(&self, k: &str) -> String {
        self.zfs_at.get(k).map_or(String::new(), |v| v.iter().fold(String::new(), |a, z| worst(&a, &z.health)))
    }

    fn base(&self, b: &Blk) -> TopoNode {
        let kind = Self::kind_of(b);
        let mut n = TopoNode {
            id: format!("b:{}", b.kname),
            name: b.name.clone(),
            kind: kind.clone(),
            size: Some(b.size).filter(|s| *s > 0),
            fs: b.fstype.clone(),
            mount: b.mount.clone(),
            ..Default::default()
        };
        if n.mount.as_deref().is_some_and(|m| m.eq_ignore_ascii_case("[swap]")) {
            n.mount = None;
            n.fs = Some("swap".to_string());
        }
        if self.t.swaps.contains(&b.kname) || self.t.swaps.contains(&b.name) || self.t.swaps.contains(&format!("mapper/{}", b.name)) {
            n.fs = Some("swap".to_string());
        }
        let entry = match &n.mount {
            Some(m) => self.s.fs.iter().find(|f| &f.mount == m),
            None => self.fs_by_src.get(&b.kname).copied(),
        };
        if let Some(f) = entry {
            n.mount = Some(f.mount.clone());
            if n.fs.is_none() {
                n.fs = Some(f.fs_type.clone());
            }
            if f.size > 0 {
                n.used = Some(f.used);
                n.cap = Some(f.size);
            }
        }
        match kind.as_str() {
            "disk" => {
                let dev = self.s.devices.iter().find(|d| d.name == b.kname);
                n.model = b.model.clone().or_else(|| dev.and_then(|d| d.model.clone())).and_then(|m| clean(&m));
                n.tran = b.tran.clone();
                let rota = b.rota.or_else(|| dev.map(|d| d.rotational));
                n.media = if b.tran.as_deref() == Some("nvme") || b.kname.starts_with("nvme") {
                    Some("nvme".to_string())
                } else {
                    rota.map(|r| if r { "hdd" } else { "ssd" }.to_string())
                };
                n.temp = dev.and_then(|d| d.temp);
                let mut h = self.leaf_health(&b.kname);
                for c in self.kids.get(&b.kname).into_iter().flatten() {
                    h = worst(&h, &self.leaf_health(c));
                }
                n.health = h;
            }
            "raid" => {
                let lt = b.kind.to_ascii_lowercase();
                n.level = if lt.starts_with("raid") || lt == "linear" { Some(lt) } else { None };
                if let Some(r) = self.s.raid.iter().find(|r| r.name == b.kname || r.name == b.name) {
                    if n.level.is_none() {
                        n.level = clean(&r.level);
                    }
                    raid_health(&mut n, r.state.as_str(), r.active_devices, r.total_devices, r.resync_pct);
                }
            }
            "lv" => {
                if let Some(l) = self.lv_name.get(&b.kname) {
                    n.name = l.clone();
                }
            }
            _ => {
                n.health = self.leaf_health(&b.kname);
            }
        }
        n
    }

    fn grow(&mut self, k: &str) -> TopoNode {
        let Some(b) = self.dev(k) else { return TopoNode::default() };
        let mut n = self.base(b);
        if !self.placed.insert(n.id.clone()) {
            n.link = true;
            return n;
        }
        let mut vgs: Vec<String> = Vec::new();
        let kids = self.kids.get(k).cloned().unwrap_or_default();
        for c in kids {
            if let Some(vg) = self.vg_of.get(&c).cloned() {
                if self.vg_of.get(k) != Some(&vg) {
                    if !vgs.contains(&vg) {
                        vgs.push(vg.clone());
                        let node = self.vg_node(&vg);
                        n.children.push(node);
                    }
                    continue;
                }
            }
            let node = self.grow(&c);
            n.children.push(node);
        }
        if let Some(vg) = self.pv_vg.get(k).cloned() {
            if !vgs.contains(&vg) {
                let node = self.vg_node(&vg);
                n.children.push(node);
            }
        }
        for a in self.zfs_at.get(k).cloned().unwrap_or_default() {
            let node = self.zfs_node(&a);
            n.children.push(node);
        }
        n
    }

    fn vg_node(&mut self, vg: &str) -> TopoNode {
        let mut n = TopoNode { id: format!("vg:{vg}"), name: vg.to_string(), kind: "vg".to_string(), ..Default::default() };
        if let Some((_, size, _)) = self.t.vgs.iter().find(|(name, _, _)| name == vg) {
            n.size = Some(*size).filter(|s| *s > 0);
        }
        if !self.placed.insert(n.id.clone()) {
            n.link = true;
            return n;
        }
        for lv in self.top_lvs.get(vg).cloned().unwrap_or_default() {
            let node = self.grow(&lv);
            n.children.push(node);
        }
        if n.size.is_none() {
            let sum: u64 = self.top_lvs.get(vg).into_iter().flatten().filter_map(|k| self.dev(k)).map(|d| d.size).sum();
            n.size = Some(sum).filter(|s| *s > 0);
        }
        n
    }

    fn zfs_node(&mut self, a: &ZAttach) -> TopoNode {
        let Some((name, kind, health)) = &a.group else { return self.pool_node(&a.pool) };
        let mut n = TopoNode {
            id: format!("zv:{}/{}", a.pool, name),
            name: name.clone(),
            kind: "vdev".to_string(),
            level: clean(kind),
            health: health.clone(),
            ..Default::default()
        };
        if !self.placed.insert(n.id.clone()) {
            n.link = true;
            return n;
        }
        let node = self.pool_node(&a.pool);
        n.children.push(node);
        n
    }

    fn pool_node(&mut self, pool: &str) -> TopoNode {
        let z = self.s.zfs.as_ref();
        let p: Option<&ZPool> = z.and_then(|z| z.pools.iter().find(|p| p.name == pool));
        let mut n = TopoNode { id: format!("zp:{pool}"), name: pool.to_string(), kind: "pool".to_string(), ..Default::default() };
        if let Some(p) = p {
            let total = p.usable_used.saturating_add(p.usable_avail);
            n.size = Some(if total > 0 { total } else { p.raw_size }).filter(|s| *s > 0);
            if total > 0 {
                n.used = Some(p.usable_used);
                n.cap = Some(total);
            }
            n.health = zfs_health(&p.health).to_string();
            n.state = clean(&p.health);
            if let Some(scan) = &p.scan {
                if scan.state.eq_ignore_ascii_case("scanning") {
                    n.progress = scan.progress_pct;
                    n.task = clean(&scan.function.to_ascii_lowercase());
                }
            }
        }
        if !self.placed.insert(n.id.clone()) {
            n.link = true;
            return n;
        }
        let sets: Vec<&ZfsDataset> = z.map(|z| z.datasets.iter().collect()).unwrap_or_default();
        if let Some(root) = sets.iter().find(|d| d.name == pool) {
            n.mount = self.ds_mount(root);
            n.fs = Some("zfs".to_string());
        }
        n.children = self.datasets(pool, &sets);
        n
    }

    fn ds_mount(&self, d: &ZfsDataset) -> Option<String> {
        match d.mountpoint.as_str() {
            "" | "-" | "none" => None,
            "legacy" => self.s.fs.iter().find(|f| f.source == d.name).map(|f| f.mount.clone()),
            m if m.starts_with('/') => {
                if self.s.fs.is_empty() || self.s.fs.iter().any(|f| f.mount == m) {
                    Some(m.to_string())
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    fn datasets(&mut self, parent: &str, sets: &[&ZfsDataset]) -> Vec<TopoNode> {
        let mut out = Vec::new();
        for d in sets.iter().filter(|d| d.name.rsplit_once('/').map(|(p, _)| p) == Some(parent)) {
            if d.kind == "snapshot" || d.kind == "bookmark" {
                continue;
            }
            let id = format!("zd:{}", d.name);
            if !self.placed.insert(id.clone()) {
                continue;
            }
            let volume = d.kind == "volume";
            let total = d.used.saturating_add(d.avail);
            let mut n = TopoNode {
                id,
                name: d.name.rsplit('/').next().unwrap_or(&d.name).to_string(),
                kind: if volume { "volume" } else { "dataset" }.to_string(),
                size: Some(if volume { d.refer.max(d.used) } else { total }).filter(|s| *s > 0),
                used: Some(d.used),
                cap: if volume { None } else { Some(total).filter(|s| *s > 0) },
                fs: if volume { None } else { Some("zfs".to_string()) },
                mount: if volume { None } else { self.ds_mount(d) },
                ..Default::default()
            };
            if volume {
                n.used = None;
            }
            n.children = self.datasets(&d.name, sets);
            out.push(n);
        }
        out
    }
}

fn raid_health(n: &mut TopoNode, state: &str, active: u32, total: u32, resync: Option<f64>) {
    let st = state.to_ascii_lowercase();
    n.state = clean(state);
    n.health = if st == "inactive" {
        "failed".to_string()
    } else if total > 0 && active < total {
        "degraded".to_string()
    } else {
        "ok".to_string()
    };
    n.progress = resync;
    n.task = resync.map(|_| "sync".to_string());
}

fn collect_leaves<'v>(v: &'v ZfsVdev, out: &mut Vec<&'v ZfsVdev>) {
    if v.children.is_empty() {
        out.push(v);
    } else {
        for c in &v.children {
            collect_leaves(c, out);
        }
    }
}

fn is_root(b: &Blk) -> bool {
    b.kind == "disk"
        && b.size > 0
        && is_physical_disk(&b.kname)
        && !b.kname.starts_with("bcache")
        && !b.kname.starts_with("fd")
        && !b.kname.contains("boot")
        && !b.kname.ends_with("rpmb")
}

fn count(nodes: &[TopoNode], problems: &mut u32) {
    for n in nodes {
        if !n.link && rank(&n.health) >= 2 && matches!(n.kind.as_str(), "disk" | "raid" | "pool") {
            *problems += 1;
        }
        count(&n.children, problems);
    }
}

pub fn build_topology(tree: &BlockTree, storage: &StorageMetrics) -> Topology {
    let mut c = Ctx::new(tree, storage);
    let mut nodes = Vec::new();
    for d in &tree.devs {
        if c.parents.contains_key(&d.kname) || !is_root(d) {
            continue;
        }
        let node = c.grow(&d.kname);
        nodes.push(node);
    }
    let disks = nodes.len() as u32;
    for r in &storage.raid {
        let id = format!("b:{}", r.name);
        if c.placed.contains(&id) {
            continue;
        }
        let k = c.resolve(&r.name);
        if let Some(k) = k.filter(|k| c.by.contains_key(k)) {
            if !c.placed.contains(&format!("b:{k}")) {
                let node = c.grow(&k);
                nodes.push(node);
            }
            continue;
        }
        let mut n = TopoNode { id, name: r.name.clone(), kind: "raid".to_string(), level: clean(&r.level), ..Default::default() };
        raid_health(&mut n, &r.state, r.active_devices, r.total_devices, r.resync_pct);
        c.placed.insert(n.id.clone());
        nodes.push(n);
    }
    if let Some(z) = &storage.zfs {
        for p in &z.pools {
            if !c.placed.contains(&format!("zp:{}", p.name)) {
                let node = c.pool_node(&p.name);
                nodes.push(node);
            }
        }
    }
    let mut problems = 0;
    count(&nodes, &mut problems);
    Topology { nodes, disks, problems, source: tree.source.clone(), error: tree.error.clone() }
}
