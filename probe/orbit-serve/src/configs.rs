use super::{run_on, shq, Api, App};
use axum::{http::HeaderMap, Json};
use probe_core::parsers::tools::{list_args, normalize_path, normalize_paths, parse_list, ConfigTree, CONFIG_LIST_MAX, CONFIG_MAX_BYTES};
use probe_core::edit::{open_args, parse_open};
use probe_core::ONDEMAND_CONFIGS_SCRIPT;
use probe_core::cfglift;
use rand::RngCore;
use serde_json::{json, Value};

const LIST_OUT_MAX: usize = CONFIG_LIST_MAX * 512;

fn command(op: &str, args: &[String]) -> String {
    let quoted: Vec<String> = args.iter().map(|a| shq(a)).collect();
    format!("sh -s -- {} {}", op, quoted.join(" "))
}

pub fn tree_json(tree: &ConfigTree) -> Value {
    let files: Vec<Value> = tree
        .files
        .iter()
        .map(|f| {
            let flags = format!("{}{}{}", if f.kind == "l" { "l" } else { "" }, if f.user { "u" } else { "" }, if f.known { "k" } else { "" });
            json!([f.path, f.state, f.size, f.mode, format!("{}:{}", f.owner, f.group), f.mtime, flags, f.src])
        })
        .collect();
    json!({ "files": files, "locked": tree.locked, "more": tree.more, "bound": tree.bound })
}

pub async fn view(app: &App, headers: &HeaderMap, id: &str, paths: &str) -> Api<Json<Value>> {
    let user = normalize_paths(paths);
    let (out, _) = run_on(app, headers, id, command("list", &list_args(&user)), ONDEMAND_CONFIGS_SCRIPT.as_bytes().to_vec(), LIST_OUT_MAX).await?;
    let tree = tokio::task::spawn_blocking(move || parse_list(&String::from_utf8_lossy(&out), &user)).await.map_err(|_| super::bad("unreachable"))?;
    Ok(Json(tree_json(&tree)))
}

pub async fn open(app: &App, headers: &HeaderMap, id: &str, path: &str) -> Api<Json<Value>> {
    let mut args = open_args(path).ok_or(super::bad("bad_path"))?;
    let op = args.remove(0);
    let (out, _) = run_on(app, headers, id, command(&op, &args), ONDEMAND_CONFIGS_SCRIPT.as_bytes().to_vec(), CONFIG_MAX_BYTES as usize + 16384).await?;
    let nonce = format!("{:08x}", rand::rngs::OsRng.next_u32());
    let target = parse_open(&out, &nonce).ok_or(super::bad("no_file"))?;
    let (path, text, editable) = (target.path.clone(), target.text.replace("\r\n", "\n"), target.editable);
    let form = tokio::task::spawn_blocking(move || editable.then(|| probe_core::cfgform::detect(&path, &text)).flatten().map(|f| f.id())).await.ok().flatten();
    let mut v = json!(target);
    v["form"] = json!(form);
    Ok(Json(v))
}

fn lifted(script: &str, args: &[String]) -> String {
    format!("sh -c {} orbit {}", shq(script), args.iter().map(|a| shq(a)).collect::<Vec<_>>().join(" "))
}

fn denied(path: &str, state: &str) -> Json<Value> {
    Json(json!(cfglift::state_only(path, state)))
}

pub async fn open_root(app: &App, headers: &HeaderMap, id: &str, path: &str) -> Api<Json<Value>> {
    let asked = normalize_path(path).ok_or(super::bad("bad_path"))?;
    let allow = super::sudo_allowed(app, headers, id);
    let (script, args) = cfglift::prelude(&asked, allow).ok_or(super::bad("bad_path"))?;
    let (out, status) = run_on(app, headers, id, lifted(script, &args), Vec::new(), 16384).await?;
    let (me, rest) = cfglift::parse_me(&out).ok_or(super::bad("unreachable"))?;
    if !allow && !me.root {
        return Ok(denied(&asked, "denied"));
    }
    let real = match cfglift::resolved(status, rest) {
        Ok(real) => real,
        Err(state) => return Ok(denied(&asked, state)),
    };
    let stat = cfglift::stat_args(&real, &me).ok_or(super::bad("bad_path"))?;
    let mut ran = vec![cfglift::resolve_shown(&asked, &me), stat.clone()];
    let (out, status) = run_on(app, headers, id, lifted(cfglift::RUN_SCRIPT, &stat), Vec::new(), 16384).await?;
    if cfglift::refused(status, &out) {
        return Ok(denied(&asked, "denied"));
    }
    let Some(facts) = cfglift::stat_facts(&real, &out).filter(|_| status == Some(0)) else {
        return Ok(denied(&asked, if status == Some(0) { "failed" } else { "absent" }));
    };
    let mut body = None;
    if facts.size <= CONFIG_MAX_BYTES {
        let read = cfglift::read_args(&real, &me).ok_or(super::bad("bad_path"))?;
        let (out, status) = run_on(app, headers, id, lifted(cfglift::RUN_SCRIPT, &read), Vec::new(), cfglift::READ_MAX as usize + 4096).await?;
        if cfglift::refused(status, &out) {
            return Ok(denied(&asked, "denied"));
        }
        if status != Some(0) {
            return Ok(denied(&asked, "failed"));
        }
        ran.push(read);
        body = Some(out);
    }
    let nonce = format!("{:08x}", rand::rngs::OsRng.next_u32());
    let mut target = cfglift::target_of(&real, &facts, body.as_deref(), &me, &nonce);
    target.via = cfglift::shown_all(&ran);
    let (path, text, editable) = (target.path.clone(), target.text.replace("\r\n", "\n"), target.editable);
    let form = tokio::task::spawn_blocking(move || editable.then(|| probe_core::cfgform::detect(&path, &text)).flatten().map(|f| f.id())).await.ok().flatten();
    let mut v = json!(target);
    v["form"] = json!(form);
    Ok(Json(v))
}

pub async fn list_root(app: &App, headers: &HeaderMap, id: &str, dir: &str) -> Api<Json<Value>> {
    let asked = normalize_path(dir).filter(|d| d == dir).ok_or(super::bad("bad_path"))?;
    let allow = super::sudo_allowed(app, headers, id);
    let (script, args) = cfglift::prelude(&asked, allow).ok_or(super::bad("bad_path"))?;
    let (out, status) = run_on(app, headers, id, lifted(script, &args), Vec::new(), 16384).await?;
    let (me, rest) = cfglift::parse_me(&out).ok_or(super::bad("unreachable"))?;
    if !allow && !me.root {
        return Ok(Json(json!({ "state": "denied" })));
    }
    match cfglift::resolved(status, rest) {
        Ok(real) if real == asked => {}
        Ok(_) => return Ok(Json(json!({ "state": "failed" }))),
        Err(state) => return Ok(Json(json!({ "state": state }))),
    }
    let find = cfglift::list_args(&asked, &me).ok_or(super::bad("bad_path"))?;
    let mut args = vec![cfglift::LIST_LINES.to_string()];
    args.extend(find.iter().cloned());
    let (out, _) = run_on(app, headers, id, lifted(cfglift::LIST_SCRIPT, &args), Vec::new(), LIST_OUT_MAX).await?;
    let tree = tokio::task::spawn_blocking(move || {
        let tree = cfglift::listed(&asked, &out);
        let no = tree.files.is_empty() && cfglift::refused(cfglift::list_status(&out).or(Some(1)), &out);
        (tree, no)
    })
    .await
    .map_err(|_| super::bad("unreachable"))?;
    if tree.1 {
        return Ok(Json(json!({ "state": "denied" })));
    }
    let mut v = tree_json(&tree.0);
    v["state"] = json!("ok");
    v["via"] = json!(cfglift::shown_all(&[cfglift::resolve_shown(dir, &me), find]));
    Ok(Json(v))
}
