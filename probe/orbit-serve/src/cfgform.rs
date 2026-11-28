use super::{bad, Api, Shared};
use axum::{extract::State, http::HeaderMap, Json};
use probe_core::cfgform::{self, Edit, Format};
use probe_core::parsers::tools::CONFIG_MAX_BYTES;
use serde::Deserialize;
use serde_json::{json, Value};

pub(crate) const MAX_BODY: usize = 4 * 1024 * 1024;
const MAX_EDITS: usize = cfgform::EDITS_MAX;
const JOBS: usize = 4;

static RUNNING: std::sync::LazyLock<std::sync::Arc<tokio::sync::Semaphore>> = std::sync::LazyLock::new(|| std::sync::Arc::new(tokio::sync::Semaphore::new(JOBS)));

fn slot() -> Api<tokio::sync::OwnedSemaphorePermit> {
    RUNNING.clone().try_acquire_owned().map_err(|_| super::ApiErr(axum::http::StatusCode::TOO_MANY_REQUESTS, "busy"))
}

#[derive(Deserialize)]
pub(crate) struct FormReq {
    path: String,
    #[serde(default)]
    form: String,
    text: String,
    #[serde(default)]
    base: Option<String>,
    #[serde(default)]
    edits: Vec<Edit>,
}

fn format_of(req: &FormReq) -> Api<Format> {
    let big = |s: &str| s.len() as u64 > CONFIG_MAX_BYTES;
    if big(&req.text) || req.base.as_deref().is_some_and(big) || req.edits.len() > MAX_EDITS {
        return Err(bad("too_big"));
    }
    let f = if req.form.is_empty() { cfgform::detect(&req.path, &req.text) } else { Format::from_id(&req.form) };
    f.ok_or(bad("no_form"))
}

pub(crate) async fn model(State(app): State<Shared>, headers: HeaderMap, Json(req): Json<FormReq>) -> Api<Json<Value>> {
    app.check_post_origin(&headers)?;
    app.require(&headers)?;
    let held = slot()?;
    let out = tokio::task::spawn_blocking(move || {
        let _held = held;
        let f = format_of(&req)?;
        Ok::<_, super::ApiErr>(json!(cfgform::model(f, &req.text, req.base.as_deref())))
    })
    .await
    .map_err(|_| bad("no_form"))??;
    Ok(Json(out))
}

pub(crate) async fn apply(State(app): State<Shared>, headers: HeaderMap, Json(req): Json<FormReq>) -> Api<Json<Value>> {
    app.check_post_origin(&headers)?;
    app.require(&headers)?;
    let held = slot()?;
    let out = tokio::task::spawn_blocking(move || {
        let _held = held;
        let f = format_of(&req)?;
        let out = cfgform::apply(f, &req.text, &req.edits);
        let m = cfgform::model(f, &out.text, req.base.as_deref());
        Ok::<_, super::ApiErr>(json!({ "text": out.text, "errors": out.errors, "model": m }))
    })
    .await
    .map_err(|_| bad("no_form"))??;
    Ok(Json(out))
}
