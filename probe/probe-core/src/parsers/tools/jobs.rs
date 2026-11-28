use crate::frame::RawFrame;
use serde::Serialize;

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Job {
    pub kind: String,
    pub source: String,
    pub schedule: String,
    pub user: String,
    pub command: String,
    pub next: String,
    pub last: String,
    pub active: bool,
}

fn cron_line(line: &str, source: &str, with_user: bool) -> Option<Job> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let first = line.split_whitespace().next()?;
    if first.contains('=') && !first.starts_with('@') {
        return None;
    }
    let take = if first.starts_with('@') { 1 } else { 5 };
    let mut rest = line;
    let mut parts = Vec::new();
    for _ in 0..take + usize::from(with_user) {
        let trimmed = rest.trim_start();
        let end = trimmed.find(char::is_whitespace)?;
        parts.push(&trimmed[..end]);
        rest = &trimmed[end..];
    }
    let user = if with_user { parts.pop()?.to_string() } else { String::new() };
    let command = rest.trim().to_string();
    if command.is_empty() {
        return None;
    }
    Some(Job { kind: "cron".to_string(), source: source.to_string(), schedule: parts.join(" "), user, command, active: true, ..Default::default() })
}

pub fn parse_jobs(frame: &RawFrame) -> Vec<Job> {
    let mut out: Vec<Job> = frame.sections.get("cron.user").map(String::as_str).unwrap_or("").lines().filter_map(|l| cron_line(l, "crontab", false)).collect();
    let mut file = String::new();
    for line in frame.sections.get("cron.system").map(String::as_str).unwrap_or("").lines() {
        if let Some(name) = line.strip_prefix("#@file ") {
            file = name.trim().to_string();
        } else if let Some(job) = cron_line(line, &file, true) {
            out.push(job);
        }
    }
    for line in frame.sections.get("cron.spool").map(String::as_str).unwrap_or("").lines() {
        if let Some(name) = line.strip_prefix("#@file ") {
            file = name.trim().to_string();
        } else if let Some(mut job) = cron_line(line, &file, false) {
            job.user = file.rsplit('/').next().unwrap_or("").to_string();
            out.push(job);
        }
    }
    for line in frame.sections.get("cron.anacron").map(String::as_str).unwrap_or("").lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut f: Vec<&str> = Vec::new();
        let mut rest = line;
        while f.len() < 3 {
            let t = rest.trim_start();
            let Some(end) = t.find(char::is_whitespace) else { break };
            f.push(&t[..end]);
            rest = &t[end..];
        }
        f.push(rest.trim());
        let first = f[0];
        if f.len() < 4 || f[3].is_empty() || first.contains('=') {
            continue;
        }
        let schedule = match first {
            "1" => "@daily".to_string(),
            "7" => "@weekly".to_string(),
            p if p.starts_with('@') => p.to_string(),
            p => format!("every {}d", p),
        };
        out.push(Job { kind: "cron".to_string(), source: "/etc/anacrontab".to_string(), schedule, user: "root".to_string(), command: f[3].trim().to_string(), active: true, ..Default::default() });
    }
    for block in frame.sections.get("cron.timers").map(String::as_str).unwrap_or("").split("\n\n") {
        let get = |key: &str| block.lines().find_map(|l| l.strip_prefix(key).and_then(|r| r.strip_prefix('='))).unwrap_or("").trim().to_string();
        let id = get("Id");
        if id.is_empty() {
            continue;
        }
        let clean = |v: String| if v == "n/a" { String::new() } else { v };
        out.push(Job { kind: "timer".to_string(), source: id, schedule: String::new(), user: String::new(), command: get("Unit"), next: clean(get("NextElapseUSecRealtime")), last: clean(get("LastTriggerUSec")), active: get("ActiveState") == "active" });
    }
    out
}
