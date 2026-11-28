use crate::frame::RawFrame;
use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct ContainerDetail {
    pub id: String,
    pub name: String,
    pub image: String,
    pub state: String,
    pub status: String,
    pub health: Option<String>,
    pub ports: String,
    pub created: String,
    pub networks: String,
    pub mounts: String,
    pub command: String,
    pub project: Option<String>,
    pub service: Option<String>,
    pub cpu_pct: Option<f64>,
    pub mem_used: Option<u64>,
    pub mem_limit: Option<u64>,
    pub net_rx: Option<u64>,
    pub net_tx: Option<u64>,
    pub blk_read: Option<u64>,
    pub blk_write: Option<u64>,
    pub pids: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct ContainersReport {
    pub engine: Option<String>,
    pub error: Option<String>,
    pub items: Vec<ContainerDetail>,
}

pub fn parse_size(text: &str) -> Option<u64> {
    let t = text.trim();
    let split = t.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(t.len());
    let n: f64 = t[..split].parse().ok()?;
    let mul = match t[split..].trim().to_ascii_lowercase().as_str() {
        "" | "b" => 1.0,
        "kb" => 1e3,
        "mb" => 1e6,
        "gb" => 1e9,
        "tb" => 1e12,
        "kib" => 1024.0,
        "mib" => 1048576.0,
        "gib" => 1073741824.0,
        "tib" => 1099511627776.0,
        _ => return None,
    };
    Some((n * mul) as u64)
}

fn pair(text: &str) -> (Option<u64>, Option<u64>) {
    let mut p = text.split('/');
    (p.next().and_then(parse_size), p.next().and_then(parse_size))
}

fn pct(text: &str) -> Option<f64> {
    text.trim().trim_end_matches('%').parse().ok()
}

fn text(v: &Value, key: &str) -> String {
    match v.get(key) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(a)) => a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(", "),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn label(v: &Value, key: &str) -> Option<String> {
    match v.get("Labels") {
        Some(Value::String(s)) => s.split(',').find_map(|kv| kv.strip_prefix(key).and_then(|r| r.strip_prefix('='))).map(String::from),
        Some(Value::Object(o)) => o.get(key).and_then(|x| x.as_str()).map(String::from),
        _ => None,
    }
    .filter(|s| !s.is_empty())
}

fn short(id: &str) -> String {
    id.chars().take(12).collect()
}

fn apply_stats(items: &mut [ContainerDetail], v: &Value, keys: [&str; 7]) {
    let id = short(&text(v, keys[0]));
    let Some(item) = items.iter_mut().find(|c| !id.is_empty() && c.id == id) else { return };
    item.cpu_pct = pct(&text(v, keys[1]));
    (item.mem_used, item.mem_limit) = pair(&text(v, keys[2]));
    (item.net_rx, item.net_tx) = pair(&text(v, keys[3]));
    (item.blk_read, item.blk_write) = pair(&text(v, keys[4]));
    item.pids = text(v, keys[5]).trim().parse().ok();
    if item.name.is_empty() {
        item.name = text(v, keys[6]);
    }
}

fn podman_ports(v: &Value) -> String {
    let Some(Value::Array(a)) = v.get("Ports") else { return String::new() };
    a.iter()
        .map(|p| {
            let host = p.get("host_port").and_then(|x| x.as_u64()).unwrap_or(0);
            let inner = p.get("container_port").and_then(|x| x.as_u64()).unwrap_or(0);
            let proto = p.get("protocol").and_then(|x| x.as_str()).unwrap_or("tcp");
            let ip = p.get("host_ip").and_then(|x| x.as_str()).filter(|s| !s.is_empty()).unwrap_or("0.0.0.0");
            format!("{ip}:{host}->{inner}/{proto}")
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn parse_containers(frame: &RawFrame) -> ContainersReport {
    let mut report = ContainersReport::default();
    report.engine = frame.sections.get("containers.engine").map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    report.error = frame.errors.get("containers").or_else(|| frame.errors.get("containers.docker")).cloned();
    if let Some(ps) = frame.sections.get("containers.docker") {
        for line in ps.lines() {
            let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
            report.items.push(ContainerDetail {
                id: short(&text(&v, "ID")),
                name: text(&v, "Names"),
                image: text(&v, "Image"),
                state: text(&v, "State"),
                status: text(&v, "Status"),
                health: Some(text(&v, "HealthStatus")).filter(|s| !s.is_empty()),
                ports: text(&v, "Ports"),
                created: text(&v, "CreatedAt"),
                networks: text(&v, "Networks"),
                mounts: text(&v, "Mounts"),
                command: text(&v, "Command").trim_matches('"').to_string(),
                project: label(&v, "com.docker.compose.project"),
                service: label(&v, "com.docker.compose.service"),
                ..Default::default()
            });
        }
        for line in frame.sections.get("containers.docker.stats").map(String::as_str).unwrap_or("").lines() {
            if let Ok(v) = serde_json::from_str::<Value>(line) {
                apply_stats(&mut report.items, &v, ["ID", "CPUPerc", "MemUsage", "NetIO", "BlockIO", "PIDs", "Name"]);
            }
        }
    } else if let Some(ps) = frame.sections.get("containers.podman") {
        if let Ok(Value::Array(list)) = serde_json::from_str::<Value>(ps) {
            for v in list {
                report.items.push(ContainerDetail {
                    id: short(&text(&v, "Id")),
                    name: text(&v, "Names"),
                    image: text(&v, "Image"),
                    state: text(&v, "State"),
                    status: text(&v, "Status"),
                    ports: podman_ports(&v),
                    created: text(&v, "CreatedAt"),
                    networks: text(&v, "Networks"),
                    command: text(&v, "Command").replace(", ", " "),
                    project: label(&v, "io.podman.compose.project").or_else(|| label(&v, "com.docker.compose.project")),
                    service: label(&v, "com.docker.compose.service"),
                    ..Default::default()
                });
            }
        }
        if let Some(Ok(Value::Array(list))) = frame.sections.get("containers.podman.stats").map(|s| serde_json::from_str::<Value>(s)) {
            for v in list {
                apply_stats(&mut report.items, &v, ["id", "cpu_percent", "mem_usage", "net_io", "block_io", "pids", "name"]);
            }
        }
    }
    report.items.sort_by(|a, b| (b.state == "running").cmp(&(a.state == "running")).then_with(|| a.project.cmp(&b.project)).then_with(|| a.name.cmp(&b.name)));
    report
}
