use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::{engine::general_purpose::STANDARD, Engine};
use hkdf::Hkdf;
use rand::RngCore;
use sha2::Sha256;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

const MAGIC: &[u8; 4] = b"ORBX";
const VERSION: u8 = 1;
const HEAD: usize = 5;
const NONCE: usize = 12;

static KEY: OnceLock<[u8; 32]> = OnceLock::new();
static KEY_FROM: OnceLock<String> = OnceLock::new();

fn key() -> &'static [u8; 32] {
    KEY.get_or_init(|| {
        if cfg!(any(test, feature = "testing")) {
            let mut k = [0u8; 32];
            rand::rngs::OsRng.fill_bytes(&mut k);
            k
        } else {
            panic!("the data key is not loaded")
        }
    })
}

fn key_from() -> &'static str {
    KEY_FROM.get().map(String::as_str).unwrap_or("ORBIT_DATA_KEY")
}

fn role_key_with(key: &[u8; 32], role: &str) -> [u8; 32] {
    let mut out = [0u8; 32];
    Hkdf::<Sha256>::new(None, key).expand(format!("orbit data v1 {role}").as_bytes(), &mut out).expect("hkdf");
    out
}

fn aad(role: &str) -> Vec<u8> {
    let mut a = MAGIC.to_vec();
    a.push(VERSION);
    a.extend_from_slice(role.as_bytes());
    a
}

pub fn encrypted(raw: &[u8]) -> bool {
    raw.starts_with(MAGIC)
}

pub fn seal(role: &str, plain: &[u8]) -> Vec<u8> {
    seal_with(key(), role, plain)
}

pub fn seal_with(key: &[u8; 32], role: &str, plain: &[u8]) -> Vec<u8> {
    let mut nonce = [0u8; NONCE];
    rand::rngs::OsRng.fill_bytes(&mut nonce);
    let ct = Aes256Gcm::new_from_slice(&role_key_with(key, role)).expect("key").encrypt(Nonce::from_slice(&nonce), Payload { msg: plain, aad: &aad(role) }).expect("encrypt");
    let mut out = MAGIC.to_vec();
    out.push(VERSION);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ct);
    out
}

pub fn open(role: &str, raw: &[u8]) -> Option<Vec<u8>> {
    if raw.len() < HEAD + NONCE + 16 || !encrypted(raw) || raw[4] != VERSION {
        return None;
    }
    open_with(key(), role, raw)
}

pub fn open_with(key: &[u8; 32], role: &str, raw: &[u8]) -> Option<Vec<u8>> {
    if raw.len() < HEAD + NONCE + 16 || !encrypted(raw) || raw[4] != VERSION {
        return None;
    }
    Aes256Gcm::new_from_slice(&role_key_with(key, role)).ok()?.decrypt(Nonce::from_slice(&raw[HEAD..HEAD + NONCE]), Payload { msg: &raw[HEAD + NONCE..], aad: &aad(role) }).ok()
}

fn config_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()).map(PathBuf::from).or_else(|| std::env::var_os("HOME").filter(|v| !v.is_empty()).map(|h| PathBuf::from(h).join(".config")))
}

pub fn key_file() -> Option<PathBuf> {
    match std::env::var_os("ORBIT_DATA_KEY_FILE").filter(|v| !v.is_empty()) {
        Some(p) => Some(PathBuf::from(p)),
        None => config_dir().map(|d| d.join("orbit").join("data.key")),
    }
}

fn parse_key(text: &str) -> Option<[u8; 32]> {
    STANDARD.decode(text.trim()).ok()?.try_into().ok()
}

fn sync_dir(dir: &Path) {
    if let Ok(d) = std::fs::File::open(dir) {
        let _ = d.sync_all();
    }
}

fn within(path: &Path, dir: &Path) -> bool {
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let d = canon(dir);
    let p = match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => canon(parent).join(name),
        _ => path.to_path_buf(),
    };
    p.starts_with(&d)
}

pub fn has_encrypted(files: &[PathBuf]) -> bool {
    files.iter().flat_map(|f| [f.clone(), backup_of(f)]).any(|f| std::fs::read(&f).is_ok_and(|raw| encrypted(&raw)))
}

pub fn load_key(data: &Path, files: &[PathBuf]) -> Result<(), String> {
    if let Some(text) = std::env::var("ORBIT_DATA_KEY").ok().filter(|v| !v.trim().is_empty()) {
        let k = parse_key(&text).ok_or("ORBIT_DATA_KEY is not 32 bytes of base64")?;
        let _ = KEY.set(k);
        let _ = KEY_FROM.set("ORBIT_DATA_KEY".into());
        return Ok(());
    }
    let file = key_file().ok_or("there is no XDG_CONFIG_HOME or HOME to keep the data key in; set ORBIT_DATA_KEY_FILE")?;
    if within(&file, data) {
        return Err(format!("the data key file {} is inside the data directory {}; keep it elsewhere", file.display(), data.display()));
    }
    let k = match std::fs::read_to_string(&file) {
        Ok(text) => parse_key(&text).ok_or_else(|| format!("the data key file {} does not hold 32 bytes of base64", file.display()))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if has_encrypted(files) {
                return Err(format!("the data in {} is encrypted but the key file {} is missing; the data cannot be read without that key", data.display(), file.display()));
            }
            let mut k = [0u8; 32];
            rand::rngs::OsRng.fill_bytes(&mut k);
            let dir = file.parent().ok_or("bad key file path")?;
            private_dir(dir).map_err(|e| format!("{}: {}", dir.display(), e))?;
            let mut o = std::fs::OpenOptions::new();
            o.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                o.mode(0o600);
            }
            let mut f = o.open(&file).map_err(|e| format!("{}: {}", file.display(), e))?;
            f.write_all(format!("{}\n", STANDARD.encode(k)).as_bytes()).and_then(|_| f.sync_all()).map_err(|e| format!("{}: {}", file.display(), e))?;
            sync_dir(dir);
            println!("orbit: created the data key at {}; back it up, without it the stored data cannot be read", file.display());
            k
        }
        Err(e) => return Err(format!("{}: {}", file.display(), e)),
    };
    let _ = KEY.set(k);
    let _ = KEY_FROM.set(file.display().to_string());
    Ok(())
}

pub fn private_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn private_file(path: &Path) -> std::io::Result<std::fs::File> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600).custom_flags(nofollow());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        o.custom_flags(0x0020_0000);
    }
    let f = o.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(f)
}

#[cfg(unix)]
fn nofollow() -> i32 {
    libc::O_NOFOLLOW
}

pub fn backup_of(path: &Path) -> PathBuf {
    path.with_extension("bak")
}

fn temps_of(path: &Path) -> [PathBuf; 2] {
    [path.with_extension("tmp"), path.with_extension("bak.tmp")]
}

pub fn write(path: &Path, role: &str, plain: &[u8], keep: bool) -> std::io::Result<()> {
    write_sealed(path, || seal(role, plain), keep)
}

pub fn write_with(key: &[u8; 32], path: &Path, role: &str, plain: &[u8], keep: bool) -> std::io::Result<()> {
    write_sealed(path, || seal_with(key, role, plain), keep)
}

fn write_sealed(path: &Path, sealed: impl FnOnce() -> Vec<u8>, keep: bool) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    {
        let mut f = private_file(&tmp)?;
        f.write_all(&sealed())?;
        f.sync_all()?;
    }
    if keep && std::fs::read(path).is_ok_and(|raw| encrypted(&raw)) {
        let link = path.with_extension("bak.tmp");
        let _ = std::fs::remove_file(&link);
        if std::fs::hard_link(path, &link).is_ok() {
            std::fs::rename(&link, backup_of(path))?;
        }
    }
    std::fs::rename(&tmp, path)?;
    if let Some(dir) = path.parent() {
        sync_dir(dir);
    }
    Ok(())
}

fn unreadable(what: &str) -> String {
    format!("{} cannot be read with the data key from {}: the key is wrong or the file is damaged, and the data cannot be read without the right key; refusing to start", what, key_from())
}

pub fn load<T: serde::Serialize + serde::de::DeserializeOwned + Default>(path: &Path, role: &str, what: &str) -> T {
    let bak = backup_of(path);
    let raw = match std::fs::read(path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if bak.exists() {
                panic!("{} ({}) is missing but its previous copy {} exists; refusing to start: copy {} to {} to restore the data, or remove {} to start empty", what, path.display(), bak.display(), bak.display(), path.display(), bak.display());
            }
            return T::default();
        }
        Err(e) => panic!("{}: {}", what, e),
    };
    let from_bak = || -> Option<(T, bool)> {
        let b = std::fs::read(&bak).ok()?;
        if encrypted(&b) {
            Some((serde_json::from_slice(&open(role, &b)?).ok()?, false))
        } else {
            Some((serde_json::from_slice(&b).ok()?, true))
        }
    };
    let (value, plain, fell_back) = if encrypted(&raw) {
        match open(role, &raw) {
            Some(p) => match serde_json::from_slice::<T>(&p) {
                Ok(v) => (v, false, false),
                Err(e) => panic!("{} ({}) opens with the data key but its content does not parse ({}); it is not damaged, so it is neither replaced by the previous copy nor rewritten; refusing to start", what, path.display(), e),
            },
            None => match from_bak() {
                Some((v, p)) => (v, p, true),
                None => panic!("{}", unreadable(what)),
            },
        }
    } else {
        match serde_json::from_slice::<T>(&raw) {
            Ok(v) => (v, true, false),
            Err(e) => match from_bak() {
                Some((v, p)) => (v, p, true),
                None => panic!("{} is damaged ({}) and there is no readable previous copy {}; refusing to start with an empty state", what, e, bak.display()),
            },
        }
    };
    if fell_back {
        eprintln!("orbit: WARNING {} is damaged; started from the previous copy {}, changes saved after that copy are lost", what, bak.display());
    }
    if plain || fell_back {
        let text = serde_json::to_vec_pretty(&value).expect("serialize");
        write(path, role, &text, false).unwrap_or_else(|e| panic!("{} could not be rewritten encrypted: {}", what, e));
        if plain {
            println!("orbit: {} is now encrypted at rest", what);
        }
    }
    for t in std::iter::once(bak.clone()).chain(temps_of(path)) {
        if std::fs::read(&t).is_ok_and(|b| t != bak || !encrypted(&b)) {
            let _ = std::fs::remove_file(&t);
        }
    }
    value
}

pub struct Saver {
    seq: AtomicU64,
    written: std::sync::Arc<tokio::sync::Mutex<u64>>,
}

impl Default for Saver {
    fn default() -> Self {
        Self { seq: AtomicU64::new(0), written: std::sync::Arc::new(tokio::sync::Mutex::new(0)) }
    }
}

impl Saver {
    pub fn mark(&self) -> u64 {
        self.seq.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub fn current(&self) -> u64 {
        self.seq.load(Ordering::SeqCst)
    }

    pub async fn commit<F>(&self, path: &Path, role: &'static str, upto: u64, snapshot: F) -> std::io::Result<()>
    where
        F: FnOnce() -> std::io::Result<(u64, Vec<u8>)> + Send + 'static,
    {
        let lock = self.written.clone();
        let p = path.to_path_buf();
        tokio::spawn(async move {
            let mut written = lock.lock_owned().await;
            if *written >= upto {
                return Ok(());
            }
            let seq = tokio::task::spawn_blocking(move || -> std::io::Result<u64> {
                let (seq, bytes) = snapshot()?;
                write(&p, role, &bytes, true)?;
                Ok(seq)
            })
            .await
            .map_err(std::io::Error::other)??;
            *written = (*written).max(seq);
            Ok(())
        })
        .await
        .map_err(std::io::Error::other)?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[derive(serde::Serialize, serde::Deserialize, Default, PartialEq, Debug)]
    struct S {
        n: u32,
        #[serde(default)]
        mail: String,
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("orbit-durable-{}-{}", std::process::id(), name)).join("data");
        private_dir(&dir).unwrap();
        dir
    }

    fn clean(dir: &Path) {
        std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    fn all_bytes(dir: &Path) -> Vec<u8> {
        let mut out = Vec::new();
        for e in std::fs::read_dir(dir).unwrap() {
            out.extend(std::fs::read(e.unwrap().path()).unwrap_or_default());
        }
        out
    }

    fn has(hay: &[u8], needle: &str) -> bool {
        hay.windows(needle.len()).any(|w| w == needle.as_bytes())
    }

    #[test]
    fn files_are_sealed_private_and_a_torn_file_falls_back() {
        let dir = scratch("torn");
        assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
        let path = dir.join("state.json");
        assert_eq!(load::<S>(&path, "state", "state.json"), S::default());
        write(&path, "state", br#"{"n":1,"mail":"planted@example.test"}"#, true).unwrap();
        write(&path, "state", br#"{"n":2,"mail":"planted@example.test"}"#, true).unwrap();
        for f in [&path, &backup_of(&path)] {
            assert_eq!(std::fs::metadata(f).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert!(!has(&all_bytes(&dir), "planted@example.test"));
        assert_eq!(load::<S>(&path, "state", "state.json").n, 2);
        let raw = std::fs::read(&path).unwrap();
        std::fs::write(&path, &raw[..raw.len() - 9]).unwrap();
        assert_eq!(load::<S>(&path, "state", "state.json").n, 1);
        assert_eq!(load::<S>(&path, "state", "state.json").n, 1);
        let victim = dir.join("victim");
        std::fs::write(&victim, b"keep").unwrap();
        std::os::unix::fs::symlink(&victim, path.with_extension("tmp")).unwrap();
        assert!(write(&path, "state", br#"{"n":3}"#, true).is_err());
        assert_eq!(std::fs::read(&victim).unwrap(), b"keep");
        clean(&dir);
    }

    #[test]
    fn a_truncated_file_without_a_good_copy_refuses_with_the_key_named() {
        let dir = scratch("trunc");
        let path = dir.join("state.json");
        write(&path, "state", br#"{"n":1}"#, false).unwrap();
        let raw = std::fs::read(&path).unwrap();
        std::fs::write(&path, &raw[..20]).unwrap();
        let p = path.clone();
        let err = std::panic::catch_unwind(move || load::<S>(&p, "state", "state.json")).unwrap_err();
        let msg = err.downcast_ref::<String>().cloned().unwrap_or_default();
        assert!(msg.contains("cannot be read with the data key") && msg.contains("refusing to start"), "{msg}");
        clean(&dir);
    }

    #[test]
    fn swapped_files_and_a_wrong_key_do_not_open() {
        let sealed = seal("state", br#"{"n":5}"#);
        assert_eq!(open("state", &sealed).as_deref(), Some(&br#"{"n":5}"#[..]));
        assert!(open("watch", &sealed).is_none());
        let mut bad = sealed.clone();
        bad[4] = 9;
        assert!(open("state", &bad).is_none());
        let mut flipped = sealed.clone();
        let last = flipped.len() - 1;
        flipped[last] ^= 1;
        assert!(open("state", &flipped).is_none());
        let other = {
            let mut k = [0u8; 32];
            rand::rngs::OsRng.fill_bytes(&mut k);
            let mut rk = [0u8; 32];
            Hkdf::<Sha256>::new(None, &k).expand(b"orbit data v1 state", &mut rk).unwrap();
            rk
        };
        let wrong = Aes256Gcm::new_from_slice(&other).unwrap().decrypt(Nonce::from_slice(&sealed[HEAD..HEAD + NONCE]), Payload { msg: &sealed[HEAD + NONCE..], aad: &aad("state") });
        assert!(wrong.is_err());
        let dir = scratch("swap");
        let (state, watch) = (dir.join("state.json"), dir.join("watch.json"));
        write(&watch, "watch", br#"{"n":7}"#, false).unwrap();
        std::fs::copy(&watch, &state).unwrap();
        let p = state.clone();
        let err = std::panic::catch_unwind(move || load::<S>(&p, "state", "state.json")).unwrap_err();
        assert!(err.downcast_ref::<String>().is_some_and(|m| m.contains("cannot be read with the data key")));
        clean(&dir);
    }

    #[test]
    fn migration_leaves_no_plaintext_behind() {
        let dir = scratch("migrate");
        let path = dir.join("state.json");
        let plain = br#"{"n":4,"mail":"marker-mail@example.test"}"#;
        std::fs::write(&path, plain).unwrap();
        std::fs::write(backup_of(&path), plain).unwrap();
        std::fs::write(path.with_extension("tmp"), plain).unwrap();
        assert_eq!(load::<S>(&path, "state", "state.json").n, 4);
        assert!(!has(&all_bytes(&dir), "marker-mail"));
        let names: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        assert_eq!(names, ["state.json"]);
        assert_eq!(load::<S>(&path, "state", "state.json").n, 4);
        clean(&dir);
    }

    #[tokio::test]
    async fn a_commit_already_covered_on_disk_takes_no_snapshot() {
        let dir = scratch("saver");
        let path = dir.join("state.json");
        let s = Saver::default();
        let a = s.mark();
        let b = s.mark();
        s.commit(&path, "state", b, move || Ok((b, br#"{"n":2}"#.to_vec()))).await.unwrap();
        s.commit(&path, "state", a, || panic!("snapshot taken for a change already on disk")).await.unwrap();
        assert_eq!(load::<S>(&path, "state", "state.json").n, 2);
        clean(&dir);
    }

    #[derive(serde::Serialize, serde::Deserialize, Default)]
    struct Many {
        ids: Vec<u32>,
    }

    struct Probe {
        disk: std::sync::Mutex<Many>,
        saver: Saver,
        alive: AtomicU64,
        most: AtomicU64,
        taken: AtomicU64,
    }

    impl Probe {
        fn snapshot(self: &std::sync::Arc<Self>, hold: std::time::Duration) -> impl FnOnce() -> std::io::Result<(u64, Vec<u8>)> + Send + 'static {
            let p = self.clone();
            move || {
                let now = p.alive.fetch_add(1, Ordering::SeqCst) + 1;
                p.most.fetch_max(now, Ordering::SeqCst);
                p.taken.fetch_add(1, Ordering::SeqCst);
                let out = {
                    let disk = p.disk.lock().unwrap();
                    (p.saver.current(), serde_json::to_vec(&*disk).unwrap())
                };
                std::thread::sleep(hold);
                p.alive.fetch_sub(1, Ordering::SeqCst);
                Ok(out)
            }
        }

        fn change(&self, id: u32) -> u64 {
            let mut disk = self.disk.lock().unwrap();
            disk.ids.push(id);
            self.saver.mark()
        }
    }

    fn probe() -> std::sync::Arc<Probe> {
        std::sync::Arc::new(Probe { disk: Default::default(), saver: Saver::default(), alive: AtomicU64::new(0), most: AtomicU64::new(0), taken: AtomicU64::new(0) })
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn concurrent_commits_share_one_snapshot_at_a_time() {
        let dir = scratch("group");
        let path = dir.join("state.json");
        let p = probe();
        let n = 100u32;
        let jobs: Vec<_> = (0..n)
            .map(|i| {
                let (p, path) = (p.clone(), path.clone());
                tokio::spawn(async move {
                    let upto = p.change(i);
                    p.saver.commit(&path, "state", upto, p.snapshot(std::time::Duration::from_millis(2))).await
                })
            })
            .collect();
        for j in jobs {
            j.await.unwrap().unwrap();
        }
        let mut ids = load::<Many>(&path, "state", "state.json").ids;
        ids.sort();
        assert_eq!(ids, (0..n).collect::<Vec<_>>());
        assert_eq!(p.most.load(Ordering::SeqCst), 1);
        assert!(p.taken.load(Ordering::SeqCst) < n as u64, "{}", p.taken.load(Ordering::SeqCst));
        clean(&dir);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_dropped_requester_does_not_release_the_writer() {
        let dir = scratch("dropped");
        let path = dir.join("state.json");
        let p = probe();
        let first = p.change(1);
        let slow = p.saver.commit(&path, "state", first, p.snapshot(std::time::Duration::from_millis(300)));
        assert!(tokio::time::timeout(std::time::Duration::from_millis(30), slow).await.is_err());
        let next = p.change(2);
        p.saver.commit(&path, "state", next, p.snapshot(std::time::Duration::ZERO)).await.unwrap();
        assert_eq!(p.most.load(Ordering::SeqCst), 1);
        assert_eq!(load::<Many>(&path, "state", "state.json").ids, [1, 2]);
        assert!(!path.with_extension("tmp").exists());
        clean(&dir);
    }

    #[test]
    fn a_missing_file_beside_its_copy_refuses_to_start() {
        let dir = scratch("missing");
        let path = dir.join("state.json");
        write(&path, "state", br#"{"n":1}"#, true).unwrap();
        write(&path, "state", br#"{"n":2}"#, true).unwrap();
        std::fs::remove_file(&path).unwrap();
        let bak = std::fs::read(backup_of(&path)).unwrap();
        let p = path.clone();
        let err = std::panic::catch_unwind(move || load::<S>(&p, "state", "state.json")).unwrap_err();
        let msg = err.downcast_ref::<String>().cloned().unwrap_or_default();
        assert!(msg.contains("state.json") && msg.contains("state.bak") && msg.contains("refusing to start"), "{msg}");
        assert!(!path.exists());
        assert_eq!(std::fs::read(backup_of(&path)).unwrap(), bak);
        clean(&dir);
    }

    #[test]
    fn a_file_that_opens_but_does_not_parse_is_left_alone() {
        let dir = scratch("noparse");
        let path = dir.join("state.json");
        write(&path, "state", br#"{"n":1}"#, true).unwrap();
        write(&path, "state", br#"{"n":2}"#, true).unwrap();
        std::fs::write(&path, seal("state", br#"{"n":"not a number"}"#)).unwrap();
        let (main, bak) = (std::fs::read(&path).unwrap(), std::fs::read(backup_of(&path)).unwrap());
        let p = path.clone();
        let err = std::panic::catch_unwind(move || load::<S>(&p, "state", "state.json")).unwrap_err();
        let msg = err.downcast_ref::<String>().cloned().unwrap_or_default();
        assert!(msg.contains("does not parse") && msg.contains("refusing to start"), "{msg}");
        assert_eq!(std::fs::read(&path).unwrap(), main);
        assert_eq!(std::fs::read(backup_of(&path)).unwrap(), bak);
        clean(&dir);
    }

    #[test]
    fn the_key_is_parsed_strictly_and_kept_out_of_the_data_directory() {
        let k = [7u8; 32];
        assert_eq!(parse_key(&format!("{}\n", STANDARD.encode(k))), Some(k));
        assert_eq!(parse_key(&STANDARD.encode([1u8; 31])), None);
        assert_eq!(parse_key("not base64"), None);
        let dir = scratch("within");
        assert!(within(&dir.join("data.key"), &dir));
        assert!(!within(&dir.parent().unwrap().join("conf").join("data.key"), &dir));
        clean(&dir);
    }
}
