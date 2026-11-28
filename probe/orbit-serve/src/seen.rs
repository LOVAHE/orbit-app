use probe_core::alerts::{self, Lists};
use probe_core::parsers::system::{parse_proc_fallback_top, parse_ps};
use probe_core::parsers::tools::parse_ports;
use probe_core::{parse_frames_limit, parse_kube, RawFrame, ONDEMAND_K8S_SCRIPT, ONDEMAND_PROCS_SCRIPT, ONDEMAND_SOCKETS_SCRIPT};
use probe_ssh::SshSession;
use std::collections::BTreeMap;

pub const MAX_KEYS: usize = 64;
pub const MAX_KEY_LEN: usize = 300;
const LIST_MAX: usize = 4 * 1024 * 1024;

pub fn clean(list: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = list.into_iter().filter(|k| k.len() <= MAX_KEY_LEN && !k.chars().any(char::is_control)).take(MAX_KEYS).collect();
    out.sort();
    out.dedup();
    out
}

async fn frame(sess: &SshSession, command: &str, script: &str, max: usize) -> Option<RawFrame> {
    let (out, code) = sess.exec_raw(command, script.as_bytes(), max, 25).await.ok()?;
    if code != Some(0) {
        return None;
    }
    parse_frames_limit(&String::from_utf8_lossy(&out), max).into_iter().next()
}

pub async fn collect(sess: &SshSession, wanted: &[String]) -> BTreeMap<String, bool> {
    let has = |kinds: &[&str]| wanted.iter().any(|k| k.split_once(':').is_some_and(|(kind, _)| kinds.contains(&kind)));
    let procs = async {
        if !has(&["proc"]) {
            return None;
        }
        let f = frame(sess, "sh -s -- 5000", ONDEMAND_PROCS_SCRIPT, LIST_MAX).await?;
        match f.sections.get("procs.ps") {
            Some(ps) => Some(parse_ps(ps)),
            None => f.sections.get("procs.proc").map(|raw| parse_proc_fallback_top(raw, f.sections.get("procs.passwd").map(String::as_str), usize::MAX)),
        }
    };
    let ports = async {
        if !has(&["port"]) {
            return None;
        }
        frame(sess, "sh -s", ONDEMAND_SOCKETS_SCRIPT, LIST_MAX).await.map(|f| parse_ports(&f))
    };
    let kube = async {
        if !has(&["pod", "work", "node"]) {
            return None;
        }
        let f = frame(sess, "sh -s -- list", ONDEMAND_K8S_SCRIPT, crate::KUBE_MAX).await?;
        tokio::task::spawn_blocking(move || parse_kube(&f)).await.ok().filter(|k| k.error.is_none())
    };
    let (procs, ports, kube) = tokio::join!(procs, ports, kube);
    alerts::seen(wanted, Lists { procs: procs.as_deref(), ports: ports.as_deref(), kube: kube.as_ref() })
}
