use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use hkdf::Hkdf;
use p256::ecdh::diffie_hellman;
use p256::elliptic_curve::sec1::ToEncodedPoint;
use p256::{PublicKey, SecretKey};
use sha2::Sha256;
use std::collections::HashSet;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const CONNECT: &[u8] = b"orbit connect v1";
pub const MONITOR_CHECK: &[u8] = b"orbit monitor check v1";
pub const MONITOR_WATCH: &[u8] = b"orbit monitor watch v1";
pub const ACT: &[u8] = b"orbit act v1";

const ROTATE: Duration = Duration::from_secs(3600);
const SEEN_MAX: usize = 200_000;

struct Gen {
    secret: SecretKey,
    public: Vec<u8>,
    seen: HashSet<Vec<u8>>,
}

impl Gen {
    fn new() -> Self {
        let secret = SecretKey::random(&mut rand::rngs::OsRng);
        let public = secret.public_key().to_encoded_point(false).as_bytes().to_vec();
        Self { secret, public, seen: HashSet::new() }
    }

    fn open(&self, info: &[u8], epk: &[u8], iv: &[u8], ct: &[u8], aad: &[u8]) -> Option<Vec<u8>> {
        if iv.len() != 12 {
            return None;
        }
        let peer = PublicKey::from_sec1_bytes(epk).ok()?;
        let shared = diffie_hellman(self.secret.to_nonzero_scalar(), peer.as_affine());
        let mut salt = epk.to_vec();
        salt.extend_from_slice(&self.public);
        let mut key = [0u8; 32];
        Hkdf::<Sha256>::new(Some(&salt), shared.raw_secret_bytes())
            .expand(info, &mut key)
            .ok()?;
        Aes256Gcm::new_from_slice(&key)
            .ok()?
            .decrypt(Nonce::from_slice(iv), Payload { msg: ct, aad })
            .ok()
    }
}

struct Keys {
    current: Gen,
    previous: Option<Gen>,
    born: Instant,
}

impl Keys {
    fn rotate(&mut self) {
        self.previous = Some(std::mem::replace(&mut self.current, Gen::new()));
        self.born = Instant::now();
    }
}

pub struct BoxKey {
    keys: Mutex<Keys>,
    every: Duration,
    cap: usize,
}

impl BoxKey {
    pub fn generate() -> Self {
        Self::rotating(ROTATE)
    }

    fn rotating(every: Duration) -> Self {
        Self { keys: Mutex::new(Keys { current: Gen::new(), previous: None, born: Instant::now() }), every, cap: SEEN_MAX }
    }

    fn keys(&self) -> std::sync::MutexGuard<'_, Keys> {
        let mut k = self.keys.lock().unwrap_or_else(|e| e.into_inner());
        if k.born.elapsed() >= self.every {
            k.rotate();
        }
        k
    }

    pub fn public(&self) -> Vec<u8> {
        self.keys().current.public.clone()
    }

    pub fn open(&self, info: &[u8], epk: &[u8], iv: &[u8], ct: &[u8], aad: &[u8]) -> Option<Vec<u8>> {
        let mut k = self.keys();
        let Keys { current, previous, .. } = &mut *k;
        let mut full = false;
        let mut got = None;
        for (gen, now) in [(Some(current), true), (previous.as_mut(), false)] {
            let Some(gen) = gen else { continue };
            if let Some(plain) = gen.open(info, epk, iv, ct, aad) {
                if !now && gen.seen.len() >= self.cap {
                    break;
                }
                if gen.seen.insert(epk.to_vec()) {
                    full = now && gen.seen.len() >= self.cap;
                    got = Some(plain);
                }
                break;
            }
        }
        if full {
            k.rotate();
        }
        got
    }
}

#[cfg(any(test, feature = "testing"))]
pub mod tests {
    use super::*;

    pub fn seal(to: &[u8], info: &[u8], aad: &[u8], msg: &[u8]) -> (Vec<u8>, [u8; 12], Vec<u8>) {
        let eph = SecretKey::random(&mut rand::rngs::OsRng);
        let epk = eph.public_key().to_encoded_point(false).as_bytes().to_vec();
        let peer = PublicKey::from_sec1_bytes(to).unwrap();
        let shared = diffie_hellman(eph.to_nonzero_scalar(), peer.as_affine());
        let mut salt = epk.clone();
        salt.extend_from_slice(to);
        let mut key = [0u8; 32];
        Hkdf::<Sha256>::new(Some(&salt), shared.raw_secret_bytes()).expand(info, &mut key).unwrap();
        let iv = [7u8; 12];
        let ct = Aes256Gcm::new_from_slice(&key).unwrap().encrypt(Nonce::from_slice(&iv), Payload { msg, aad }).unwrap();
        (epk, iv, ct)
    }

    #[test]
    fn purpose_binds_the_endpoint() {
        let k = BoxKey::generate();
        let (epk, iv, ct) = seal(&k.public(), CONNECT, b"u1", b"{}");
        assert_eq!(k.open(CONNECT, &epk, &iv, &ct, b"u1").as_deref(), Some(&b"{}"[..]));
        assert!(k.open(MONITOR_WATCH, &epk, &iv, &ct, b"u1").is_none());
        assert!(k.open(MONITOR_CHECK, &epk, &iv, &ct, b"u1").is_none());
        assert!(k.open(CONNECT, &epk, &iv, &ct, b"u2").is_none());
        let (epk, iv, ct) = seal(&k.public(), MONITOR_WATCH, b"u1", b"{}");
        assert!(k.open(MONITOR_WATCH, &epk, &iv, &ct, b"u1").is_some());
        assert!(k.open(CONNECT, &epk, &iv, &ct, b"u1").is_none());
    }

    #[test]
    fn a_sealed_request_opens_once() {
        let k = BoxKey::generate();
        let (epk, iv, ct) = seal(&k.public(), CONNECT, b"u1", b"{\"host\":\"h\"}");
        assert!(k.open(CONNECT, &epk, &iv, &ct, b"u2").is_none());
        assert!(k.open(CONNECT, &epk, &iv, &ct, b"u1").is_some());
        assert!(k.open(CONNECT, &epk, &iv, &ct, b"u1").is_none());
        let (epk2, iv2, ct2) = seal(&k.public(), CONNECT, b"u1", b"{}");
        assert!(k.open(CONNECT, &epk2, &iv2, &ct2, b"u1").is_some());
    }

    #[test]
    fn the_key_rotates_and_the_previous_one_still_opens_once() {
        let k = BoxKey::rotating(Duration::from_millis(40));
        let first = k.public();
        let (epk, iv, ct) = seal(&first, CONNECT, b"u1", b"{}");
        let (epk2, iv2, ct2) = seal(&first, CONNECT, b"u1", b"{}");
        assert!(k.open(CONNECT, &epk, &iv, &ct, b"u1").is_some());
        std::thread::sleep(Duration::from_millis(50));
        assert_ne!(k.public(), first);
        assert!(k.open(CONNECT, &epk, &iv, &ct, b"u1").is_none());
        assert!(k.open(CONNECT, &epk2, &iv2, &ct2, b"u1").is_some());
        let (epk3, iv3, ct3) = seal(&first, CONNECT, b"u1", b"{}");
        std::thread::sleep(Duration::from_millis(50));
        let _ = k.public();
        assert!(k.open(CONNECT, &epk3, &iv3, &ct3, b"u1").is_none());
    }

    #[test]
    fn a_full_previous_key_takes_nothing_new() {
        let k = BoxKey { cap: 3, ..BoxKey::rotating(Duration::from_secs(3600)) };
        let first = k.public();
        let early = seal(&first, CONNECT, b"u1", b"{}");
        assert!(k.open(CONNECT, &early.0, &early.1, &early.2, b"u1").is_some());
        k.keys.lock().unwrap().rotate();
        assert_ne!(k.public(), first);
        let late: Vec<_> = (0..3).map(|_| seal(&first, CONNECT, b"u1", b"{}")).collect();
        assert!(k.open(CONNECT, &late[0].0, &late[0].1, &late[0].2, b"u1").is_some());
        assert!(k.open(CONNECT, &late[1].0, &late[1].1, &late[1].2, b"u1").is_some());
        assert!(k.open(CONNECT, &late[2].0, &late[2].1, &late[2].2, b"u1").is_none());
        assert!(k.open(CONNECT, &early.0, &early.1, &early.2, b"u1").is_none());
        assert_eq!(k.keys.lock().unwrap().previous.as_ref().unwrap().seen.len(), 3);
        let fresh = seal(&k.public(), CONNECT, b"u1", b"{}");
        assert!(k.open(CONNECT, &fresh.0, &fresh.1, &fresh.2, b"u1").is_some());
    }
}
