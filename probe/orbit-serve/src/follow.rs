use crate::{shq, Api, Cmd, Shared};
use axum::{
    extract::State,
    http::{header, HeaderMap},
    response::{IntoResponse, Response},
    Json,
};
use probe_core::parsers::tools::{follow_level, source_ok, Admit, FollowCap, LogFollow, FOLLOW_SECS};
use probe_core::ONDEMAND_LOGS_FOLLOW_SCRIPT;
use probe_ssh::SshSession;
use rand::RngCore;
use serde::Deserialize;
use serde_json::json;
use std::convert::Infallible;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::Notify;
use tokio_stream::StreamExt;

const MAX_BYTES: usize = 64 * 1024 * 1024;
const BEAT: Duration = Duration::from_secs(10);

#[derive(Deserialize)]
pub struct FollowReq {
    id: String,
    #[serde(default)]
    level: String,
    #[serde(default)]
    source: String,
}

pub async fn follow(State(app): State<Shared>, headers: HeaderMap, Json(req): Json<FollowReq>) -> Api<Response> {
    app.check_post_origin(&headers)?;
    let (sid, _) = app.require(&headers)?;
    if !req.source.is_empty() && !source_ok(&req.source) {
        return Err(crate::bad("bad_name"));
    }
    let (cmd, slot) = crate::live_long(&app, &sid, &req.id)?;
    let (reply, rx) = crate::flow::feed_held(slot);
    let spec = format!("{} {}", follow_level(&req.level), req.source);
    crate::submit(&cmd, Cmd::Follow { level: spec, reply }).await?;
    let lines = rx.map(|l| Ok::<_, Infallible>(format!("{l}\n")));
    Ok(([(header::CONTENT_TYPE, "text/event-stream"), (header::CACHE_CONTROL, "no-store")], axum::body::Body::from_stream(lines)).into_response())
}

fn wall() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

async fn stop(sess: &SshSession, pid: u32) {
    if pid > 1 {
        let _ = sess.exec_raw(&format!("sh -c 'kill -TERM {} 2>/dev/null'", pid), &[], 4096, 10).await;
    }
}

pub async fn run(sess: &SshSession, spec: String, reply: crate::flow::Feed<String>) {
    let (level, source) = spec.split_once(' ').unwrap_or((&spec, ""));
    let level = follow_level(level);
    let source = if source_ok(source) { source } else { "" };
    let token = format!("{:016x}", rand::rngs::OsRng.next_u64());
    let command = format!("sh -s -- {} {} {}", shq(if level.is_empty() { "_" } else { level }), shq(if source.is_empty() { "_" } else { source }), token);
    let pid = AtomicU32::new(0);
    let halt = Notify::new();
    let mut parser = LogFollow::new(level, &token).only(source);
    let mut cap = FollowCap::default();
    let bytes = AtomicUsize::new(0);
    let mut told: Option<String> = None;
    let started = Instant::now();
    let streamed = sess.exec_stream(&command, ONDEMAND_LOGS_FOLLOW_SCRIPT.as_bytes(), MAX_BYTES, FOLLOW_SECS + 120, |data| {
        bytes.fetch_add(data.len(), Ordering::Relaxed);
        let lines = parser.push(data, wall());
        if let Some(p) = parser.pid {
            pid.store(p, Ordering::Relaxed);
        }
        if parser.error.is_some() && told.is_none() {
            told = parser.error.clone();
            let _ = reply.send(json!({ "error": told }).to_string());
        }
        let before = cap.skipped;
        let mut out = Vec::new();
        for line in lines {
            match cap.admit(started.elapsed().as_secs_f64()) {
                Admit::Send => out.push(line),
                Admit::Skip => {}
                Admit::Stop => {
                    halt.notify_one();
                    break;
                }
            }
        }
        if !out.is_empty() || cap.skipped != before {
            let _ = reply.send(json!({ "lines": out, "skipped": cap.skipped }).to_string());
        }
    });
    let limit = Duration::from_secs(FOLLOW_SECS);
    let watch = async {
        let mut beat = tokio::time::interval(BEAT);
        beat.tick().await;
        let deadline = tokio::time::sleep(limit);
        tokio::pin!(deadline);
        loop {
            tokio::select! {
                _ = reply.closed() => break "gone",
                _ = &mut deadline => break "time",
                _ = halt.notified() => break "cap",
                _ = beat.tick() => { let _ = reply.send("{}".to_string()); }
            }
        }
    };
    tokio::pin!(streamed);
    let (why, result) = tokio::select! {
        r = &mut streamed => (None, Some(r)),
        why = watch => (Some(why), None),
    };
    let result = match result {
        Some(r) => r,
        None => {
            let done = AtomicBool::new(false);
            let drain = async {
                let r = (&mut streamed).await;
                done.store(true, Ordering::Relaxed);
                r
            };
            let killer = async {
                for _ in 0..20 {
                    if done.load(Ordering::Relaxed) || pid.load(Ordering::Relaxed) != 0 {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
                if !done.load(Ordering::Relaxed) {
                    stop(sess, pid.load(Ordering::Relaxed)).await;
                }
            };
            let (r, _) = tokio::join!(tokio::time::timeout(Duration::from_secs(15), drain), killer);
            r.unwrap_or(Ok(None))
        }
    };
    let over = bytes_over(bytes.load(Ordering::Relaxed));
    finish(&reply, why, Some(result), sess, &pid, over).await
}

fn bytes_over(bytes: usize) -> bool {
    bytes > MAX_BYTES
}

async fn finish(reply: &crate::flow::Feed<String>, why: Option<&'static str>, result: Option<Result<Option<u32>, probe_ssh::SshError>>, sess: &SshSession, pid: &AtomicU32, over: bool) {
    let failed = matches!(result, Some(Err(_)));
    if failed && why.is_none() {
        stop(sess, pid.load(Ordering::Relaxed)).await;
    }
    let end = why.unwrap_or(if over { "cap" } else if failed { "failed" } else { "done" });
    let _ = reply.send(json!({ "end": end }).to_string());
}
