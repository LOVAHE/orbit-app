use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use hkdf::Hkdf;
use ml_kem::array::Array;
use ml_kem::{Decapsulate, KeyExport, MlKem768};
use p256::ecdh::diffie_hellman;
use p256::elliptic_curve::sec1::ToEncodedPoint;
use p256::{PublicKey, SecretKey};
use rand::RngCore;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

pub const CONNECT: &[u8] = b"orbit connect v1";
pub const MONITOR_CHECK: &[u8] = b"orbit monitor check v1";
pub const MONITOR_WATCH: &[u8] = b"orbit monitor watch v1";
pub const ACT: &[u8] = b"orbit act v1";

const ROTATE: Duration = Duration::from_secs(3600);
const SEEN_MAX: usize = 200_000;
pub const KCT_LEN: usize = 1088;

struct Gen {
    secret: SecretKey,
    public: Vec<u8>,
    pq: ml_kem::DecapsulationKey<MlKem768>,
    pq_public: Vec<u8>,
    pq_hash: [u8; 32],
    seen: HashSet<Vec<u8>>,
}

impl Gen {
    fn new() -> Self {
        let secret = SecretKey::random(&mut rand::rngs::OsRng);
        let public = secret.public_key().to_encoded_point(false).as_bytes().to_vec();
        let mut seed = Zeroizing::new([0u8; 64]);
        rand::rngs::OsRng.fill_bytes(&mut seed[..]);
        let pq = ml_kem::DecapsulationKey::<MlKem768>::from_seed(Array::from(*seed));
        let pq_public = pq.encapsulation_key().to_bytes().to_vec();
        let pq_hash = Sha256::digest(&pq_public).into();
        Self { secret, public, pq, pq_public, pq_hash, seen: HashSet::new() }
    }

    fn open(&self, info: &[u8], epk: &[u8], kct: Option<&[u8]>, iv: &[u8], ct: &[u8], aad: &[u8]) -> Option<Vec<u8>> {
        if iv.len() != 12 || kct.is_some_and(|k| k.len() != KCT_LEN) {
            return None;
        }
        let peer = PublicKey::from_sec1_bytes(epk).ok();
        let shared = peer.map(|p| diffie_hellman(self.secret.to_nonzero_scalar(), p.as_affine()));
        let mut ikm = Zeroizing::new(Vec::with_capacity(64));
        ikm.extend_from_slice(shared.as_ref().map_or(&[0u8; 32][..], |s| s.raw_secret_bytes().as_slice()));
        let mut salt = epk.to_vec();
        salt.extend_from_slice(&self.public);
        if let Some(kct) = kct {
            let c = Array::try_from(kct).ok()?;
            ikm.extend_from_slice(&self.pq.decapsulate(&c));
            salt.extend_from_slice(kct);
            salt.extend_from_slice(&self.pq_hash);
        }
        let mut key = Zeroizing::new([0u8; 32]);
        Hkdf::<Sha256>::new(Some(&salt), &ikm).expand(info, &mut key[..]).ok()?;
        let plain = Aes256Gcm::new_from_slice(&key[..]).ok()?.decrypt(Nonce::from_slice(iv), Payload { msg: ct, aad }).ok();
        shared.and(plain)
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

    pub fn published(&self) -> (Vec<u8>, Vec<u8>) {
        let k = self.keys();
        (k.current.public.clone(), k.current.pq_public.clone())
    }

    pub fn open_sealed(&self, info: &[u8], v: Option<u64>, epk: &str, kct: Option<&str>, iv: &str, ct: &str, aad: &[u8]) -> Option<Vec<u8>> {
        let kct = match (v, kct) {
            (None, None) => None,
            (Some(2), Some(k)) => Some(crate::codec::unb64(k)?),
            _ => return None,
        };
        self.open(info, &crate::codec::unb64(epk)?, kct.as_deref(), &crate::codec::unb64(iv)?, &crate::codec::unb64(ct)?, aad)
    }

    pub fn open(&self, info: &[u8], epk: &[u8], kct: Option<&[u8]>, iv: &[u8], ct: &[u8], aad: &[u8]) -> Option<Vec<u8>> {
        let mut k = self.keys();
        let Keys { current, previous, .. } = &mut *k;
        let mut full = false;
        let mut got = None;
        for (gen, now) in [(Some(current), true), (previous.as_mut(), false)] {
            let Some(gen) = gen else { continue };
            if let Some(plain) = gen.open(info, epk, kct, iv, ct, aad) {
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

    pub fn seal2(to: &[u8], to_pq: &[u8], info: &[u8], aad: &[u8], msg: &[u8]) -> (Vec<u8>, Vec<u8>, [u8; 12], Vec<u8>) {
        let eph = SecretKey::random(&mut rand::rngs::OsRng);
        let epk = eph.public_key().to_encoded_point(false).as_bytes().to_vec();
        let peer = PublicKey::from_sec1_bytes(to).unwrap();
        let shared = diffie_hellman(eph.to_nonzero_scalar(), peer.as_affine());
        let ek = ml_kem::EncapsulationKey::<MlKem768>::new(&Array::try_from(to_pq).unwrap()).unwrap();
        let mut m = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut m);
        let (kct, pq_shared) = ek.encapsulate_deterministic(&Array::from(m));
        let kct = kct.to_vec();
        let mut ikm = shared.raw_secret_bytes().to_vec();
        ikm.extend_from_slice(&pq_shared);
        let mut salt = epk.clone();
        salt.extend_from_slice(to);
        salt.extend_from_slice(&kct);
        salt.extend_from_slice(&Sha256::digest(to_pq));
        let mut key = [0u8; 32];
        Hkdf::<Sha256>::new(Some(&salt), &ikm).expand(info, &mut key).unwrap();
        let mut iv = [0u8; 12];
        rand::rngs::OsRng.fill_bytes(&mut iv);
        let ct = Aes256Gcm::new_from_slice(&key).unwrap().encrypt(Nonce::from_slice(&iv), Payload { msg, aad }).unwrap();
        (epk, kct, iv, ct)
    }

    #[test]
    fn purpose_binds_the_endpoint() {
        let k = BoxKey::generate();
        let (epk, iv, ct) = seal(&k.public(), CONNECT, b"u1", b"{}");
        assert_eq!(k.open(CONNECT, &epk, None, &iv, &ct, b"u1").as_deref(), Some(&b"{}"[..]));
        assert!(k.open(MONITOR_WATCH, &epk, None, &iv, &ct, b"u1").is_none());
        assert!(k.open(MONITOR_CHECK, &epk, None, &iv, &ct, b"u1").is_none());
        assert!(k.open(CONNECT, &epk, None, &iv, &ct, b"u2").is_none());
        let (epk, iv, ct) = seal(&k.public(), MONITOR_WATCH, b"u1", b"{}");
        assert!(k.open(MONITOR_WATCH, &epk, None, &iv, &ct, b"u1").is_some());
        assert!(k.open(CONNECT, &epk, None, &iv, &ct, b"u1").is_none());
    }

    #[test]
    fn a_sealed_request_opens_once() {
        let k = BoxKey::generate();
        let (epk, iv, ct) = seal(&k.public(), CONNECT, b"u1", b"{\"host\":\"h\"}");
        assert!(k.open(CONNECT, &epk, None, &iv, &ct, b"u2").is_none());
        assert!(k.open(CONNECT, &epk, None, &iv, &ct, b"u1").is_some());
        assert!(k.open(CONNECT, &epk, None, &iv, &ct, b"u1").is_none());
        let (epk2, iv2, ct2) = seal(&k.public(), CONNECT, b"u1", b"{}");
        assert!(k.open(CONNECT, &epk2, None, &iv2, &ct2, b"u1").is_some());
    }

    #[test]
    fn the_key_rotates_and_the_previous_one_still_opens_once() {
        let k = BoxKey::rotating(Duration::from_millis(40));
        let first = k.public();
        let (epk, iv, ct) = seal(&first, CONNECT, b"u1", b"{}");
        let (epk2, iv2, ct2) = seal(&first, CONNECT, b"u1", b"{}");
        assert!(k.open(CONNECT, &epk, None, &iv, &ct, b"u1").is_some());
        std::thread::sleep(Duration::from_millis(50));
        assert_ne!(k.public(), first);
        assert!(k.open(CONNECT, &epk, None, &iv, &ct, b"u1").is_none());
        assert!(k.open(CONNECT, &epk2, None, &iv2, &ct2, b"u1").is_some());
        let (epk3, iv3, ct3) = seal(&first, CONNECT, b"u1", b"{}");
        std::thread::sleep(Duration::from_millis(50));
        let _ = k.public();
        assert!(k.open(CONNECT, &epk3, None, &iv3, &ct3, b"u1").is_none());
    }

    #[test]
    fn a_full_previous_key_takes_nothing_new() {
        let k = BoxKey { cap: 3, ..BoxKey::rotating(Duration::from_secs(3600)) };
        let first = k.public();
        let early = seal(&first, CONNECT, b"u1", b"{}");
        assert!(k.open(CONNECT, &early.0, None, &early.1, &early.2, b"u1").is_some());
        k.keys.lock().unwrap().rotate();
        assert_ne!(k.public(), first);
        let late: Vec<_> = (0..3).map(|_| seal(&first, CONNECT, b"u1", b"{}")).collect();
        assert!(k.open(CONNECT, &late[0].0, None, &late[0].1, &late[0].2, b"u1").is_some());
        assert!(k.open(CONNECT, &late[1].0, None, &late[1].1, &late[1].2, b"u1").is_some());
        assert!(k.open(CONNECT, &late[2].0, None, &late[2].1, &late[2].2, b"u1").is_none());
        assert!(k.open(CONNECT, &early.0, None, &early.1, &early.2, b"u1").is_none());
        assert_eq!(k.keys.lock().unwrap().previous.as_ref().unwrap().seen.len(), 3);
        let fresh = seal(&k.public(), CONNECT, b"u1", b"{}");
        assert!(k.open(CONNECT, &fresh.0, None, &fresh.1, &fresh.2, b"u1").is_some());
    }

    #[test]
    fn a_hybrid_seal_opens_once_and_binds_both_keys() {
        let k = BoxKey::generate();
        let (p256, pq) = k.published();
        assert_eq!((p256.len(), pq.len()), (65, 1184));
        let (epk, kct, iv, ct) = seal2(&p256, &pq, CONNECT, b"u1", b"{}");
        assert_eq!(kct.len(), KCT_LEN);
        assert!(k.open(CONNECT, &epk, None, &iv, &ct, b"u1").is_none());
        assert!(k.open(MONITOR_WATCH, &epk, Some(&kct), &iv, &ct, b"u1").is_none());
        assert!(k.open(CONNECT, &epk, Some(&kct), &iv, &ct, b"u2").is_none());
        assert!(k.open(CONNECT, &epk, Some(&kct[..KCT_LEN - 1]), &iv, &ct, b"u1").is_none());
        for at in [0, 500, KCT_LEN - 1] {
            let mut bad = kct.clone();
            bad[at] ^= 1;
            assert!(k.open(CONNECT, &epk, Some(&bad), &iv, &ct, b"u1").is_none(), "{at}");
        }
        let mut bad_epk = epk.clone();
        bad_epk[40] ^= 1;
        assert!(k.open(CONNECT, &bad_epk, Some(&kct), &iv, &ct, b"u1").is_none());
        let (other, _) = BoxKey::generate().published();
        let mut swapped = epk.clone();
        swapped.copy_from_slice(&other);
        assert!(k.open(CONNECT, &swapped, Some(&kct), &iv, &ct, b"u1").is_none());
        assert_eq!(k.open(CONNECT, &epk, Some(&kct), &iv, &ct, b"u1").as_deref(), Some(&b"{}"[..]));
        assert!(k.open(CONNECT, &epk, Some(&kct), &iv, &ct, b"u1").is_none());
    }

    #[test]
    fn the_wire_form_takes_v2_and_v1_and_nothing_else() {
        use crate::codec::b64;
        let k = BoxKey::generate();
        let (p256, pq) = k.published();
        let (epk, kct, iv, ct) = seal2(&p256, &pq, ACT, b"u1", b"{}");
        let (e, kc, i, c) = (b64(&epk), b64(&kct), b64(&iv), b64(&ct));
        assert!(k.open_sealed(ACT, Some(2), &e, None, &i, &c, b"u1").is_none());
        assert!(k.open_sealed(ACT, None, &e, Some(&kc), &i, &c, b"u1").is_none());
        assert!(k.open_sealed(ACT, Some(3), &e, Some(&kc), &i, &c, b"u1").is_none());
        assert!(k.open_sealed(ACT, Some(1), &e, Some(&kc), &i, &c, b"u1").is_none());
        assert!(k.open_sealed(ACT, Some(2), &e, Some("@@"), &i, &c, b"u1").is_none());
        assert!(k.open_sealed(ACT, Some(2), &e, Some(&kc), &i, &c, b"u1").is_some());
        let (epk1, iv1, ct1) = seal(&p256, ACT, b"u1", b"{}");
        assert!(k.open_sealed(ACT, Some(1), &b64(&epk1), None, &b64(&iv1), &b64(&ct1), b"u1").is_none());
        assert!(k.open_sealed(ACT, Some(2), &b64(&epk1), Some(&kc), &b64(&iv1), &b64(&ct1), b"u1").is_none());
        assert!(k.open_sealed(ACT, None, &b64(&epk1), None, &b64(&iv1), &b64(&ct1), b"u1").is_some());
    }

    #[test]
    fn a_hybrid_seal_survives_one_rotation_like_v1() {
        let k = BoxKey::rotating(Duration::from_millis(40));
        let (p256, pq) = k.published();
        let (epk, kct, iv, ct) = seal2(&p256, &pq, CONNECT, b"u1", b"{}");
        std::thread::sleep(Duration::from_millis(50));
        assert_ne!(k.published().1, pq);
        assert!(k.open(CONNECT, &epk, Some(&kct), &iv, &ct, b"u1").is_some());
    }

    #[test]
    fn a_seal_made_by_the_page_library_opens() {
        let fx: serde_json::Value = serde_json::from_str(include_str!("../tests/fixtures/noble-seal-v2.json")).unwrap();
        let s = |n: &str| fx[n].as_str().unwrap().to_string();
        let raw = |n: &str| crate::codec::unb64(fx[n].as_str().unwrap()).unwrap();
        let mut secret = [0u8; 32];
        secret.copy_from_slice(&raw("p256Secret"));
        let mut seed = [0u8; 64];
        seed.copy_from_slice(&raw("pqSeed"));
        let secret = SecretKey::from_bytes(&secret.into()).unwrap();
        let public = secret.public_key().to_encoded_point(false).as_bytes().to_vec();
        let pq = ml_kem::DecapsulationKey::<MlKem768>::from_seed(Array::from(seed));
        let pq_public = pq.encapsulation_key().to_bytes().to_vec();
        assert_eq!((crate::codec::b64(&public), crate::codec::b64(&pq_public)), (s("boxKey"), s("boxPq")));
        let pq_hash = Sha256::digest(&pq_public).into();
        let gen = Gen { secret, public, pq, pq_public, pq_hash, seen: HashSet::new() };
        let k = BoxKey { keys: Mutex::new(Keys { current: gen, previous: None, born: Instant::now() }), every: ROTATE, cap: SEEN_MAX };
        let sealed = &fx["sealed"];
        let f = |n: &str| sealed[n].as_str().unwrap();
        assert_eq!(sealed["v"].as_u64(), Some(2));
        let plain = k.open_sealed(CONNECT, sealed["v"].as_u64(), f("epk"), Some(f("kct")), f("iv"), f("ct"), s("userId").as_bytes());
        assert_eq!(plain.as_deref().map(String::from_utf8_lossy).as_deref(), Some(s("plain").as_str()));
    }
}
