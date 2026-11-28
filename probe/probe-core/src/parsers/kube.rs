use crate::frame::RawFrame;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct KubeNode {
    pub name: String,
    pub ready: bool,
    pub schedulable: bool,
    pub roles: Vec<String>,
    pub pressure: Vec<String>,
    pub version: String,
    pub os: String,
    pub kernel: String,
    pub runtime: String,
    pub arch: String,
    pub ip: String,
    pub created: String,
    pub cpu_m: u64,
    pub mem: u64,
    pub pod_capacity: u64,
    pub pods: u32,
    pub cpu_used_m: Option<u64>,
    pub mem_used: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct KubeContainer {
    pub name: String,
    pub image: String,
    pub ready: bool,
    pub restarts: u32,
    pub state: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct KubePod {
    pub ns: String,
    pub name: String,
    pub status: String,
    pub level: String,
    pub ready: u32,
    pub total: u32,
    pub restarts: u32,
    pub node: String,
    pub ip: String,
    pub created: String,
    pub owner: String,
    pub containers: Vec<KubeContainer>,
    pub cpu_m: Option<u64>,
    pub mem: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct KubeWorkload {
    pub kind: String,
    pub ns: String,
    pub name: String,
    pub ready: u32,
    pub desired: u32,
    pub updated: u32,
    pub available: u32,
    pub created: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct KubeReport {
    pub tool: Option<String>,
    pub error: Option<String>,
    pub nodes: Vec<KubeNode>,
    pub pods: Vec<KubePod>,
    pub workloads: Vec<KubeWorkload>,
}

pub fn parse_cpu_m(text: &str) -> Option<u64> {
    let t = text.trim();
    let (num, mul) = match t.chars().last()? {
        'm' => (&t[..t.len() - 1], 1.0),
        'u' => (&t[..t.len() - 1], 1e-3),
        'n' => (&t[..t.len() - 1], 1e-6),
        _ => (t, 1000.0),
    };
    num.parse::<f64>().ok().map(|v| (v * mul).round() as u64)
}

pub fn parse_mem(text: &str) -> Option<u64> {
    let t = text.trim();
    let split = t.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(t.len());
    let n: f64 = t[..split].parse().ok()?;
    let mul = match &t[split..] {
        "" => 1.0,
        "m" => 1e-3,
        "k" | "K" => 1e3,
        "M" => 1e6,
        "G" => 1e9,
        "T" => 1e12,
        "Ki" => 1024.0,
        "Mi" => 1048576.0,
        "Gi" => 1073741824.0,
        "Ti" => 1099511627776.0,
        _ => return None,
    };
    Some((n * mul) as u64)
}

fn s(v: &Value, path: &[&str]) -> String {
    at(v, path).and_then(|x| x.as_str()).unwrap_or("").to_string()
}

fn n(v: &Value, path: &[&str]) -> u32 {
    at(v, path).and_then(|x| x.as_u64()).unwrap_or(0) as u32
}

fn at<'a>(v: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(v, |cur, key| cur.get(key))
}

fn list<'a>(v: &'a Value, path: &[&str]) -> &'a [Value] {
    at(v, path).and_then(|x| x.as_array()).map(Vec::as_slice).unwrap_or(&[])
}

fn node(v: &Value) -> KubeNode {
    let cond = |kind: &str| list(v, &["status", "conditions"]).iter().find(|c| s(c, &["type"]) == kind).map(|c| s(c, &["status"]) == "True");
    let labels = at(v, &["metadata", "labels"]).and_then(|x| x.as_object());
    let mut roles: Vec<String> = labels
        .map(|o| o.keys().filter_map(|k| k.strip_prefix("node-role.kubernetes.io/")).filter(|r| !r.is_empty()).map(String::from).collect())
        .unwrap_or_default();
    roles.sort();
    KubeNode {
        name: s(v, &["metadata", "name"]),
        ready: cond("Ready").unwrap_or(false),
        schedulable: !at(v, &["spec", "unschedulable"]).and_then(|x| x.as_bool()).unwrap_or(false),
        roles,
        pressure: ["MemoryPressure", "DiskPressure", "PIDPressure", "NetworkUnavailable"].iter().filter(|k| cond(k) == Some(true)).map(|k| k.to_string()).collect(),
        version: s(v, &["status", "nodeInfo", "kubeletVersion"]),
        os: s(v, &["status", "nodeInfo", "osImage"]),
        kernel: s(v, &["status", "nodeInfo", "kernelVersion"]),
        runtime: s(v, &["status", "nodeInfo", "containerRuntimeVersion"]),
        arch: s(v, &["status", "nodeInfo", "architecture"]),
        ip: list(v, &["status", "addresses"]).iter().find(|a| s(a, &["type"]) == "InternalIP").map(|a| s(a, &["address"])).unwrap_or_default(),
        created: s(v, &["metadata", "creationTimestamp"]),
        cpu_m: parse_cpu_m(&s(v, &["status", "allocatable", "cpu"])).unwrap_or(0),
        mem: parse_mem(&s(v, &["status", "allocatable", "memory"])).unwrap_or(0),
        pod_capacity: s(v, &["status", "allocatable", "pods"]).parse().unwrap_or(0),
        ..Default::default()
    }
}

fn ended(c: &Value) -> String {
    let reason = s(c, &["state", "terminated", "reason"]);
    if !reason.is_empty() {
        return reason;
    }
    match at(c, &["state", "terminated", "signal"]).and_then(|x| x.as_u64()).filter(|x| *x != 0) {
        Some(sig) => format!("Signal:{sig}"),
        None => format!("ExitCode:{}", at(c, &["state", "terminated", "exitCode"]).and_then(|x| x.as_i64()).unwrap_or(0)),
    }
}

fn pod(v: &Value) -> KubePod {
    let mut status = s(v, &["status", "phase"]);
    let why = s(v, &["status", "reason"]);
    if !why.is_empty() {
        status = why.clone();
    }
    let mut restarts = 0;
    let inits = list(v, &["status", "initContainerStatuses"]);
    let specs = list(v, &["spec", "initContainers"]);
    let mut starting = false;
    for (i, c) in inits.iter().enumerate() {
        restarts += n(c, &["restartCount"]);
        let done = at(c, &["state", "terminated"]).is_some() && at(c, &["state", "terminated", "exitCode"]).and_then(|x| x.as_i64()) == Some(0);
        let sidecar = specs.iter().find(|sp| s(sp, &["name"]) == s(c, &["name"])).is_some_and(|sp| s(sp, &["restartPolicy"]) == "Always") && at(c, &["started"]).and_then(|x| x.as_bool()) == Some(true);
        if done || sidecar {
            continue;
        }
        let waiting = s(c, &["state", "waiting", "reason"]);
        status = if at(c, &["state", "terminated"]).is_some() {
            format!("Init:{}", ended(c))
        } else if !waiting.is_empty() && waiting != "PodInitializing" {
            format!("Init:{waiting}")
        } else {
            format!("Init:{}/{}", i, specs.len().max(inits.len()))
        };
        starting = true;
        break;
    }
    let states = list(v, &["status", "containerStatuses"]);
    let mut containers = Vec::new();
    let mut running = false;
    for c in states.iter().rev() {
        restarts += n(c, &["restartCount"]);
        let ready = at(c, &["ready"]).and_then(|x| x.as_bool()).unwrap_or(false);
        let waiting = s(c, &["state", "waiting", "reason"]);
        let (state, reason) = if at(c, &["state", "terminated"]).is_some() {
            ("terminated", ended(c))
        } else if at(c, &["state", "running"]).is_some() {
            ("running", String::new())
        } else {
            ("waiting", waiting.clone())
        };
        if !starting {
            if !waiting.is_empty() {
                status = waiting;
            } else if state == "terminated" {
                status = reason.clone();
            } else if ready && state == "running" {
                running = true;
            }
        }
        containers.push(KubeContainer { name: s(c, &["name"]), image: s(c, &["image"]), ready, restarts: n(c, &["restartCount"]), state: state.to_string(), reason });
    }
    containers.reverse();
    let pod_ready = list(v, &["status", "conditions"]).iter().any(|c| s(c, &["type"]) == "Ready" && s(c, &["status"]) == "True");
    if !starting && status == "Completed" && running {
        status = if pod_ready { "Running".to_string() } else { "NotReady".to_string() };
    }
    if at(v, &["metadata", "deletionTimestamp"]).is_some() {
        status = if why == "NodeLost" { "Unknown".to_string() } else { "Terminating".to_string() };
    }
    let ready = containers.iter().filter(|c| c.ready).count() as u32;
    let total = list(v, &["spec", "containers"]).len().max(containers.len()) as u32;
    let level = match status.as_str() {
        "Completed" | "Succeeded" => "ok",
        "Running" if ready == total => "ok",
        "Running" | "Pending" | "ContainerCreating" | "PodInitializing" | "Terminating" | "NotReady" => "warn",
        st if st.starts_with("Init:") && st[5..].chars().next().is_some_and(|c| c.is_ascii_digit()) => "warn",
        _ => "down",
    };
    KubePod {
        ns: s(v, &["metadata", "namespace"]),
        name: s(v, &["metadata", "name"]),
        status,
        level: level.to_string(),
        ready,
        total,
        restarts,
        node: s(v, &["spec", "nodeName"]),
        ip: s(v, &["status", "podIP"]),
        created: s(v, &["metadata", "creationTimestamp"]),
        owner: list(v, &["metadata", "ownerReferences"]).first().map(|o| format!("{}/{}", s(o, &["kind"]), s(o, &["name"]))).unwrap_or_default(),
        containers,
        cpu_m: None,
        mem: None,
    }
}

fn workload(v: &Value, kind: &str) -> KubeWorkload {
    let daemon = kind == "DaemonSet";
    KubeWorkload {
        kind: kind.to_string(),
        ns: s(v, &["metadata", "namespace"]),
        name: s(v, &["metadata", "name"]),
        ready: n(v, &["status", if daemon { "numberReady" } else { "readyReplicas" }]),
        desired: if daemon { n(v, &["status", "desiredNumberScheduled"]) } else { n(v, &["spec", "replicas"]) },
        updated: n(v, &["status", if daemon { "updatedNumberScheduled" } else { "updatedReplicas" }]),
        available: n(v, &["status", if daemon { "numberAvailable" } else { "availableReplicas" }]),
        created: s(v, &["metadata", "creationTimestamp"]),
    }
}

pub fn parse_kube(frame: &RawFrame) -> KubeReport {
    let mut report = KubeReport { tool: frame.sections.get("k8s.tool").map(|t| t.trim().to_string()).filter(|t| !t.is_empty()), ..Default::default() };
    if let Some(reason) = frame.errors.get("k8s") {
        report.error = Some(reason.clone());
        return report;
    }
    let failure = frame.sections.get("k8s.error").map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
    let parsed = frame.sections.get("k8s.objects").and_then(|t| serde_json::from_str::<Value>(t).ok());
    let Some(root) = parsed else {
        report.error = Some(failure.unwrap_or_else(|| "unreadable".to_string()));
        return report;
    };
    for item in list(&root, &["items"]) {
        match s(item, &["kind"]).as_str() {
            "Node" => report.nodes.push(node(item)),
            "Pod" => report.pods.push(pod(item)),
            kind @ ("Deployment" | "StatefulSet" | "DaemonSet") => report.workloads.push(workload(item, kind)),
            _ => {}
        }
    }
    if report.nodes.is_empty() && report.pods.is_empty() && report.workloads.is_empty() {
        report.error = failure;
    }
    let mut per_node: BTreeMap<&str, u32> = BTreeMap::new();
    for p in &report.pods {
        if p.status != "Completed" && p.status != "Succeeded" {
            *per_node.entry(p.node.as_str()).or_default() += 1;
        }
    }
    for nd in &mut report.nodes {
        nd.pods = per_node.get(nd.name.as_str()).copied().unwrap_or(0);
    }
    for line in frame.sections.get("k8s.top.nodes").map(String::as_str).unwrap_or("").lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() < 4 {
            continue;
        }
        if let Some(nd) = report.nodes.iter_mut().find(|x| x.name == f[0]) {
            nd.cpu_used_m = parse_cpu_m(f[1]);
            nd.mem_used = parse_mem(f[3]);
        }
    }
    for line in frame.sections.get("k8s.top.pods").map(String::as_str).unwrap_or("").lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() < 4 {
            continue;
        }
        if let Some(p) = report.pods.iter_mut().find(|x| x.ns == f[0] && x.name == f[1]) {
            p.cpu_m = parse_cpu_m(f[2]);
            p.mem = parse_mem(f[3]);
        }
    }
    report.pods.sort_by(|a, b| a.ns.cmp(&b.ns).then_with(|| a.name.cmp(&b.name)));
    report.workloads.sort_by(|a, b| a.ns.cmp(&b.ns).then_with(|| a.name.cmp(&b.name)));
    report
}
