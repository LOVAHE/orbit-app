use super::{first_frame, run_on, Api, App, VIEW_MAX};
use axum::http::HeaderMap;
use probe_core::hostact::{enable_tried, reload_undo};
use probe_core::parsers::tools::{exposure, parse_firewall, parse_ports};
use probe_core::{ONDEMAND_FIREWALL_SCRIPT, ONDEMAND_SOCKETS_SCRIPT};
use serde_json::{json, Value};

pub async fn view(app: &App, headers: &HeaderMap, id: &str) -> Api<Value> {
    let (fw, ports) = tokio::join!(
        run_on(app, headers, id, probe_core::hostact::firewall_command(super::sudo_allowed(app, headers, id)).to_string(), ONDEMAND_FIREWALL_SCRIPT.as_bytes().to_vec(), VIEW_MAX),
        run_on(app, headers, id, "sh -s".to_string(), ONDEMAND_SOCKETS_SCRIPT.as_bytes().to_vec(), VIEW_MAX),
    );
    let report = parse_firewall(&first_frame(&fw?.0, VIEW_MAX)?);
    let listen = match ports {
        Ok((out, _)) => first_frame(&out, VIEW_MAX).map(|f| exposure(&report, &parse_ports(&f))).unwrap_or_default(),
        Err(_) => Vec::new(),
    };
    let mut v = json!(report);
    v["listen"] = json!(listen);
    v["reload_try"] = json!(reload_undo(&report, true).is_some());
    v["enable_try"] = json!(enable_tried(&report));
    if let Some(t) = app.require(headers).ok().and_then(|(sid, _)| super::hostops::outcome(&sid, id, false)) {
        v["tried"] = t;
    }
    if let Some(left) = app.require(headers).ok().and_then(|(_, user_id)| super::hostops::held_in(&user_id, id)) {
        v["held_in"] = json!(left);
    }
    Ok(v)
}
