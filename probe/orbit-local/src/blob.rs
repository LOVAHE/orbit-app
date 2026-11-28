use std::collections::HashMap;
use std::time::{Duration, Instant};

pub const TTL: Duration = Duration::from_secs(300);
pub const MAX_HELD: usize = 256 * 1024 * 1024;

pub struct Blob {
    pub name: String,
    pub kind: String,
    pub bytes: axum::body::Bytes,
    at: Instant,
}

pub struct Blobs {
    held: HashMap<String, Blob>,
    ttl: Duration,
    cap: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    TooBig,
    Full,
}

impl Blobs {
    pub fn new(ttl: Duration, cap: usize) -> Blobs {
        Blobs { held: HashMap::new(), ttl, cap }
    }

    pub fn sweep(&mut self) {
        let ttl = self.ttl;
        self.held.retain(|_, b| b.at.elapsed() < ttl);
    }

    pub fn size(&self) -> usize {
        self.held.values().map(|b| b.bytes.len()).sum()
    }

    pub fn put(&mut self, id: String, name: String, kind: String, bytes: impl Into<axum::body::Bytes>) -> Result<(), Refused> {
        let bytes = bytes.into();
        if bytes.len() > self.cap {
            return Err(Refused::TooBig);
        }
        self.sweep();
        if self.size() + bytes.len() > self.cap {
            return Err(Refused::Full);
        }
        self.held.insert(id, Blob { name, kind, bytes, at: Instant::now() });
        Ok(())
    }

    pub fn take(&mut self, id: &str) -> Option<Blob> {
        self.sweep();
        self.held.remove(id)
    }
}

pub fn file_name(raw: Option<&str>) -> String {
    let decoded = raw.map(percent_decode).unwrap_or_default();
    let clean: String = decoded.chars().filter(|c| !c.is_control() && !matches!(c, '/' | '\\')).take(200).collect();
    let clean = clean.trim().trim_start_matches('.').to_string();
    if clean.is_empty() {
        "download".to_string()
    } else {
        clean
    }
}

fn percent_decode(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        match (b[i], b.get(i + 1).and_then(|c| hex(*c)), b.get(i + 2).and_then(|c| hex(*c))) {
            (b'%', Some(h), Some(l)) => {
                out.push((h * 16 + l) as u8);
                i += 3;
            }
            (c, _, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn disposition(name: &str) -> String {
    let plain: String = name.chars().map(|c| if c.is_ascii_graphic() && c != '"' && c != '%' || c == ' ' { c } else { '_' }).collect();
    let encoded: String = name.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    format!("attachment; filename=\"{plain}\"; filename*=UTF-8''{encoded}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blob_is_read_once() {
        let mut b = Blobs::new(TTL, 1024);
        b.put("a".into(), "x.txt".into(), "text/plain".into(), b"hello".to_vec()).unwrap();
        let got = b.take("a").unwrap();
        assert_eq!((got.name.as_str(), got.kind.as_str(), &got.bytes[..]), ("x.txt", "text/plain", &b"hello"[..]));
        assert!(b.take("a").is_none());
        assert!(b.take("nothing").is_none());
    }

    #[test]
    fn a_blob_expires() {
        let mut b = Blobs::new(Duration::from_millis(30), 1024);
        b.put("a".into(), "x".into(), "y".into(), vec![1; 10]).unwrap();
        std::thread::sleep(Duration::from_millis(60));
        assert!(b.take("a").is_none());
        assert_eq!(b.size(), 0);
    }

    #[test]
    fn the_store_holds_at_most_its_cap_and_frees_room_as_blobs_go() {
        let mut b = Blobs::new(TTL, 100);
        assert_eq!(b.put("big".into(), "x".into(), "y".into(), vec![0; 101]), Err(Refused::TooBig));
        b.put("a".into(), "x".into(), "y".into(), vec![0; 60]).unwrap();
        assert_eq!(b.put("b".into(), "x".into(), "y".into(), vec![0; 41]), Err(Refused::Full));
        b.put("c".into(), "x".into(), "y".into(), vec![0; 40]).unwrap();
        assert!(b.take("a").is_some());
        b.put("d".into(), "x".into(), "y".into(), vec![0; 60]).unwrap();
        assert_eq!(b.size(), 100);
    }

    #[test]
    fn names_are_cleaned_and_carried_in_both_forms() {
        assert_eq!(file_name(Some("%E6%97%A5%E5%BF%97.txt")), "日志.txt");
        assert_eq!(file_name(Some("../../etc/passwd")), "etcpasswd");
        assert_eq!(file_name(Some("")), "download");
        assert_eq!(file_name(None), "download");
        assert_eq!(disposition("日志 a.txt"), "attachment; filename=\"__ a.txt\"; filename*=UTF-8''%E6%97%A5%E5%BF%97%20a.txt");
    }
}
