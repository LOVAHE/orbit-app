use crate::model::{BlockDev, FsEntry, RaidArray, StorageSummary, ZfsMetrics};
use std::collections::{BTreeMap, BTreeSet};

const PSEUDO_FS: &[&str] = &[
    "tmpfs", "devtmpfs", "proc", "sysfs", "cgroup", "cgroup2", "nsfs",
    "overlay", "squashfs", "devpts", "mqueue", "hugetlbfs", "debugfs",
    "tracefs", "securityfs", "pstore", "efivarfs", "autofs", "fusectl",
];

const CONTAINER_FILE_MOUNTS: &[&str] = &["/etc/hosts", "/etc/hostname", "/etc/resolv.conf"];

const NETWORK_FS: &[&str] = &[
    "nfs", "nfs4", "cifs", "smb3", "9p", "virtiofs",
    "fuse.sshfs", "fuse.rclone", "fuse.s3fs", "glusterfs", "ceph",
];

#[derive(Debug, Clone, Default)]
pub struct RawDiskStat {
    pub name: String,
    pub reads: u64,
    pub sectors_read: u64,
    pub writes: u64,
    pub sectors_written: u64,
    pub io_ticks_ms: u64,
}

#[derive(Debug, Clone, Default)]
pub struct RawBlockInfo {
    pub name: String,
    pub size: u64,
    pub rotational: bool,
    pub model: Option<String>,
}

pub fn is_physical_disk(name: &str) -> bool {
    !(name.starts_with("loop")
        || name.starts_with("ram")
        || name.starts_with("zram")
        || name.starts_with("dm-")
        || name.starts_with("md")
        || name.starts_with("zd")
        || name.starts_with("nbd")
        || name.starts_with("sr"))
}

pub fn parse_mounts(text: &str) -> BTreeMap<String, (String, String)> {
    let mut map = BTreeMap::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 3 {
            map.insert(parts[1].to_string(), (parts[0].to_string(), parts[2].to_string()));
        }
    }
    map
}

pub fn parse_df(df_k: &str, df_i: Option<&str>, mounts: &BTreeMap<String, (String, String)>) -> Vec<FsEntry> {
    let mut inodes: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    if let Some(txt) = df_i {
        for line in txt.lines().skip(1) {
            let p: Vec<&str> = line.split_whitespace().collect();
            if p.len() >= 6 {
                let tot = p[1].parse::<u64>().unwrap_or(0);
                let used = p[2].parse::<u64>().unwrap_or(0);
                inodes.insert(p[5].to_string(), (tot, used));
            }
        }
    }

    let mut out = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for line in df_k.lines().skip(1) {
        let p: Vec<&str> = line.split_whitespace().collect();
        if p.len() < 6 {
            continue;
        }
        let source = p[0].to_string();
        let size = p[1].parse::<u64>().unwrap_or(0) * 1024;
        let used = p[2].parse::<u64>().unwrap_or(0) * 1024;
        let free = p[3].parse::<u64>().unwrap_or(0) * 1024;
        let mount = p[5].to_string();
        if !source.starts_with("/dev/") && !matches!(source.as_str(), "tmpfs" | "overlay" | "none") && !seen.insert((source.clone(), size, used)) {
            continue;
        }
        if CONTAINER_FILE_MOUNTS.contains(&mount.as_str()) {
            continue;
        }
        let root_overlay = mount == "/" && source == "overlay";
        let fs_type = match mounts.get(&mount) {
            Some((_, t)) => t.clone(),
            None if root_overlay => "overlay".to_string(),
            None if !mounts.is_empty() && mount != "/" => continue,
            None => {
                if source.contains(':') && !source.starts_with('/') {
                    "nfs4".to_string()
                } else if source.starts_with("//") {
                    "cifs".to_string()
                } else {
                    "ext4".to_string()
                }
            }
        };
        if PSEUDO_FS.contains(&fs_type.as_str()) && !root_overlay {
            continue;
        }
        let network = NETWORK_FS.contains(&fs_type.as_str());
        let (inodes_total, inodes_used) = inodes.get(&mount).copied().unwrap_or((0, 0));
        out.push(FsEntry {
            mount,
            source,
            fs_type,
            size,
            used,
            free,
            inodes_total,
            inodes_used,
            network,
        });
    }
    out
}

pub fn parse_blk_info(text: &str) -> Vec<RawBlockInfo> {
    let mut out = Vec::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split('|').collect();
        if parts.len() < 3 {
            continue;
        }
        let name = parts[0].trim().to_string();
        if name.is_empty() {
            continue;
        }
        let sectors = parts[1].trim().parse::<u64>().unwrap_or(0);
        let rotational = parts[2].trim() == "1";
        let model = parts
            .get(3)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(String::from);
        out.push(RawBlockInfo {
            name,
            size: sectors * 512,
            rotational,
            model,
        });
    }
    out
}

pub fn parse_diskstats(text: &str) -> BTreeMap<String, RawDiskStat> {
    let mut map = BTreeMap::new();
    for line in text.lines() {
        let p: Vec<&str> = line.split_whitespace().collect();
        if p.len() < 13 {
            continue;
        }
        let name = p[2].to_string();
        map.insert(
            name.clone(),
            RawDiskStat {
                name,
                reads: p[3].parse().unwrap_or(0),
                sectors_read: p[5].parse().unwrap_or(0),
                writes: p[7].parse().unwrap_or(0),
                sectors_written: p[9].parse().unwrap_or(0),
                io_ticks_ms: p[12].parse().unwrap_or(0),
            },
        );
    }
    map
}

pub fn compute_block_devs(
    info: &[RawBlockInfo],
    cur: &BTreeMap<String, RawDiskStat>,
    prev: Option<&BTreeMap<String, RawDiskStat>>,
    dt_s: f64,
    temps: &BTreeMap<String, f64>,
) -> Vec<BlockDev> {
    let mut out = Vec::new();
    for b in info {
        if !is_physical_disk(&b.name) {
            continue;
        }
        let (read_bps, write_bps, read_iops, write_iops, busy) = match (cur.get(&b.name), prev.and_then(|m| m.get(&b.name))) {
            (Some(c), Some(p)) if dt_s > 0.0 => {
                let rb = crate::parsers::grew(c.sectors_read, p.sectors_read) as f64 * 512.0 / dt_s;
                let wb = crate::parsers::grew(c.sectors_written, p.sectors_written) as f64 * 512.0 / dt_s;
                let ri = crate::parsers::grew(c.reads, p.reads) as f64 / dt_s;
                let wi = crate::parsers::grew(c.writes, p.writes) as f64 / dt_s;
                let bt = ((crate::parsers::grew(c.io_ticks_ms, p.io_ticks_ms) as f64) / (dt_s * 1000.0) * 100.0).min(100.0);
                (rb, wb, ri, wi, bt)
            }
            _ => (0.0, 0.0, 0.0, 0.0, 0.0),
        };
        let temp = temps
            .get(&b.name)
            .copied()
            .or_else(|| {
                let prefix = b.name.strip_suffix("n1").unwrap_or(&b.name);
                temps.get(prefix).copied()
            });
        out.push(BlockDev {
            name: b.name.clone(),
            model: b.model.clone(),
            size: b.size,
            rotational: b.rotational,
            read_bps,
            write_bps,
            read_iops,
            write_iops,
            busy,
            temp,
            smart: None,
        });
    }
    out
}

pub fn parse_mdstat(text: &str) -> Vec<RaidArray> {
    let mut arrays = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let l = lines[i].trim();
        if let Some((name, rest)) = l.split_once(" : ") {
            if name.starts_with("md") {
                let parts: Vec<&str> = rest.split_whitespace().collect();
                let state = parts.first().copied().unwrap_or("unknown").to_string();
                let level = parts.get(1).copied().unwrap_or("unknown").to_string();
                let members: Vec<String> = parts
                    .iter()
                    .skip(2)
                    .map(|s| s.split('[').next().unwrap_or(s).to_string())
                    .collect();
                let mut total_devices = members.len() as u32;
                let mut active_devices = total_devices;
                let mut resync_pct = None;
                if let Some(next) = lines.get(i + 1) {
                    if let Some(start) = next.find('[') {
                        if let Some(end) = next[start + 1..].find(']') {
                            let inner = &next[start + 1..start + 1 + end];
                            if let Some((t, a)) = inner.split_once('/') {
                                total_devices = t.parse().unwrap_or(total_devices);
                                active_devices = a.parse().unwrap_or(active_devices);
                            }
                        }
                    }
                }
                if let Some(third) = lines.get(i + 2) {
                    if third.contains("recovery") || third.contains("resync") || third.contains("reshape") {
                        for tok in third.split_whitespace() {
                            if let Some(pct) = tok.strip_suffix('%') {
                                if let Ok(v) = pct.parse::<f64>() {
                                    resync_pct = Some(v);
                                }
                            }
                        }
                    }
                }
                arrays.push(RaidArray {
                    name: name.trim().to_string(),
                    level,
                    state,
                    members,
                    active_devices,
                    total_devices,
                    resync_pct,
                });
            }
        }
        i += 1;
    }
    arrays
}

pub fn compute_storage_summary(
    fs: &[FsEntry],
    devices: &[BlockDev],
    zfs: Option<&ZfsMetrics>,
) -> StorageSummary {
    let mut used = 0u64;
    let mut free = 0u64;
    let mut pools = 0u32;
    if let Some(z) = zfs {
        pools = z.pools.len() as u32;
        for p in &z.pools {
            used = used.saturating_add(p.usable_used);
            free = free.saturating_add(p.usable_avail);
        }
    }
    let mut seen_sources = BTreeSet::new();
    let mut network_mounts = 0u32;
    for entry in fs {
        if entry.network {
            network_mounts += 1;
            continue;
        }
        if entry.fs_type == "zfs" && pools > 0 {
            continue;
        }
        if seen_sources.insert(entry.source.clone()) {
            used = used.saturating_add(entry.used);
            free = free.saturating_add(entry.free);
        }
    }
    StorageSummary {
        used,
        free,
        total: used.saturating_add(free),
        disks: devices.len() as u32,
        pools,
        network_mounts,
    }
}
