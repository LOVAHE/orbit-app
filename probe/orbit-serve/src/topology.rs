use crate::{first_frame, run_on, Api, App, VIEW_MAX};
use axum::http::HeaderMap;
use probe_core::model::StorageMetrics;
use probe_core::topology::parse_topology;
use probe_core::ONDEMAND_TOPOLOGY_SCRIPT;
use serde_json::{json, Value};

fn storage_of(snap: Option<&Value>) -> StorageMetrics {
    snap.and_then(|v| v.get("storage")).and_then(|s| serde_json::from_value(s.clone()).ok()).unwrap_or_default()
}

pub async fn view(app: &App, headers: &HeaderMap, id: &str) -> Api<Value> {
    let (out, _) = run_on(app, headers, id, "sh -s".to_string(), ONDEMAND_TOPOLOGY_SCRIPT.as_bytes().to_vec(), VIEW_MAX).await?;
    let frame = first_frame(&out, VIEW_MAX)?;
    let (sid, _) = app.require(headers)?;
    let snap = app.live.lock().unwrap().get(&(sid, id.to_string())).and_then(|l| l.last.lock().unwrap().clone()).map(|(_, v)| v);
    Ok(json!(parse_topology(&frame, &storage_of(snap.as_deref()))))
}
