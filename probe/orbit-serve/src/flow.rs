use std::collections::HashMap;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::task::{Context, Poll};
use tokio::sync::{mpsc, Notify, OwnedSemaphorePermit, Semaphore};

const MIB: usize = 1024 * 1024;
pub const FEED_MAX: usize = 4 * MIB;
pub const HELD_TOTAL: usize = 1024 * MIB;
pub const HELD_ACCOUNT: usize = 160 * MIB;
pub const AGENTS_TOTAL: usize = 2048 * MIB;
pub const AGENTS_ACCOUNT: usize = 512 * MIB;
pub const UPLOADS_TOTAL: usize = 256 * MIB;
pub const UPLOADS_ACCOUNT: usize = 64 * MIB;
const UNIT: usize = 64 * 1024;

pub trait Weigh {
    fn weight(&self) -> usize;
}

impl Weigh for String {
    fn weight(&self) -> usize {
        self.len()
    }
}

impl Weigh for serde_json::Value {
    fn weight(&self) -> usize {
        match self {
            serde_json::Value::String(s) => s.len() + 2,
            serde_json::Value::Array(a) => a.iter().map(Weigh::weight).sum::<usize>() + 2,
            serde_json::Value::Object(o) => o.iter().map(|(k, v)| k.len() + 4 + v.weight()).sum::<usize>() + 2,
            _ => 8,
        }
    }
}

struct Shared {
    queued: AtomicUsize,
    over: AtomicBool,
    shut: Notify,
    cap: usize,
}

pub struct Feed<T> {
    tx: mpsc::UnboundedSender<(usize, T)>,
    s: Arc<Shared>,
    _slot: Option<Arc<OwnedSemaphorePermit>>,
}

impl<T> Clone for Feed<T> {
    fn clone(&self) -> Self {
        Self { tx: self.tx.clone(), s: self.s.clone(), _slot: self._slot.clone() }
    }
}

pub struct Drain<T> {
    rx: mpsc::UnboundedReceiver<(usize, T)>,
    s: Arc<Shared>,
}

pub fn feed<T>() -> (Feed<T>, Drain<T>) {
    feed_with(FEED_MAX)
}

pub fn feed_with<T>(cap: usize) -> (Feed<T>, Drain<T>) {
    let (tx, rx) = mpsc::unbounded_channel();
    let s = Arc::new(Shared { queued: AtomicUsize::new(0), over: AtomicBool::new(false), shut: Notify::new(), cap });
    (Feed { tx, s: s.clone(), _slot: None }, Drain { rx, s })
}

pub fn feed_held<T>(slot: OwnedSemaphorePermit) -> (Feed<T>, Drain<T>) {
    let (mut tx, rx) = feed();
    tx._slot = Some(Arc::new(slot));
    (tx, rx)
}

impl<T: Weigh> Feed<T> {
    pub fn send(&self, item: T) -> Result<(), T> {
        if self.is_closed() {
            return Err(item);
        }
        let n = item.weight();
        let before = self.s.queued.fetch_add(n, Ordering::SeqCst);
        if before > 0 && before + n > self.s.cap {
            self.s.queued.fetch_sub(n, Ordering::SeqCst);
            self.s.over.store(true, Ordering::SeqCst);
            self.s.shut.notify_waiters();
            return Err(item);
        }
        self.tx.send((n, item)).map_err(|e| {
            self.s.queued.fetch_sub(n, Ordering::SeqCst);
            e.0 .1
        })
    }
}

impl<T> Feed<T> {
    pub fn is_closed(&self) -> bool {
        self.s.over.load(Ordering::SeqCst) || self.tx.is_closed()
    }

    pub async fn closed(&self) {
        let shut = self.s.shut.notified();
        tokio::pin!(shut);
        shut.as_mut().enable();
        if self.s.over.load(Ordering::SeqCst) {
            return;
        }
        tokio::select! {
            _ = self.tx.closed() => {}
            _ = shut => {}
        }
    }
}

impl<T> tokio_stream::Stream for Drain<T> {
    type Item = T;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<T>> {
        match self.rx.poll_recv(cx) {
            Poll::Ready(Some((n, item))) => {
                self.s.queued.fetch_sub(n, Ordering::SeqCst);
                Poll::Ready(Some(item))
            }
            Poll::Ready(None) => Poll::Ready(None),
            Poll::Pending if self.s.over.load(Ordering::SeqCst) => Poll::Ready(None),
            Poll::Pending => Poll::Pending,
        }
    }
}

pub struct Budget {
    total: Arc<Semaphore>,
    account: usize,
    accounts: Mutex<HashMap<String, Arc<Semaphore>>>,
    uploads: Arc<Semaphore>,
    upload_account: usize,
    upload_accounts: Mutex<HashMap<String, Arc<Semaphore>>>,
}

pub struct Held {
    _total: OwnedSemaphorePermit,
    _account: OwnedSemaphorePermit,
}

fn of_account(map: &Mutex<HashMap<String, Arc<Semaphore>>>, user: &str, size: usize) -> Arc<Semaphore> {
    let mut map = map.lock().unwrap_or_else(|e| e.into_inner());
    if map.len() >= 4096 {
        map.retain(|_, s| s.available_permits() < size);
    }
    map.entry(user.to_string()).or_insert_with(|| Arc::new(Semaphore::new(size))).clone()
}

fn units(bytes: usize) -> u32 {
    bytes.div_ceil(UNIT).clamp(1, u32::MAX as usize) as u32
}

impl Budget {
    pub fn new(total: usize, account: usize, uploads: usize, upload_account: usize) -> Self {
        Self {
            total: Arc::new(Semaphore::new(units(total) as usize)),
            account: units(account) as usize,
            accounts: Mutex::new(HashMap::new()),
            uploads: Arc::new(Semaphore::new(units(uploads) as usize)),
            upload_account: units(upload_account) as usize,
            upload_accounts: Mutex::new(HashMap::new()),
        }
    }

    pub fn hold(&self, user: &str, bytes: usize) -> Option<Held> {
        let n = units(bytes);
        let account = of_account(&self.accounts, user, self.account).try_acquire_many_owned(n).ok()?;
        let total = self.total.clone().try_acquire_many_owned(n).ok()?;
        Some(Held { _total: total, _account: account })
    }

    pub fn upload(&self, user: &str, bytes: usize) -> Option<Held> {
        let n = units(bytes);
        let account = of_account(&self.upload_accounts, user, self.upload_account).try_acquire_many_owned(n).ok()?;
        let total = self.uploads.clone().try_acquire_many_owned(n).ok()?;
        Some(Held { _total: total, _account: account })
    }
}

pub static BUDGET: LazyLock<Budget> = LazyLock::new(|| Budget::new(HELD_TOTAL, HELD_ACCOUNT, UPLOADS_TOTAL, UPLOADS_ACCOUNT));
pub static AGENTS: LazyLock<Budget> = LazyLock::new(|| Budget::new(AGENTS_TOTAL, AGENTS_ACCOUNT, 0, 0));

#[cfg(test)]
mod tests {
    use super::*;
    use tokio_stream::StreamExt;

    #[tokio::test]
    async fn a_reader_that_stops_ends_its_feed_without_growing_it() {
        let (tx, mut rx) = feed_with::<String>(100);
        assert!(tx.send("x".repeat(60)).is_ok());
        assert!(tx.send("y".repeat(30)).is_ok());
        assert!(tx.send("z".repeat(30)).is_err());
        assert!(tx.is_closed());
        tokio::time::timeout(std::time::Duration::from_secs(1), tx.closed()).await.unwrap();
        assert_eq!(rx.next().await.map(|s| s.len()), Some(60));
        assert_eq!(rx.next().await.map(|s| s.len()), Some(30));
        assert_eq!(rx.next().await, None);
        let (tx, mut rx) = feed_with::<String>(100);
        assert!(tx.send("a".repeat(500)).is_ok());
        assert_eq!(rx.next().await.map(|s| s.len()), Some(500));
        for _ in 0..50 {
            assert!(tx.send("b".repeat(90)).is_ok());
            assert_eq!(rx.next().await.map(|s| s.len()), Some(90));
        }
        drop(rx);
        assert!(tx.is_closed());
        tokio::time::timeout(std::time::Duration::from_secs(1), tx.closed()).await.unwrap();
    }

    #[test]
    fn held_bytes_are_capped_per_account_and_in_total() {
        let b = Budget::new(10 * MIB, 4 * MIB, 3 * MIB, 2 * MIB);
        let a1 = b.hold("a", 3 * MIB).unwrap();
        assert!(b.hold("a", 2 * MIB).is_none());
        let a2 = b.hold("a", MIB).unwrap();
        let b1 = b.hold("b", 4 * MIB).unwrap();
        let c1 = b.hold("c", 2 * MIB).unwrap();
        assert!(b.hold("d", MIB).is_none());
        drop((a1, c1));
        assert!(b.hold("d", 3 * MIB).is_some());
        drop((a2, b1));
        let u = b.upload("a", 2 * MIB).unwrap();
        assert!(b.upload("a", 1).is_none());
        let v = b.upload("b", MIB).unwrap();
        assert!(b.upload("c", 1).is_none());
        drop(u);
        assert!(b.upload("a", MIB).is_some());
        drop(v);
        assert!(b.upload("b", 2 * MIB).is_some());
    }
}
