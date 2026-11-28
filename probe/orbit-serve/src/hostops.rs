use super::{bad, first_frame, live_cmd, run_for, run_on, seal, shq, codec, Api, App, Cmd, Shared, VIEW_MAX};
use axum::extract::State;
use axum::http::HeaderMap;
use axum::Json;
use probe_core::edit::STEPS_SCRIPT;
use probe_core::hostact::{fw_plan, fw_undo, fw_untried, parse_conn, reboot_result, reboot_steps, run_args, shown_plan, tried_out, try_args, scan_blocks, undo_survives, Armed, Conn, FwReq, SealedEntry, CANCEL_SCRIPT, CONFIRM_SECS, CONN_COMMAND, KNOCKS, LOGIND_COMMAND, TRY_SCRIPT, UNDO_SECS};
use probe_core::parsers::tools::parse_firewall;
use probe_core::safety::strip_ansi;
use probe_core::ONDEMAND_FIREWALL_SCRIPT;
use probe_ssh::{HostKeyPolicy, Knock, SshConfig, SshError, SshSession};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::{mpsc, oneshot};

async fn conn_of(app: &App, headers: &HeaderMap, id: &str) -> Api<Conn> {
    let (out, _) = run_for(app, headers, id, CONN_COMMAND.to_string(), Vec::new(), 4096, 15).await?;
    Ok(parse_conn(&String::from_utf8_lossy(&out)))
}

const TRY_B: &str = "try";

#[allow(clippy::too_many_arguments)]
pub async fn act(app: &App, headers: &HeaderMap, id: &str, kind: &str, a: &str, b: &str, fw: &FwReq, seen: &str, sudo: bool, dry: bool) -> Api<Value> {
    if kind == "host.reboot" {
        let conn = conn_of(app, headers, id).await?;
        let steps = reboot_steps(a, b, &conn, sudo).map_err(bad)?;
        let steps = probe_core::safety::sudo_gate(super::sudo_allowed(app, headers, id), steps).map_err(bad)?;
        let shown = shown_plan(&steps);
        if dry {
            return Ok(json!({ "command": shown }));
        }
        if !seen.is_empty() && seen != shown {
            return Err(bad("act_changed"));
        }
        let command = format!("sh -c {} orbit {}", shq(STEPS_SCRIPT), run_args(&steps).iter().map(|w| shq(w)).collect::<Vec<_>>().join(" "));
        let res = run_for(app, headers, id, command, Vec::new(), 65536, 90).await;
        let ok = reboot_result(res.as_ref().ok().map(|(_, s)| *s));
        let output = res.as_ref().map(|(o, _)| strip_ansi(&String::from_utf8_lossy(o))).unwrap_or_default();
        let status = res.as_ref().ok().and_then(|(_, s)| *s);
        return Ok(json!({ "command": shown, "ok": ok, "status": status, "output": if ok { String::new() } else { output }, "gone": ok }));
    }
    let (sid, user_id) = app.require(headers)?;
    let allow = super::sudo_allowed(app, headers, id);
    let entry = fw.entry.as_ref().map(|e| entry_cfg(app, headers, id, Some(e), true));
    let target = live_target(app, &sid, id).ok_or(super::ApiErr(axum::http::StatusCode::NOT_FOUND, "not_connected"))?;
    let keys = hold_keys(&user_id, id, Some(&target));
    let hold = if dry {
        if held_left(&keys, now_ms()).is_some() {
            return Err(bad("fw_busy"));
        }
        None
    } else {
        Some(Hold::take(keys).ok_or(bad("fw_busy"))?)
    };
    let (report, conn, scan) = tokio::join!(
        run_on(app, headers, id, probe_core::hostact::firewall_command(allow).to_string(), ONDEMAND_FIREWALL_SCRIPT.as_bytes().to_vec(), VIEW_MAX),
        conn_of(app, headers, id),
        run_for(app, headers, id, LOGIND_COMMAND.to_string(), Vec::new(), 8192, 15)
    );
    let report = parse_firewall(&first_frame(&report?.0, VIEW_MAX)?);
    let conn = conn?;
    let scan = scan.ok().map(|(out, _)| String::from_utf8_lossy(&out).to_string());
    if scan_blocks(scan.as_deref()) {
        return Err(bad("fw_busy"));
    }
    let steps = probe_core::safety::sudo_gate(allow, fw_plan(kind, fw, &report, &conn, sudo).map_err(bad)?).map_err(bad)?;
    let mut undo = fw_undo(kind, fw, &report, &conn, sudo, &steps).map(|u| probe_core::safety::sudo_gate(allow, u)).transpose().map_err(bad)?;
    if undo.is_some() && !scan.as_deref().is_some_and(undo_survives) {
        return Err(bad("fw_noundo"));
    }
    let mut untried = if undo.is_none() { fw_untried(kind, fw, &report) } else { None };
    let mut cfg = None;
    if undo.is_some() {
        let (c, sig) = match entry {
            Some(e) => e?,
            None => return Err(bad("bad_seal")),
        };
        untried = untried_why(&sig, &target_of(&c), now_ms());
        if untried.is_some() {
            undo = None;
        } else {
            cfg = Some((c, sig));
        }
    }
    let shown = shown_plan(&steps);
    if dry {
        untried = dry_untried(kind, undo.is_some(), untried);
    }
    if dry || (seen.is_empty() && untried.is_some()) {
        return Ok(match (undo.is_some(), untried) {
            (true, _) => json!({ "command": shown, "info": { "trial": true, "b": TRY_B } }),
            (false, Some(why)) => json!({ "command": shown, "info": { "untried": why } }),
            _ => json!({ "command": shown }),
        });
    }
    if !seen_ok(seen, &shown, b, undo.is_some()) {
        return Err(bad("act_changed"));
    }
    if let (Some(undo), Some((cfg, sig)), Some(hold)) = (undo, cfg, hold) {
        let cmd = live_cmd(app, &sid, id)?;
        let tid = tid();
        let command = format!("sh -c {} orbit {}", shq(TRY_SCRIPT), try_args(&undo, &steps, &tid).iter().map(|w| shq(w)).collect::<Vec<_>>().join(" "));
        let (tx, rx) = oneshot::channel();
        let target = target_of(&cfg);
        tokio::spawn(trial(Trial { tid, cmd, cfg, sig, target, hold, key: (sid, id.to_string()), shown }, command, tx));
        return rx.await.map_err(|_| bad("not_connected"))?;
    }
    let command = format!("sh -c {} orbit {}", shq(STEPS_SCRIPT), run_args(&steps).iter().map(|w| shq(w)).collect::<Vec<_>>().join(" "));
    let (out, status) = run_for(app, headers, id, command, Vec::new(), 65536, 90).await?;
    let mut v = json!({ "command": shown, "ok": status == Some(0), "status": status, "output": strip_ansi(&String::from_utf8_lossy(&out)) });
    if let Some(why) = untried {
        v["untried"] = json!(why);
    }
    Ok(v)
}

fn dry_untried(kind: &str, tried: bool, untried: Option<&'static str>) -> Option<&'static str> {
    if !tried && untried.is_none() && matches!(kind, "fw.enable" | "fw.reload") {
        Some("now")
    } else {
        untried
    }
}

fn seen_ok(seen: &str, shown: &str, b: &str, tried: bool) -> bool {
    seen.is_empty() || (seen == shown && (b == TRY_B) == tried)
}

fn target_of(c: &SshConfig) -> String {
    format!("{}:{}", c.host.to_ascii_lowercase(), c.port)
}

fn untried_why(sig: &[u8; 32], target: &str, now: i64) -> Option<&'static str> {
    if STALE.lock().unwrap().contains(sig) {
        Some("sign")
    } else if knock_room(target, now) < KNOCKS as usize {
        Some("budget")
    } else {
        None
    }
}

const HOLD_MARGIN_MS: i64 = 30_000;
const HOLD_LONG_MS: i64 = 120_000;
const KNOCK_CAP: usize = 4;
const KNOCK_WINDOW_MS: i64 = 30_000;

static HELD: LazyLock<Mutex<HashMap<String, i64>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static KNOCKED: LazyLock<Mutex<HashMap<String, Vec<i64>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static STALE: LazyLock<Mutex<HashSet<[u8; 32]>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

fn hold_keys(user_id: &str, id: &str, target: Option<&str>) -> Vec<String> {
    let mut keys = vec![format!("a\u{0}{user_id}\u{0}{id}")];
    keys.extend(target.map(|t| format!("t\u{0}{t}")));
    keys
}

fn held_left(keys: &[String], now: i64) -> Option<i64> {
    let mut m = HELD.lock().unwrap();
    m.retain(|_, until| *until > now);
    keys.iter().filter_map(|k| m.get(k)).max().map(|until| until.saturating_sub(now))
}

pub fn held_in(user_id: &str, id: &str) -> Option<i64> {
    held_left(&hold_keys(user_id, id, None), now_ms()).map(|ms| (ms.min(HOLD_LONG_MS) + 999) / 1000)
}

struct Hold {
    keys: Vec<String>,
    until: Option<i64>,
}

impl Hold {
    fn take(keys: Vec<String>) -> Option<Hold> {
        let now = now_ms();
        let mut m = HELD.lock().unwrap();
        m.retain(|_, until| *until > now);
        if keys.iter().any(|k| m.contains_key(k)) {
            return None;
        }
        for k in &keys {
            m.insert(k.clone(), i64::MAX);
        }
        Some(Hold { keys, until: None })
    }

    fn armed(&mut self, undo_at: i64) {
        self.until = Some(undo_at + HOLD_MARGIN_MS);
    }

    fn kept(&mut self) {
        self.until = None;
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        let mut m = HELD.lock().unwrap();
        for k in &self.keys {
            match self.until {
                Some(until) if until > now_ms() => {
                    m.insert(k.clone(), until);
                }
                _ => {
                    m.remove(k);
                }
            }
        }
    }
}

fn knock_room(target: &str, now: i64) -> usize {
    let mut m = KNOCKED.lock().unwrap();
    m.retain(|_, v| {
        v.retain(|t| now - *t < KNOCK_WINDOW_MS);
        !v.is_empty()
    });
    KNOCK_CAP.saturating_sub(m.get(target).map_or(0, Vec::len))
}

fn knocked(target: &str) {
    KNOCKED.lock().unwrap().entry(target.to_string()).or_default().push(now_ms());
}

pub fn signed_in(sig: &[u8; 32]) {
    STALE.lock().unwrap().remove(sig);
}

static TARGETS: LazyLock<Mutex<HashMap<[u8; 32], String>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
const TARGETS_MAX: usize = 4096;

pub fn reached(app: &App, sig: &[u8; 32], target: &str) {
    let full = TARGETS.lock().unwrap().len() >= TARGETS_MAX;
    let live: Option<HashSet<[u8; 32]>> = full.then(|| app.live.lock().unwrap().values().map(|l| l.sig).collect());
    let mut m = TARGETS.lock().unwrap();
    if let Some(live) = live {
        m.retain(|k, _| live.contains(k));
    }
    m.insert(*sig, target.to_string());
}

pub(crate) fn live_target(app: &App, sid: &str, id: &str) -> Option<String> {
    let sig = app.live.lock().unwrap().get(&(sid.to_string(), id.to_string())).map(|l| l.sig)?;
    TARGETS.lock().unwrap().get(&sig).cloned()
}

#[derive(Deserialize)]
struct Entry {
    host: String,
    port: Option<u16>,
    user: String,
    key: String,
    pin: Option<String>,
    interval_ms: Option<u64>,
}

fn sig_of(e: &Entry) -> [u8; 32] {
    let mut h = Sha256::new();
    for part in [e.host.trim().as_bytes(), &e.port.unwrap_or(22).to_be_bytes(), e.user.trim().as_bytes(), e.key.as_bytes(), &e.interval_ms.unwrap_or(2000).to_be_bytes()] {
        h.update((part.len() as u64).to_be_bytes());
        h.update(part);
    }
    h.finalize().into()
}

fn entry_cfg(app: &App, headers: &HeaderMap, id: &str, sealed: Option<&SealedEntry>, need_live: bool) -> Api<(SshConfig, [u8; 32])> {
    let (sid, user_id) = app.require(headers)?;
    let sealed = sealed.ok_or(bad("bad_seal"))?;
    let e: Entry = (|| {
        let plain = app.box_key.open(seal::ACT, &codec::unb64(&sealed.epk)?, &codec::unb64(&sealed.iv)?, &codec::unb64(&sealed.ct)?, user_id.as_bytes())?;
        serde_json::from_slice(&plain).ok()
    })()
    .ok_or(bad("bad_seal"))?;
    if e.host.trim().is_empty() || e.user.trim().is_empty() || e.key.is_empty() || e.key.len() > 32 * 1024 {
        return Err(bad("bad_server"));
    }
    let sig = sig_of(&e);
    let live = app.live.lock().unwrap().get(&(sid, id.to_string())).map(|l| (l.sig, l.fingerprint.clone()));
    let pin = match live {
        Some((live_sig, fingerprint)) if live_sig == sig && !fingerprint.is_empty() => fingerprint,
        Some(_) => return Err(bad("bad_server")),
        None if need_live => return Err(bad("not_connected")),
        None => e.pin.clone().filter(|p| !p.is_empty()).ok_or(bad("bad_server"))?,
    };
    let (key_pem, password) = if e.key.contains("PRIVATE KEY-----") { (Some(e.key.clone()), None) } else { (None, Some(e.key.trim_end_matches(['\r', '\n']).to_string())) };
    if password.as_deref().is_some_and(str::is_empty) {
        return Err(bad("bad_key"));
    }
    Ok((SshConfig { host: e.host.trim().to_string(), port: e.port.unwrap_or(22), user: e.user.trim().to_string(), key_path: None, key_pem, password, host_key_policy: HostKeyPolicy::Pinned(pin), keepalive_secs: 15 }, sig))
}

fn tid() -> String {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    format!("{}-{}", now_ms(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

type Key = (String, String);

static TRIALS: LazyLock<Mutex<HashMap<Key, Value>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn shaped(mut v: Value) -> Value {
    let now = now_ms();
    for (from, to) in [("undo_at", "undo_in"), ("at", "at_in"), ("held_until", "held_in")] {
        if let (Some(at), Some(o)) = (v[from].as_i64(), v.as_object_mut()) {
            o.insert(to.into(), json!((at - now) / 1000));
        }
    }
    v
}

fn keep(key: &Key, v: &Value) {
    let mut m = TRIALS.lock().unwrap();
    let old = now_ms() - 3_600_000;
    m.retain(|_, x| x["at"].as_i64().is_some_and(|t| t > old));
    let mut v = v.clone();
    v["at"] = json!(now_ms());
    m.insert(key.clone(), v);
}

pub fn outcome(sid: &str, id: &str, take: bool) -> Option<Value> {
    let key = (sid.to_string(), id.to_string());
    let mut m = TRIALS.lock().unwrap();
    let v = m.get(&key)?.clone();
    if take && v["wait"] != json!(true) {
        m.remove(&key);
    }
    Some(shaped(v))
}

struct Trial {
    tid: String,
    cmd: mpsc::Sender<Cmd>,
    cfg: SshConfig,
    sig: [u8; 32],
    target: String,
    hold: Hold,
    key: Key,
    shown: String,
}

type Reply = oneshot::Sender<Api<Value>>;

#[derive(Debug, PartialEq)]
pub enum Ran {
    Done(Vec<u8>, Option<u32>),
    NotStarted,
    Unknown,
}

pub fn ran(res: Result<(Vec<u8>, Option<u32>), SshError>) -> Ran {
    match res {
        Ok((out, status)) => Ran::Done(out, status),
        Err(SshError::NotStarted(_)) => Ran::NotStarted,
        Err(_) => Ran::Unknown,
    }
}

async fn run_via(cmd: &mpsc::Sender<Cmd>, command: String, max: usize, secs: u64) -> Ran {
    let (reply, rx) = oneshot::channel();
    if crate::submit(cmd, Cmd::RunTry { command, max, secs, reply }).await.is_err() {
        return Ran::NotStarted;
    }
    match tokio::time::timeout(Duration::from_secs(secs + 30), rx).await {
        Ok(Ok(r)) => r,
        _ => Ran::Unknown,
    }
}

async fn knocks<S, F, Fut>(mut knock: F, budget: Duration, step: Duration, most: u32) -> (Knock, Option<S>, u32)
where
    F: FnMut(Duration) -> Fut,
    Fut: Future<Output = (Knock, Option<S>)>,
{
    let end = Instant::now() + budget;
    let mut n = 0;
    loop {
        n += 1;
        let (k, sess) = knock(end.saturating_duration_since(Instant::now()).max(Duration::from_secs(1))).await;
        let pause = step * n;
        if k != Knock::Out || n >= most.min(KNOCKS) || end.saturating_duration_since(Instant::now()) <= pause + step {
            return (k, sess, n);
        }
        tokio::time::sleep(pause).await;
    }
}

async fn confirm(t: &Trial, most: u32) -> (Knock, Option<SshSession>) {
    let (cfg, target) = (&t.cfg, t.target.as_str());
    let (k, sess, _) = knocks(
        |left| {
            knocked(target);
            SshSession::knock(cfg, left.as_secs().max(1))
        },
        Duration::from_secs(CONFIRM_SECS),
        Duration::from_secs(2),
        most,
    )
    .await;
    mark(k, &t.sig);
    (k, sess)
}

fn mark(k: Knock, sig: &[u8; 32]) {
    if k == Knock::Rejected {
        STALE.lock().unwrap().insert(*sig);
    }
}

fn gets_in(k: Knock) -> bool {
    matches!(k, Knock::SignedIn | Knock::Rejected | Knock::Reached)
}

async fn cancel(cmd: &mpsc::Sender<Cmd>, fresh: Option<SshSession>, pid: u32) -> bool {
    let command = format!("sh -c {} orbit {}", shq(CANCEL_SCRIPT), pid);
    let res = match fresh {
        Some(sess) => {
            let res = sess.exec_raw(&command, &[], 4096, 30).await.ok();
            let _ = sess.close().await;
            match res {
                Some((out, status)) => Ran::Done(out, status),
                None => run_via(cmd, command, 4096, 30).await,
            }
        }
        None => run_via(cmd, command, 4096, 30).await,
    };
    matches!(res, Ran::Done(out, Some(0)) if String::from_utf8_lossy(&out).trim() == "gone")
}

fn hand(tx: Reply, key: &Key, mut v: Value, held: Option<i64>) {
    if let Some(until) = held {
        v["held_until"] = json!(until);
    }
    keep(key, &v);
    let _ = tx.send(Ok(shaped(v)));
}

async fn trial(mut t: Trial, command: String, tx: Reply) {
    let res = run_via(&t.cmd, command, 65536, 90).await;
    let undo_at = now_ms() + UNDO_SECS as i64 * 1000;
    let (out, status) = match res {
        Ran::Done(out, status) => (out, status),
        Ran::NotStarted => {
            let _ = tx.send(Err(bad("not_connected")));
            return;
        }
        Ran::Unknown => (Vec::new(), None),
    };
    let text = String::from_utf8_lossy(&out).to_string();
    let (pid, output) = match tried_out(&text, status, &t.tid) {
        Armed::No => {
            let _ = tx.send(Err(bad("fw_noundo")));
            return;
        }
        Armed::Unsure(output) => (None, strip_ansi(output)),
        Armed::Yes(pid, output) => (status.map(|_| pid), strip_ansi(output)),
    };
    let Some(pid) = pid else {
        t.hold.until = Some(undo_at + HOLD_LONG_MS);
        hand(tx, &t.key, json!({ "tid": t.tid, "command": t.shown, "ok": false, "status": status, "output": output, "trial": "unsure", "undo_at": undo_at, "wait": true }), t.hold.until);
        follow(&t, undo_at).await;
        return;
    };
    let status = status.unwrap_or_default();
    t.hold.armed(undo_at);
    let (knock, fresh) = confirm(&t, KNOCKS).await;
    if gets_in(knock) {
        let gone = cancel(&t.cmd, fresh, pid).await && now_ms() < undo_at;
        if gone {
            t.hold.kept();
        }
        hand(tx, &t.key, json!({ "tid": t.tid, "command": t.shown, "ok": status == 0, "status": status, "output": output, "trial": if gone { "kept" } else { "unsure" }, "undo_at": undo_at, "signin": knock != Knock::Rejected }), t.hold.until);
        return;
    }
    hand(tx, &t.key, json!({ "tid": t.tid, "command": t.shown, "ok": false, "status": status, "output": output, "trial": "cut", "undo_at": undo_at, "wait": true }), t.hold.until);
    follow(&t, undo_at).await;
}

async fn follow(t: &Trial, undo_at: i64) {
    let wait = (undo_at + 5000 - now_ms()).max(0) as u64;
    tokio::time::sleep(Duration::from_millis(wait)).await;
    let mut room = knock_room(&t.target, now_ms());
    for _ in 0..30 {
        if room > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
        room = knock_room(&t.target, now_ms());
    }
    let (knock, fresh) = confirm(t, room.max(1) as u32).await;
    if let Some(sess) = fresh {
        let _ = sess.close().await;
    }
    keep(&t.key, &json!({ "tid": t.tid, "command": t.shown, "trial": if gets_in(knock) { "back" } else { "lost" }, "undo_at": undo_at, "signin": knock != Knock::Rejected }));
}

#[derive(Deserialize)]
pub struct TryReq {
    id: String,
}

pub async fn tried(State(app): State<Shared>, headers: HeaderMap, Json(req): Json<TryReq>) -> Api<Json<Value>> {
    app.check_post_origin(&headers)?;
    let (sid, _) = app.require(&headers)?;
    Ok(Json(outcome(&sid, &req.id, true).unwrap_or_else(|| json!({}))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    async fn run(seq: &[Knock], slow: bool) -> (Knock, u32) {
        let (k, _, n) = tries(seq, slow).await;
        (k, n)
    }

    async fn tries(seq: &[Knock], slow: bool) -> (Knock, Option<()>, u32) {
        let left = std::sync::Arc::new(Mutex::new(seq.iter().copied().collect::<VecDeque<_>>()));
        knocks(
            |budget| {
                let left = left.clone();
                async move {
                    if slow {
                        tokio::time::sleep(budget).await;
                    }
                    let k = left.lock().unwrap().pop_front().unwrap_or(Knock::Out);
                    (k, (k == Knock::SignedIn).then_some(()))
                }
            },
            Duration::from_millis(300),
            Duration::from_millis(10),
            KNOCKS,
        )
        .await
    }

    #[tokio::test]
    async fn a_refusal_is_retried_and_a_rejected_sign_in_still_gets_in() {
        assert_eq!(run(&[Knock::Out, Knock::Out, Knock::SignedIn], false).await, (Knock::SignedIn, 3));
        assert_eq!(run(&[Knock::Out, Knock::Rejected], false).await, (Knock::Rejected, 2));
        assert_eq!(run(&[Knock::Rejected], false).await, (Knock::Rejected, 1));
        assert!(gets_in(Knock::Rejected) && gets_in(Knock::SignedIn) && !gets_in(Knock::Out) && !gets_in(Knock::KeyChanged));
        assert_eq!(run(&[Knock::KeyChanged, Knock::SignedIn], false).await, (Knock::KeyChanged, 1));
        assert_eq!(run(&[Knock::Out; 6], false).await, (Knock::Out, KNOCKS));
        assert_eq!(run(&[Knock::Out, Knock::SignedIn], true).await, (Knock::Out, 1));
    }

    #[test]
    fn a_trial_holds_every_firewall_action_on_that_server_for_any_account() {
        let mine = hold_keys("u1", "srv-a", Some("203.0.113.5:22"));
        let theirs = hold_keys("u2", "srv-b", Some("203.0.113.5:22"));
        let other = hold_keys("u1", "srv-c", Some("203.0.113.6:22"));
        let mut h = Hold::take(mine.clone()).unwrap();
        assert!(Hold::take(mine.clone()).is_none());
        assert!(Hold::take(theirs.clone()).is_none());
        assert!(held_in("u1", "srv-a").is_some() && held_in("u2", "srv-b").is_none());
        drop(Hold::take(other.clone()).unwrap());
        assert!(held_left(&other, now_ms()).is_none());
        h.until = Some(now_ms() + 150);
        drop(h);
        assert!(Hold::take(theirs.clone()).is_none());
        assert!(held_in("u1", "srv-a").is_some_and(|s| s == 1));
        std::thread::sleep(Duration::from_millis(200));
        let kept = Hold::take(theirs.clone()).unwrap();
        drop(kept);
        assert!(held_left(&theirs, now_ms()).is_none() && held_left(&mine, now_ms()).is_none());
    }

    #[test]
    fn fresh_connections_are_budgeted_per_server_and_a_rejected_sign_in_stops_them() {
        let target = "198.51.100.9:2222";
        let sig = [7u8; 32];
        assert_eq!(untried_why(&sig, target, now_ms()), None);
        knocked(target);
        assert_eq!(untried_why(&sig, target, now_ms()), None);
        knocked(target);
        assert_eq!(untried_why(&sig, target, now_ms()), Some("budget"));
        assert_eq!(untried_why(&sig, "198.51.100.10:22", now_ms()), None);
        assert_eq!(knock_room(target, now_ms() + KNOCK_WINDOW_MS), KNOCK_CAP);
        let other = "198.51.100.11:22";
        STALE.lock().unwrap().insert(sig);
        assert_eq!(untried_why(&sig, other, now_ms()), Some("sign"));
        assert_eq!(untried_why(&[8u8; 32], other, now_ms()), None);
        signed_in(&sig);
        assert_eq!(untried_why(&sig, other, now_ms()), None);
    }

    #[test]
    fn only_a_refused_sign_in_marks_the_saved_sign_in_stale() {
        let sig = [9u8; 32];
        let target = "198.51.100.20:22";
        mark(Knock::Reached, &sig);
        mark(Knock::Out, &sig);
        mark(Knock::SignedIn, &sig);
        assert!(gets_in(Knock::Reached));
        assert_eq!(untried_why(&sig, target, now_ms()), None);
        mark(Knock::Rejected, &sig);
        assert_eq!(untried_why(&sig, target, now_ms()), Some("sign"));
        signed_in(&sig);
    }

    #[test]
    fn the_hold_stands_from_the_arm_until_a_confirmed_cancel_even_through_a_panic() {
        let keys = hold_keys("u9", "srv-p", Some("203.0.113.90:22"));
        let mut h = Hold::take(keys.clone()).unwrap();
        h.armed(now_ms() + 60_000);
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _h = h;
            panic!("confirm failed");
        }));
        assert!(res.is_err());
        assert!(held_left(&keys, now_ms()).is_some_and(|ms| ms > 60_000));
        for key in &keys {
            HELD.lock().unwrap().remove(key);
        }
        let mut k = Hold::take(keys.clone()).unwrap();
        k.armed(now_ms() + 60_000);
        k.kept();
        drop(k);
        assert!(held_left(&keys, now_ms()).is_none());
    }

    #[tokio::test]
    async fn a_command_that_never_started_is_told_apart_from_one_whose_end_is_unknown() {
        assert_eq!(ran(Err(SshError::NotStarted("open failed".into()))), Ran::NotStarted);
        assert_eq!(ran(Err(SshError::FrameTimeout(90))), Ran::Unknown);
        assert_eq!(ran(Err(SshError::ChannelClosed)), Ran::Unknown);
        assert_eq!(ran(Ok((b"x".to_vec(), Some(0)))), Ran::Done(b"x".to_vec(), Some(0)));
        let (tx, rx) = mpsc::channel(1);
        drop(rx);
        assert_eq!(run_via(&tx, "true".into(), 10, 1).await, Ran::NotStarted);
        let (tx, mut rx) = mpsc::channel(1);
        let serve = tokio::spawn(async move {
            if let Some(Cmd::RunTry { reply, .. }) = rx.recv().await {
                let _ = reply.send(Ran::NotStarted);
            }
            if let Some(Cmd::RunTry { reply, .. }) = rx.recv().await {
                drop(reply);
            }
        });
        assert_eq!(run_via(&tx, "true".into(), 10, 1).await, Ran::NotStarted);
        assert_eq!(run_via(&tx, "true".into(), 10, 1).await, Ran::Unknown);
        serve.await.unwrap();
    }

    #[test]
    fn a_one_tap_kind_asked_ahead_without_an_undo_now_says_so() {
        assert_eq!(dry_untried("fw.enable", false, None), Some("now"));
        assert_eq!(dry_untried("fw.reload", false, None), Some("now"));
        assert_eq!(dry_untried("fw.enable", false, Some("sign")), Some("sign"));
        assert_eq!(dry_untried("fw.enable", true, None), None);
        assert_eq!(dry_untried("fw.add", false, None), None);
        assert_eq!(dry_untried("fw.delete", false, None), None);
    }

    #[test]
    fn the_second_tap_must_run_what_the_first_promised() {
        assert!(seen_ok("", "x", "", true));
        assert!(seen_ok("ufw deny 1", "ufw deny 1", TRY_B, true));
        assert!(seen_ok("ufw deny 1", "ufw deny 1", "", false));
        assert!(!seen_ok("ufw deny 1", "ufw deny 1", TRY_B, false));
        assert!(!seen_ok("ufw deny 1", "ufw deny 1", "", true));
        assert!(!seen_ok("ufw deny 1", "ufw deny 2", TRY_B, true));
    }

    #[test]
    fn an_outcome_is_kept_until_a_page_has_read_its_end() {
        let key = ("s1".to_string(), "srv".to_string());
        keep(&key, &json!({ "trial": "cut", "undo_at": now_ms() + 30_000, "wait": true }));
        let first = outcome("s1", "srv", true).unwrap();
        assert!(first["undo_in"].as_i64().is_some_and(|n| (28..=30).contains(&n)));
        assert!(outcome("s1", "srv", true).is_some());
        assert!(outcome("s2", "srv", true).is_none());
        keep(&key, &json!({ "trial": "back", "undo_at": now_ms() - 10_000 }));
        assert!(outcome("s1", "srv", false).is_some());
        assert_eq!(outcome("s1", "srv", true).unwrap()["trial"], "back");
        assert!(outcome("s1", "srv", true).is_none());
    }
}
