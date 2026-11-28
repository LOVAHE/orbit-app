use super::{bad, run_for, shq, Api, App};
use axum::http::HeaderMap;
use probe_core::files::{decide, inspect, parse_check, FileAct};
use probe_core::ONDEMAND_FILES_SCRIPT;

pub async fn plan(app: &App, headers: &HeaderMap, id: &str, kind: &str, a: &str, b: &str, sudo: bool) -> Api<FileAct> {
    let ins = inspect(kind, a, b).map_err(bad)?;
    let command = format!("sh -s -- {}", ins.args().iter().map(|w| shq(w)).collect::<Vec<_>>().join(" "));
    let (out, _) = run_for(app, headers, id, command, ONDEMAND_FILES_SCRIPT.as_bytes().to_vec(), 65536, 20).await?;
    decide(kind, a, b, sudo, &parse_check(&String::from_utf8_lossy(&out))).map_err(bad)
}
