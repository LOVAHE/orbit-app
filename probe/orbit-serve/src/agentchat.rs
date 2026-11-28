use crate::{bad, live_cmd, Api, Cmd, Shared};
use axum::{
    extract::State,
    http::{header, HeaderMap},
    response::{IntoResponse, Response},
    Json,
};
use probe_core::agentchat::{build, duplex, launch, marker, stop_command, valid_dir, Agent, Answer, Duplex, Marker, Parser, Phase, Run, Step, STOP_SCRIPT};
use probe_core::agentchat::parent_of;
use probe_core::agentlog;
use probe_core::codex::{self, Got, Query};
use probe_core::duplex::Probe;
use probe_core::agy;
use probe_ssh::{DuplexEvent, SshSession};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
use std::convert::Infallible;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot};
use tokio_stream::StreamExt;

const RUN_SECS: u64 = 30 * 60;
const MAX_OUT: usize = 1024 * 1024 * 1024;
const MAX_LINE: usize = 1024 * 1024;
const SAY_MAX: usize = 2 * 1024 * 1024;
const QUERY_LINE: usize = 4 * 1024 * 1024;
const RUN_HOLD: usize = 24 * 1024 * 1024;
const QUERY_HOLD: usize = 20 * 1024 * 1024;
const BEAT: Duration = Duration::from_secs(2);
const PER_SERVER: usize = 2;
const GRACE: Duration = Duration::from_secs(10);
const QUERY_SECS: u64 = 20;

static RUNNING: Mutex<Option<HashMap<(String, String), usize>>> = Mutex::new(None);
static RUNS: Mutex<Option<HashMap<String, (String, mpsc::UnboundedSender<Ctl>)>>> = Mutex::new(None);

pub enum Ctl {
    Answer { request: String, answer: Answer, done: oneshot::Sender<Result<(), &'static str>> },
    Stop,
}

pub struct Slot {
    key: (String, String),
    run: String,
    ctl: Option<mpsc::UnboundedReceiver<Ctl>>,
    _held: Option<crate::flow::Held>,
}

impl Slot {
    fn take(sid: &str, id: &str) -> Option<Slot> {
        let key = (sid.to_string(), id.to_string());
        {
            let mut g = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
            let n = g.get_or_insert_with(HashMap::new).entry(key.clone()).or_insert(0);
            if *n >= PER_SERVER {
                return None;
            }
            *n += 1;
        }
        let run = crate::token(18);
        let (tx, rx) = mpsc::unbounded_channel();
        RUNS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(run.clone(), (sid.to_string(), tx));
        Some(Slot { key, run, ctl: Some(rx), _held: None })
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        if let Some(map) = RUNS.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            map.remove(&self.run);
        }
        let mut g = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(map) = g.as_mut() {
            if let Some(n) = map.get_mut(&self.key) {
                *n = n.saturating_sub(1);
                if *n == 0 {
                    map.remove(&self.key);
                }
            }
        }
    }
}

fn control(sid: &str, run: &str) -> Option<mpsc::UnboundedSender<Ctl>> {
    let g = RUNS.lock().unwrap_or_else(|e| e.into_inner());
    g.as_ref()?.get(run).filter(|(owner, _)| owner == sid).map(|(_, tx)| tx.clone())
}

async fn recv(ctl: &mut Option<mpsc::UnboundedReceiver<Ctl>>) -> Option<Ctl> {
    match ctl {
        Some(rx) => rx.recv().await,
        None => std::future::pending().await,
    }
}

pub enum Job {
    Chat { duplex: Duplex, fallback: Run, slot: Slot, reply: crate::flow::Feed<String> },
    Query { command: String, query: Box<dyn Probe>, secs: u64, reply: oneshot::Sender<Got>, held: std::sync::Arc<crate::flow::Held> },
}

pub async fn run_job(sess: &SshSession, job: Job) {
    match job {
        Job::Chat { duplex, fallback, slot, reply } => chat_duplex(sess, duplex, fallback, slot, reply).await,
        Job::Query { command, query, secs, reply, held } => {
            let got = ask_server(sess, &command, query, secs).await;
            let _ = reply.send(got);
            drop(held);
        }
    }
}

#[derive(Deserialize)]
pub struct ChatReq {
    id: String,
    agent: String,
    path: String,
    #[serde(default)]
    dir: String,
    #[serde(default)]
    resume: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    prompt: String,
    #[serde(default)]
    dry: bool,
}

fn one_way(agent: &str) -> bool {
    std::env::var("ORBIT_ONEWAY").is_ok_and(|v| v.split(',').any(|a| a.trim() == agent))
}

pub async fn chat(State(app): State<Shared>, headers: HeaderMap, Json(req): Json<ChatReq>) -> Api<Response> {
    app.check_post_origin(&headers)?;
    let (sid, user) = app.require(&headers)?;
    let dir = if req.dir.trim().is_empty() { "~".to_string() } else { req.dir.trim().to_string() };
    let prompt = if req.dry { "-" } else { req.prompt.as_str() };
    let run = build(&req.agent, &req.path, &dir, req.resume.as_deref(), req.model.as_deref(), prompt).map_err(bad)?;
    let two = if one_way(&req.agent) { None } else { Some(duplex(&req.agent, &req.path, &dir, req.resume.as_deref(), req.model.as_deref(), prompt).map_err(bad)?) };
    if req.dry {
        let duplex = two.is_some();
        let argv = two.map(|d| d.argv).unwrap_or(run.argv);
        return Ok(Json(json!({ "argv": argv, "duplex": duplex })).into_response());
    }
    let (cmd, long) = crate::live_long(&app, &sid, &req.id)?;
    let held = crate::flow::AGENTS.hold(&user, RUN_HOLD).ok_or(crate::ApiErr(axum::http::StatusCode::TOO_MANY_REQUESTS, "busy"))?;
    let mut slot = Slot::take(&sid, &req.id).ok_or(bad("busy"))?;
    slot._held = Some(held);
    let (reply, rx) = crate::flow::feed_held(long);
    match two {
        Some(d) => {
            let _ = reply.send(json!({ "argv": d.argv, "run": slot.run, "duplex": true }).to_string());
            crate::submit(&cmd, Cmd::AgentDuplex { job: Job::Chat { duplex: d, fallback: run, slot, reply } }).await?;
        }
        None => {
            let _ = reply.send(json!({ "argv": run.argv, "run": slot.run }).to_string());
            crate::submit(&cmd, Cmd::AgentChat { run, slot, reply }).await?;
        }
    }
    let lines = rx.map(|l| Ok::<_, Infallible>(format!("{l}\n")));
    Ok(([(header::CONTENT_TYPE, "text/event-stream"), (header::CACHE_CONTROL, "no-store")], axum::body::Body::from_stream(lines)).into_response())
}

fn plain_id(text: &str) -> bool {
    !text.is_empty() && text.len() <= 64 && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[derive(Deserialize)]
pub struct AnswerReq {
    run: String,
    request: String,
    #[serde(flatten)]
    answer: Answer,
}

pub async fn answer(State(app): State<Shared>, headers: HeaderMap, Json(req): Json<AnswerReq>) -> Api<Json<serde_json::Value>> {
    app.check_post_origin(&headers)?;
    let (sid, _) = app.require(&headers)?;
    if !plain_id(&req.run) || !plain_id(&req.request) {
        return Err(bad("no_run"));
    }
    let tx = control(&sid, &req.run).ok_or(bad("no_run"))?;
    let (done, rx) = oneshot::channel();
    tx.send(Ctl::Answer { request: req.request, answer: req.answer, done }).map_err(|_| bad("no_run"))?;
    match tokio::time::timeout(Duration::from_secs(15), rx).await {
        Ok(Ok(Ok(()))) => Ok(Json(json!({ "ok": true }))),
        Ok(Ok(Err(code))) => Err(bad(code)),
        _ => Err(bad("no_run")),
    }
}

#[derive(Deserialize)]
pub struct StopReq {
    run: String,
}

pub async fn stop(State(app): State<Shared>, headers: HeaderMap, Json(req): Json<StopReq>) -> Api<Json<serde_json::Value>> {
    app.check_post_origin(&headers)?;
    let (sid, _) = app.require(&headers)?;
    if !plain_id(&req.run) {
        return Err(bad("no_run"));
    }
    let tx = control(&sid, &req.run).ok_or(bad("no_run"))?;
    tx.send(Ctl::Stop).map_err(|_| bad("no_run"))?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Default)]
struct Lines {
    buf: Vec<u8>,
    seen: usize,
    skip: bool,
}

enum Piece {
    Line(Vec<u8>),
    Cut,
}

impl Lines {
    fn feed(&mut self, data: &[u8], max: usize) -> Vec<Piece> {
        let mut out = Vec::new();
        let mut data = data;
        if self.skip {
            match data.iter().position(|b| *b == b'\n') {
                Some(i) => {
                    self.skip = false;
                    data = &data[i + 1..];
                }
                None => return out,
            }
        }
        self.buf.extend_from_slice(data);
        let mut from = 0;
        let mut at = self.seen;
        while let Some(i) = self.buf[at..].iter().position(|b| *b == b'\n') {
            let end = at + i + 1;
            if end - from > max + 1 {
                out.push(Piece::Cut);
            } else {
                out.push(Piece::Line(self.buf[from..end].to_vec()));
            }
            from = end;
            at = end;
        }
        if from > 0 {
            self.buf.drain(..from);
        }
        self.seen = self.buf.len();
        if self.buf.len() > max {
            self.seen = 0;
            self.skip = true;
            self.buf = Vec::new();
            out.push(Piece::Cut);
        }
        out
    }

    fn rest(&mut self) -> Vec<u8> {
        self.seen = 0;
        std::mem::take(&mut self.buf)
    }
}

fn ev_line(ev: serde_json::Value) -> String {
    let text = json!({ "ev": ev }).to_string();
    if text.len() > SAY_MAX {
        return cut_line();
    }
    text
}

fn cut_line() -> String {
    json!({ "cut": true }).to_string()
}

enum End {
    Exit(Option<u32>),
    Failed,
    Stopped,
    Timeout,
}

pub async fn drive(sess: &SshSession, run: Run, mut slot: Slot, reply: crate::flow::Feed<String>) {
    let mut ctl = slot.ctl.take();
    let _slot = slot;
    let pgid = AtomicU32::new(0);
    let mut parser = Parser::new(run.agent);
    let mut buf = Lines::default();
    let mut live = false;
    let mut nodir = false;
    let started = Instant::now();
    let end = {
        let mut handle = |line: &[u8], live: &mut bool, nodir: &mut bool| {
            let text = String::from_utf8_lossy(line);
            if !*live {
                match marker(&text) {
                    Some(Marker::Started(g)) => {
                        pgid.store(g, Ordering::Relaxed);
                        *live = true;
                        let _ = reply.send(json!({ "started": true }).to_string());
                    }
                    Some(Marker::NoDir) => *nodir = true,
                    Some(Marker::Cwd(_)) | None => {}
                }
                return;
            }
            let parent = parent_of(run.agent, &text);
            for ev in parser.line(&text) {
                let mut ev = json!(ev);
                if let Some(p) = &parent {
                    ev["parent"] = json!(p);
                }
                let _ = reply.send(ev_line(ev));
            }
        };
        let work = sess.exec_stream(&run.command, &run.stdin, MAX_OUT, RUN_SECS, |data| {
            for piece in buf.feed(data, MAX_LINE) {
                match piece {
                    Piece::Line(line) => handle(&line, &mut live, &mut nodir),
                    Piece::Cut => {
                        let _ = reply.send(cut_line());
                    }
                }
            }
        });
        tokio::pin!(work);
        let deadline = tokio::time::sleep(Duration::from_secs(RUN_SECS));
        tokio::pin!(deadline);
        let mut beat = tokio::time::interval(BEAT);
        let first = loop {
            tokio::select! {
                r = &mut work => break Some(match r { Ok(code) => End::Exit(code), Err(_) => End::Failed }),
                _ = &mut deadline => break None,
                _ = reply.closed() => break None,
                c = recv(&mut ctl) => match c {
                    Some(Ctl::Stop) => break None,
                    Some(Ctl::Answer { done, .. }) => { let _ = done.send(Err("no_request")); }
                    None => ctl = None,
                },
                _ = beat.tick() => { let _ = reply.send(String::new()); }
            }
        };
        match first {
            Some(end) => end,
            None => {
                let timed_out = !reply.is_closed() && started.elapsed() >= Duration::from_secs(RUN_SECS);
                let wait = Instant::now();
                let mut finished = false;
                while !finished && pgid.load(Ordering::Relaxed) == 0 && wait.elapsed() < Duration::from_secs(10) {
                    tokio::select! {
                        _ = &mut work => finished = true,
                        _ = tokio::time::sleep(Duration::from_millis(200)) => {}
                    }
                }
                if !finished {
                    if let Some(command) = stop_command(pgid.load(Ordering::Relaxed)) {
                        let stop = sess.exec_raw(&command, STOP_SCRIPT.as_bytes(), 64 * 1024, 30);
                        let _ = tokio::join!(stop, tokio::time::timeout(Duration::from_secs(20), &mut work));
                    }
                }
                if timed_out { End::Timeout } else { End::Stopped }
            }
        }
    };
    let buf = buf.rest();
    if !buf.is_empty() && live {
        for ev in parser.line(&String::from_utf8_lossy(&buf)) {
            let _ = reply.send(ev_line(json!(ev)));
        }
    }
    let ms = started.elapsed().as_millis() as u64;
    let last = match end {
        End::Exit(_) if nodir => json!({ "end": true, "fail": "nodir", "ms": ms }),
        End::Exit(code) => json!({ "end": true, "code": code, "started": live, "ms": ms }),
        End::Failed => json!({ "end": true, "fail": "failed", "ms": ms }),
        End::Stopped => json!({ "end": true, "stopped": true, "ms": ms }),
        End::Timeout => json!({ "end": true, "fail": "timeout", "ms": ms }),
    };
    let _ = reply.send(last.to_string());
}

async fn put(ch: &mut probe_ssh::Duplex, reply: &crate::flow::Feed<String>, step: Step, over: bool) {
    put_from(ch, reply, step, over, None).await;
}

async fn put_from(ch: &mut probe_ssh::Duplex, reply: &crate::flow::Feed<String>, step: Step, over: bool, parent: Option<&str>) {
    for ev in step.events {
        let mut ev = json!(ev);
        if let Some(p) = parent {
            ev["parent"] = json!(p);
        }
        let _ = reply.send(ev_line(ev));
    }
    if !step.write.is_empty() && ch.stdin_open() {
        let mut text = step.write.join("\n");
        text.push('\n');
        let _ = ch.write(text.as_bytes()).await;
    }
    if step.close || over {
        ch.close_stdin().await;
    }
}

type Kill<'a> = Pin<Box<dyn Future<Output = ()> + Send + 'a>>;

fn killer(sess: &SshSession, pgid: u32) -> Option<Kill<'_>> {
    let command = stop_command(pgid)?;
    Some(Box::pin(async move {
        let _ = sess.exec_raw(&command, STOP_SCRIPT.as_bytes(), 64 * 1024, 30).await;
    }))
}

async fn chat_duplex(sess: &SshSession, mut d: Duplex, fallback: Run, mut slot: Slot, reply: crate::flow::Feed<String>) {
    let mut ctl = slot.ctl.take();
    let started = Instant::now();
    let Ok(mut ch) = sess.exec_duplex(&d.command, MAX_OUT).await else {
        let _ = reply.send(json!({ "end": true, "fail": "failed", "ms": started.elapsed().as_millis() as u64 }).to_string());
        return;
    };
    let driver = &mut d.driver;
    let first = driver.start();
    put(&mut ch, &reply, first, false).await;
    let mut buf = Lines::default();
    let (mut live, mut nodir, mut pgid) = (false, false, 0u32);
    let (mut asked_stop, mut dropped, mut timed_out, mut too_big) = (false, false, false, false);
    let mut code: Option<u32> = None;
    let mut grace: Option<Instant> = None;
    let mut over_at: Option<Instant> = None;
    let mut kill: Option<Kill<'_>> = None;
    let mut killed: Option<Instant> = None;
    let mut beat = tokio::time::interval(BEAT);
    loop {
        tokio::select! {
            ev = ch.next() => match ev {
                DuplexEvent::Data(data) => {
                    for piece in buf.feed(&data, MAX_LINE) {
                        let line = match piece {
                            Piece::Line(line) => line,
                            Piece::Cut => {
                                let _ = reply.send(cut_line());
                                continue;
                            }
                        };
                        let text = String::from_utf8_lossy(&line).into_owned();
                        if !live {
                            match marker(&text) {
                                Some(Marker::Started(g)) => {
                                    pgid = g;
                                    live = true;
                                    let _ = reply.send(json!({ "started": true }).to_string());
                                }
                                Some(Marker::Cwd(dir)) => driver.cwd(&dir),
                                Some(Marker::NoDir) => nodir = true,
                                None => {}
                            }
                            continue;
                        }
                        let parent = parent_of(fallback.agent, &text);
                        let step = driver.line(&text);
                        let over = driver.phase().over();
                        put_from(&mut ch, &reply, step, over, parent.as_deref()).await;
                    }
                }
                DuplexEvent::Closed(status) => {
                    code = status;
                    break;
                }
                DuplexEvent::TooBig => {
                    too_big = true;
                    break;
                }
            },
            c = recv(&mut ctl) => match c {
                Some(Ctl::Answer { done, .. }) if !ch.stdin_open() => { let _ = done.send(Err("no_request")); }
                Some(Ctl::Answer { request, answer, done }) => match driver.answer(&request, &answer) {
                    Ok(step) => {
                        let over = driver.phase().over();
                        put(&mut ch, &reply, step, over).await;
                        let _ = done.send(Ok(()));
                    }
                    Err(e) => { let _ = done.send(Err(e)); }
                },
                Some(Ctl::Stop) => {
                    if !asked_stop {
                        asked_stop = true;
                        let step = driver.interrupt();
                        let over = driver.phase().over();
                        put(&mut ch, &reply, step, over).await;
                        grace.get_or_insert(Instant::now() + GRACE);
                    }
                }
                None => ctl = None,
            },
            _ = reply.closed(), if !dropped => {
                dropped = true;
                asked_stop = true;
                let step = driver.interrupt();
                let over = driver.phase().over();
                put(&mut ch, &reply, step, over).await;
                grace.get_or_insert(Instant::now() + GRACE);
            }
            _ = async { if let Some(k) = kill.as_mut() { k.await } }, if kill.is_some() => {
                kill = None;
            }
            _ = beat.tick() => {
                let _ = reply.send(String::new());
                let now = Instant::now();
                if driver.phase().over() {
                    over_at.get_or_insert(now);
                }
                if !timed_out && started.elapsed() >= Duration::from_secs(RUN_SECS) {
                    timed_out = true;
                    let step = driver.interrupt();
                    let over = driver.phase().over();
                    put(&mut ch, &reply, step, over).await;
                    grace.get_or_insert(now + GRACE);
                }
                let starting = driver.phase() == Phase::Starting && started.elapsed() >= Duration::from_secs(driver.start_limit());
                let late = grace.is_some_and(|g| now >= g) || over_at.is_some_and(|o| now >= o + GRACE) || starting;
                if late && killed.is_none() {
                    killed = Some(now);
                    ch.close_stdin().await;
                    kill = killer(sess, pgid);
                }
                if killed.is_some_and(|k| now >= k + Duration::from_secs(30)) {
                    break;
                }
            }
        }
    }
    drop(kill);
    let buf = buf.rest();
    if !buf.is_empty() && live {
        let step = driver.line(&String::from_utf8_lossy(&buf));
        put(&mut ch, &reply, step, true).await;
    }
    if too_big || killed.is_some() {
        if killed.is_none() {
            if let Some(k) = killer(sess, pgid) {
                k.await;
            }
        }
        ch.close().await;
    }
    let tail = driver.exited();
    for ev in tail.events {
        let _ = reply.send(ev_line(json!(ev)));
    }
    let ms = started.elapsed().as_millis() as u64;
    if nodir {
        let _ = reply.send(json!({ "end": true, "fail": "nodir", "ms": ms }).to_string());
        return;
    }
    let phase = driver.phase();
    if phase == Phase::Fallback && !asked_stop && !too_big && !reply.is_closed() {
        drop(ch);
        let _ = reply.send(json!({ "argv": fallback.argv, "fallback": true }).to_string());
        slot.ctl = ctl;
        drive(sess, fallback, slot, reply).await;
        return;
    }
    let last = if timed_out {
        json!({ "end": true, "fail": "timeout", "ms": ms })
    } else if asked_stop || phase == Phase::Stopped || phase == Phase::Fallback {
        json!({ "end": true, "stopped": true, "ms": ms })
    } else if too_big {
        json!({ "end": true, "fail": "failed", "ms": ms })
    } else if let Some(fail) = driver.failure() {
        json!({ "end": true, "fail": fail, "ms": ms })
    } else if phase == Phase::Done {
        json!({ "end": true, "code": code, "started": live, "ms": ms })
    } else if code.is_some_and(|c| c != 0) {
        json!({ "end": true, "code": code, "started": live, "ms": ms })
    } else {
        json!({ "end": true, "fail": "ended", "ms": ms })
    };
    let _ = reply.send(last.to_string());
}

async fn ask_server(sess: &SshSession, command: &str, mut q: Box<dyn Probe>, secs: u64) -> Got {
    let Ok(mut ch) = sess.exec_duplex(command, codex::QUERY_OUT_MAX).await else { return Got::Unusable };
    let first = q.start();
    let mut text = first.write.join("\n");
    text.push('\n');
    let _ = ch.write(text.as_bytes()).await;
    let pgid = AtomicU32::new(0);
    let mut live = false;
    let mut buf = Lines::default();
    let mut got: Option<Got> = None;
    let mut q = Some(q);
    let work = async {
        loop {
            match ch.next().await {
                DuplexEvent::Data(data) => {
                    for piece in buf.feed(&data, QUERY_LINE) {
                        let Piece::Line(line) = piece else { return };
                        let Some(mut probe) = q.take() else { return };
                        let line = String::from_utf8_lossy(&line).into_owned();
                        if !live {
                            match marker(&line) {
                                Some(Marker::Started(g)) => {
                                    pgid.store(g, Ordering::Relaxed);
                                    live = true;
                                }
                                Some(Marker::Cwd(dir)) => probe.cwd(&dir),
                                Some(Marker::NoDir) => return,
                                None => {}
                            }
                            q = Some(probe);
                            continue;
                        }
                        let Ok((probe, step)) = tokio::task::spawn_blocking(move || {
                            let step = probe.line(&line);
                            (probe, step)
                        })
                        .await
                        else {
                            return;
                        };
                        q = Some(probe);
                        if !step.write.is_empty() {
                            let mut text = step.write.join("\n");
                            text.push('\n');
                            let _ = ch.write(text.as_bytes()).await;
                        }
                        if step.close {
                            ch.close_stdin().await;
                        }
                        if let Some(g) = step.got {
                            got = Some(g);
                            return;
                        }
                    }
                }
                DuplexEvent::Closed(_) | DuplexEvent::TooBig => return,
            }
        }
    };
    let finished = tokio::time::timeout(Duration::from_secs(secs), work).await.is_ok();
    ch.close_stdin().await;
    if !finished {
        if let Some(k) = killer(sess, pgid.load(Ordering::Relaxed)) {
            k.await;
        }
    }
    ch.close().await;
    got.or_else(|| q.as_mut().map(|q| q.exited())).unwrap_or(Got::Unusable)
}

async fn query(app: &crate::App, sid: &str, user: &str, id: &str, command: String, q: impl Probe + 'static) -> (Got, Option<std::sync::Arc<crate::flow::Held>>) {
    let Ok(cmd) = live_cmd(app, sid, id) else { return (Got::Unusable, None) };
    let Some(held) = crate::flow::AGENTS.hold(user, QUERY_HOLD).map(std::sync::Arc::new) else { return (Got::Unusable, None) };
    let (reply, rx) = oneshot::channel();
    if crate::submit(&cmd, Cmd::AgentDuplex { job: Job::Query { command, query: Box::new(q), secs: QUERY_SECS, reply, held: held.clone() } }).await.is_err() {
        return (Got::Unusable, None);
    }
    let got = tokio::time::timeout(Duration::from_secs(QUERY_SECS + 40), rx).await.ok().and_then(|r| r.ok()).unwrap_or(Got::Unusable);
    (got, Some(held))
}

#[derive(Deserialize)]
pub struct LogReq {
    id: String,
    agent: String,
    #[serde(default)]
    dir: String,
    #[serde(default)]
    session: String,
    #[serde(default)]
    list: bool,
    #[serde(default)]
    path: String,
}

const LOG_SECS: u64 = 20;
const LOG_MAX: usize = agentlog::RECORD_MAX + 64 * 1024;

pub async fn log(State(app): State<Shared>, headers: HeaderMap, Json(req): Json<LogReq>) -> Api<Json<serde_json::Value>> {
    app.check_post_origin(&headers)?;
    let (sid, user) = app.require(&headers)?;
    let agent = Agent::from_id(&req.agent).ok_or(bad("unsupported"))?;
    let dir = if req.dir.trim().is_empty() { "~".to_string() } else { req.dir.trim().to_string() };
    let command = if req.list { agentlog::list_command(agent, &dir) } else { agentlog::read_command(agent, &req.session) }.map_err(bad)?;
    let list = req.list;
    if agent == Agent::Agy && !one_way(&req.agent) && probe_core::agentchat::valid_path(agent, &req.path) && valid_dir(&dir) {
        let argv = agy::argv(&req.path);
        let (got, held) = if list { query(&app, &sid, &user, &req.id, launch(&dir, &argv), agy::Query::list()).await } else if let Some(q) = agy::Query::read(&req.session) { query(&app, &sid, &user, &req.id, launch(&dir, &argv), q).await } else { (Got::Unusable, None) };
        if let Got::Value(v) = got {
            let answer = crate::off_runtime(move || if list { json!({ "list": agy::parse_sessions(&v), "source": "server" }) } else { json!(agy::parse_replay(&v)) }).await?;
            drop(held);
            return Ok(Json(answer));
        }
    }
    if !agentlog::readable(agent) {
        return Ok(Json(json!({ "unsupported": true })));
    }
    if agent == Agent::Codex && probe_core::agentchat::valid_path(agent, &req.path) && valid_dir(&dir) {
        let argv = codex::argv(&req.path);
        let asked = if list { Some((launch(&dir, &argv), Query::list())) } else { Query::read(&req.session).map(|q| (launch("~", &argv), q)) };
        if let Some((command, q)) = asked {
            if let (Got::Value(v), held) = query(&app, &sid, &user, &req.id, command, q).await {
                let answer = crate::off_runtime(move || if list { json!({ "list": codex::parse_threads(&v), "source": "server" }) } else { json!(codex::parse_turns(&v)) }).await?;
                drop(held);
                return Ok(Json(answer));
            }
        }
    }
    let (out, _) = crate::run_for(&app, &headers, &req.id, command, agentlog::LOG_SCRIPT.as_bytes().to_vec(), LOG_MAX, LOG_SECS).await?;
    let answer = crate::off_runtime(move || {
        let text = String::from_utf8_lossy(&out);
        if list {
            json!({ "list": agentlog::parse_list(agent, &text) })
        } else {
            json!(agentlog::parse_record(agent, &text))
        }
    })
    .await?;
    Ok(Json(answer))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_split_by_looking_only_at_new_bytes() {
        let text = |p: &Piece| match p {
            Piece::Line(l) => format!("L:{}", String::from_utf8_lossy(l)),
            Piece::Cut => "X".to_string(),
        };
        let mut b = Lines::default();
        assert!(b.feed(b"{\"a\":", 64).is_empty());
        assert_eq!(b.seen, 5);
        let got: Vec<String> = b.feed(b"1}\n{\"b\":2}\nhalf", 64).iter().map(text).collect();
        assert_eq!(got, ["L:{\"a\":1}\n", "L:{\"b\":2}\n"]);
        assert_eq!((b.buf.as_slice(), b.seen), (&b"half"[..], 4));
        let got: Vec<String> = b.feed(b" more\n\n", 64).iter().map(text).collect();
        assert_eq!(got, ["L:half more\n", "L:\n"]);
        let got: Vec<String> = b.feed(&[b'x'; 10], 8).iter().map(text).collect();
        assert_eq!(got, ["X"]);
        assert!(b.buf.is_empty() && b.seen == 0);
        assert!(b.feed(&[b'x'; 100], 8).is_empty());
        let got: Vec<String> = b.feed(b"xx\nok\n", 8).iter().map(text).collect();
        assert_eq!(got, ["L:ok\n"]);
        let got: Vec<String> = b.feed(b"12345\n123456789\nfine\n", 8).iter().map(text).collect();
        assert_eq!(got, ["L:12345\n", "X", "L:fine\n"]);
        let _ = b.feed(b"tail", 8);
        assert_eq!(b.rest(), b"tail");
        let big = vec![b'y'; MAX_LINE - 1];
        let mut b = Lines::default();
        let started = Instant::now();
        for chunk in big.chunks(4096) {
            assert!(b.feed(chunk, MAX_LINE).is_empty());
        }
        let got = b.feed(b"\n", MAX_LINE);
        assert!(matches!(got.as_slice(), [Piece::Line(l)] if l.len() == big.len() + 1));
        assert!(started.elapsed() < Duration::from_secs(2));
        let mut b = Lines::default();
        let mut cuts = 0;
        for chunk in vec![b'z'; 64 * MAX_LINE].chunks(32 * 1024) {
            for p in b.feed(chunk, MAX_LINE) {
                assert!(matches!(p, Piece::Cut));
                cuts += 1;
            }
            assert!(b.buf.len() <= MAX_LINE + 32 * 1024);
        }
        assert_eq!(cuts, 1);
        assert!(matches!(b.feed(b"\n{}\n", MAX_LINE).as_slice(), [Piece::Line(l)] if l == b"{}\n"));
    }

    #[test]
    fn an_oversized_message_becomes_a_cut_note() {
        assert_eq!(ev_line(json!({ "k": "text", "text": "hi" })), r#"{"ev":{"k":"text","text":"hi"}}"#);
        assert_eq!(ev_line(json!({ "k": "text", "text": "x".repeat(SAY_MAX) })), r#"{"cut":true}"#);
    }

    #[test]
    fn a_run_answers_only_to_the_session_that_started_it() {
        let slot = Slot::take("sess-a", "srv-1").unwrap();
        assert!(plain_id(&slot.run));
        assert!(control("sess-a", &slot.run).is_some());
        assert!(control("sess-b", &slot.run).is_none());
        assert!(control("sess-a", "not-a-run").is_none());
        let run = slot.run.clone();
        drop(slot);
        assert!(control("sess-a", &run).is_none());
        assert!(!plain_id("../x") && !plain_id("") && !plain_id(&"a".repeat(65)));
    }
}
