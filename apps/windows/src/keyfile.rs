use std::fs;
use std::io;
use std::path::Path;

const MAGIC: &[u8; 4] = b"ORBK";
const VERSION: u8 = 1;
const MAX_FILE: u64 = 64 * 1024;

pub trait Protector {
    fn protect(&self, plain: &[u8]) -> io::Result<Vec<u8>>;
    fn unprotect(&self, sealed: &[u8]) -> io::Result<Vec<u8>>;
}

#[derive(Debug, PartialEq, Eq)]
pub enum DataKey {
    Ready([u8; 32]),
    Lost,
}

pub fn encode(sealed: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(sealed.len() + 5);
    out.extend_from_slice(MAGIC);
    out.push(VERSION);
    out.extend_from_slice(sealed);
    out
}

pub fn decode(bytes: &[u8]) -> Option<&[u8]> {
    let rest = bytes.strip_prefix(MAGIC.as_slice())?;
    let (&version, sealed) = rest.split_first()?;
    (version == VERSION && !sealed.is_empty()).then_some(sealed)
}

pub fn has_data(data_dir: &Path) -> bool {
    data_dir.join("state.json").exists()
        || fs::read_dir(data_dir.join("versions")).is_ok_and(|mut entries| entries.next().is_some())
}

pub fn load_or_create(
    path: &Path,
    data_exists: bool,
    protector: &dyn Protector,
    fresh: impl FnOnce() -> [u8; 32],
) -> io::Result<DataKey> {
    match read(path, protector) {
        Ok(Some(key)) => return Ok(DataKey::Ready(key)),
        Ok(None) | Err(_) if data_exists => return Ok(DataKey::Lost),
        _ => {}
    }
    let key = fresh();
    write(path, &key, protector)?;
    Ok(DataKey::Ready(key))
}

fn read(path: &Path, protector: &dyn Protector) -> io::Result<Option<[u8; 32]>> {
    let meta = match fs::metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    if !meta.is_file() || meta.len() > MAX_FILE {
        return Ok(None);
    }
    let bytes = fs::read(path)?;
    let Some(sealed) = decode(&bytes) else {
        return Ok(None);
    };
    let plain = protector.unprotect(sealed)?;
    Ok(<[u8; 32]>::try_from(plain.as_slice()).ok())
}

fn write(path: &Path, key: &[u8; 32], protector: &dyn Protector) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let sealed = protector.protect(key)?;
    let staging = path.with_extension("new");
    fs::write(&staging, encode(&sealed))?;
    fs::rename(&staging, path).inspect_err(|_| {
        let _ = fs::remove_file(&staging);
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::path::PathBuf;

    struct Xor(u8, Cell<bool>);

    impl Protector for Xor {
        fn protect(&self, plain: &[u8]) -> io::Result<Vec<u8>> {
            Ok(plain.iter().map(|b| b ^ self.0).chain([self.0]).collect())
        }

        fn unprotect(&self, sealed: &[u8]) -> io::Result<Vec<u8>> {
            if self.1.get() || sealed.last() != Some(&self.0) {
                return Err(io::Error::other("cannot unprotect"));
            }
            Ok(sealed[..sealed.len() - 1]
                .iter()
                .map(|b| b ^ self.0)
                .collect())
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("orbit-keyfile-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn format_round_trips() {
        assert_eq!(decode(&encode(b"sealed")), Some(b"sealed".as_slice()));
        assert_eq!(decode(b"ORBK\x01"), None);
        assert_eq!(decode(b"ORBK\x02abc"), None);
        assert_eq!(decode(b"XXXX\x01abc"), None);
    }

    #[test]
    fn creates_once_then_reads_back() {
        let dir = scratch("create");
        let path = dir.join("data.key");
        let p = Xor(0x5a, Cell::new(false));
        let first = load_or_create(&path, false, &p, || [7u8; 32]).unwrap();
        assert_eq!(first, DataKey::Ready([7u8; 32]));
        let raw = fs::read(&path).unwrap();
        assert!(raw.starts_with(b"ORBK\x01"));
        assert!(!raw.windows(32).any(|w| w == [7u8; 32]));
        let again =
            load_or_create(&path, true, &p, || panic!("must not create a second key")).unwrap();
        assert_eq!(again, DataKey::Ready([7u8; 32]));
        assert!(!dir.join("data.new").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn lost_key_with_data_is_reported() {
        let dir = scratch("lost");
        let path = dir.join("data.key");
        let p = Xor(1, Cell::new(false));
        assert_eq!(
            load_or_create(&path, true, &p, || [1u8; 32]).unwrap(),
            DataKey::Lost
        );
        assert!(!path.exists());
        load_or_create(&path, false, &p, || [2u8; 32]).unwrap();
        p.1.set(true);
        assert_eq!(
            load_or_create(&path, true, &p, || [3u8; 32]).unwrap(),
            DataKey::Lost
        );
        fs::write(&path, b"garbage").unwrap();
        p.1.set(false);
        assert_eq!(
            load_or_create(&path, true, &p, || [3u8; 32]).unwrap(),
            DataKey::Lost
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn unreadable_key_without_data_is_replaced() {
        let dir = scratch("replace");
        let path = dir.join("data.key");
        fs::write(&path, b"garbage").unwrap();
        let p = Xor(9, Cell::new(false));
        assert_eq!(
            load_or_create(&path, false, &p, || [4u8; 32]).unwrap(),
            DataKey::Ready([4u8; 32])
        );
        assert_eq!(
            load_or_create(&path, true, &p, || [5u8; 32]).unwrap(),
            DataKey::Ready([4u8; 32])
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn data_presence() {
        let dir = scratch("data");
        assert!(!has_data(&dir));
        fs::write(dir.join("port"), "4000").unwrap();
        assert!(!has_data(&dir));
        fs::create_dir(dir.join("versions")).unwrap();
        assert!(!has_data(&dir));
        fs::write(dir.join("versions").join("x"), "1").unwrap();
        assert!(has_data(&dir));
        fs::remove_dir_all(dir.join("versions")).unwrap();
        fs::write(dir.join("state.json"), "{}").unwrap();
        assert!(has_data(&dir));
        fs::remove_dir_all(&dir).unwrap();
    }
}
