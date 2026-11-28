use crate::model::{ContainerInfo, FailedUnit, LoggedUser, ProcEntry, ServicesMetrics, SystemMetrics, UnitUsage};
use serde_json::Value;
use std::collections::BTreeMap;

pub fn parse_uptime(text: &str) -> f64 {
    text.split_whitespace()
        .next()
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(0.0)
}

pub fn parse_file_nr(text: &str) -> (u64, u64) {
    let p: Vec<&str> = text.split_whitespace().collect();
    let used = p.first().and_then(|v| v.parse().ok()).unwrap_or(0);
    let max = p.get(2).and_then(|v| v.parse().ok()).unwrap_or(0);
    (used, max)
}

pub fn parse_system_meta(text: &str, sys: &mut SystemMetrics) {
    for line in text.lines() {
        let l = line.trim();
        if let Some(v) = l.strip_prefix("NTPSynchronized=") {
            sys.time_synced = Some(v == "yes");
        } else if let Some(v) = l.strip_prefix("reboot_required=") {
            sys.reboot_required = v == "1";
        } else if let Some(w) = l.strip_prefix("who=") {
            let p: Vec<&str> = w.split_whitespace().collect();
            if p.len() >= 4 {
                sys.users.push(LoggedUser {
                    user: p[0].to_string(),
                    tty: p[1].to_string(),
                    since: format!("{} {}", p[2], p[3]),
                });
            }
        }
    }
}

pub fn parse_ps(text: &str) -> Vec<ProcEntry> {
    let mut out = Vec::new();
    let mut lines = text.lines();
    let Some(header) = lines.next() else { return out };
    let hc: Vec<char> = header.chars().collect();
    let find = |from: usize| -> Option<usize> {
        let pat: Vec<char> = "COMMAND".chars().collect();
        (from..hc.len().saturating_sub(pat.len() - 1)).find(|&i| hc[i..i + pat.len()] == pat[..])
    };
    let has_ni = header.split_whitespace().any(|w| w == "NI");
    let pre_n = if has_ni { 7 } else { 6 };
    let comm_at = find(0);
    let args_at = comm_at.and_then(|c| find(c + 1));
    for line in lines {
        let ch: Vec<char> = line.chars().collect();
        let (pre, comm, args): (String, String, String) = match (comm_at, args_at) {
            (Some(c), Some(a)) if ch.len() > c => (
                ch[..c].iter().collect(),
                ch[c..a.min(ch.len())].iter().collect::<String>().trim().to_string(),
                if ch.len() > a { ch[a..].iter().collect::<String>().trim().to_string() } else { String::new() },
            ),
            _ => {
                let p: Vec<&str> = line.split_whitespace().collect();
                if p.len() < pre_n + 2 {
                    continue;
                }
                (p[..pre_n].join(" "), p[pre_n].to_string(), p[pre_n + 1..].join(" "))
            }
        };
        let p: Vec<&str> = pre.split_whitespace().collect();
        if p.len() < pre_n {
            continue;
        }
        let Ok(pid) = p[0].parse::<u32>() else { continue };
        out.push(ProcEntry {
            pid,
            user: p[1].to_string(),
            cpu_pct: p[2].parse().unwrap_or(0.0),
            mem_pct: p[3].parse().unwrap_or(0.0),
            rss: p[4].parse::<u64>().unwrap_or(0) * 1024,
            elapsed_s: p[5].parse().unwrap_or(0),
            comm,
            args,
            ni: if has_ni { p[6].parse().ok() } else { None },
        });
    }
    out
}

pub fn parse_proc_fallback(text: &str, passwd: Option<&str>) -> Vec<ProcEntry> {
    parse_proc_fallback_top(text, passwd, 50)
}

pub fn parse_proc_fallback_top(text: &str, passwd: Option<&str>, limit: usize) -> Vec<ProcEntry> {
    const HZ: f64 = 100.0;
    const PAGE: u64 = 4096;
    let mut users: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
    for line in passwd.unwrap_or("").lines() {
        if let Some((name, uid)) = line.split_once(':') {
            users.entry(uid.trim().to_string()).or_insert_with(|| name.trim().to_string());
        }
    }
    let mut uptime = 0.0f64;
    let mut mem_total = 0u64;
    let mut out = Vec::new();
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("uptime=") {
            uptime = v.trim().parse().unwrap_or(0.0);
            continue;
        }
        if let Some(v) = line.strip_prefix("memtotal_kb=") {
            mem_total = v.trim().parse::<u64>().unwrap_or(0) * 1024;
            continue;
        }
        let mut head = line.splitn(3, '|');
        let (Some(pid), Some(uid), Some(rest)) = (head.next(), head.next(), head.next()) else { continue };
        let Ok(pid) = pid.trim().parse::<u32>() else { continue };
        let (Some(open), Some(close)) = (rest.find('('), rest.rfind(") ")) else { continue };
        if close <= open {
            continue;
        }
        let comm = rest[open + 1..close].to_string();
        let tail = &rest[close + 2..];
        let (nums, cmdline) = tail.split_once('|').unwrap_or((tail, ""));
        let f: Vec<&str> = nums.split_whitespace().collect();
        if f.len() < 22 {
            continue;
        }
        let num = |i: usize| f[i].parse::<f64>().unwrap_or(0.0);
        let cpu_s = (num(11) + num(12)) / HZ;
        let elapsed = (uptime - num(19) / HZ).max(0.0);
        let rss = f[21].parse::<u64>().unwrap_or(0) * PAGE;
        let args = cmdline.trim();
        out.push(ProcEntry {
            pid,
            user: users.get(uid.trim()).cloned().unwrap_or_else(|| uid.trim().to_string()),
            cpu_pct: if elapsed > 0.0 { ((cpu_s / elapsed) * 1000.0).round() / 10.0 } else { 0.0 },
            mem_pct: if mem_total > 0 { ((rss as f64 / mem_total as f64) * 1000.0).round() / 10.0 } else { 0.0 },
            rss,
            elapsed_s: elapsed as u64,
            comm: comm.clone(),
            args: if args.is_empty() { format!("[{}]", comm) } else { args.to_string() },
            ni: f[16].parse().ok(),
        });
    }
    out.sort_by(|a, b| b.cpu_pct.partial_cmp(&a.cpu_pct).unwrap_or(std::cmp::Ordering::Equal));
    out.truncate(limit);
    out
}

pub fn parse_docker_ps(text: &str) -> Vec<ContainerInfo> {
    let mut out = Vec::new();
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        out.push(ContainerInfo {
            id: v.get("ID").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            name: v.get("Names").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            image: v.get("Image").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            state: v.get("State").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            status: v.get("Status").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            cpu_pct: None,
            mem_used: None,
        });
    }
    out
}

pub fn parse_podman_ps(text: &str) -> Vec<ContainerInfo> {
    let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    arr.into_iter()
        .map(|v| {
            let name = v
                .get("Names")
                .and_then(|x| x.as_array())
                .and_then(|a| a.first())
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            ContainerInfo {
                id: v.get("Id").and_then(|x| x.as_str()).unwrap_or("").chars().take(12).collect(),
                name,
                image: v.get("Image").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                state: v.get("State").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                status: v.get("Status").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                cpu_pct: None,
                mem_used: None,
            }
        })
        .collect()
}

pub fn parse_services(
    failed_txt: Option<&str>,
    cgroup_txt: Option<&str>,
    prev_cgroup_cpu: &mut BTreeMap<String, u64>,
    dt_s: f64,
) -> Option<ServicesMetrics> {
    if failed_txt.is_none() && cgroup_txt.is_none() {
        return None;
    }
    let mut failed = Vec::new();
    if let Some(ft) = failed_txt {
        for line in ft.lines() {
            let p: Vec<&str> = line.split_whitespace().collect();
            if p.len() >= 4 {
                failed.push(FailedUnit {
                    unit: p[0].to_string(),
                    load: p[1].to_string(),
                    active: p[2].to_string(),
                    sub: p[3].to_string(),
                    desc: p.get(4..).map(|s| s.join(" ")).unwrap_or_default(),
                });
            }
        }
    }

    let mut top = Vec::new();
    if let Some(ct) = cgroup_txt {
        for line in ct.lines() {
            let p: Vec<&str> = line.split('|').collect();
            if p.len() < 3 {
                continue;
            }
            let unit = p[0].trim().to_string();
            let mem_bytes = p[1].trim().parse::<u64>().unwrap_or(0);
            let cpu_usec = p[2].trim().parse::<u64>().unwrap_or(0);
            let prev = prev_cgroup_cpu.insert(unit.clone(), cpu_usec);
            let cpu_pct = match prev {
                Some(pu) if dt_s > 0.0 => {
                    (crate::parsers::grew(cpu_usec, pu) as f64 / (dt_s * 1_000_000.0)) * 100.0
                }
                _ => 0.0,
            };
            top.push(UnitUsage {
                unit,
                mem_bytes,
                cpu_pct,
            });
        }
        top.sort_by(|a, b| b.mem_bytes.cmp(&a.mem_bytes));
        top.truncate(20);
    }

    Some(ServicesMetrics { failed, top })
}
