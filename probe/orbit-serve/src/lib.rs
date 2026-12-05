pub mod agentchat;
pub mod cast;
pub mod cfgform;
pub mod codec;
pub mod configs;
pub mod delta;
pub mod durable;
pub mod fileops;
pub mod firewall;
pub mod flow;
pub mod follow;
pub mod hostops;
pub mod journal;
pub mod pkgrun;
pub mod roots;
pub mod seal;
pub mod seen;
pub mod topology;
pub mod versions;
pub mod viewops;

use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path as AxPath, Request, State,
    },
    http::{header, HeaderMap, HeaderValue, StatusCode},
    middleware::Next,
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    routing::{get, post},
    Json, Router,
};
use probe_core::detect::parse_where;
use probe_core::model::ProcEntry;
use probe_core::rootread::{self, Outcome, RootRead};
use probe_core::parsers::system::{parse_proc_fallback, parse_proc_fallback_top, parse_ps};
use probe_core::actions::{build_steps, shown};
use probe_core::edit::{shown_steps, steps_args, STEPS_SCRIPT};
use probe_core::files::{parse_listing, KINDS as FILE_KINDS};
use probe_core::parsers::tools::{parse_history, parse_jobs, parse_ports, parse_security};
use probe_core::safety::{strip_ansi, validate_id};
use probe_core::{ONDEMAND_CRON_SCRIPT, ONDEMAND_HISTORY_SCRIPT, ONDEMAND_SECURITY_SCRIPT, ONDEMAND_SOCKETS_SCRIPT};
use probe_core::safety::shq;
use probe_core::{parse_containers, parse_frames_limit, parse_kube, RawFrame, ONDEMAND_CONTAINERS_SCRIPT, ONDEMAND_K8S_SCRIPT};
use probe_core::{parse_detect, parse_frames, Capabilities, ProbeEngine, ONDEMAND_PROCS_SCRIPT, ONDEMAND_WHERE_SCRIPT};
use probe_core::{parse_agents, ONDEMAND_AGENTS_SCRIPT, ONDEMAND_FILES_SCRIPT, ONDEMAND_PUT_SCRIPT};
use probe_core::{parsers::tools::parse_sites, ONDEMAND_SITES_SCRIPT};
use probe_ssh::{HostKeyPolicy, SshConfig, SshError, SshSession, TermEvent, Terminal};
use rand::RngCore;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    convert::Infallible,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tokio::sync::{broadcast, mpsc, oneshot, Notify};
use futures_util::stream::FuturesUnordered;
use tokio_stream::{wrappers::BroadcastStream, StreamExt};



const LIVE_IDLE: Duration = Duration::from_secs(60);
const LEAVE_GRACE: Duration = Duration::from_secs(20);

pub trait Host: Send + Sync + 'static {
    fn caller(&self, headers: &HeaderMap) -> Api<(String, String)>;
    fn check_origin(&self, headers: &HeaderMap) -> Api<()>;
    fn alive(&self, sid: &str) -> bool;
    fn sessions_of(&self, user: &str) -> HashSet<String>;
    fn open_post(&self, path: &str) -> bool;
    fn live_caps(&self, user: &str) -> (usize, usize);
    fn snapshots(&self, user: &str) -> (&'static str, versions::Limits);
    fn ssh_try(&self, user: &str, target: &str) -> Api<()>;
    fn ssh_failed(&self, user: &str, target: &str);
    fn ssh_signed_in(&self, user: &str, target: &str);
    fn note(&self, user: &str, what: &str);
    fn vault_gen(&self, user: &str) -> u64;
}

pub struct App {
    pub live: Mutex<HashMap<(String, String), Live>>,
    pub box_key: seal::BoxKey,
    pub versions: versions::Store,
    pub host: Arc<dyn Host>,
    pub roots: Mutex<roots::RootTable>,
}

pub type Shared = Arc<App>;

impl App {
    pub fn new(host: Arc<dyn Host>, versions: versions::Store) -> App {
        App { live: Mutex::new(HashMap::new()), box_key: seal::BoxKey::generate(), versions, host, roots: Mutex::new(roots::RootTable::default()) }
    }

    pub fn require(&self, headers: &HeaderMap) -> Api<(String, String)> {
        self.host.caller(headers)
    }

    pub fn check_post_origin(&self, headers: &HeaderMap) -> Api<()> {
        self.host.check_origin(headers)
    }

    pub fn session_alive(&self, sid: &str) -> bool {
        self.host.alive(sid)
    }

    pub fn sessions_of(&self, user: &str) -> HashSet<String> {
        self.host.sessions_of(user)
    }

    pub fn note(&self, user: &str, what: &str) {
        self.host.note(user, what)
    }

    pub fn vault_moved(&self, user: &str, gen: u64) {
        let mine = self.sessions_of(user);
        let msg = format!("{VAULT_EVENT}{gen}}}");
        for ((sid, _), l) in self.live.lock().unwrap().iter() {
            if mine.contains(sid) && l.tx.receiver_count() > 0 {
                let _ = l.tx.send(msg.clone());
            }
        }
    }
}

const VAULT_EVENT: &str = "{\"vault\":";

pub enum Cmd {
    Term { cols: u32, rows: u32, command: Option<String>, reply: oneshot::Sender<Option<Terminal>> },
    Agents { reply: crate::flow::Feed<String> },
    Follow { level: String, reply: crate::flow::Feed<String> },
    AgentChat { run: probe_core::agentchat::Run, slot: agentchat::Slot, reply: crate::flow::Feed<String> },
    AgentDuplex { job: agentchat::Job },
    Cast { script: String, secs: u64, reply: crate::flow::Feed<String> },
    Ping { reply: oneshot::Sender<Option<f64>> },
    Detect,
    Run { command: String, stdin: axum::body::Bytes, max: usize, secs: u64, reply: oneshot::Sender<Result<(Vec<u8>, Option<u32>), &'static str>> },
    RunTry { command: String, max: usize, secs: u64, reply: oneshot::Sender<hostops::Ran> },
}

pub struct Live {
    tab: String,
    cmd: mpsc::Sender<Cmd>,
    tx: broadcast::Sender<String>,
    stop: Arc<AtomicBool>,
    wake: Arc<Notify>,
    last: Arc<Mutex<Option<(u64, Arc<Value>)>>>,
    leaving: Arc<AtomicBool>,
    sig: [u8; 32],
    fingerprint: String,
    latency: u64,
    watching: Watching,
    long: Arc<tokio::sync::Semaphore>,
    sudo: bool,
}

type Watching = Arc<(Mutex<Vec<String>>, Notify)>;

fn set_watching(w: &Watching, list: Vec<String>) {
    let list = seen::clean(list);
    let mut cur = w.0.lock().unwrap();
    if *cur != list {
        *cur = list;
        w.1.notify_one();
    }
}

pub struct ApiErr(pub StatusCode, pub &'static str);

impl IntoResponse for ApiErr {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

pub type Api<T> = Result<T, ApiErr>;

pub fn bad(code: &'static str) -> ApiErr {
    ApiErr(StatusCode::BAD_REQUEST, code)
}

pub fn token(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    rand::rngs::OsRng.fill_bytes(&mut buf);
    codec::b64(&buf)
}

impl App {
    pub fn drop_live(&self, sid: &str, id: Option<&str>) {
        let mut live = self.live.lock().unwrap();
        live.retain(|(s, i), l| {
            let hit = s == sid && id.map_or(true, |x| x == i);
            if hit {
                l.stop.store(true, Ordering::Relaxed);
                l.wake.notify_one();
            }
            !hit
        });
    }
}

pub fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(header::COOKIE)?
        .to_str()
        .ok()?
        .split(';')
        .filter_map(|p| p.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.to_string())
}


#[derive(Deserialize)]
struct LeaveReq {
    tab: String,
}

async fn leave(State(app): State<Shared>, headers: HeaderMap, Json(req): Json<LeaveReq>) -> Api<Json<Value>> {
    app.check_post_origin(&headers)?;
    if let Ok((sid, _)) = app.require(&headers) {
        let marked: Vec<Arc<AtomicBool>> = {
            let live = app.live.lock().unwrap();
            live.iter().filter(|((s, _), l)| *s == sid && l.tab == req.tab).map(|(_, l)| l.leaving.clone()).collect()
        };
        if !marked.is_empty() {
            marked.iter().for_each(|m| m.store(true, Ordering::Relaxed));
            let app2 = app.clone();
            tokio::spawn(async move {
                tokio::time::sleep(LEAVE_GRACE).await;
                let mut live = app2.live.lock().unwrap();
                live.retain(|_, l| {
                    let hit = marked.iter().any(|m| Arc::ptr_eq(m, &l.leaving)) && l.leaving.load(Ordering::Relaxed) && l.tx.receiver_count() == 0;
                    if hit {
                        l.stop.store(true, Ordering::Relaxed);
                        l.wake.notify_one();
                    }
                    !hit
                });
            });
        }
    }
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct ConnectReq {
    id: String,
    host: String,
    port: Option<u16>,
    user: String,
    key: String,
    pin: Option<String>,
    interval_ms: Option<u64>,
    locate: Option<bool>,
    tab: Option<String>,
    resume: Option<bool>,
    watch: Option<Vec<String>>,
    sudo: Option<bool>,
    gen: Option<u64>,
}

#[derive(Deserialize)]
pub struct Sealed {
    pub v: Option<u64>,
    pub epk: String,
    pub kct: Option<String>,
    pub iv: String,
    pub ct: String,
}

impl Sealed {
    pub fn open(&self, key: &seal::BoxKey, info: &[u8], aad: &[u8]) -> Option<Vec<u8>> {
        key.open_sealed(info, self.v, &self.epk, self.kct.as_deref(), &self.iv, &self.ct, aad)
    }
}

pub fn ssh_error(e: &SshError) -> &'static str {
    match e {
        SshError::HostKeyChanged { .. } => "host_key_changed",
        SshError::AuthFailed { why: "password_off", .. } => "password_off",
        SshError::AuthFailed { why: "wrong_password", .. } => "wrong_password",
        SshError::AuthFailed { why: "needs_code", .. } => "needs_code",
        SshError::AuthFailed { .. } => "key_refused",
        SshError::KeyLoad(_) => "bad_key",
        SshError::NotPublic => "not_public",
        _ => "unreachable",
    }
}

pub async fn connect(State(app): State<Shared>, headers: HeaderMap, Json(sealed): Json<Sealed>) -> Api<Json<Value>> {
    app.check_post_origin(&headers)?;
    let (sid, user_id) = app.require(&headers)?;
    let req: ConnectReq = (|| {
        let plain = sealed.open(&app.box_key, seal::CONNECT, user_id.as_bytes())?;
        serde_json::from_slice(&plain).ok()
    })()
    .ok_or(bad("bad_seal"))?;
    if probe_core::safety::validate_id(&req.id).is_err() || req.host.trim().is_empty() || req.user.trim().is_empty() || req.key.len() > 32 * 1024 {
        return Err(bad("bad_server"));
    }
    if req.gen.is_some_and(|g| g < app.host.vault_gen(&user_id)) {
        return Err(ApiErr(StatusCode::CONFLICT, "stale"));
    }
    let sig: [u8; 32] = {
        let mut h = Sha256::new();
        for part in [req.host.trim().as_bytes(), &req.port.unwrap_or(22).to_be_bytes(), req.user.trim().as_bytes(), req.key.as_bytes(), &req.interval_ms.unwrap_or(2000).to_be_bytes()] {
            h.update((part.len() as u64).to_be_bytes());
            h.update(part);
        }
        h.finalize().into()
    };
    if req.resume == Some(true) {
        let mut live = app.live.lock().unwrap();
        let same = live.get_mut(&(sid.clone(), req.id.clone())).filter(|l| {
            l.sig == sig
                && l.sudo == req.sudo.unwrap_or(true)
                && !l.stop.load(Ordering::Relaxed)
                && l.last.lock().unwrap().is_some()
                && req.pin.as_deref().filter(|p| !p.is_empty()).map_or(true, |p| p == l.fingerprint)
        });
        if let Some(l) = same {
            l.tab = req.tab.clone().unwrap_or_default();
            l.leaving.store(false, Ordering::Relaxed);
            let _ = l.cmd.try_send(Cmd::Detect);
            set_watching(&l.watching, req.watch.clone().unwrap_or_default());
            return Ok(Json(json!({ "fingerprint": l.fingerprint, "latency_ms": l.latency, "resumed": true })));
        }
    }
    if req.sudo == Some(false) {
        if let Some(l) = app.live.lock().unwrap().get_mut(&(sid.clone(), req.id.clone())) {
            l.sudo = false;
        }
    }
    if live_full(&app, &sid, &user_id, &req.id) {
        return Err(ApiErr(StatusCode::TOO_MANY_REQUESTS, "busy"));
    }
    let tried = ssh_gate(&app, &user_id, &req.host, req.port.unwrap_or(22))?;
    app.drop_live(&sid, Some(&req.id));
    let policy = match req.pin.as_deref().filter(|p| !p.is_empty()) {
        Some(p) => HostKeyPolicy::Pinned(p.to_string()),
        None => HostKeyPolicy::Tofu(Arc::new(Mutex::new(None))),
    };
    let (key_pem, password) = if req.key.contains("PRIVATE KEY-----") {
        (Some(req.key), None)
    } else {
        (None, Some(req.key.trim_end_matches(['\r', '\n']).to_string()))
    };
    if password.as_deref().is_some_and(str::is_empty) {
        return Err(bad("bad_key"));
    }
    let cfg = SshConfig {
        host: req.host.trim().to_string(),
        port: req.port.unwrap_or(22),
        user: req.user.trim().to_string(),
        key_path: None,
        key_pem,
        password,
        host_key_policy: policy,
        keepalive_secs: 15,
    };
    let sess = match tokio::time::timeout(Duration::from_secs(20), SshSession::connect(&cfg)).await {
        Err(_) => {
            app.note(&user_id, "connect: timeout");
            return Err(bad("timeout"));
        }
        Ok(Err(e)) => {
            if matches!(e, SshError::AuthFailed { .. }) {
                app.host.ssh_failed(&user_id, &tried);
            }
            let code = match &e {
                SshError::Transport(why) if why.to_ascii_lowercase().contains("refused") => "refused",
                _ => ssh_error(&e),
            };
            app.note(&user_id, &format!("connect: {code}"));
            return Err(bad(code));
        }
        Ok(Ok(sess)) => sess,
    };
    drop(cfg);
    app.host.ssh_signed_in(&user_id, &tried);
    hostops::signed_in(&sig);
    hostops::reached(&app, &sig, &tried);
    let fingerprint = sess.fingerprint.clone();
    let latency = sess.latency_ms;
    let (tx, _) = broadcast::channel::<String>(8);
    let stop = Arc::new(AtomicBool::new(false));
    let wake = Arc::new(Notify::new());
    let last: Arc<Mutex<Option<(u64, Arc<Value>)>>> = Arc::new(Mutex::new(None));
    let leaving = Arc::new(AtomicBool::new(false));
    let (cmd_tx, mut cmd_rx) = mpsc::channel::<Cmd>(8);
    let watching: Watching = Arc::new((Mutex::new(seen::clean(req.watch.clone().unwrap_or_default())), Notify::new()));
    let key = (sid.clone(), req.id);
    let alive = app.session_alive(&sid);
    let mine = app.sessions_of(&user_id);
    let caps = app.host.live_caps(&user_id);
    if req.gen.is_some_and(|g| g < app.host.vault_gen(&user_id)) {
        let _ = sess.close().await;
        return Err(ApiErr(StatusCode::CONFLICT, "stale"));
    }
    let refused = {
        let mut live = app.live.lock().unwrap();
        let full = live_full_in(&live, &mine, &key, caps);
        if full || !alive {
            true
        } else {
            if let Some(old) = live.insert(key.clone(), Live { tab: req.tab.clone().unwrap_or_default(), cmd: cmd_tx, tx: tx.clone(), stop: stop.clone(), wake: wake.clone(), last: last.clone(), leaving, sig, fingerprint: fingerprint.clone(), latency, watching: watching.clone(), long: Arc::new(tokio::sync::Semaphore::new(MAX_LONG)), sudo: req.sudo.unwrap_or(true) }) {
                old.stop.store(true, Ordering::Relaxed);
                old.wake.notify_one();
            }
            false
        }
    };
    if refused {
        let _ = sess.close().await;
        return Err(ApiErr(StatusCode::TOO_MANY_REQUESTS, "busy"));
    }
    let interval = req.interval_ms.unwrap_or(2000);
    let locate = req.locate.unwrap_or(false);
    let sudo_on = req.sudo.unwrap_or(true);
    let root_user = user_id.clone();
    let app2 = app.clone();
    tokio::spawn(async move {
        let reason = {
            let slot: Arc<Mutex<Option<Capabilities>>> = Arc::new(Mutex::new(None));
            let mut engine = ProbeEngine::new(Default::default());
            let (slot2, slot3) = (slot.clone(), slot.clone());
            let seen: Arc<Mutex<Option<Capabilities>>> = Arc::new(Mutex::new(None));
            let seen2 = seen.clone();
            let restart = Arc::new(AtomicBool::new(false));
            let again = Arc::new(AtomicBool::new(false));
            let (restart2, again2, again3) = (restart.clone(), again.clone(), again.clone());
            let detect = async {
                if let Ok((_, frame)) = sess.run_detect().await {
                    let caps = parse_detect(&frame);
                    *seen2.lock().unwrap() = Some(caps.clone());
                    *slot2.lock().unwrap() = Some(caps);
                }
            };
            let (tx2, stop2, last2) = (tx.clone(), stop.clone(), last.clone());
            let top: Arc<Mutex<Option<Vec<ProcEntry>>>> = Arc::new(Mutex::new(None));
            let place: Arc<Mutex<Option<Value>>> = Arc::new(Mutex::new(None));
            let (top2, place2) = (top.clone(), place.clone());
            let sight: Arc<Mutex<Option<Value>>> = Arc::new(Mutex::new(None));
            let sight2 = sight.clone();
            let hold = roots::lock(&app2.roots).hold(&root_user, &key.1, (sig, sudo_on), Instant::now());
            let rooted = hold.slot.clone();
            let rooted2 = rooted.clone();
            let still = || roots::lock(&app2.roots).current(&root_user, &key.1, (sig, sudo_on));
            let (seen3, last3, tx3) = (seen.clone(), last.clone(), tx.clone());
            let mut on_frame = move |_raw: String, frame: RawFrame| {
                if let Some(c) = slot.lock().unwrap().take() {
                    engine.set_caps(c);
                }
                let mut snap = engine.ingest(&frame);
                if snap.procs.top.is_none() {
                    snap.procs.top = top2.lock().unwrap().clone();
                }
                if let Some(r) = roots::lock(&rooted2).read.as_ref() {
                    r.apply(&mut snap);
                }
                if let Ok(mut v) = serde_json::to_value(&snap) {
                    delta::round(&mut v);
                    if let (Some(w), Some(o)) = (place2.lock().unwrap().clone(), v.as_object_mut()) {
                        o.insert("where".to_string(), w);
                    }
                    if let (Some(w), Some(o)) = (sight2.lock().unwrap().clone(), v.as_object_mut()) {
                        o.insert("seen".to_string(), w);
                    }
                    let v = Arc::new(v);
                    let mut held = last2.lock().unwrap();
                    let seq = held.as_ref().map_or(1, |(n, _)| n + 1);
                    if tx2.receiver_count() > 0 {
                        let _ = tx2.send(match held.as_ref() {
                            Some((_, old)) => delta::step(seq, old, &v),
                            None => delta::full(seq, &v),
                        });
                    }
                    *held = Some((seq, v));
                }
                if restart2.swap(false, Ordering::Relaxed) {
                    again2.store(true, Ordering::Relaxed);
                    return false;
                }
                !stop2.load(Ordering::Relaxed)
            };
            let stream = async {
                loop {
                    let res = sess.stream_samples(interval, false, &mut on_frame).await;
                    if res.is_err() || !again3.swap(false, Ordering::Relaxed) {
                        break res;
                    }
                }
            };
            let side = async {
                if locate {
                    if let Ok(raw) = sess.exec_script(ONDEMAND_WHERE_SCRIPT, 8).await {
                        let found = parse_frames(&raw).into_iter().next().and_then(|f| f.sections.get("where").and_then(|t| parse_where(t)));
                        if let Some((colo, loc)) = found {
                            *place.lock().unwrap() = Some(json!({ "colo": colo, "loc": loc }));
                        }
                    }
                }
                let every = Duration::from_millis(interval.max(5000));
                loop {
                    if let Ok(raw) = sess.exec_script(ONDEMAND_PROCS_SCRIPT, 10).await {
                        if let Some(f) = parse_frames(&raw).into_iter().next() {
                            let list = match f.sections.get("procs.ps") {
                                Some(ps) => Some(parse_ps(ps)),
                                None => f.sections.get("procs.proc").map(|raw| parse_proc_fallback(raw, f.sections.get("procs.passwd").map(String::as_str))),
                            };
                            if list.is_some() {
                                *top.lock().unwrap() = list;
                            }
                        }
                    }
                    tokio::time::sleep(every).await;
                }
            };
            let look = async {
                loop {
                    let list = watching.0.lock().unwrap().clone();
                    let found = if list.is_empty() { None } else { Some(json!(seen::collect(&sess, &list).await)) };
                    *sight.lock().unwrap() = found;
                    tokio::select! {
                        _ = tokio::time::sleep(WATCH_EVERY.max(Duration::from_millis(interval))) => {}
                        _ = watching.1.notified() => {}
                    }
                }
            };
            let root = async {
                let Some(script) = rootread::script() else { return std::future::pending::<()>().await };
                let as_root = loop {
                    let user = seen3.lock().unwrap().as_ref().map(|c| c.user == "root");
                    match user {
                        Some(r) if last3.lock().unwrap().is_some() => break r,
                        _ => tokio::time::sleep(Duration::from_millis(500)).await,
                    }
                };
                let Ok(steps) = probe_core::safety::sudo_gate(sudo_on, rootread::steps(as_root)) else { return std::future::pending::<()>().await };
                let Some(command) = rootread::command(&steps) else { return std::future::pending::<()>().await };
                let every = rootread_every();
                {
                    let mut held = roots::lock(&rooted);
                    if held.read.as_ref().map(RootRead::as_root) != Some(as_root) {
                        held.read = Some(RootRead::new(as_root, every.as_secs()));
                    }
                }
                loop {
                    while tx3.receiver_count() == 0 {
                        tokio::time::sleep(Duration::from_secs(2)).await;
                    }
                    if !still() {
                        break;
                    }
                    let claimed = roots::lock(&rooted).pace.claim(Instant::now(), every);
                    if let Err(wait) = claimed {
                        tokio::time::sleep(wait.min(Duration::from_secs(5)) + Duration::from_millis(50)).await;
                        continue;
                    }
                    let claim = roots::RootClaim(rooted.clone());
                    let ran = tokio::time::timeout(Duration::from_secs(rootread::TIMEOUT_SECS + 10), sess.exec_raw(&command, script.as_bytes(), rootread::MAX_OUTPUT, rootread::TIMEOUT_SECS)).await;
                    let outcome = match ran {
                        Err(_) | Ok(Err(SshError::FrameTimeout(_))) => Outcome::Fail("timeout"),
                        Ok(Err(_)) => Outcome::Fail("failed"),
                        Ok(Ok((out, status))) => rootread::classify(&out, status, !as_root),
                    };
                    let now_unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
                    if !still() {
                        break;
                    }
                    let mut held = roots::lock(&rooted);
                    held.pace.done(Instant::now(), outcome.stops());
                    if let Some(r) = held.read.as_mut() {
                        r.record(outcome, now_unix);
                    }
                    drop(held);
                    drop(claim);
                }
                std::future::pending::<()>().await
            };
            let work = async {
                let main = async { tokio::join!(detect, stream).1 };
                tokio::select! {
                    res = main => res,
                    _ = side => Ok(()),
                    _ = look => Ok(()),
                    _ = root => Ok(()),
                }
            };
            tokio::pin!(work);
            let sess = &sess;
            let start = |cmd: Cmd| -> Job<'_> {
                match cmd {
                    Cmd::Term { cols, rows, command, reply } => Box::pin(async move {
                        let _ = reply.send(sess.open_terminal(cols, rows, command.as_deref()).await.ok());
                    }),
                    Cmd::Ping { mut reply } => Box::pin(async move {
                        tokio::select! {
                            r = sess.ping() => { let _ = reply.send(r.ok()); }
                            _ = reply.closed() => {}
                        }
                    }),
                    Cmd::Detect => {
                        let (slot, seen, restart) = (slot3.clone(), seen.clone(), restart.clone());
                        Box::pin(async move {
                            if let Ok((_, frame)) = sess.run_detect().await {
                                let caps = parse_detect(&frame);
                                let mut old = seen.lock().unwrap();
                                let same = old.as_ref().is_some_and(|o| o.commands == caps.commands && o.access == caps.access && o.groups == caps.groups);
                                if !same {
                                    *old = Some(caps.clone());
                                    *slot.lock().unwrap() = Some(caps);
                                    restart.store(true, Ordering::Relaxed);
                                }
                            }
                        })
                    }
                    Cmd::Run { command, stdin, max, secs, mut reply } => Box::pin(async move {
                        tokio::select! {
                            r = tokio::time::timeout(Duration::from_secs(secs + RUN_GRACE), sess.exec_raw(&command, &stdin, max, secs)) => {
                                let _ = reply.send(match r {
                                    Err(_) => Err("timeout"),
                                    Ok(r) => r.map_err(|e| run_error(&e)),
                                });
                            }
                            _ = reply.closed() => {}
                        }
                    }),
                    Cmd::RunTry { command, max, secs, reply } => Box::pin(async move {
                        let _ = reply.send(hostops::ran(sess.exec_raw(&command, &[], max, secs).await));
                    }),
                    Cmd::Follow { level, reply } => Box::pin(follow::run(sess, level, reply)),
                    Cmd::AgentChat { run, slot, reply } => Box::pin(agentchat::drive(sess, run, slot, reply)),
                    Cmd::AgentDuplex { job } => Box::pin(agentchat::run_job(sess, job)),
                    Cmd::Cast { script, secs, reply } => Box::pin(cast::run(sess, script, secs, reply)),
                    Cmd::Agents { reply } => Box::pin(async move {
                        let mut text = String::new();
                        let mut last = String::new();
                        let mut tell = |text: &str, done: bool| {
                            let upto = text.rfind('\n').map_or(0, |i| i + 1);
                            let Some(frame) = parse_frames(&format!("{}@@end\n", &text[..upto])).into_iter().next() else { return };
                            let Ok(mut v) = serde_json::to_value(parse_agents(&frame)) else { return };
                            v["done"] = json!(done);
                            let line = v.to_string();
                            if line != last {
                                let _ = reply.send(line.clone());
                                last = line;
                            }
                        };
                        let ran = sess
                            .exec_stream("sh -s", ONDEMAND_AGENTS_SCRIPT.as_bytes(), 64 * 1024, 15, |data| {
                                text.push_str(&String::from_utf8_lossy(data));
                                tell(&text, false);
                            })
                            .await;
                        if ran.is_ok() && text.contains("@@end") {
                            tell(&text, true);
                        }
                    }),
                }
            };
            let mut jobs: FuturesUnordered<Job<'_>> = FuturesUnordered::new();
            let mut long: FuturesUnordered<Job<'_>> = FuturesUnordered::new();
            let mut queued: std::collections::VecDeque<Cmd> = std::collections::VecDeque::new();
            let mut tick = tokio::time::interval(Duration::from_secs(5));
            let mut unwatched: Option<Instant> = None;
            loop {
                while jobs.len() < MAX_JOBS {
                    match queued.pop_front() {
                        Some(c) if c.abandoned() => {}
                        Some(c) => jobs.push(start(c)),
                        None => break,
                    }
                }
                tokio::select! {
                    res = &mut work => break match res {
                        Err(e) if !stop.load(Ordering::Relaxed) => ssh_error(&e),
                        _ => "closed",
                    },
                    _ = wake.notified() => break "closed",
                    Some(()) = long.next(), if !long.is_empty() => {}
                    Some(()) = jobs.next(), if !jobs.is_empty() => {}
                    Some(cmd) = cmd_rx.recv() => {
                        if cmd.abandoned() {
                            continue;
                        }
                        let is_long = cmd.long();
                        if !is_long && jobs.len() >= MAX_JOBS {
                            if queued.len() < MAX_QUEUED {
                                queued.push_back(cmd);
                            }
                            continue;
                        }
                        let job = start(cmd);
                        if is_long {
                            long.push(job);
                        } else {
                            jobs.push(job);
                        }
                    }
                    _ = tick.tick() => {
                        if tx.receiver_count() > 0 {
                            unwatched = None;
                        } else if unwatched.get_or_insert_with(Instant::now).elapsed() >= LIVE_IDLE {
                            break "closed";
                        }
                        if !app2.session_alive(&key.0) {
                            break "closed";
                        }
                    }
                }
            }
        };
        let _ = tx.send(json!({ "closed": reason }).to_string());
        {
            let mut live = app2.live.lock().unwrap();
            if live.get(&key).is_some_and(|l| Arc::ptr_eq(&l.stop, &stop)) {
                live.remove(&key);
            }
        }
        let _ = sess.close().await;
    });
    Ok(Json(json!({ "fingerprint": fingerprint, "latency_ms": latency })))
}

#[derive(Deserialize)]
struct IdReq {
    id: String,
}

async fn disconnect(State(app): State<Shared>, headers: HeaderMap, Json(req): Json<IdReq>) -> Api<Json<Value>> {
    app.check_post_origin(&headers)?;
    let (sid, _) = app.require(&headers)?;
    app.drop_live(&sid, Some(&req.id));
    Ok(Json(json!({ "ok": true })))
}

fn live_full_in(live: &HashMap<(String, String), Live>, mine: &HashSet<String>, key: &(String, String), (per_session, per_account): (usize, usize)) -> bool {
    !live.contains_key(key) && (live.keys().filter(|(s, _)| *s == key.0).count() >= per_session || live.keys().filter(|(s, _)| mine.contains(s)).count() >= per_account)
}

fn live_full(app: &App, sid: &str, user_id: &str, id: &str) -> bool {
    let mine = app.sessions_of(user_id);
    let caps = app.host.live_caps(user_id);
    let live = app.live.lock().unwrap();
    live_full_in(&live, &mine, &(sid.to_string(), id.to_string()), caps)
}

pub fn ssh_target(host: &str, port: u16) -> String {
    format!("{}:{}", host.trim().to_ascii_lowercase(), port)
}

pub fn ssh_gate(app: &App, user: &str, host: &str, port: u16) -> Api<String> {
    let target = ssh_target(host, port);
    app.host.ssh_try(user, &target)?;
    Ok(target)
}

fn rootread_every() -> Duration {
    Duration::from_secs(std::env::var("ORBIT_TEST_ROOTREAD_SECS").ok().and_then(|v| v.trim().parse().ok()).filter(|s| *s >= 5).unwrap_or(rootread::EVERY_SECS))
}

pub(crate) fn sudo_allowed(app: &App, headers: &HeaderMap, id: &str) -> bool {
    let Ok((sid, _)) = app.require(headers) else { return true };
    app.live.lock().unwrap().get(&(sid, id.to_string())).map_or(true, |l| l.sudo)
}

fn live_cmd(app: &App, sid: &str, id: &str) -> Api<mpsc::Sender<Cmd>> {
    app.live
        .lock()
        .unwrap()
        .get(&(sid.to_string(), id.to_string()))
        .map(|l| l.cmd.clone())
        .ok_or(ApiErr(StatusCode::NOT_FOUND, "not_connected"))
}

async fn agents(State(app): State<Shared>, headers: HeaderMap, Json(req): Json<IdReq>) -> Api<Response> {
    app.check_post_origin(&headers)?;
    let (sid, _) = app.require(&headers)?;
    let (cmd, slot) = live_long(&app, &sid, &req.id)?;
    let (reply, rx) = crate::flow::feed_held(slot);
    submit(&cmd, Cmd::Agents { reply }).await?;
    let lines = rx.map(|l| Ok::<_, Infallible>(format!("{l}\n")));
    Ok(([(header::CONTENT_TYPE, "text/event-stream"), (header::CACHE_CONTROL, "no-store")], axum::body::Body::from_stream(lines)).into_response())
}

#[derive(Deserialize)]
struct WatchingReq {
    id: String,
    watch: Vec<String>,
}

async fn watching(State(app): State<Shared>, headers: HeaderMap, Json(req): Json<WatchingReq>) -> Api<Json<Value>> {
    app.check_post_origin(&headers)?;
    let (sid, _) = app.require(&headers)?;
    let live = app.live.lock().unwrap();
    let l = live.get(&(sid, req.id)).ok_or(ApiErr(StatusCode::NOT_FOUND, "not_connected"))?;
    set_watching(&l.watching, req.watch);
    Ok(Json(json!({ "ok": true })))
}

const WATCH_EVERY: Duration = Duration::from_secs(20);

pub async fn gate(State(app): State<Shared>, req: Request, next: Next) -> Response {
    if matches!(*req.method(), axum::http::Method::GET | axum::http::Method::HEAD) {
        return next.run(req).await;
    }
    let path = req.uri().path().trim_end_matches('/').to_string();
    let mut user = None;
    if !app.host.open_post(&path) {
        match app.check_post_origin(req.headers()).and_then(|_| app.require(req.headers())) {
            Ok((_, u)) => user = Some(u),
            Err(e) => return e.into_response(),
        }
    }
    let _upload = if path.ends_with("/files/chunk") {
        let said = req.headers().get(header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<usize>().ok());
        match user.as_deref().and_then(|u| flow::BUDGET.upload(u, said.unwrap_or(MAX_CHUNK).min(MAX_CHUNK + 4096))) {
            Some(p) => Some(p),
            None => return ApiErr(StatusCode::TOO_MANY_REQUESTS, "busy").into_response(),
        }
    } else {
        None
    };
    next.run(req).await
}

const MAX_JOBS: usize = 6;
const MAX_LONG: usize = 4;
const MAX_QUEUED: usize = 24;
const RUN_GRACE: u64 = 20;
const SEND_WAIT: Duration = Duration::from_secs(5);

impl Cmd {
    fn long(&self) -> bool {
        matches!(self, Cmd::Agents { .. } | Cmd::Follow { .. } | Cmd::AgentChat { .. } | Cmd::Cast { .. } | Cmd::AgentDuplex { job: agentchat::Job::Chat { .. } })
    }

    fn abandoned(&self) -> bool {
        match self {
            Cmd::Run { reply, .. } => reply.is_closed(),
            Cmd::Ping { reply } => reply.is_closed(),
            Cmd::Term { reply, .. } => reply.is_closed(),
            Cmd::AgentDuplex { job: agentchat::Job::Query { reply, .. } } => reply.is_closed(),
            _ => false,
        }
    }
}

pub(crate) async fn submit(cmd: &mpsc::Sender<Cmd>, what: Cmd) -> Api<()> {
    match cmd.send_timeout(what, SEND_WAIT).await {
        Ok(()) => Ok(()),
        Err(mpsc::error::SendTimeoutError::Timeout(_)) => Err(ApiErr(StatusCode::TOO_MANY_REQUESTS, "busy")),
        Err(mpsc::error::SendTimeoutError::Closed(_)) => Err(bad("not_connected")),
    }
}

fn run_error(e: &SshError) -> &'static str {
    match e {
        SshError::Transport(why) if why.contains("exceeds size limit") => "too_big",
        SshError::FrameTimeout(_) => "timeout",
        e => ssh_error(e),
    }
}

pub(crate) fn live_long(app: &App, sid: &str, id: &str) -> Api<(mpsc::Sender<Cmd>, tokio::sync::OwnedSemaphorePermit)> {
    let (cmd, long) = app
        .live
        .lock()
        .unwrap()
        .get(&(sid.to_string(), id.to_string()))
        .map(|l| (l.cmd.clone(), l.long.clone()))
        .ok_or(ApiErr(StatusCode::NOT_FOUND, "not_connected"))?;
    let slot = long.try_acquire_owned().map_err(|_| ApiErr(StatusCode::TOO_MANY_REQUESTS, "busy"))?;
    Ok((cmd, slot))
}
type Job<'a> = std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>>;

const MIB: usize = 1024 * 1024;
const MAX_CHUNK: usize = 25 * MIB;
const CHUNK_SECS: u64 = 600;

async fn ping(State(app): State<Shared>, headers: HeaderMap, Json(req): Json<IdReq>) -> Api<Json<Value>> {
    app.check_post_origin(&headers)?;
    let (sid, _) = app.require(&headers)?;
    let Ok(cmd) = live_cmd(&app, &sid, &req.id) else {
        return Ok(Json(json!({ "gone": true })));
    };
    let (reply, rx) = oneshot::channel();
    submit(&cmd, Cmd::Ping { reply }).await?;
    let ms = match tokio::time::timeout(Duration::from_secs(12), rx).await {
        Err(_) => return Err(bad("timeout")),
        Ok(Err(_)) => return Err(ApiErr(StatusCode::TOO_MANY_REQUESTS, "busy")),
        Ok(Ok(ms)) => ms.ok_or(bad("unreachable"))?,
    };
    Ok(Json(json!({ "ms": ms })))
}

async fn run_on(app: &App, headers: &HeaderMap, id: &str, command: String, stdin: Vec<u8>, max: usize) -> Api<(Vec<u8>, Option<u32>)> {
    run_for(app, headers, id, command, stdin, max, 60).await
}

async fn run_for(app: &App, headers: &HeaderMap, id: &str, command: String, stdin: impl Into<axum::body::Bytes>, max: usize, secs: u64) -> Api<(Vec<u8>, Option<u32>)> {
    run_kept(app, headers, id, command, stdin.into(), max, secs).await.map(|(out, status, _)| (out, status))
}

async fn run_kept(app: &App, headers: &HeaderMap, id: &str, command: String, stdin: axum::body::Bytes, max: usize, secs: u64) -> Api<(Vec<u8>, Option<u32>, flow::Held)> {
    app.check_post_origin(headers)?;
    let (sid, user) = app.require(headers)?;
    let cmd = live_cmd(app, &sid, id)?;
    let held = flow::BUDGET.hold(&user, max.saturating_add(stdin.len())).ok_or(ApiErr(StatusCode::TOO_MANY_REQUESTS, "busy"))?;
    let (reply, rx) = oneshot::channel();
    submit(&cmd, Cmd::Run { command, stdin, max, secs, reply }).await?;
    match tokio::time::timeout(Duration::from_secs(secs + RUN_GRACE + 10), rx).await {
        Err(_) => Err(bad("timeout")),
        Ok(Err(_)) => Err(ApiErr(StatusCode::TOO_MANY_REQUESTS, "busy")),
        Ok(Ok(Err(code))) => Err(bad(code)),
        Ok(Ok(Ok((out, status)))) => Ok((out, status, held)),
    }
}

#[derive(Deserialize)]
struct FileReq {
    id: String,
    path: String,
    max: Option<usize>,
    skip: Option<u64>,
    count: Option<usize>,
}

fn clean_path(path: &str) -> Api<&str> {
    if path.len() > 4096 || path.contains('\0') {
        return Err(bad("bad_path"));
    }
    Ok(path)
}

async fn files_list(State(app): State<Shared>, headers: HeaderMap, Json(req): Json<FileReq>) -> Api<Json<Value>> {
    let command = format!("sh -s -- list {}", shq(clean_path(&req.path)?));
    let (out, _) = run_on(&app, &headers, &req.id, command, ONDEMAND_FILES_SCRIPT.as_bytes().to_vec(), 4 * 1024 * 1024).await?;
    Ok(Json(json!(parse_listing(&out, 5000).ok_or(bad("no_dir"))?)))
}

async fn files_get(State(app): State<Shared>, headers: HeaderMap, Json(req): Json<FileReq>) -> Api<Response> {
    let path = shq(clean_path(&req.path)?);
    let (command, max) = match req.count {
        Some(count) => {
            let count = count.clamp(1, MAX_CHUNK / MIB);
            (format!("sh -s -- range {} {} {}", path, count, req.skip.unwrap_or(0)), count * MIB)
        }
        None => {
            let max = req.max.unwrap_or(MIB).min(MAX_CHUNK);
            (format!("sh -s -- get {} {}", path, max), max)
        }
    };
    let (out, status, held) = run_kept(&app, &headers, &req.id, command, axum::body::Bytes::from_static(ONDEMAND_FILES_SCRIPT.as_bytes()), max + 1024, CHUNK_SECS).await?;
    if status != Some(0) {
        return Err(bad("no_file"));
    }
    let body = futures_util::stream::once(async move {
        let _held = held;
        Ok::<_, Infallible>(axum::body::Bytes::from(out))
    });
    Ok(([(header::CONTENT_TYPE, "application/octet-stream")], axum::body::Body::from_stream(body)).into_response())
}

#[derive(Deserialize)]
struct ChunkMeta {
    id: String,
    part: String,
    #[serde(default)]
    path: String,
    offset: u64,
    total: u64,
}

fn sized(out: &[u8]) -> Option<u64> {
    String::from_utf8_lossy(out).lines().find_map(|l| l.strip_prefix("SIZE").and_then(|r| r.trim().parse().ok()))
}

async fn files_chunk(State(app): State<Shared>, headers: HeaderMap, body: axum::body::Bytes) -> Api<Json<Value>> {
    let meta = headers.get("x-orbit-meta").and_then(|v| v.to_str().ok()).and_then(codec::unb64).and_then(|raw| serde_json::from_slice::<ChunkMeta>(&raw).ok()).ok_or(bad("bad_file"))?;
    if body.len() > MAX_CHUNK {
        return Err(bad("too_big"));
    }
    let command = format!("sh -c {} orbit {} {} {} {}", shq(ONDEMAND_PUT_SCRIPT), shq(clean_path(&meta.part)?), meta.offset, shq(clean_path(&meta.path)?), meta.total);
    let (out, status) = run_for(&app, &headers, &meta.id, command, body, 4096, CHUNK_SECS).await?;
    match (status, sized(&out)) {
        (Some(0), Some(size)) => Ok(Json(json!({ "size": size }))),
        _ => Err(bad("not_saved")),
    }
}

async fn files_size(State(app): State<Shared>, headers: HeaderMap, Json(req): Json<FileReq>) -> Api<Json<Value>> {
    let command = format!("sh -s -- size {}", shq(clean_path(&req.path)?));
    let (out, _) = run_on(&app, &headers, &req.id, command, ONDEMAND_FILES_SCRIPT.as_bytes().to_vec(), 4096).await?;
    Ok(Json(json!({ "size": sized(&out).unwrap_or(0) })))
}

#[derive(Deserialize)]
struct ViewReq {
    id: String,
    kind: String,
    #[serde(default)]
    a: String,
    #[serde(default)]
    b: String,
    n: Option<u32>,
}

const VIEW_MAX: usize = 4 * 1024 * 1024;
const HISTORY_MAX: usize = 320 * 1024;
const KUBE_MAX: usize = 48 * 1024 * 1024;

fn first_frame(out: &[u8], limit: usize) -> Api<RawFrame> {
    parse_frames_limit(&String::from_utf8_lossy(out), limit).into_iter().next().ok_or(bad("unreachable"))
}

pub(crate) async fn off_runtime<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Api<T> {
    tokio::task::spawn_blocking(work).await.map_err(|_| bad("failed"))
}

fn kube_name(name: &str) -> Api<&str> {
    let fine = !name.is_empty()
        && name.len() <= 253
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.')
        && name.as_bytes()[0].is_ascii_alphanumeric();
    if fine {
        Ok(name)
    } else {
        Err(bad("bad_name"))
    }
}

async fn view(State(app): State<Shared>, headers: HeaderMap, Json(req): Json<ViewReq>) -> Api<Json<Value>> {
    let lines = req.n.unwrap_or(200).clamp(10, 2000);
    let script = |text: &str| text.as_bytes().to_vec();
    let plain = |out: Vec<u8>| Json(json!({ "text": strip_ansi(&String::from_utf8_lossy(&out)) }));
    match req.kind.as_str() {
        "procs" => {
            let (out, _) = run_on(&app, &headers, &req.id, "sh -s -- 5000".to_string(), script(ONDEMAND_PROCS_SCRIPT), VIEW_MAX).await?;
            let frame = first_frame(&out, VIEW_MAX)?;
            let list = match frame.sections.get("procs.ps") {
                Some(ps) => parse_ps(ps),
                None => parse_proc_fallback_top(frame.sections.get("procs.proc").map(String::as_str).unwrap_or(""), frame.sections.get("procs.passwd").map(String::as_str), usize::MAX),
            };
            Ok(Json(json!({ "procs": list })))
        }
        "containers" => {
            let (out, _) = run_on(&app, &headers, &req.id, "sh -s -- list".to_string(), script(ONDEMAND_CONTAINERS_SCRIPT), VIEW_MAX).await?;
            Ok(Json(json!(parse_containers(&first_frame(&out, VIEW_MAX)?))))
        }
        "container.logs" => {
            let name = validate_id(&req.a).map_err(|_| bad("bad_name"))?;
            let command = format!("sh -s -- logs {} {}", shq(name), lines);
            let (out, _) = run_on(&app, &headers, &req.id, command, script(ONDEMAND_CONTAINERS_SCRIPT), VIEW_MAX).await?;
            Ok(plain(out))
        }
        "k8s" => {
            let (out, _) = run_on(&app, &headers, &req.id, "sh -s -- list".to_string(), script(ONDEMAND_K8S_SCRIPT), KUBE_MAX).await?;
            Ok(Json(off_runtime(move || first_frame(&out, KUBE_MAX).map(|f| json!(parse_kube(&f)))).await??))
        }
        "k8s.logs" | "k8s.describe" => {
            let mode = if req.kind == "k8s.logs" { "logs" } else { "describe" };
            let command = format!("sh -s -- {} {} {} {}", mode, shq(kube_name(&req.a)?), shq(kube_name(&req.b)?), lines);
            let (out, _) = run_on(&app, &headers, &req.id, command, script(ONDEMAND_K8S_SCRIPT), VIEW_MAX).await?;
            Ok(plain(out))
        }
        "ports" => {
            let (out, _) = run_on(&app, &headers, &req.id, "sh -s".to_string(), script(ONDEMAND_SOCKETS_SCRIPT), VIEW_MAX).await?;
            Ok(Json(json!({ "ports": parse_ports(&first_frame(&out, VIEW_MAX)?) })))
        }
        "security" => {
            let (out, _) = run_on(&app, &headers, &req.id, "sh -s".to_string(), script(ONDEMAND_SECURITY_SCRIPT), VIEW_MAX).await?;
            Ok(Json(json!(parse_security(&first_frame(&out, VIEW_MAX)?))))
        }
        "jobs" => {
            let (out, _) = run_on(&app, &headers, &req.id, "sh -s".to_string(), script(ONDEMAND_CRON_SCRIPT), VIEW_MAX).await?;
            Ok(Json(json!({ "jobs": parse_jobs(&first_frame(&out, VIEW_MAX)?) })))
        }
        "history" => {
            let (out, _) = run_on(&app, &headers, &req.id, "sh -s".to_string(), script(ONDEMAND_HISTORY_SCRIPT), HISTORY_MAX).await?;
            Ok(Json(json!(parse_history(&first_frame(&out, HISTORY_MAX)?))))
        }
        "sites" => {
            let (out, _) = run_on(&app, &headers, &req.id, "sh -s".to_string(), script(ONDEMAND_SITES_SCRIPT), VIEW_MAX).await?;
            Ok(Json(off_runtime(move || first_frame(&out, VIEW_MAX).map(|f| json!(parse_sites(&f)))).await??))
        }
        "firewall" => Ok(Json(firewall::view(&app, &headers, &req.id).await?)),
        "topology" => Ok(Json(topology::view(&app, &headers, &req.id).await?)),
        "configs" => configs::view(&app, &headers, &req.id, &req.a).await,
        "configs.open" => configs::open(&app, &headers, &req.id, &req.a).await,
        "configs.root" => configs::open_root(&app, &headers, &req.id, &req.a).await,
        "configs.rootdir" => configs::list_root(&app, &headers, &req.id, &req.a).await,
        "acthost" => viewops::view(&app, &headers, &req.id, &req.a).await,
        "zfs" => viewops::snaps(&app, &headers, &req.id).await,
        _ => Err(bad("bad_view")),
    }
}

#[derive(Deserialize)]
struct ActReq {
    id: String,
    kind: String,
    #[serde(default)]
    a: String,
    #[serde(default)]
    b: String,
    #[serde(default)]
    c: String,
    #[serde(default)]
    sudo: bool,
    #[serde(default)]
    dry: bool,
    #[serde(default)]
    fw: probe_core::hostact::FwReq,
    #[serde(default)]
    seen: String,
    #[serde(default)]
    once: bool,
}

async fn act(State(app): State<Shared>, headers: HeaderMap, Json(req): Json<ActReq>) -> Api<Json<Value>> {
    app.check_post_origin(&headers)?;
    app.require(&headers)?;
    let req = ActReq { dry: req.dry || (req.once && probe_core::viewact::two_taps(&req.kind, &req.fw.action)), ..req };
    if req.sudo && !sudo_allowed(&app, &headers, &req.id) {
        return Err(bad(probe_core::safety::SUDO_OFF));
    }
    if !req.dry && probe_core::viewact::two_taps(&req.kind, &req.fw.action) && req.seen.is_empty() {
        return Err(bad("act_changed"));
    }
    if probe_core::viewact::routed(&req.kind, &req.a, &req.c) {
        return viewops::act(&app, &headers, &req).await.map(Json);
    }
    if probe_core::viewact::KINDS.contains(&req.kind.as_str()) {
        return viewops::act(&app, &headers, &req).await.map(Json);
    }
    if probe_core::hostact::KINDS.contains(&req.kind.as_str()) {
        return hostops::act(&app, &headers, &req.id, &req.kind, &req.a, &req.b, &req.fw, &req.seen, req.sudo, req.dry).await.map(Json);
    }
    let mut info = Value::Null;
    let steps = if FILE_KINDS.contains(&req.kind.as_str()) {
        let plan = fileops::plan(&app, &headers, &req.id, &req.kind, &req.a, &req.b, req.sudo).await?;
        info = json!({ "b": plan.b, "type": plan.kind, "count": plan.count, "partial": plan.partial });
        vec![plan.words]
    } else {
        build_steps(&req.kind, &req.a, &req.b, &req.c, req.sudo).ok_or(bad("bad_action"))?
    };
    let steps = probe_core::safety::sudo_gate(sudo_allowed(&app, &headers, &req.id), steps).map_err(bad)?;
    let shown = match steps.as_slice() {
        [words] => shown(words),
        _ => shown_steps(&steps),
    };
    if req.dry {
        return Ok(Json(if info.is_null() { json!({ "command": shown }) } else { json!({ "command": shown, "info": info }) }));
    }
    if probe_core::viewact::two_taps(&req.kind, "") && req.seen != shown {
        return Err(bad("act_changed"));
    }
    let command = match steps.as_slice() {
        [words] => format!("sh -c 'exec \"$@\" 2>&1' orbit {}", words.iter().map(|w| shq(w)).collect::<Vec<_>>().join(" ")),
        _ => format!("sh -c {} orbit {}", shq(STEPS_SCRIPT), steps_args(&steps).iter().map(|w| shq(w)).collect::<Vec<_>>().join(" ")),
    };
    let (out, status) = run_for(&app, &headers, &req.id, command, Vec::new(), 65536, 90).await?;
    Ok(Json(json!({ "command": shown, "ok": status == Some(0), "status": status, "output": strip_ansi(&String::from_utf8_lossy(&out)) })))
}

async fn act_steps() -> Json<Value> {
    Json(json!(probe_core::viewact::STEPS.iter().map(|(k, two)| (k.to_string(), json!(if *two { 2 } else { 1 }))).collect::<serde_json::Map<String, Value>>()))
}

#[derive(Deserialize)]
struct TermOpen {
    cols: u32,
    rows: u32,
    command: Option<String>,
}

#[derive(Deserialize)]
struct TermResize {
    resize: (u32, u32),
}

async fn term(State(app): State<Shared>, headers: HeaderMap, AxPath(id): AxPath<String>, ws: WebSocketUpgrade) -> Api<Response> {
    app.check_post_origin(&headers)?;
    let (sid, _) = app.require(&headers)?;
    let cmd = live_cmd(&app, &sid, &id)?;
    let allow = sudo_allowed(&app, &headers, &id);
    Ok(ws.max_message_size(256 * 1024).on_upgrade(move |socket| term_session(socket, cmd, allow)))
}

pub const TERM_BEAT_SECS: u64 = 30;

fn term_beat() -> Duration {
    static BEAT: std::sync::OnceLock<Duration> = std::sync::OnceLock::new();
    *BEAT.get_or_init(|| Duration::from_secs(std::env::var("ORBIT_TEST_TERM_BEAT_SECS").ok().and_then(|v| v.trim().parse().ok()).filter(|s| *s >= 1).unwrap_or(TERM_BEAT_SECS)))
}

trait Pty {
    fn next(&mut self) -> impl std::future::Future<Output = TermEvent> + Send;
    fn write(&self, bytes: &[u8]) -> impl std::future::Future<Output = bool> + Send;
    fn resize(&self, cols: u32, rows: u32) -> impl std::future::Future<Output = ()> + Send;
}

impl Pty for Terminal {
    async fn next(&mut self) -> TermEvent {
        Terminal::next(self).await
    }

    async fn write(&self, bytes: &[u8]) -> bool {
        Terminal::write(self, bytes).await.is_ok()
    }

    async fn resize(&self, cols: u32, rows: u32) {
        let _ = Terminal::resize(self, cols, rows).await;
    }
}

async fn term_pump<P: Pty>(ws: &mut WebSocket, term: &mut P, beat: Duration) {
    let mut ping = tokio::time::interval_at(tokio::time::Instant::now() + beat, beat);
    ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            ev = term.next() => match ev {
                TermEvent::Data(bytes) => {
                    if ws.send(Message::Binary(bytes)).await.is_err() {
                        break;
                    }
                }
                TermEvent::Exit(code) => {
                    let _ = ws.send(Message::Text(json!({ "exit": code }).to_string())).await;
                }
                TermEvent::Closed => break,
            },
            _ = ping.tick() => {
                if ws.send(Message::Ping(Vec::new())).await.is_err() {
                    break;
                }
            }
            msg = ws.recv() => match msg {
                Some(Ok(Message::Binary(bytes))) => {
                    if !term.write(&bytes).await {
                        break;
                    }
                }
                Some(Ok(Message::Text(text))) => {
                    if let Ok(r) = serde_json::from_str::<TermResize>(&text) {
                        term.resize(r.resize.0, r.resize.1).await;
                    }
                }
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                _ => {}
            },
        }
    }
}

async fn term_session(mut ws: WebSocket, cmd: mpsc::Sender<Cmd>, allow: bool) {
    let open = match tokio::time::timeout(Duration::from_secs(10), ws.recv()).await {
        Ok(Some(Ok(Message::Text(text)))) => serde_json::from_str::<TermOpen>(&text).ok(),
        _ => None,
    };
    let Some(open) = open.filter(|o| o.command.as_ref().map_or(true, |c| c.len() <= 16 * 1024)) else {
        return;
    };
    if !allow && open.command.as_deref().is_some_and(probe_core::safety::command_elevates) {
        let _ = ws.send(Message::Text(json!({ "closed": probe_core::safety::SUDO_OFF }).to_string())).await;
        return;
    }
    let (reply, rx) = oneshot::channel();
    if submit(&cmd, Cmd::Term { cols: open.cols, rows: open.rows, command: open.command, reply }).await.is_err() {
        return;
    }
    let Ok(Some(mut term)) = rx.await else {
        let _ = ws.send(Message::Text(json!({ "closed": "failed" }).to_string())).await;
        return;
    };
    term_pump(&mut ws, &mut term, term_beat()).await;
    term.close().await;
    let _ = ws.send(Message::Text(json!({ "closed": "closed" }).to_string())).await;
}

async fn stream(State(app): State<Shared>, headers: HeaderMap, AxPath(id): AxPath<String>) -> Api<Sse<impl tokio_stream::Stream<Item = Result<Event, Infallible>>>> {
    let (sid, user) = app.require(&headers)?;
    let (rx, first) = {
        let live = app.live.lock().unwrap();
        let l = live.get(&(sid, id)).ok_or(ApiErr(StatusCode::NOT_FOUND, "not_connected"))?;
        let held = l.last.lock().unwrap();
        l.leaving.store(false, Ordering::Relaxed);
        (l.tx.subscribe(), held.clone())
    };
    let now = Event::default().event("vault").data(format!("{VAULT_EVENT}{}}}", app.host.vault_gen(&user)));
    let head = tokio_stream::iter(std::iter::once(Ok(now)).chain(first.into_iter().map(|(seq, v)| Ok(Event::default().data(delta::full(seq, &v))))));
    let tail = BroadcastStream::new(rx).filter_map(|m| m.ok().map(|js| Ok(if js.starts_with(VAULT_EVENT) { Event::default().event("vault").data(js) } else { Event::default().data(js) })));
    Ok(Sse::new(head.chain(tail)).keep_alive(KeepAlive::default()))
}

pub async fn response_headers(req: Request, next: Next) -> Response {
    let api = req.uri().path().starts_with("/api/");
    let versioned = req.uri().path().starts_with("/app/assets/") || req.uri().query().is_some_and(|q| q.split('&').any(|p| p.starts_with("v=")));
    let mut res = next.run(req).await;
    let cache = if api {
        "no-store"
    } else if versioned && res.status().is_success() {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let limited = api && res.status() == StatusCode::TOO_MANY_REQUESTS;
    let h = res.headers_mut();
    if limited && !h.contains_key(header::RETRY_AFTER) {
        h.insert(header::RETRY_AFTER, HeaderValue::from_static("600"));
    }
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    if !api {
        h.insert(header::VARY, HeaderValue::from_static("accept-encoding"));
    }
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    h.insert("x-frame-options", HeaderValue::from_static("DENY"));
    h.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    res
}

pub fn router(app: Shared) -> Router {
    Router::new()
        .route("/leave", post(leave))
        .route("/connect", post(connect))
        .route("/disconnect", post(disconnect))
        .route("/stream/:id", get(stream))
        .route("/term/:id", get(term))
        .route("/agents", post(agents))
        .route("/logs/follow", post(follow::follow))
        .route("/journal", post(journal::read))
        .route("/journal/space", post(journal::space))
        .route("/agentchat", post(agentchat::chat))
        .route("/agentchat/answer", post(agentchat::answer))
        .route("/agentchat/stop", post(agentchat::stop))
        .route("/agentlog", post(agentchat::log))
        .route("/cast", post(cast::cast))
        .route("/pkg/start", post(pkgrun::start))
        .route("/pkg/watch", post(pkgrun::watch))
        .route("/pkg/stop", post(pkgrun::stop))
        .route("/ping", post(ping))
        .route("/watching", post(watching))
        .route("/view", post(view))
        .route("/act", post(act))
        .route("/act/steps", get(act_steps))
        .route("/act/try", post(hostops::tried))
        .route("/cfgform/model", post(cfgform::model).layer(axum::extract::DefaultBodyLimit::max(cfgform::MAX_BODY)))
        .route("/cfgform/apply", post(cfgform::apply).layer(axum::extract::DefaultBodyLimit::max(cfgform::MAX_BODY)))
        .route("/versions/list", post(versions::list))
        .route("/versions/put", post(versions::put).layer(axum::extract::DefaultBodyLimit::max(versions::MAX_BODY)))
        .route("/versions/get", post(versions::get))
        .route("/versions/delete", post(versions::delete))
        .route("/files/list", post(files_list))
        .route("/files/get", post(files_get))
        .route("/files/size", post(files_size))
        .route("/files/chunk", post(files_chunk).layer(axum::extract::DefaultBodyLimit::max(MAX_CHUNK + 4096)))
        .with_state(app)
}

#[cfg(any(test, feature = "testing"))]
pub fn fake_live() -> Live {
    Live {
        tab: String::new(),
        cmd: mpsc::channel(1).0,
        tx: broadcast::channel(1).0,
        stop: Arc::new(AtomicBool::new(false)),
        wake: Arc::new(Notify::new()),
        last: Arc::new(Mutex::new(None)),
        leaving: Arc::new(AtomicBool::new(false)),
        sig: [0; 32],
        fingerprint: String::new(),
        latency: 0,
        watching: Arc::new((Mutex::new(Vec::new()), Notify::new())),
        long: Arc::new(tokio::sync::Semaphore::new(1)),
        sudo: true,
    }
}

#[cfg(any(test, feature = "testing"))]
pub fn fake_listen(app: &App, sid: &str, id: &str) -> Option<broadcast::Receiver<String>> {
    app.live.lock().unwrap().get(&(sid.to_string(), id.to_string())).map(|l| l.tx.subscribe())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Open;

    impl Host for Open {
        fn caller(&self, _headers: &HeaderMap) -> Api<(String, String)> {
            Err(ApiErr(StatusCode::UNAUTHORIZED, "signed_out"))
        }

        fn check_origin(&self, _headers: &HeaderMap) -> Api<()> {
            Ok(())
        }

        fn alive(&self, _sid: &str) -> bool {
            true
        }

        fn sessions_of(&self, _user: &str) -> HashSet<String> {
            HashSet::new()
        }

        fn open_post(&self, _path: &str) -> bool {
            false
        }

        fn live_caps(&self, _user: &str) -> (usize, usize) {
            (32, 64)
        }

        fn snapshots(&self, _user: &str) -> (&'static str, versions::Limits) {
            ("free", versions::limits("free"))
        }

        fn ssh_try(&self, _user: &str, _target: &str) -> Api<()> {
            Ok(())
        }

        fn ssh_failed(&self, _user: &str, _target: &str) {}

        fn ssh_signed_in(&self, _user: &str, _target: &str) {}

        fn note(&self, _user: &str, _what: &str) {}

        fn vault_gen(&self, _user: &str) -> u64 {
            0
        }
    }

    fn rig() -> Shared {
        Arc::new(App::new(Arc::new(Open), versions::Store::new(std::env::temp_dir().join(format!("orbit-serve-{}", std::process::id())), None)))
    }

    #[tokio::test]
    async fn a_firewall_hold_takes_the_server_from_the_live_connection() {
        let app = rig();
        for (sid, id, sig) in [("sidA", "a", [1u8; 32]), ("sidB", "b", [2u8; 32])] {
            let mut l = fake_live();
            l.sig = sig;
            app.live.lock().unwrap().insert((sid.into(), id.into()), l);
            hostops::reached(&app, &sig, &ssh_target(" Box.Example ", 22));
        }
        assert_eq!(hostops::live_target(&app, "sidA", "a").as_deref(), Some("box.example:22"));
        assert_eq!(hostops::live_target(&app, "sidA", "a"), hostops::live_target(&app, "sidB", "b"));
        assert_eq!(hostops::live_target(&app, "sidB", "a"), None);
    }

    struct Quiet(Arc<Mutex<Vec<u8>>>);

    impl Pty for Quiet {
        async fn next(&mut self) -> TermEvent {
            std::future::pending().await
        }

        async fn write(&self, bytes: &[u8]) -> bool {
            self.0.lock().unwrap().extend_from_slice(bytes);
            true
        }

        async fn resize(&self, _cols: u32, _rows: u32) {}
    }

    fn masked(op: u8, payload: &[u8]) -> Vec<u8> {
        let key = [7u8, 1, 9, 3];
        let mut out = vec![0x80 | op, 0x80 | payload.len() as u8];
        out.extend_from_slice(&key);
        out.extend(payload.iter().enumerate().map(|(i, b)| b ^ key[i % 4]));
        out
    }

    #[tokio::test]
    async fn an_idle_terminal_socket_gets_a_ping_each_beat_and_a_heartbeat_never_reaches_the_pty() {
        use std::io::{Read, Write};
        let written = Arc::new(Mutex::new(Vec::new()));
        let pty = written.clone();
        let router = Router::new().route(
            "/",
            get(move |ws: WebSocketUpgrade| {
                let pty = pty.clone();
                async move { ws.on_upgrade(move |mut socket| async move { term_pump(&mut socket, &mut Quiet(pty), Duration::from_millis(300)).await }) }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let pings = tokio::task::spawn_blocking(move || {
            let mut c = std::net::TcpStream::connect(addr).unwrap();
            c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            c.write_all(b"GET / HTTP/1.1\r\nHost: t\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n").unwrap();
            let mut head = Vec::new();
            let mut b = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") {
                c.read_exact(&mut b).unwrap();
                head.push(b[0]);
            }
            assert!(head.starts_with(b"HTTP/1.1 101"), "{}", String::from_utf8_lossy(&head));
            c.write_all(&masked(0x1, br#"{"hb":1}"#)).unwrap();
            c.write_all(&masked(0x2, b"ls\r")).unwrap();
            let start = std::time::Instant::now();
            let mut pings = Vec::new();
            while pings.len() < 2 {
                let mut h = [0u8; 2];
                c.read_exact(&mut h).unwrap();
                let mut body = vec![0u8; (h[1] & 0x7f) as usize];
                c.read_exact(&mut body).unwrap();
                if h[0] & 0x0f == 0x9 {
                    pings.push(start.elapsed());
                }
            }
            c.write_all(&masked(0x8, &[])).unwrap();
            pings
        })
        .await
        .unwrap();
        assert!(pings[0] >= Duration::from_millis(200) && pings[0] < Duration::from_millis(1500), "{pings:?}");
        assert!(pings[1] - pings[0] >= Duration::from_millis(200), "{pings:?}");
        assert_eq!(written.lock().unwrap().as_slice(), b"ls\r");
    }
}
