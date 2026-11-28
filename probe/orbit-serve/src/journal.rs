use crate::{bad, first_frame, run_on, shq, Api, Shared, VIEW_MAX};
use axum::{extract::State, http::HeaderMap, Json};
use probe_core::parsers::tools::{logs_args, parse_logs, parse_space, PAGE};
use probe_core::{ONDEMAND_LOGS_SCRIPT, ONDEMAND_LOGS_SPACE_SCRIPT};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
pub struct ReadReq {
    id: String,
    #[serde(default)]
    range: String,
    #[serde(default)]
    level: String,
    #[serde(default)]
    source: String,
    #[serde(default)]
    cursor: String,
    #[serde(default)]
    counts: bool,
    n: Option<u32>,
}

#[derive(Deserialize)]
pub struct SpaceReq {
    id: String,
}

pub async fn read(State(app): State<Shared>, headers: HeaderMap, Json(req): Json<ReadReq>) -> Api<Json<Value>> {
    let args = logs_args(&req.range, &req.level, &req.source, &req.cursor, req.n.unwrap_or(PAGE), req.counts).map_err(bad)?;
    let command = format!("sh -s -- {}", args.iter().map(|a| shq(a)).collect::<Vec<_>>().join(" "));
    let (out, _) = run_on(&app, &headers, &req.id, command, ONDEMAND_LOGS_SCRIPT.as_bytes().to_vec(), VIEW_MAX).await?;
    Ok(Json(json!(parse_logs(&first_frame(&out, VIEW_MAX)?))))
}

pub async fn space(State(app): State<Shared>, headers: HeaderMap, Json(req): Json<SpaceReq>) -> Api<Json<Value>> {
    let (out, _) = run_on(&app, &headers, &req.id, "sh -s".to_string(), ONDEMAND_LOGS_SPACE_SCRIPT.as_bytes().to_vec(), 64 * 1024).await?;
    Ok(Json(json!(parse_space(&first_frame(&out, 64 * 1024)?))))
}
