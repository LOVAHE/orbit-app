use probe_core::rootread::{Pace, RootRead, STOP_SECS};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

pub const PER_ACCOUNT: usize = 32;
pub const TOTAL: usize = 4096;

pub type Version = ([u8; 32], bool);
type Key = (String, String, [u8; 32], bool);

pub struct RootSlot {
    pub pace: Pace,
    pub read: Option<RootRead>,
    holders: usize,
    touched: Instant,
}

pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct RootHold {
    pub slot: Arc<Mutex<RootSlot>>,
}

impl Drop for RootHold {
    fn drop(&mut self) {
        let mut s = lock(&self.slot);
        s.holders = s.holders.saturating_sub(1);
        s.touched = Instant::now();
        if s.holders == 0 {
            if let Some(r) = s.read.as_mut() {
                r.drop_data();
            }
        }
    }
}

pub struct RootClaim(pub Arc<Mutex<RootSlot>>);

impl Drop for RootClaim {
    fn drop(&mut self) {
        lock(&self.0).pace.release();
    }
}

#[derive(Default)]
pub struct RootTable {
    slots: HashMap<Key, Arc<Mutex<RootSlot>>>,
    current: HashMap<(String, String), Version>,
}

impl RootTable {
    pub fn hold(&mut self, user: &str, id: &str, version: Version, now: Instant) -> RootHold {
        self.prune(now);
        let key = (user.to_string(), id.to_string(), version.0, version.1);
        if !self.slots.contains_key(&key) {
            self.slots.insert(key.clone(), Arc::new(Mutex::new(RootSlot { pace: Pace::default(), read: None, holders: 0, touched: now })));
        }
        let entry = (user.to_string(), id.to_string());
        if self.current.insert(entry, version) != Some(version) {
            for (k, s) in self.slots.iter() {
                if k.0 == user && k.1 == id {
                    lock(s).pace.clear_stop();
                }
            }
        }
        let slot = self.slots[&key].clone();
        {
            let mut s = lock(&slot);
            s.holders += 1;
            s.touched = now;
        }
        RootHold { slot }
    }

    pub fn current(&self, user: &str, id: &str, version: Version) -> bool {
        self.current.get(&(user.to_string(), id.to_string())) == Some(&version)
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn count(&self, user: &str) -> usize {
        self.slots.keys().filter(|k| k.0 == user).count()
    }

    fn prune(&mut self, now: Instant) {
        let idle = Duration::from_secs(STOP_SECS);
        let mut unheld: Vec<(Instant, Key)> = Vec::new();
        self.slots.retain(|k, s| {
            let s = lock(s);
            if s.holders > 0 {
                return true;
            }
            let keep = now.saturating_duration_since(s.touched) < idle;
            if keep {
                unheld.push((s.touched, k.clone()));
            }
            keep
        });
        unheld.sort();
        let mut per: HashMap<String, usize> = HashMap::new();
        for (_, k) in &unheld {
            *per.entry(k.0.clone()).or_default() += 1;
        }
        let mut total = unheld.len();
        for (_, k) in unheld {
            let mine = per.get_mut(&k.0).unwrap();
            if *mine >= PER_ACCOUNT || total >= TOTAL {
                self.slots.remove(&k);
                *mine -= 1;
                total -= 1;
            }
        }
        self.forget_unused();
    }

    fn forget_unused(&mut self) {
        let used: std::collections::HashSet<(&String, &String)> = self.slots.keys().map(|k| (&k.0, &k.1)).collect();
        self.current.retain(|(u, i), _| used.contains(&(u, i)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(n: u8, sudo: bool) -> Version {
        ([n; 32], sudo)
    }

    #[test]
    fn a_slot_belongs_to_one_entry_version() {
        let mut t = RootTable::default();
        let now = Instant::now();
        let a = t.hold("u", "s1", v(1, true), now);
        lock(&a.slot).pace.claim(now, Duration::from_secs(300)).unwrap();
        lock(&a.slot).read = Some(RootRead::new(false, 300));
        let b = t.hold("u", "s1", v(2, true), now);
        assert!(!Arc::ptr_eq(&a.slot, &b.slot));
        assert!(lock(&b.slot).read.is_none());
        assert!(lock(&b.slot).pace.claim(now, Duration::from_secs(300)).is_ok());
        assert!(!t.current("u", "s1", v(1, true)) && t.current("u", "s1", v(2, true)));
        let c = t.hold("u", "s1", v(2, false), now);
        assert!(!t.current("u", "s1", v(2, true)) && t.current("u", "s1", v(2, false)));
        lock(&c.slot).pace.claim(now, Duration::from_secs(300)).unwrap();
        lock(&c.slot).pace.done(now, true);
        let c2 = t.hold("u", "s1", v(2, false), now + Duration::from_secs(10));
        assert!(Arc::ptr_eq(&c.slot, &c2.slot));
        assert!(lock(&c2.slot).pace.stopped(now + Duration::from_secs(10)));
        assert!(!lock(&a.slot).pace.stopped(now + Duration::from_secs(10)));
        let a2 = t.hold("u", "s1", v(1, true), now + Duration::from_secs(20));
        assert!(Arc::ptr_eq(&a.slot, &a2.slot));
        assert!(!lock(&c2.slot).pace.stopped(now + Duration::from_secs(20)));
        assert!(lock(&a2.slot).pace.claim(now + Duration::from_secs(20), Duration::from_secs(300)).is_err());
        let other = t.hold("w", "s1", v(1, true), now);
        assert!(!Arc::ptr_eq(&a.slot, &other.slot));
    }

    #[test]
    fn an_unheld_slot_keeps_only_its_timing_and_goes_after_an_hour() {
        let mut t = RootTable::default();
        let now = Instant::now();
        let h = t.hold("u", "s1", v(1, true), now);
        let slot = h.slot.clone();
        let mut r = RootRead::new(false, 300);
        r.record(probe_core::rootread::classify(b"@@frame 0\n@@sec lvm.vgs\n{\"report\":[{\"vg\":[]}]}\n\n#@rc 0\n@@end\n", Some(0), true), 1.0);
        lock(&slot).read = Some(r);
        lock(&slot).pace.claim(now, Duration::from_secs(300)).unwrap();
        lock(&slot).pace.done(now, true);
        let second = t.hold("u", "s1", v(1, true), now);
        drop(h);
        assert!(lock(&slot).read.as_ref().unwrap().has_data());
        drop(second);
        assert!(!lock(&slot).read.as_ref().unwrap().has_data());
        assert!(lock(&slot).pace.stopped(now + Duration::from_secs(60)));
        let later = Instant::now() + Duration::from_secs(STOP_SECS + 1);
        let _x = t.hold("u", "s2", v(1, true), later);
        assert_eq!(t.len(), 1);
        assert!(!t.current("u", "s1", v(1, true)));
    }

    #[test]
    fn slots_are_capped_per_account_and_in_total() {
        let mut t = RootTable::default();
        let now = Instant::now();
        let mut held = Vec::new();
        for i in 0..40 {
            held.push(t.hold("u", &format!("s{i}"), v(1, true), now + Duration::from_millis(i)));
        }
        assert_eq!(t.count("u"), 40);
        assert!((0..40).all(|i| t.current("u", &format!("s{i}"), v(1, true))));
        assert!(held.iter().all(|h| lock(&h.slot).holders == 1));
        drop(held);
        drop(t.hold("u", "s40", v(1, true), now + Duration::from_millis(50)));
        assert!(t.count("u") <= PER_ACCOUNT + 1);
        assert!(t.current("u", "s39", v(1, true)) && !t.current("u", "s0", v(1, true)));
        for a in 0..200 {
            for i in 0..30 {
                drop(t.hold(&format!("a{a}"), &format!("s{i}"), v(1, true), now + Duration::from_millis(1000 + a * 30 + i)));
            }
        }
        assert!(t.len() <= TOTAL + 1);
        assert!(t.count("a199") == 30 && t.count("u") == 0);
        let live: Vec<RootHold> = (0..50).map(|i| t.hold("big", &format!("s{i}"), v(1, true), now + Duration::from_secs(9))).collect();
        assert_eq!(t.count("big"), 50);
        assert!(live.iter().all(|h| lock(&h.slot).holders == 1));
    }
}
