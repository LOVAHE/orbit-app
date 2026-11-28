use crate::model::{CpuUsage, Psi};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default)]
pub struct RawCpuTimes {
    pub user: u64,
    pub nice: u64,
    pub system: u64,
    pub idle: u64,
    pub iowait: u64,
    pub irq: u64,
    pub softirq: u64,
    pub steal: u64,
}

impl RawCpuTimes {
    pub fn delta_usage(&self, prev: &RawCpuTimes) -> CpuUsage {
        let du = crate::parsers::grew(self.user, prev.user);
        let dn = crate::parsers::grew(self.nice, prev.nice);
        let ds = crate::parsers::grew(self.system, prev.system);
        let di = crate::parsers::grew(self.idle, prev.idle);
        let dw = crate::parsers::grew(self.iowait, prev.iowait);
        let dq = crate::parsers::grew(self.irq, prev.irq);
        let df = crate::parsers::grew(self.softirq, prev.softirq);
        let dt = crate::parsers::grew(self.steal, prev.steal);
        let sum = [du, dn, ds, di, dw, dq, df, dt].iter().map(|d| *d as f64).sum::<f64>();
        if sum <= 0.0 {
            return CpuUsage::default();
        }
        let f = sum;
        let idle_pct = (di as f64 / f) * 100.0;
        CpuUsage {
            pct: ((sum - di as f64 - dw as f64).max(0.0) / f) * 100.0,
            user: (du as f64 / f) * 100.0,
            nice: (dn as f64 / f) * 100.0,
            system: (ds as f64 / f) * 100.0,
            idle: idle_pct,
            iowait: (dw as f64 / f) * 100.0,
            irq: (dq as f64 / f) * 100.0,
            softirq: (df as f64 / f) * 100.0,
            steal: (dt as f64 / f) * 100.0,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct RawProcStat {
    pub total: RawCpuTimes,
    pub cores: BTreeMap<u32, RawCpuTimes>,
    pub ctxt: u64,
    pub intr: u64,
    pub btime: u64,
    pub processes: u64,
}

pub fn parse_proc_stat(text: &str) -> RawProcStat {
    let mut out = RawProcStat::default();
    for line in text.lines() {
        let mut it = line.split_whitespace();
        let Some(tag) = it.next() else { continue };
        if tag == "cpu" {
            out.total = parse_times(it);
        } else if let Some(num) = tag.strip_prefix("cpu") {
            if let Ok(idx) = num.parse::<u32>() {
                out.cores.insert(idx, parse_times(it));
            }
        } else if tag == "ctxt" {
            out.ctxt = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
        } else if tag == "intr" {
            out.intr = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
        } else if tag == "btime" {
            out.btime = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
        } else if tag == "processes" {
            out.processes = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
        }
    }
    out
}

fn parse_times<'a>(mut it: impl Iterator<Item = &'a str>) -> RawCpuTimes {
    let mut n = || it.next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
    RawCpuTimes {
        user: n(),
        nice: n(),
        system: n(),
        idle: n(),
        iowait: n(),
        irq: n(),
        softirq: n(),
        steal: n(),
    }
}

pub fn parse_loadavg(text: &str) -> ([f32; 3], u32, u32) {
    let parts: Vec<&str> = text.split_whitespace().collect();
    let l1 = parts.first().and_then(|v| v.parse().ok()).unwrap_or(0.0);
    let l5 = parts.get(1).and_then(|v| v.parse().ok()).unwrap_or(0.0);
    let l15 = parts.get(2).and_then(|v| v.parse().ok()).unwrap_or(0.0);
    let (runnable, total) = parts
        .get(3)
        .and_then(|s| s.split_once('/'))
        .map(|(a, b)| (a.parse().unwrap_or(0), b.parse().unwrap_or(0)))
        .unwrap_or((0, 0));
    ([l1, l5, l15], runnable, total)
}

pub fn parse_cpu_freq(text: &str) -> Vec<u32> {
    let mut map: BTreeMap<u32, u32> = BTreeMap::new();
    for line in text.lines() {
        let Some((path, val)) = line.split_once('=') else { continue };
        let khz = val.trim().parse::<u64>().unwrap_or(0);
        let idx = path
            .split('/')
            .find_map(|seg| seg.strip_prefix("cpu").and_then(|n| n.parse::<u32>().ok()));
        if let Some(i) = idx {
            map.insert(i, (khz / 1000) as u32);
        }
    }
    map.into_values().collect()
}

pub fn parse_psi(text: &str) -> Option<Psi> {
    let mut psi = Psi::default();
    let mut found = false;
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let Some(kind) = parts.next() else { continue };
        let mut avg10 = 0.0;
        let mut avg60 = 0.0;
        let mut avg300 = 0.0;
        for tok in parts {
            if let Some((k, v)) = tok.split_once('=') {
                if let Ok(num) = v.parse::<f64>() {
                    match k {
                        "avg10" => avg10 = num,
                        "avg60" => avg60 = num,
                        "avg300" => avg300 = num,
                        _ => {}
                    }
                }
            }
        }
        if kind == "some" {
            psi.some_avg10 = avg10;
            psi.some_avg60 = avg60;
            psi.some_avg300 = avg300;
            found = true;
        } else if kind == "full" {
            psi.full_avg10 = Some(avg10);
            psi.full_avg60 = Some(avg60);
            psi.full_avg300 = Some(avg300);
            found = true;
        }
    }
    if found { Some(psi) } else { None }
}
