use crate::model::{ArcStats, MemMetrics};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default)]
pub struct RawArc {
    pub size: u64,
    pub target: u64,
    pub min: u64,
    pub max: u64,
    pub hits: u64,
    pub misses: u64,
    pub mru_size: u64,
    pub mfu_size: u64,
    pub l2_size: u64,
    pub l2_hits: u64,
    pub l2_misses: u64,
}

#[derive(Debug, Clone, Default)]
pub struct RawVmstat {
    pub pswpin: u64,
    pub pswpout: u64,
}

#[derive(Debug, Clone, Default)]
pub struct RawCgroupV2 {
    pub mem_current: Option<u64>,
    pub mem_max: Option<u64>,
    pub cpu_quota_cores: Option<f64>,
    pub cpu_usage_usec: Option<u64>,
}

pub fn parse_meminfo(text: &str) -> MemMetrics {
    let mut kv: BTreeMap<&str, u64> = BTreeMap::new();
    for line in text.lines() {
        let Some((k, rest)) = line.split_once(':') else { continue };
        let val = rest
            .split_whitespace()
            .next()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        let bytes = if rest.contains("kB") { val * 1024 } else { val };
        kv.insert(k.trim(), bytes);
    }
    let total = *kv.get("MemTotal").unwrap_or(&0);
    let free = *kv.get("MemFree").unwrap_or(&0);
    let buffers = *kv.get("Buffers").unwrap_or(&0);
    let cached = *kv.get("Cached").unwrap_or(&0);
    let sreclaim = *kv.get("SReclaimable").unwrap_or(&0);
    let shmem = *kv.get("Shmem").unwrap_or(&0);
    let slab = *kv.get("Slab").unwrap_or(&0);
    let dirty = *kv.get("Dirty").unwrap_or(&0);
    let available = kv
        .get("MemAvailable")
        .copied()
        .unwrap_or_else(|| free.saturating_add(buffers).saturating_add(cached));
    let cache = cached.saturating_add(sreclaim).saturating_sub(shmem);
    let used = total
        .saturating_sub(free)
        .saturating_sub(buffers)
        .saturating_sub(cached)
        .saturating_sub(sreclaim);
    let swap_total = *kv.get("SwapTotal").unwrap_or(&0);
    let swap_free = *kv.get("SwapFree").unwrap_or(&0);
    let swap_used = swap_total.saturating_sub(swap_free);

    MemMetrics {
        total,
        available,
        available_incl_arc: available,
        used,
        cache,
        buffers,
        shared: shmem,
        slab,
        dirty,
        swap_total,
        swap_used,
        ..Default::default()
    }
}

pub fn parse_vmstat(text: &str) -> RawVmstat {
    let mut out = RawVmstat::default();
    for line in text.lines() {
        let mut it = line.split_whitespace();
        let Some(k) = it.next() else { continue };
        let val = it.next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        match k {
            "pswpin" => out.pswpin = val,
            "pswpout" => out.pswpout = val,
            _ => {}
        }
    }
    out
}

pub fn parse_arcstats(text: &str) -> Option<RawArc> {
    let mut out = RawArc::default();
    let mut found = false;
    for line in text.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 3 {
            continue;
        }
        let Ok(val) = parts[2].parse::<u64>() else { continue };
        match parts[0] {
            "size" => { out.size = val; found = true; }
            "c" => out.target = val,
            "c_min" => out.min = val,
            "c_max" => out.max = val,
            "hits" => out.hits = val,
            "misses" => out.misses = val,
            "mru_size" => out.mru_size = val,
            "mfu_size" => out.mfu_size = val,
            "l2_size" => out.l2_size = val,
            "l2_hits" => out.l2_hits = val,
            "l2_misses" => out.l2_misses = val,
            _ => {}
        }
    }
    if found { Some(out) } else { None }
}

pub fn compute_arc(cur: &RawArc, prev: Option<&RawArc>) -> ArcStats {
    let (dh, dm) = match prev {
        Some(p) => (crate::parsers::grew(cur.hits, p.hits), crate::parsers::grew(cur.misses, p.misses)),
        None => (cur.hits, cur.misses),
    };
    let hit_ratio = if dh + dm > 0 {
        (dh as f64 / (dh + dm) as f64) * 100.0
    } else if cur.hits + cur.misses > 0 {
        (cur.hits as f64 / (cur.hits + cur.misses) as f64) * 100.0
    } else {
        0.0
    };
    let (dl2h, dl2m) = match prev {
        Some(p) => (crate::parsers::grew(cur.l2_hits, p.l2_hits), crate::parsers::grew(cur.l2_misses, p.l2_misses)),
        None => (cur.l2_hits, cur.l2_misses),
    };
    let l2_hit_ratio = if dl2h + dl2m > 0 {
        (dl2h as f64 / (dl2h + dl2m) as f64) * 100.0
    } else {
        0.0
    };
    ArcStats {
        size: cur.size,
        target: cur.target,
        min: cur.min,
        max: cur.max,
        hit_ratio,
        mru_size: cur.mru_size,
        mfu_size: cur.mfu_size,
        l2_size: cur.l2_size,
        l2_hit_ratio,
    }
}

pub fn parse_cgroup_v2(text: &str) -> RawCgroupV2 {
    let mut out = RawCgroupV2::default();
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let val = v.trim();
        match k {
            "memory.current" => out.mem_current = val.parse::<u64>().ok(),
            "memory.max" => {
                if val != "max" {
                    out.mem_max = val.parse::<u64>().ok();
                }
            }
            "cpu.max" => {
                let mut parts = val.split_whitespace();
                if let (Some(q), Some(p)) = (parts.next(), parts.next()) {
                    if q != "max" {
                        if let (Ok(qn), Ok(pn)) = (q.parse::<f64>(), p.parse::<f64>()) {
                            if pn > 0.0 {
                                out.cpu_quota_cores = Some(qn / pn);
                            }
                        }
                    }
                }
            }
            "cpu.stat" => {
                let toks: Vec<&str> = val.split_whitespace().collect();
                for w in toks.windows(2) {
                    if w[0] == "usage_usec" {
                        out.cpu_usage_usec = w[1].parse::<u64>().ok();
                    }
                }
            }
            _ => {}
        }
    }
    out
}
