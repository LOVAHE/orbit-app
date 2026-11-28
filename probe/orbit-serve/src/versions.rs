use super::{bad, codec, Api, ApiErr, Shared};
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const MIB: u64 = 1024 * 1024;
pub const MAX_BLOB: usize = probe_core::parsers::tools::CONFIG_MAX_BYTES as usize + 4096;
pub const MAX_META: usize = 1024;
pub const MAX_BODY: usize = MAX_BLOB * 4 / 3 + MAX_META * 2 + 4096;
const MIN_SEALED: usize = 12 + 16 + 1;
const FIRST_AT: u64 = 1_500_000_000_000;
const AHEAD_MS: u64 = 24 * 3600 * 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub files: usize,
    pub keep: usize,
    pub bytes: u64,
    pub per_server: bool,
}

impl Limits {
    pub fn stores(&self) -> bool {
        self.files > 0 && self.bytes > 0
    }

    pub fn capped(self, cap: Option<usize>) -> Limits {
        match cap {
            Some(n) => Limits { keep: self.keep.min(n.max(1)), ..self },
            None => self,
        }
    }
}

pub fn limits(plan: &str) -> Limits {
    match plan {
        "plus" => Limits { files: 100, keep: 10, bytes: 50 * MIB, per_server: false },
        "pro" => Limits { files: 1000, keep: 25, bytes: 500 * MIB, per_server: false },
        "business" => Limits { files: 1000, keep: 25, bytes: 500 * MIB, per_server: true },
        _ => Limits { files: 0, keep: 1, bytes: 0, per_server: false },
    }
}

pub fn valid_id(s: &str) -> bool {
    (8..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub fn valid_at(at: u64, now: u64) -> bool {
    at >= FIRST_AT && at <= now.saturating_add(AHEAD_MS)
}

pub fn valid_sizes(meta: usize, blob: usize) -> bool {
    (MIN_SEALED..=MAX_META).contains(&meta) && (MIN_SEALED..=MAX_BLOB).contains(&blob)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stored {
    pub at: u64,
    pub size: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    pub files: usize,
    pub bytes: u64,
}

pub fn usage(files: &[Vec<Stored>]) -> Usage {
    files.iter().filter(|f| !f.is_empty()).fold(Usage::default(), |u, f| Usage { files: u.files + 1, bytes: u.bytes + f.iter().map(|s| s.size).sum::<u64>() })
}

#[derive(Debug, PartialEq, Eq)]
pub enum Full {
    Closed,
    Files,
    Space,
}

impl Full {
    fn code(&self) -> &'static str {
        match self {
            Full::Closed => "plan_limit",
            Full::Files => "history_files",
            Full::Space => "history_space",
        }
    }
}

pub fn admit(lim: Limits, used: Usage, file: &[Stored], size: u64) -> Result<Vec<u64>, Full> {
    if !lim.stores() {
        return Err(Full::Closed);
    }
    if file.is_empty() && used.files >= lim.files {
        return Err(Full::Files);
    }
    let mut old = file.to_vec();
    old.sort_by_key(|s| s.at);
    let n = (old.len() + 1).saturating_sub(lim.keep.max(1));
    let gone = &old[..n.min(old.len())];
    let freed: u64 = gone.iter().map(|s| s.size).sum();
    if used.bytes.saturating_sub(freed).saturating_add(size) > lim.bytes {
        return Err(Full::Space);
    }
    Ok(gone.iter().map(|s| s.at).collect())
}

pub fn slot(file: &[Stored], at: u64) -> u64 {
    let mut a = at;
    while file.iter().any(|s| s.at == a) {
        a += 1;
    }
    a
}

pub fn pack(meta: &[u8], blob: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(2 + meta.len() + blob.len());
    out.extend_from_slice(&(meta.len() as u16).to_be_bytes());
    out.extend_from_slice(meta);
    out.extend_from_slice(blob);
    out
}

pub fn unpack(raw: &[u8]) -> Option<(&[u8], &[u8])> {
    let n = u16::from_be_bytes([*raw.first()?, *raw.get(1)?]) as usize;
    if raw.len() < 2 + n {
        return None;
    }
    Some((&raw[2..2 + n], &raw[2 + n..]))
}

pub struct Store {
    root: PathBuf,
    cap: Option<usize>,
    lock: Mutex<()>,
}

fn private_dir(p: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(p)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn names(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir).map(|r| r.filter_map(|e| e.ok()).filter_map(|e| e.file_name().into_string().ok()).filter(|n| valid_id(n)).collect()).unwrap_or_default()
}

fn versions_in(dir: &Path) -> Vec<Stored> {
    let mut out: Vec<Stored> = std::fs::read_dir(dir)
        .map(|r| {
            r.filter_map(|e| e.ok())
                .filter_map(|e| {
                    let at = e.file_name().to_str()?.parse::<u64>().ok()?;
                    let size = e.metadata().ok().filter(|m| m.is_file())?.len();
                    Some(Stored { at, size })
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort_by_key(|s| std::cmp::Reverse(s.at));
    out
}

fn meta_of(path: &Path) -> Option<Vec<u8>> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut head = [0u8; 2];
    f.read_exact(&mut head).ok()?;
    let mut meta = vec![0u8; u16::from_be_bytes(head) as usize];
    f.read_exact(&mut meta).ok()?;
    Some(meta)
}

pub type Listed = Vec<(String, Vec<(Stored, Vec<u8>)>)>;

pub enum PutErr {
    Full(Full),
    Io,
}

impl Store {
    pub fn new(root: PathBuf, cap: Option<usize>) -> Store {
        Store { root, cap, lock: Mutex::new(()) }
    }

    pub fn limits(&self, plan: &str) -> Limits {
        limits(plan).capped(self.cap)
    }

    fn server_dir(&self, user: &str, server: &str) -> PathBuf {
        self.root.join(user).join(server)
    }

    fn files_of(&self, user: &str, server: &str) -> Vec<(String, Vec<Stored>)> {
        let dir = self.server_dir(user, server);
        names(&dir).into_iter().map(|f| {
            let v = versions_in(&dir.join(&f));
            (f, v)
        }).filter(|(_, v)| !v.is_empty()).collect()
    }

    fn used(&self, user: &str, server: &str, lim: Limits) -> Usage {
        let servers = if lim.per_server { vec![server.to_string()] } else { names(&self.root.join(user)) };
        let all: Vec<Vec<Stored>> = servers.iter().flat_map(|s| self.files_of(user, s).into_iter().map(|(_, v)| v)).collect();
        usage(&all)
    }

    pub fn usage(&self, user: &str, server: &str, lim: Limits) -> Usage {
        let _g = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        self.used(user, server, lim)
    }

    pub fn list(&self, user: &str, server: &str) -> Listed {
        let _g = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let dir = self.server_dir(user, server);
        self.files_of(user, server)
            .into_iter()
            .map(|(f, v)| {
                let items = v.into_iter().filter_map(|s| meta_of(&dir.join(&f).join(s.at.to_string())).map(|m| (s, m))).collect();
                (f, items)
            })
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn put(&self, user: &str, server: &str, file: &str, at: u64, lim: Limits, meta: &[u8], blob: &[u8]) -> Result<(u64, Vec<u64>, Usage), PutErr> {
        let _g = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let dir = self.server_dir(user, server).join(file);
        let have = versions_in(&dir);
        let data = pack(meta, blob);
        let drop = admit(lim, self.used(user, server, lim), &have, data.len() as u64).map_err(PutErr::Full)?;
        let at = slot(&have, at);
        private_dir(&self.root).map_err(|_| PutErr::Io)?;
        private_dir(&self.root.join(user)).map_err(|_| PutErr::Io)?;
        private_dir(&self.server_dir(user, server)).map_err(|_| PutErr::Io)?;
        private_dir(&dir).map_err(|_| PutErr::Io)?;
        let tmp = dir.join(format!(".{}.tmp", at));
        let write = || -> std::io::Result<()> {
            use std::io::Write;
            let mut opts = std::fs::OpenOptions::new();
            opts.write(true).create(true).truncate(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            let mut f = opts.open(&tmp)?;
            f.write_all(&data)?;
            f.sync_all()?;
            std::fs::rename(&tmp, dir.join(at.to_string()))
        };
        if write().is_err() {
            let _ = std::fs::remove_file(&tmp);
            return Err(PutErr::Io);
        }
        for old in &drop {
            let _ = std::fs::remove_file(dir.join(old.to_string()));
        }
        Ok((at, drop, self.used(user, server, lim)))
    }

    pub fn get(&self, user: &str, server: &str, file: &str, at: u64) -> Option<Vec<u8>> {
        std::fs::read(self.server_dir(user, server).join(file).join(at.to_string())).ok()
    }

    pub fn delete(&self, user: &str, server: &str, file: Option<&str>, at: Option<u64>) -> std::io::Result<()> {
        let _g = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let dir = self.server_dir(user, server);
        let gone = |r: std::io::Result<()>| match r {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
        match (file, at) {
            (Some(f), Some(a)) => {
                gone(std::fs::remove_file(dir.join(f).join(a.to_string())))?;
                let _ = std::fs::remove_dir(dir.join(f));
                Ok(())
            }
            (Some(f), None) => gone(std::fs::remove_dir_all(dir.join(f))),
            _ => gone(std::fs::remove_dir_all(dir)),
        }
    }

    pub fn wipe(&self, user: &str) -> std::io::Result<()> {
        let _g = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        match std::fs::remove_dir_all(self.root.join(user)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn not_saved() -> ApiErr {
    ApiErr(StatusCode::INTERNAL_SERVER_ERROR, "not_saved")
}

fn used_json(u: Usage) -> Value {
    json!({ "files": u.files, "bytes": u.bytes })
}

fn limits_json(plan: &str, lim: Limits, u: Usage) -> Value {
    json!({ "plan": plan, "files": lim.files, "keep": lim.keep, "bytes": lim.bytes, "scope": if lim.per_server { "server" } else { "account" }, "used": used_json(u) })
}

fn ids(server: &str, file: Option<&str>) -> Api<()> {
    if !valid_id(server) || file.is_some_and(|f| !valid_id(f)) {
        return Err(bad("bad_id"));
    }
    Ok(())
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Api<T> {
    tokio::task::spawn_blocking(f).await.map_err(|_| not_saved())
}

#[derive(Deserialize)]
pub struct ListReq {
    id: String,
}

pub async fn list(State(app): State<Shared>, headers: HeaderMap, Json(req): Json<ListReq>) -> Api<Json<Value>> {
    app.check_post_origin(&headers)?;
    let (_, user) = app.require(&headers)?;
    ids(&req.id, None)?;
    let (plan, lim) = app.host.snapshots(&user);
    let lim = lim.capped(app.versions.cap);
    let a = app.clone();
    let (files, used) = blocking(move || (a.versions.list(&user, &req.id), a.versions.usage(&user, &req.id, lim))).await?;
    let mut out = Map::new();
    for (f, v) in files {
        out.insert(f, json!(v.into_iter().map(|(s, m)| json!([s.at, s.size, codec::b64(&m)])).collect::<Vec<_>>()));
    }
    let mut v = limits_json(plan, lim, used);
    v["list"] = Value::Object(out);
    Ok(Json(v))
}

#[derive(Deserialize)]
pub struct PutReq {
    id: String,
    file: String,
    at: u64,
    meta: String,
    blob: String,
}

pub async fn put(State(app): State<Shared>, headers: HeaderMap, Json(req): Json<PutReq>) -> Api<Json<Value>> {
    app.check_post_origin(&headers)?;
    let (_, user) = app.require(&headers)?;
    ids(&req.id, Some(&req.file))?;
    if !valid_at(req.at, now_ms()) {
        return Err(bad("bad_time"));
    }
    let meta = codec::unb64(&req.meta).ok_or(bad("bad_blob"))?;
    let blob = codec::unb64(&req.blob).ok_or(bad("bad_blob"))?;
    if !valid_sizes(meta.len(), blob.len()) {
        return Err(bad("bad_blob"));
    }
    let (_, lim) = app.host.snapshots(&user);
    let lim = lim.capped(app.versions.cap);
    let a = app.clone();
    let done = blocking(move || a.versions.put(&user, &req.id, &req.file, req.at, lim, &meta, &blob)).await?;
    match done {
        Ok((at, dropped, used)) => Ok(Json(json!({ "ok": true, "at": at, "dropped": dropped, "used": used_json(used) }))),
        Err(PutErr::Full(Full::Closed)) => Err(bad(Full::Closed.code())),
        Err(PutErr::Full(f)) => Err(ApiErr(StatusCode::CONFLICT, f.code())),
        Err(PutErr::Io) => Err(not_saved()),
    }
}

#[derive(Deserialize)]
pub struct GetReq {
    id: String,
    file: String,
    at: u64,
}

pub async fn get(State(app): State<Shared>, headers: HeaderMap, Json(req): Json<GetReq>) -> Api<Json<Value>> {
    app.check_post_origin(&headers)?;
    let (_, user) = app.require(&headers)?;
    ids(&req.id, Some(&req.file))?;
    let a = app.clone();
    let raw = blocking(move || a.versions.get(&user, &req.id, &req.file, req.at)).await?.ok_or(ApiErr(StatusCode::NOT_FOUND, "gone"))?;
    let (meta, blob) = unpack(&raw).ok_or(ApiErr(StatusCode::NOT_FOUND, "gone"))?;
    Ok(Json(json!({ "meta": codec::b64(meta), "blob": codec::b64(blob) })))
}

#[derive(Deserialize)]
pub struct DeleteReq {
    id: String,
    file: Option<String>,
    at: Option<u64>,
}

pub async fn delete(State(app): State<Shared>, headers: HeaderMap, Json(req): Json<DeleteReq>) -> Api<Json<Value>> {
    app.check_post_origin(&headers)?;
    let (_, user) = app.require(&headers)?;
    ids(&req.id, req.file.as_deref())?;
    if req.at.is_some() && req.file.is_none() {
        return Err(bad("bad_id"));
    }
    let (_, lim) = app.host.snapshots(&user);
    let lim = lim.capped(app.versions.cap);
    let a = app.clone();
    let used = blocking(move || {
        a.versions.delete(&user, &req.id, req.file.as_deref(), req.at).map(|_| a.versions.usage(&user, &req.id, lim))
    })
    .await?
    .map_err(|_| not_saved())?;
    Ok(Json(json!({ "ok": true, "used": used_json(used) })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(list: &[(u64, u64)]) -> Vec<Stored> {
        list.iter().map(|&(at, size)| Stored { at, size }).collect()
    }

    fn scratch(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join("orbit-versions-unit").join(format!("{}-{}", std::process::id(), name));
        let _ = std::fs::remove_dir_all(&p);
        p
    }

    const T: u64 = 1_700_000_000_000;

    #[test]
    fn plans_have_their_limits() {
        assert_eq!(limits("free"), Limits { files: 0, keep: 1, bytes: 0, per_server: false });
        assert!(!limits("free").stores());
        assert!(!limits("nonsense").stores());
        assert_eq!(limits("plus"), Limits { files: 100, keep: 10, bytes: 50 * MIB, per_server: false });
        assert_eq!(limits("pro"), Limits { files: 1000, keep: 25, bytes: 500 * MIB, per_server: false });
        assert_eq!(limits("business"), Limits { files: 1000, keep: 25, bytes: 500 * MIB, per_server: true });
        assert_eq!(limits("pro").capped(Some(3)).keep, 3);
        assert_eq!(limits("plus").capped(Some(50)).keep, 10);
        assert_eq!(limits("pro").capped(Some(0)).keep, 1);
        assert_eq!(limits("pro").capped(None).keep, 25);
    }

    #[test]
    fn ids_times_and_sizes_are_checked() {
        assert!(valid_id("sAbc123xyz_-9"));
        assert!(valid_id("fAAAAAAAAAAAAAAAA"));
        for bad in ["", "short", "../../etc", "a/b/c/d/e/f", "abc.defgh", "with space x", &"x".repeat(65), "ünïcödeee"] {
            assert!(!valid_id(bad), "{bad}");
        }
        assert!(valid_at(T, T));
        assert!(valid_at(T + AHEAD_MS, T));
        assert!(!valid_at(T + AHEAD_MS + 1, T));
        assert!(!valid_at(1000, T));
        assert!(!valid_sizes(10, 100));
        assert!(!valid_sizes(100, 10));
        assert!(valid_sizes(MIN_SEALED, MIN_SEALED));
        assert!(valid_sizes(MAX_META, MAX_BLOB));
        assert!(!valid_sizes(MAX_META + 1, 100));
        assert!(!valid_sizes(100, MAX_BLOB + 1));
    }

    #[test]
    fn usage_counts_files_with_versions_and_their_bytes() {
        assert_eq!(usage(&[]), Usage::default());
        assert_eq!(usage(&[v(&[(1, 10), (2, 20)]), v(&[]), v(&[(3, 5)])]), Usage { files: 2, bytes: 35 });
    }

    #[test]
    fn the_oldest_versions_past_the_count_are_dropped() {
        let lim = limits("pro").capped(Some(3));
        let file = v(&[(T + 2, 10), (T, 10), (T + 1, 10)]);
        assert_eq!(admit(lim, Usage { files: 1, bytes: 30 }, &file, 10), Ok(vec![T]));
        assert_eq!(admit(lim, Usage { files: 1, bytes: 20 }, &file[..2], 10), Ok(vec![]));
        let many = v(&(0..30).map(|i| (T + i, 1)).collect::<Vec<_>>());
        let gone = admit(limits("plus"), Usage { files: 1, bytes: 30 }, &many, 1).unwrap();
        assert_eq!(gone, (0..21).map(|i| T + i).collect::<Vec<_>>());
    }

    #[test]
    fn full_plans_refuse_with_a_distinct_reason() {
        let plus = limits("plus");
        assert_eq!(admit(limits("free"), Usage::default(), &[], 10), Err(Full::Closed));
        assert_eq!(admit(plus, Usage { files: 100, bytes: 100 }, &[], 10), Err(Full::Files));
        assert_eq!(admit(plus, Usage { files: 100, bytes: 100 }, &v(&[(T, 1)]), 10), Ok(vec![]));
        assert_eq!(admit(plus, Usage { files: 1, bytes: 50 * MIB - 5 }, &v(&[(T, 1)]), 10), Err(Full::Space));
        assert_eq!(admit(plus, Usage { files: 1, bytes: 50 * MIB - 10 }, &v(&[(T, 1)]), 10), Ok(vec![]));
        let lim = plus.capped(Some(1));
        assert_eq!(admit(lim, Usage { files: 1, bytes: 50 * MIB }, &v(&[(T, 100)]), 50), Ok(vec![T]));
        assert_eq!(Full::Files.code(), "history_files");
        assert_eq!(Full::Space.code(), "history_space");
        assert_eq!(Full::Closed.code(), "plan_limit");
    }

    #[test]
    fn a_taken_time_moves_to_the_next_free_one() {
        let file = v(&[(T, 1), (T + 1, 1)]);
        assert_eq!(slot(&file, T), T + 2);
        assert_eq!(slot(&file, T + 5), T + 5);
    }

    #[test]
    fn packing_keeps_meta_and_blob_apart() {
        let raw = pack(b"meta", b"blob bytes");
        assert_eq!(unpack(&raw), Some((&b"meta"[..], &b"blob bytes"[..])));
        assert_eq!(unpack(&[0, 9, 1]), None);
        assert_eq!(unpack(&[]), None);
    }

    #[test]
    fn the_store_enforces_limits_per_account_or_per_server() {
        let root = scratch("store");
        let s = Store::new(root.clone(), Some(2));
        let meta = vec![7u8; 40];
        let blob = vec![9u8; 100];
        let lim = s.limits("pro");
        assert_eq!(lim.keep, 2);
        let (a1, d1, _) = s.put("user0001", "server01", "file0001", T, lim, &meta, &blob).ok().unwrap();
        let (a2, _, _) = s.put("user0001", "server01", "file0001", T, lim, &meta, &blob).ok().unwrap();
        assert_eq!((a1, a2, d1.len()), (T, T + 1, 0));
        let (_, d3, used) = s.put("user0001", "server01", "file0001", T + 10, lim, &meta, &blob).ok().unwrap();
        assert_eq!(d3, vec![T]);
        assert_eq!(used, Usage { files: 1, bytes: 2 * (2 + 140) });
        let list = s.list("user0001", "server01");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].1.iter().map(|(x, m)| (x.at, m.len())).collect::<Vec<_>>(), vec![(T + 10, 40), (T + 1, 40)]);
        let raw = s.get("user0001", "server01", "file0001", T + 1).unwrap();
        assert_eq!(unpack(&raw), Some((&meta[..], &blob[..])));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let m = std::fs::metadata(root.join("user0001/server01/file0001").join((T + 1).to_string())).unwrap().permissions().mode();
            assert_eq!(m & 0o777, 0o600);
            let d = std::fs::metadata(root.join("user0001/server01")).unwrap().permissions().mode();
            assert_eq!(d & 0o777, 0o700);
        }
        let one = Limits { files: 1, keep: 2, bytes: MIB, per_server: false };
        assert!(matches!(s.put("user0001", "server02", "file0002", T, one, &meta, &blob), Err(PutErr::Full(Full::Files))));
        let per = Limits { per_server: true, ..one };
        assert!(s.put("user0001", "server02", "file0002", T, per, &meta, &blob).is_ok());
        assert!(s.put("user0002", "server01", "file0001", T, one, &meta, &blob).is_ok());
        assert_eq!(s.usage("user0001", "server01", one).files, 2);
        assert_eq!(s.usage("user0001", "server01", per).files, 1);
        s.delete("user0001", "server01", Some("file0001"), Some(T + 1)).unwrap();
        assert_eq!(s.list("user0001", "server01")[0].1.len(), 1);
        s.delete("user0001", "server02", None, None).unwrap();
        assert!(!root.join("user0001/server02").exists());
        s.delete("user0001", "server09", None, None).unwrap();
        s.wipe("user0001").unwrap();
        assert!(!root.join("user0001").exists());
        assert!(root.join("user0002/server01/file0001").exists());
        s.wipe("user0001").unwrap();
        let _ = std::fs::remove_dir_all(&root);
    }
}
