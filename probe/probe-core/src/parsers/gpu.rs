use crate::model::{GpuMetrics, GpuProc};
use std::collections::BTreeMap;

pub fn parse_nvidia(csv: &str, procs_csv: Option<&str>) -> Vec<GpuMetrics> {
    let mut procs = Vec::new();
    if let Some(p) = procs_csv {
        for line in p.lines() {
            let cols: Vec<&str> = line.split(',').map(|s| s.trim()).collect();
            if cols.len() >= 3 {
                if let (Ok(pid), Ok(mib)) = (cols[0].parse::<u32>(), cols[2].parse::<u64>()) {
                    let name = cols[1].rsplit('/').next().unwrap_or(cols[1]).to_string();
                    procs.push(GpuProc {
                        pid,
                        name,
                        vram: mib * 1024 * 1024,
                    });
                }
            }
        }
    }

    let mut out = Vec::new();
    for (idx, line) in csv.lines().enumerate() {
        let cols: Vec<&str> = line.split(',').map(|s| s.trim()).collect();
        if cols.len() < 7 {
            continue;
        }
        out.push(GpuMetrics {
            vendor: "NVIDIA".to_string(),
            model: cols[0].to_string(),
            util: cols[1].parse::<f64>().ok(),
            vram_used: cols[2].parse::<u64>().ok().map(|m| m * 1024 * 1024),
            vram_total: cols[3].parse::<u64>().ok().map(|m| m * 1024 * 1024),
            temp: cols[4].parse::<f64>().ok(),
            power_w: cols[5].parse::<f64>().ok(),
            clock_mhz: cols[6].parse::<u32>().ok(),
            fan_pct: cols.get(7).and_then(|v| v.parse::<u32>().ok()),
            procs: if idx == 0 { procs.clone() } else { Vec::new() },
        });
    }
    out
}

pub fn parse_drm(text: &str) -> Vec<GpuMetrics> {
    let mut cards: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for line in text.lines() {
        let Some((path, val)) = line.split_once('=') else { continue };
        let segs: Vec<&str> = path.split('/').collect();
        let Some(pos) = segs.iter().position(|s| s.starts_with("card")) else { continue };
        let card = segs[pos].to_string();
        let rest = segs[pos + 1..].join("/");
        if card.contains('-') {
            continue;
        }
        let val = val.trim();
        let val = if rest.ends_with("pp_dpm_sclk") { val } else { val.trim_end_matches(';') };
        cards.entry(card).or_default().insert(rest, val.to_string());
    }

    let mut out = Vec::new();
    for (card, kv) in cards {
        let ven = kv.get("device/vendor").map(String::as_str).unwrap_or("");
        let dev = kv.get("device/device").map(String::as_str).unwrap_or("");
        let (vendor, default_model) = match ven.to_ascii_lowercase().as_str() {
            "0x1002" => ("AMD", format!("AMD Radeon ({})", dev)),
            "0x8086" => ("Intel", format!("Intel Graphics ({})", dev)),
            "0x10de" => ("NVIDIA", format!("NVIDIA ({})", dev)),
            _ => ("GPU", format!("{} ({})", card, dev)),
        };
        if vendor == "NVIDIA" || matches!(ven.to_ascii_lowercase().as_str(), "0x1a03" | "0x102b") {
            continue;
        }
        let util = kv.get("device/gpu_busy_percent").and_then(|v| v.parse::<f64>().ok());
        let vram_used = kv.get("device/mem_info_vram_used").and_then(|v| v.parse::<u64>().ok());
        let vram_total = kv.get("device/mem_info_vram_total").and_then(|v| v.parse::<u64>().ok());
        let clock_mhz = kv
            .get("device/pp_dpm_sclk")
            .and_then(|s| {
                s.split(';').find_map(|item| {
                    if item.contains('*') {
                        item.split_whitespace()
                            .find_map(|tok| tok.strip_suffix("Mhz").and_then(|n| n.parse::<u32>().ok()))
                    } else {
                        None
                    }
                })
            })
            .or_else(|| kv.get("gt_cur_freq_mhz").and_then(|v| v.parse::<u32>().ok()))
            .or_else(|| kv.get("gt/gt0/rps_cur_freq_mhz").and_then(|v| v.parse::<u32>().ok()));

        if util.is_some() || vram_total.is_some() || clock_mhz.is_some() {
            out.push(GpuMetrics {
                vendor: vendor.to_string(),
                model: default_model,
                util,
                vram_used,
                vram_total,
                temp: None,
                power_w: None,
                clock_mhz,
                fan_pct: None,
                procs: Vec::new(),
            });
        }
    }
    out
}
