use super::{bad, first_frame, run_for, run_on, shq, ActReq, Api, App, VIEW_MAX};
use axum::http::HeaderMap;
use axum::Json;
use probe_core::edit::STEPS_SCRIPT;
use probe_core::hostact::{run_args, shown_plan};
use probe_core::safety::{strip_ansi, validate_pid};
use probe_core::viewact::{parse_tools, plan, qualifier, reads, secs_for, stdin_for, two_taps, HostTools, KUBE_KINDS};
use probe_core::{ONDEMAND_ACTHOST_SCRIPT, ONDEMAND_ZFS_SNAPSHOTS_SCRIPT};
use serde_json::{json, Value};

async fn tools(app: &App, headers: &HeaderMap, id: &str, args: &[String]) -> Api<HostTools> {
    let command = if args.is_empty() { "sh -s".to_string() } else { format!("sh -s -- {}", args.iter().map(|a| shq(a)).collect::<Vec<_>>().join(" ")) };
    let (out, _) = run_for(app, headers, id, command, ONDEMAND_ACTHOST_SCRIPT.as_bytes().to_vec(), 262144, 30).await?;
    Ok(parse_tools(&String::from_utf8_lossy(&out)))
}

pub(crate) async fn act(app: &App, headers: &HeaderMap, req: &ActReq) -> Api<Value> {
    let host = if KUBE_KINDS.contains(&req.kind.as_str()) { HostTools::default() } else { tools(app, headers, &req.id, &reads(&req.kind, &req.a)).await? };
    let steps = plan(&req.kind, &req.a, &req.b, &req.c, req.sudo, &host).map_err(bad)?;
    let steps = probe_core::safety::sudo_gate(super::sudo_allowed(app, headers, &req.id), steps).map_err(bad)?;
    let shown = shown_plan(&steps);
    let two = two_taps(&req.kind, qualifier(&req.kind, &req.a, &req.b, &host));
    if req.dry || (req.once && two) {
        return Ok(json!({ "command": shown }));
    }
    if two && req.seen != shown {
        return Err(bad("act_changed"));
    }
    let input = stdin_for(&req.kind);
    let command = format!("sh -c {} orbit {}", shq(STEPS_SCRIPT), run_args(&steps).iter().map(|w| shq(w)).collect::<Vec<_>>().join(" "));
    let (out, status) = run_for(app, headers, &req.id, command, input.as_bytes().to_vec(), 65536, secs_for(&req.kind)).await?;
    let output = strip_ansi(&String::from_utf8_lossy(&out));
    let output = if input.is_empty() { output } else { output.replacen(input, "", 1) };
    Ok(json!({ "command": shown, "ok": status == Some(0), "status": status, "output": output }))
}

pub(crate) async fn view(app: &App, headers: &HeaderMap, id: &str, a: &str) -> Api<Json<Value>> {
    let pids: Vec<&str> = a.split(',').filter(|p| validate_pid(p).is_ok()).take(64).collect();
    let args: Vec<String> = pids.iter().flat_map(|p| ["pid".to_string(), p.to_string()]).collect();
    let t = tools(app, headers, id, &args).await?;
    Ok(Json(json!(t)))
}

pub(crate) async fn snaps(app: &App, headers: &HeaderMap, id: &str) -> Api<Json<Value>> {
    let (out, _) = run_on(app, headers, id, "sh -s".to_string(), ONDEMAND_ZFS_SNAPSHOTS_SCRIPT.as_bytes().to_vec(), VIEW_MAX).await?;
    let frame = first_frame(&out, VIEW_MAX)?;
    if frame.errors.contains_key("zfs.snapshots") {
        return Ok(Json(json!({ "snaps": [], "error": "absent" })));
    }
    let snaps: Vec<Value> = frame
        .sections
        .get("zfs.snapshots")
        .map(String::as_str)
        .unwrap_or("")
        .lines()
        .filter_map(|l| {
            let mut f = l.split('\t');
            let (name, used, at) = (f.next()?, f.next()?, f.next()?);
            probe_core::viewact::snap_ok(name).then(|| json!({ "name": name, "used": used.parse::<u64>().unwrap_or(0), "created": at.parse::<u64>().unwrap_or(0) }))
        })
        .collect();
    Ok(Json(json!({ "snaps": snaps })))
}
