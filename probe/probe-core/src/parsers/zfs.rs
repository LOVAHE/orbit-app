use crate::model::{ZPool, ZfsDataset, ZfsMetrics, ZfsScan, ZfsVdev};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default)]
pub struct RawObjset {
    pub pool: String,
    pub dataset: String,
    pub reads: u64,
    pub writes: u64,
    pub nread: u64,
    pub nwritten: u64,
}

pub fn parse_zfs_json(
    list_json: Option<&str>,
    status_json: Option<&str>,
    datasets_json: Option<&str>,
    version: Option<String>,
) -> Option<ZfsMetrics> {
    let mut pools: BTreeMap<String, ZPool> = BTreeMap::new();

    if let Some(lj) = list_json {
        if let Ok(v) = serde_json::from_str::<Value>(lj) {
            if let Some(pmap) = v.get("pools").and_then(|p| p.as_object()) {
                for (name, pv) in pmap {
                    let props = pv.get("properties");
                    let raw_size = prop_u64(props, "size").unwrap_or(0);
                    let alloc = prop_u64(props, "allocated").unwrap_or(0);
                    let free = prop_u64(props, "free").unwrap_or(0);
                    let frag = prop_u64(props, "fragmentation").map(|x| x as u32);
                    let cap = prop_u64(props, "capacity").unwrap_or(0) as u32;
                    let dedup = prop_f64(props, "dedupratio").unwrap_or(1.0);
                    let ashift = prop_u64(props, "ashift").map(|x| x as u32);
                    let autotrim = prop_str(props, "autotrim");
                    let health = pv
                        .get("state")
                        .and_then(|s| s.as_str())
                        .or_else(|| props.and_then(|p| p.get("health")).and_then(|h| h.get("value")).and_then(|x| x.as_str()))
                        .unwrap_or("ONLINE")
                        .to_string();
                    pools.insert(
                        name.clone(),
                        ZPool {
                            name: name.clone(),
                            health,
                            usable_used: alloc,
                            usable_avail: free,
                            raw_size,
                            frag,
                            cap,
                            dedup,
                            compressratio: 1.0,
                            ashift,
                            autotrim,
                            ..Default::default()
                        },
                    );
                }
            }
        }
    }

    if let Some(sj) = status_json {
        if let Ok(v) = serde_json::from_str::<Value>(sj) {
            if let Some(pmap) = v.get("pools").and_then(|p| p.as_object()) {
                for (name, pv) in pmap {
                    let pool = pools.entry(name.clone()).or_insert_with(|| ZPool {
                        name: name.clone(),
                        ..Default::default()
                    });
                    if let Some(st) = pv.get("state").and_then(|s| s.as_str()) {
                        pool.health = st.to_string();
                    }
                    pool.status = pv.get("status").and_then(|s| s.as_str()).filter(|s| !s.is_empty()).map(String::from);
                    pool.action = pv.get("action").and_then(|s| s.as_str()).filter(|s| !s.is_empty()).map(String::from);
                    if let Some(st) = &pool.status {
                        if st.to_ascii_lowercase().contains("features are not enabled") {
                            pool.features_pending = true;
                        }
                    }
                    if let Some(scan) = pv.get("scan_stats") {
                        pool.scan = parse_scan_json(scan);
                    }
                    if let Some(vdevs) = pv.get("vdevs").and_then(|x| x.as_object()) {
                        if let Some(root) = vdevs.get(name) {
                            pool.vdevs = parse_vdev_children_json(root);
                        }
                    }
                }
            }
        }
    }

    let mut datasets = Vec::new();
    if let Some(dj) = datasets_json {
        if let Ok(v) = serde_json::from_str::<Value>(dj) {
            if let Some(dmap) = v.get("datasets").and_then(|d| d.as_object()) {
                for (name, dv) in dmap {
                    let props = dv.get("properties");
                    let used = prop_u64(props, "used").unwrap_or(0);
                    let avail = prop_u64(props, "available").or_else(|| prop_u64(props, "avail")).unwrap_or(0);
                    let refer = prop_u64(props, "referenced").or_else(|| prop_u64(props, "refer")).unwrap_or(0);
                    let used_by_snapshots = prop_u64(props, "usedbysnapshots").unwrap_or(0);
                    let compression = prop_str(props, "compression").unwrap_or_else(|| "off".to_string());
                    let compressratio = prop_f64(props, "compressratio").unwrap_or(1.0);
                    let quota = prop_u64(props, "quota").filter(|&q| q > 0);
                    let recordsize = prop_u64(props, "recordsize").or_else(|| prop_u64(props, "volblocksize"));
                    let mountpoint = prop_str(props, "mountpoint").unwrap_or_else(|| "-".to_string());
                    let encryption = prop_str(props, "encryption").unwrap_or_else(|| "off".to_string());
                    let key_status = prop_str(props, "keystatus").filter(|s| s != "-" && s != "none");
                    let kind = dv
                        .get("type")
                        .and_then(|t| t.as_str())
                        .unwrap_or("FILESYSTEM")
                        .to_ascii_lowercase();
                    if let Some(pool) = pools.get_mut(name) {
                        pool.usable_used = used;
                        pool.usable_avail = avail;
                        pool.compressratio = compressratio;
                    }
                    datasets.push(ZfsDataset {
                        name: name.clone(),
                        kind,
                        used,
                        avail,
                        refer,
                        used_by_snapshots,
                        compression,
                        compressratio,
                        quota,
                        recordsize,
                        mountpoint,
                        encryption,
                        key_status,
                        read_iops: 0.0,
                        write_iops: 0.0,
                    });
                }
            }
        }
    }

    if pools.is_empty() && datasets.is_empty() {
        return None;
    }
    Some(ZfsMetrics {
        version,
        pools: pools.into_values().collect(),
        datasets,
        arc: None,
    })
}

fn prop_val<'a>(props: Option<&'a Value>, key: &str) -> Option<&'a Value> {
    props?.get(key).and_then(|v| v.get("value").or(Some(v)))
}

fn prop_u64(props: Option<&Value>, key: &str) -> Option<u64> {
    let v = prop_val(props, key)?;
    v.as_u64().or_else(|| v.as_str()?.trim_end_matches('%').parse::<u64>().ok())
}

fn prop_f64(props: Option<&Value>, key: &str) -> Option<f64> {
    let v = prop_val(props, key)?;
    v.as_f64().or_else(|| v.as_str()?.trim_end_matches('x').parse::<f64>().ok())
}

fn prop_str(props: Option<&Value>, key: &str) -> Option<String> {
    let v = prop_val(props, key)?;
    v.as_str().map(String::from)
}

fn parse_scan_json(v: &Value) -> Option<ZfsScan> {
    let function = v.get("function")?.as_str()?.to_ascii_lowercase();
    let state = v.get("state").and_then(|s| s.as_str()).unwrap_or("none").to_ascii_lowercase();
    let to_examine = v.get("to_examine").and_then(|x| x.as_u64()).unwrap_or(0);
    let examined = v.get("examined").and_then(|x| x.as_u64()).unwrap_or(0);
    let progress_pct = if to_examine > 0 {
        Some((examined as f64 / to_examine as f64) * 100.0)
    } else {
        None
    };
    let repaired_bytes = v.get("repaired").and_then(|x| x.as_u64()).unwrap_or(0);
    let errors = v.get("errors").and_then(|x| x.as_u64()).unwrap_or(0);
    let finished_ts = v.get("end_time").and_then(|x| x.as_u64());
    let rate_bps = v.get("issued_rate").and_then(|x| x.as_u64());
    let eta_s = if state == "scanning" {
        match (rate_bps, to_examine.checked_sub(examined)) {
            (Some(r), Some(rem)) if r > 0 => Some(rem / r),
            _ => None,
        }
    } else {
        None
    };
    Some(ZfsScan {
        function,
        state,
        progress_pct,
        rate_bps,
        eta_s,
        finished_ts,
        repaired_bytes,
        errors,
    })
}

fn parse_vdev_children_json(node: &Value) -> Vec<ZfsVdev> {
    let mut out = Vec::new();
    let Some(map) = node.get("vdevs").and_then(|v| v.as_object()) else {
        return out;
    };
    for (name, v) in map {
        out.push(ZfsVdev {
            name: name.clone(),
            kind: v.get("vdev_type").and_then(|s| s.as_str()).unwrap_or("disk").to_string(),
            state: v.get("state").and_then(|s| s.as_str()).unwrap_or("ONLINE").to_string(),
            read_errors: v.get("read_errors").and_then(|x| x.as_u64()).unwrap_or(0),
            write_errors: v.get("write_errors").and_then(|x| x.as_u64()).unwrap_or(0),
            cksum_errors: v.get("checksum_errors").and_then(|x| x.as_u64()).unwrap_or(0),
            model: None,
            size: v.get("phys_space").and_then(|x| x.as_u64()),
            temp: None,
            children: parse_vdev_children_json(v),
        });
    }
    out
}

pub fn parse_zfs_text(
    list_txt: Option<&str>,
    status_txt: Option<&str>,
    datasets_txt: Option<&str>,
    version: Option<String>,
) -> Option<ZfsMetrics> {
    let mut pools: BTreeMap<String, ZPool> = BTreeMap::new();

    if let Some(lt) = list_txt {
        for line in lt.lines() {
            let p: Vec<&str> = line.split('\t').collect();
            if p.len() < 8 {
                continue;
            }
            let name = p[0].trim().to_string();
            pools.insert(
                name.clone(),
                ZPool {
                    name,
                    raw_size: p[1].parse().unwrap_or(0),
                    usable_used: p[2].parse().unwrap_or(0),
                    usable_avail: p[3].parse().unwrap_or(0),
                    frag: p[4].trim_end_matches('%').parse().ok(),
                    cap: p[5].trim_end_matches('%').parse().unwrap_or(0),
                    dedup: p[6].trim_end_matches('x').parse().unwrap_or(1.0),
                    health: p[7].trim().to_string(),
                    compressratio: 1.0,
                    ..Default::default()
                },
            );
        }
    }

    if let Some(st) = status_txt {
        let mut cur_pool: Option<String> = None;
        let mut in_config = false;
        let mut cur_group: Option<ZfsVdev> = None;
        for line in st.lines() {
            let t = line.trim();
            if let Some(name) = t.strip_prefix("pool:") {
                if let (Some(pn), Some(grp)) = (&cur_pool, cur_group.take()) {
                    if let Some(pool) = pools.get_mut(pn) {
                        pool.vdevs.push(grp);
                    }
                }
                let pn = name.trim().to_string();
                pools.entry(pn.clone()).or_insert_with(|| ZPool { name: pn.clone(), ..Default::default() });
                cur_pool = Some(pn);
                in_config = false;
                continue;
            }
            let Some(pn) = cur_pool.clone() else { continue };
            let Some(pool) = pools.get_mut(&pn) else { continue };
            if let Some(val) = t.strip_prefix("state:") {
                pool.health = val.trim().to_string();
            } else if let Some(val) = t.strip_prefix("status:") {
                pool.status = Some(val.trim().to_string());
                if val.to_ascii_lowercase().contains("features are not enabled") {
                    pool.features_pending = true;
                }
            } else if let Some(val) = t.strip_prefix("action:") {
                pool.action = Some(val.trim().to_string());
            } else if let Some(val) = t.strip_prefix("scan:") {
                let s = val.trim();
                let state = if s.contains("in progress") {
                    "scanning"
                } else if s.contains("repaired") {
                    "finished"
                } else {
                    "none"
                };
                let fn_name = if s.contains("resilver") { "resilver" } else { "scrub" };
                let errors = s
                    .split("with ")
                    .nth(1)
                    .and_then(|r| r.split_whitespace().next())
                    .and_then(|n| n.parse::<u64>().ok())
                    .unwrap_or(0);
                pool.scan = Some(ZfsScan {
                    function: fn_name.to_string(),
                    state: state.to_string(),
                    errors,
                    ..Default::default()
                });
            } else if t.starts_with("config:") {
                in_config = true;
            } else if t.starts_with("errors:") {
                in_config = false;
                if let Some(grp) = cur_group.take() {
                    pool.vdevs.push(grp);
                }
            } else if in_config {
                if t.is_empty() || t.starts_with("NAME") {
                    continue;
                }
                let cols: Vec<&str> = t.split_whitespace().collect();
                if cols.len() < 5 || cols[0] == pn {
                    continue;
                }
                let vdev = ZfsVdev {
                    name: cols[0].to_string(),
                    kind: infer_vdev_kind(cols[0]),
                    state: cols[1].to_string(),
                    read_errors: cols[2].parse().unwrap_or(0),
                    write_errors: cols[3].parse().unwrap_or(0),
                    cksum_errors: cols[4].parse().unwrap_or(0),
                    ..Default::default()
                };
                if vdev.kind != "disk" {
                    if let Some(prev_g) = cur_group.replace(vdev) {
                        pool.vdevs.push(prev_g);
                    }
                } else if let Some(grp) = &mut cur_group {
                    grp.children.push(vdev);
                } else {
                    pool.vdevs.push(vdev);
                }
            }
        }
        if let (Some(pn), Some(grp)) = (cur_pool, cur_group) {
            if let Some(pool) = pools.get_mut(&pn) {
                pool.vdevs.push(grp);
            }
        }
    }

    let mut datasets = Vec::new();
    if let Some(dt) = datasets_txt {
        for line in dt.lines() {
            let p: Vec<&str> = line.split('\t').collect();
            if p.len() < 13 {
                continue;
            }
            let name = p[0].to_string();
            let used = p[2].parse().unwrap_or(0);
            let avail = p[3].parse().unwrap_or(0);
            let compressratio = p[7].trim_end_matches('x').parse().unwrap_or(1.0);
            if let Some(pool) = pools.get_mut(&name) {
                pool.usable_used = used;
                pool.usable_avail = avail;
                pool.compressratio = compressratio;
            }
            datasets.push(ZfsDataset {
                name,
                kind: p[1].to_string(),
                used,
                avail,
                refer: p[4].parse().unwrap_or(0),
                used_by_snapshots: p[5].parse().unwrap_or(0),
                compression: p[6].to_string(),
                compressratio,
                quota: p[8].parse::<u64>().ok().filter(|&q| q > 0),
                recordsize: p[9].parse::<u64>().ok(),
                mountpoint: p[10].to_string(),
                encryption: p[11].to_string(),
                key_status: Some(p[12].to_string()).filter(|s| s != "-" && s != "none"),
                read_iops: 0.0,
                write_iops: 0.0,
            });
        }
    }

    if pools.is_empty() && datasets.is_empty() {
        return None;
    }
    Some(ZfsMetrics {
        version,
        pools: pools.into_values().collect(),
        datasets,
        arc: None,
    })
}

fn infer_vdev_kind(name: &str) -> String {
    for k in ["mirror", "raidz3", "raidz2", "raidz1", "raidz", "draid", "special", "dedup", "logs", "cache", "spares"] {
        if name.starts_with(k) {
            return k.to_string();
        }
    }
    "disk".to_string()
}

pub fn parse_zfs_objsets(text: &str) -> BTreeMap<String, RawObjset> {
    let mut out = BTreeMap::new();
    let mut cur: Option<RawObjset> = None;
    for line in text.lines() {
        if let Some(path) = line.strip_prefix("FILE:") {
            if let Some(o) = cur.take() {
                if !o.dataset.is_empty() {
                    out.insert(o.dataset.clone(), o);
                }
            }
            let pool = path
                .split('/')
                .rev()
                .nth(1)
                .unwrap_or("")
                .to_string();
            cur = Some(RawObjset {
                pool,
                ..Default::default()
            });
            continue;
        }
        let Some(o) = &mut cur else { continue };
        let p: Vec<&str> = line.split_whitespace().collect();
        if p.len() < 3 {
            continue;
        }
        match p[0] {
            "dataset_name" => o.dataset = p[2].to_string(),
            "reads" => o.reads = p[2].parse().unwrap_or(0),
            "writes" => o.writes = p[2].parse().unwrap_or(0),
            "nread" => o.nread = p[2].parse().unwrap_or(0),
            "nwritten" => o.nwritten = p[2].parse().unwrap_or(0),
            _ => {}
        }
    }
    if let Some(o) = cur {
        if !o.dataset.is_empty() {
            out.insert(o.dataset.clone(), o);
        }
    }
    out
}
