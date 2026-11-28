use super::{bad, run_for, Api, Shared};
use axum::{
    extract::State,
    http::{header, HeaderMap},
    response::{IntoResponse, Response},
    Json,
};
use probe_core::pkgrun::{clean_script, end_of, keep_script, parse_logind, parse_poll, poll_script, start_script, stop_command, stop_script, survives, Follow, Head, Live, Poll, Recent, CHUNK, POLL_MS};
use serde::Deserialize;
use serde_json::{json, Value};
use std::convert::Infallible;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;
use std::time::Duration;
use tokio_stream::StreamExt;

const FAR: u64 = 1 << 50;

static RECENT: OnceLock<Mutex<Recent>> = OnceLock::new();

fn recent() -> std::sync::MutexGuard<'static, Recent> {
    RECENT.get_or_init(|| Mutex::new(Recent::new())).lock().unwrap_or_else(|e| e.into_inner())
}

fn run_key(user: &str, id: &str) -> String {
    format!("{user}\n{id}")
}

async fn detached(app: &Shared, headers: &HeaderMap, id: &str) -> Api<bool> {
    Ok(survives(&parse_logind(&String::from_utf8_lossy(&script(app, headers, id, keep_script(), 8192).await?))))
}

#[derive(Deserialize)]
pub(crate) struct StartReq {
    id: String,
    command: String,
}

#[derive(Deserialize)]
pub(crate) struct WatchReq {
    id: String,
}

#[derive(Deserialize)]
pub(crate) struct StopReq {
    id: String,
    #[serde(default)]
    seen: String,
}

async fn script(app: &Shared, headers: &HeaderMap, id: &str, text: String, max: usize) -> Api<Vec<u8>> {
    run_for(app, headers, id, "sh -s".to_string(), text.into_bytes(), max, 30).await.map(|(out, _)| out)
}

async fn poll(app: &Shared, headers: &HeaderMap, id: &str, from: Option<u64>) -> Api<Poll> {
    parse_poll(&script(app, headers, id, poll_script(from), CHUNK as usize + 8192).await?).ok_or(bad("pkg_failed"))
}

pub(crate) async fn start(State(app): State<Shared>, headers: HeaderMap, Json(req): Json<StartReq>) -> Api<Json<Value>> {
    app.check_post_origin(&headers)?;
    app.require(&headers)?;
    probe_core::cast::check(&req.command).map_err(bad)?;
    if probe_core::safety::starts_elevated(&req.command) && !super::sudo_allowed(&app, &headers, &req.id) {
        return Err(bad(probe_core::safety::SUDO_OFF));
    }
    if !detached(&app, &headers, &req.id).await? {
        return Err(bad("pkg_term"));
    }
    let out = script(&app, &headers, &req.id, start_script(&req.command), 4096).await?;
    match String::from_utf8_lossy(&out).trim() {
        "started" => Ok(Json(json!({ "ok": true }))),
        "busy" => Err(bad("pkg_busy")),
        "foreign" => Err(bad("pkg_foreign")),
        _ => Err(bad("pkg_failed")),
    }
}

pub(crate) async fn stop(State(app): State<Shared>, headers: HeaderMap, Json(req): Json<StopReq>) -> Api<Json<Value>> {
    app.check_post_origin(&headers)?;
    app.require(&headers)?;
    let p = poll(&app, &headers, &req.id, Some(FAR)).await?;
    let head = p.head.filter(|_| p.live == Live::Run).ok_or(bad("act_gone"))?;
    let shown = stop_command(head.group).ok_or(bad("act_gone"))?;
    if probe_core::viewact::two_taps("pkg.stop", "") && req.seen != shown {
        return if req.seen.is_empty() { Ok(Json(json!({ "command": shown }))) } else { Err(bad("act_changed")) };
    }
    let run = stop_script(&head).ok_or(bad("act_gone"))?;
    match String::from_utf8_lossy(&script(&app, &headers, &req.id, run, 4096).await?).trim() {
        "stopped" => Ok(Json(json!({ "command": shown, "ok": true }))),
        _ => Err(bad("act_gone")),
    }
}

pub(crate) async fn watch(State(app): State<Shared>, headers: HeaderMap, Json(req): Json<WatchReq>) -> Api<Response> {
    app.check_post_origin(&headers)?;
    let (_, user) = app.require(&headers)?;
    let keep = detached(&app, &headers, &req.id).await?;
    let first = poll(&app, &headers, &req.id, None).await?;
    let (tx, rx) = crate::flow::feed();
    let _ = tx.send(json!({ "detach": keep }));
    tokio::spawn(follow(app.clone(), headers, run_key(&user, &req.id), req.id, first, tx));
    let lines = rx.map(|l: Value| Ok::<_, Infallible>(format!("{l}\n")));
    Ok(([(header::CONTENT_TYPE, "text/event-stream"), (header::CACHE_CONTROL, "no-store")], axum::body::Body::from_stream(lines)).into_response())
}

async fn follow(app: Shared, headers: HeaderMap, key: String, id: String, first: Poll, tx: crate::flow::Feed<Value>) {
    if first.live == Live::None {
        let _ = tx.send(json!({ "none": true }));
        return;
    }
    let _ = tx.send(json!({ "run": { "command": first.command } }));
    let mut f = Follow::new();
    let mut seen: Option<Head> = None;
    let mut next = Some(first);
    loop {
        let p = match next.take() {
            Some(p) => p,
            None => match poll(&app, &headers, &id, Some(f.offset)).await {
                Ok(p) => p,
                Err(_) => {
                    let _ = tx.send(json!({ "end": { "state": "failed", "reason": "not_connected", "truncated": false, "detached": true } }));
                    return;
                }
            },
        };
        let other = matches!((&seen, &p.head), (Some(a), Some(b)) if a != b);
        if p.live == Live::None || f.moved(&p) || other {
            let ended = seen.as_ref().and_then(|h| recent().get(&key, &h.ident, Instant::now()));
            let _ = tx.send(match ended {
                Some(end) => json!({ "end": end }),
                None if seen.is_some() => json!({ "none": true }),
                None => json!({ "end": { "state": "failed", "reason": "pkg_lost", "truncated": false } }),
            });
            return;
        }
        if seen.is_none() {
            seen = p.head.clone();
        }
        let text = f.feed(&p);
        if !text.is_empty() && tx.send(json!({ "o": text })).is_err() {
            return;
        }
        if f.offset < p.size {
            continue;
        }
        if let Some(end) = end_of(p.live, &f) {
            if let Some(h) = &seen {
                recent().put(&key, &h.ident, end.clone(), Instant::now());
            }
            let _ = tx.send(json!({ "end": end }));
            let _ = script(&app, &headers, &id, clean_script(), 4096).await;
            return;
        }
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(POLL_MS)) => {}
            _ = tx.closed() => return,
        }
    }
}
