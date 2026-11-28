use super::{bad, Api, Cmd, Shared};
use axum::{
    extract::State,
    http::{header, HeaderMap},
    response::{IntoResponse, Response},
    Json,
};
use probe_core::cast::{self, Finish, Output};
use probe_ssh::SshSession;
use serde::Deserialize;
use std::convert::Infallible;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::sync::Notify;
use tokio_stream::StreamExt;

const GUARD: usize = 64 * 1024 * 1024;

#[derive(Deserialize)]
pub(crate) struct CastReq {
    id: String,
    command: String,
    secs: u64,
}

pub(crate) async fn cast(State(app): State<Shared>, headers: HeaderMap, Json(req): Json<CastReq>) -> Api<Response> {
    app.check_post_origin(&headers)?;
    let (sid, _) = app.require(&headers)?;
    let secs = cast::limit(req.secs).ok_or(bad("bad_limit"))?;
    cast::check(&req.command).map_err(bad)?;
    let (cmd, slot) = crate::live_long(&app, &sid, &req.id)?;
    let (reply, rx) = crate::flow::feed_held(slot);
    crate::submit(&cmd, Cmd::Cast { script: cast::script(&req.command), secs, reply }).await?;
    let lines = rx.map(|l| Ok::<_, Infallible>(format!("{l}\n")));
    Ok(([(header::CONTENT_TYPE, "text/event-stream"), (header::CACHE_CONTROL, "no-store")], axum::body::Body::from_stream(lines)).into_response())
}

pub(crate) async fn run(sess: &SshSession, script: String, secs: u64, reply: crate::flow::Feed<String>) {
    let started = Instant::now();
    let out = Mutex::new(Output::new());
    let full = Notify::new();
    let heard = Notify::new();
    let exec = sess.exec_stream("sh -s", script.as_bytes(), GUARD, secs + 30, |data| {
        heard.notify_one();
        let mut o = out.lock().unwrap();
        if o.truncated() {
            return;
        }
        let text = o.feed(data);
        if !text.is_empty() {
            let _ = reply.send(cast::chunk_line(&text));
        }
        if o.truncated() {
            full.notify_one();
        }
    });
    tokio::pin!(exec);
    let deadline = tokio::time::sleep(Duration::from_secs(secs));
    tokio::pin!(deadline);
    let longest = tokio::time::sleep(Duration::from_secs(cast::RUN_MAX));
    tokio::pin!(longest);
    let every = Duration::from_secs(cast::TICK_SECS);
    let mut tick = tokio::time::interval_at(tokio::time::Instant::now() + every, every);
    let how = loop {
        tokio::select! {
            r = &mut exec => break match r {
                Ok(code) => Finish::Exited(code),
                Err(_) => Finish::Lost,
            },
            _ = &mut deadline => break Finish::TimeLimit,
            _ = &mut longest => break Finish::TimeLimit,
            _ = heard.notified() => deadline.as_mut().reset(tokio::time::Instant::now() + Duration::from_secs(secs)),
            _ = full.notified() => break Finish::Full,
            _ = reply.closed() => break Finish::Dropped,
            _ = tick.tick() => {
                let _ = reply.send(cast::tick_line(started.elapsed().as_millis() as u64));
            }
        }
    };
    if !matches!(how, Finish::Exited(_) | Finish::Lost) {
        let stop = out.lock().unwrap().stop_script();
        if let Some(stop) = stop {
            let _ = sess.exec_raw("sh -s", stop.as_bytes(), 4096, 10).await;
        }
        let _ = tokio::time::timeout(Duration::from_secs(3), &mut exec).await;
    }
    let mut o = out.lock().unwrap();
    let rest = o.finish();
    if !rest.is_empty() && how != Finish::Full {
        let _ = reply.send(cast::chunk_line(&rest));
    }
    let _ = reply.send(cast::end_line(&cast::end(how, started.elapsed().as_millis() as u64, &o)));
}
