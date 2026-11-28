use crate::frame::RawFrame;
use crate::model::{Availability, AvailabilityState, Capabilities, HostInfo, LogSource, OsInfo};
use std::collections::BTreeMap;

pub fn parse_detect(frame: &RawFrame) -> Capabilities {
    let mut caps = Capabilities {
        cgroup_version: 2,
        ..Default::default()
    };

    if let Some(uname) = frame.sections.get("uname") {
        let parts: Vec<&str> = uname.split_whitespace().collect();
        if parts.len() >= 3 {
            caps.host.kernel = parts[1].to_string();
            caps.host.arch = parts[2].to_string();
        }
    }

    if let Some(h) = frame.sections.get("hostname") {
        caps.host.hostname = h.trim().to_string();
    }

    if let Some(tz) = frame.sections.get("tz") {
        caps.host.timezone = parse_timezone(tz);
    }

    if let Some(osr) = frame.sections.get("os.release") {
        caps.host.os = parse_os_release(osr);
    }

    if let Some(ci) = frame.sections.get("cpu.info") {
        parse_cpuinfo_host(ci, &mut caps.host);
    }

    if let Some(topo) = frame.sections.get("cpu.topo") {
        for line in topo.lines() {
            if let Some(v) = line.strip_prefix("nproc=") {
                if let Ok(n) = v.trim().parse::<u32>() {
                    if caps.host.threads == 0 {
                        caps.host.threads = n;
                    }
                    if caps.host.cores == 0 {
                        caps.host.cores = n;
                    }
                }
            }
        }
    }

    if let Some(dmi) = frame.sections.get("dmi") {
        for line in dmi.lines() {
            if let Some((k, v)) = line.split_once('=') {
                let val = v.trim();
                if val.is_empty() {
                    continue;
                }
                match k.trim() {
                    "sys_vendor" => caps.host.sys_vendor = Some(val.to_string()),
                    "product_name" => caps.host.product_name = Some(val.to_string()),
                    "board_vendor" => caps.host.board_vendor = Some(val.to_string()),
                    "board_name" => caps.host.board_name = Some(val.to_string()),
                    _ => {}
                }
            }
        }
    }

    if let Some(pve) = frame.sections.get("pve") {
        let mut has_dir = false;
        let mut ver = None;
        for line in pve.lines() {
            if line.trim() == "etc_pve=1" {
                has_dir = true;
            } else if let Some(rest) = line.trim().strip_prefix("pve-manager/") {
                if let Some(v) = rest.split('/').next() {
                    ver = Some(format!("Proxmox VE {}", v));
                }
            }
        }
        if has_dir {
            caps.host.pve_version = ver.or_else(|| Some("Proxmox VE".to_string()));
        }
    }

    if let Some(grp) = frame.sections.get("groups") {
        for line in grp.lines() {
            if let Some(u) = line.strip_prefix("user=") {
                caps.user = u.trim().to_string();
            } else if let Some(gs) = line.strip_prefix("groups=") {
                caps.groups = gs.split_whitespace().map(|s| s.to_string()).collect();
            }
        }
    }

    if let Some(cmds) = frame.sections.get("commands") {
        for line in cmds.lines() {
            if let Some((k, v)) = line.split_once('=') {
                caps.commands.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
        caps.host.kube = ["kubectl", "k3s", "microk8s"].iter().find(|c| caps.commands.contains_key(**c)).map(|c| c.to_string());
    }

    if let Some(zv) = frame.sections.get("zfs.version") {
        if let Some(first) = zv.lines().next() {
            if let Some(rest) = first.trim().strip_prefix("zfs-") {
                let ver = rest.split('-').next().unwrap_or(rest).to_string();
                let supports_json = parse_semver_ge(&ver, 2, 3);
                caps.zfs_version = Some(ver);
                caps.zfs_supports_json = supports_json;
            }
        }
    }

    if let Some(virt) = frame.sections.get("virt") {
        let mut docker = false;
        let mut podman = false;
        let mut lxc = false;
        let mut openvz = false;
        for line in virt.lines() {
            let l = line.trim();
            if l == "dockerenv=1" {
                docker = true;
            } else if l == "containerenv=1" {
                podman = true;
            } else if l == "openvz=1" {
                openvz = true;
            } else if let Some(env_c) = l.strip_prefix("env_container=") {
                if env_c.contains("lxc") {
                    lxc = true;
                }
            } else if let Some(cg) = l.strip_prefix("cgroup1=") {
                if cg.contains("docker") {
                    docker = true;
                } else if cg.contains("lxc") {
                    lxc = true;
                }
            } else if let Some(cv) = l.strip_prefix("cgroup_ver=") {
                caps.cgroup_version = cv.parse::<u8>().unwrap_or(2);
            }
        }
        if docker {
            caps.host.container = Some("docker".to_string());
        } else if podman {
            caps.host.container = Some("podman".to_string());
        } else if lxc {
            caps.host.container = Some("lxc".to_string());
        } else if openvz {
            caps.host.container = Some("openvz".to_string());
        }
    }

    if caps.host.virt.is_empty() {
        caps.host.virt = infer_virt(&caps.host);
    }

    if let Some(acc) = frame.sections.get("access") {
        for line in acc.lines() {
            if let Some((k, v)) = line.split_once('=') {
                caps.access.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
    }

    if let Some(lm) = frame.sections.get("logs.meta") {
        caps.logs = Some(
            lm.lines()
                .filter_map(|l| {
                    let mut p = l.trim().splitn(3, '|');
                    let path = p.next()?.to_string();
                    let readable = p.next()? == "readable";
                    let group = p.next().unwrap_or("").to_string();
                    (path.starts_with('/') || path == "logread").then_some(LogSource { path, readable, group })
                })
                .collect(),
        );
    }

    caps.availability = build_availability(&caps);
    caps
}

fn parse_os_release(text: &str) -> OsInfo {
    let mut os = OsInfo::default();
    let mut kv: BTreeMap<String, String> = BTreeMap::new();
    for line in text.lines() {
        if let Some((k, v)) = line.split_once('=') {
            let v = v.trim();
            let val = if v.len() >= 2 && ((v.starts_with('"') && v.ends_with('"')) || (v.starts_with('\'') && v.ends_with('\''))) { &v[1..v.len() - 1] } else { v };
            kv.entry(k.trim().to_string()).or_insert_with(|| val.replace("\\\"", "\"").replace("\\$", "$").replace("\\\\", "\\"));
        }
    }
    let get = |keys: &[&str]| keys.iter().find_map(|k| kv.get(*k).filter(|v| !v.is_empty()).cloned());
    os.id = get(&["ID"]).or_else(|| get(&["DISTRIB_ID"]).map(|v| v.to_lowercase())).unwrap_or_default();
    os.name = get(&["PRETTY_NAME", "DISTRIB_DESCRIPTION"]).unwrap_or_default();
    os.version = get(&["VERSION_ID", "DISTRIB_RELEASE"]).unwrap_or_default();
    os.codename = get(&["VERSION_CODENAME", "DISTRIB_CODENAME"]);
    os.id_like = get(&["ID_LIKE"]);
    if os.name.is_empty() {
        os.name = match get(&["NAME"]) {
            Some(n) => format!("{} {}", n, get(&["VERSION"]).unwrap_or_default()).trim().to_string(),
            None => format!("{} {}", os.id, os.version).trim().to_string(),
        };
    }
    os
}

fn parse_cpuinfo_host(text: &str, host: &mut HostInfo) {
    let mut processors = 0u32;
    let mut cpu_cores = 0u32;
    let mut hypervisor = false;
    for line in text.lines() {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            match key {
                "processor" => processors += 1,
                "model name" | "Model" | "Hardware" if host.cpu_model.is_empty() => {
                    host.cpu_model = val.to_string();
                }
                "cpu cores" if cpu_cores == 0 => {
                    cpu_cores = val.parse().unwrap_or(0);
                }
                "flags" | "Features" => {
                    if val.split_whitespace().any(|f| f == "hypervisor") {
                        hypervisor = true;
                    }
                }
                _ => {}
            }
        }
    }
    host.threads = processors;
    host.cores = if cpu_cores > 0 { cpu_cores } else { processors };
    if hypervisor && host.virt.is_empty() {
        host.virt = "vm".to_string();
    }
}

fn infer_virt(host: &HostInfo) -> String {
    if let Some(c) = &host.container {
        return c.clone();
    }
    let combined = format!(
        "{} {}",
        host.sys_vendor.as_deref().unwrap_or(""),
        host.product_name.as_deref().unwrap_or("")
    )
    .to_lowercase();
    if combined.contains("kvm") || combined.contains("qemu") {
        "kvm".to_string()
    } else if combined.contains("vmware") {
        "vmware".to_string()
    } else if combined.contains("virtualbox") {
        "virtualbox".to_string()
    } else if combined.contains("xen") {
        "xen".to_string()
    } else if combined.contains("microsoft") && combined.contains("virtual") {
        "hyper-v".to_string()
    } else {
        "bare-metal".to_string()
    }
}

fn parse_semver_ge(ver: &str, maj: u32, min: u32) -> bool {
    let mut parts = ver.split('.');
    let a = parts.next().and_then(|x| x.parse::<u32>().ok()).unwrap_or(0);
    let b = parts.next().and_then(|x| x.parse::<u32>().ok()).unwrap_or(0);
    (a, b) >= (maj, min)
}

fn build_availability(caps: &Capabilities) -> BTreeMap<String, Availability> {
    let mut map = BTreeMap::new();
    let user = if caps.user.is_empty() { "user" } else { &caps.user };

    map.insert(
        "cpu.usage".to_string(),
        Availability {
            state: AvailabilityState::Available,
            reason: "/proc/stat readable".to_string(),
            fix: None,
        },
    );
    map.insert(
        "mem.info".to_string(),
        Availability {
            state: AvailabilityState::Available,
            reason: "/proc/meminfo readable".to_string(),
            fix: None,
        },
    );

    if caps.commands.contains_key("docker") {
        let sock = caps.access.get("/var/run/docker.sock").map(String::as_str);
        if sock == Some("readable") {
            map.insert(
                "containers.docker".to_string(),
                Availability {
                    state: AvailabilityState::Available,
                    reason: "Docker socket readable".to_string(),
                    fix: None,
                },
            );
        } else {
            map.insert(
                "containers.docker".to_string(),
                Availability {
                    state: AvailabilityState::NeedsGroup("docker".to_string()),
                    reason: "Socket /var/run/docker.sock is not readable by this user.".to_string(),
                    fix: Some(format!("Add {} to the docker group: sudo usermod -aG docker {}", user, user)),
                },
            );
        }
    } else if caps.commands.contains_key("podman") {
        map.insert(
            "containers.podman".to_string(),
            Availability {
                state: AvailabilityState::Available,
                reason: "Podman CLI available".to_string(),
                fix: None,
            },
        );
    } else {
        map.insert(
            "containers".to_string(),
            Availability {
                state: AvailabilityState::Absent,
                reason: "Neither docker nor podman is installed.".to_string(),
                fix: None,
            },
        );
    }

    match caps.access.get("/sys/class/powercap/intel-rapl:0/energy_uj").map(String::as_str) {
        Some("readable") => {
            map.insert(
                "sensors.rapl".to_string(),
                Availability {
                    state: AvailabilityState::Available,
                    reason: "RAPL energy counter readable".to_string(),
                    fix: None,
                },
            );
        }
        Some("denied") => {
            map.insert(
                "sensors.rapl".to_string(),
                Availability {
                    state: AvailabilityState::NeedsRoot,
                    reason: "Kernel restricts RAPL energy_uj to root.".to_string(),
                    fix: Some("Allow cat /sys/class/powercap/intel-rapl:0/energy_uj in sudoers.".to_string()),
                },
            );
        }
        _ => {
            map.insert(
                "sensors.rapl".to_string(),
                Availability {
                    state: AvailabilityState::Absent,
                    reason: "RAPL powercap interface not present.".to_string(),
                    fix: None,
                },
            );
        }
    }

    if caps.commands.contains_key("smartctl") || caps.commands.contains_key("nvme") {
        map.insert(
            "storage.smart".to_string(),
            Availability {
                state: AvailabilityState::NeedsRoot,
                reason: "Reading drive SMART attributes requires root.".to_string(),
                fix: Some("Allow smartctl -H -A -j /dev/* and nvme smart-log -o json /dev/nvme* via sudoers.".to_string()),
            },
        );
    } else {
        map.insert(
            "storage.smart".to_string(),
            Availability {
                state: AvailabilityState::Absent,
                reason: "smartctl and nvme CLI are not installed.".to_string(),
                fix: None,
            },
        );
    }

    if caps.commands.contains_key("zpool") {
        let dev = caps.access.get("/dev/zfs").map(String::as_str);
        let state = if dev == Some("denied") {
            AvailabilityState::NeedsRoot
        } else {
            AvailabilityState::Available
        };
        map.insert(
            "storage.zfs".to_string(),
            Availability {
                state,
                reason: format!("OpenZFS {}", caps.zfs_version.as_deref().unwrap_or("detected")),
                fix: None,
            },
        );
    } else {
        map.insert(
            "storage.zfs".to_string(),
            Availability {
                state: AvailabilityState::Absent,
                reason: "zpool is not installed.".to_string(),
                fix: None,
            },
        );
    }

    if caps.commands.contains_key("lvs") {
        map.insert(
            "storage.lvm".to_string(),
            Availability {
                state: AvailabilityState::NeedsRoot,
                reason: "LVM queries (lvs/vgs) require root on Debian/Ubuntu.".to_string(),
                fix: None,
            },
        );
    }

    if caps.commands.contains_key("btrfs") {
        map.insert(
            "storage.btrfs".to_string(),
            Availability {
                state: AvailabilityState::NeedsRoot,
                reason: "btrfs filesystem usage details require root; df totals are shown.".to_string(),
                fix: None,
            },
        );
    }

    match &caps.logs {
        None => {
            map.insert("system.journal".to_string(), journal_availability(caps, user, "systemd-journal"));
        }
        Some(logs) => {
            let journal = logs.iter().find(|l| l.path.ends_with("/log/journal"));
            let text: Vec<&LogSource> = logs.iter().filter(|l| !l.path.ends_with("/log/journal")).collect();
            let avail = if let (Some(j), true) = (journal, caps.commands.contains_key("journalctl")) {
                let group = if j.group.is_empty() || j.group == "root" { "systemd-journal" } else { j.group.as_str() };
                journal_availability(caps, user, group)
            } else if text.iter().any(|l| l.readable) {
                Availability {
                    state: AvailabilityState::Available,
                    reason: "System log readable".to_string(),
                    fix: None,
                }
            } else if let Some(l) = text.iter().find(|l| l.path.starts_with('/')) {
                if l.group.is_empty() || l.group == "root" {
                    Availability {
                        state: AvailabilityState::NeedsRoot,
                        reason: format!("{} is readable only by root.", l.path),
                        fix: None,
                    }
                } else {
                    Availability {
                        state: AvailabilityState::NeedsGroup(l.group.clone()),
                        reason: format!("{} is readable by the {} group.", l.path, l.group),
                        fix: Some(format!("Add {} to {}: sudo usermod -aG {} {}", user, l.group, l.group, user)),
                    }
                }
            } else {
                Availability {
                    state: AvailabilityState::Absent,
                    reason: "No system journal or syslog file found.".to_string(),
                    fix: None,
                }
            };
            map.insert("system.journal".to_string(), avail);
        }
    }

    map
}

fn journal_availability(caps: &Capabilities, user: &str, group: &str) -> Availability {
    let member = caps.user == "root" || caps.groups.iter().any(|g| g == "systemd-journal" || g == "adm" || g == "wheel" || g == group);
    if member {
        Availability {
            state: AvailabilityState::Available,
            reason: "User has journal group membership".to_string(),
            fix: None,
        }
    } else {
        Availability {
            state: AvailabilityState::NeedsGroup(group.to_string()),
            reason: if group == "systemd-journal" { "Journal logs require systemd-journal or adm group.".to_string() } else { format!("Journal logs require the {} group.", group) },
            fix: Some(format!("Add {} to {}: sudo usermod -aG {} {}", user, group, group, user)),
        }
    }
}

pub fn parse_timezone(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let line = line.trim();
        let name = match line.rfind("zoneinfo/") {
            Some(i) => &line[i + 9..],
            None => line,
        };
        let name = name.trim_start_matches("posix/").trim_start_matches("right/");
        let ok = !name.is_empty()
            && name.len() <= 64
            && !name.starts_with('/')
            && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '+'));
        ok.then(|| if name == "Factory" { "UTC".to_string() } else { name.to_string() })
    })
}

pub fn parse_where(text: &str) -> Option<(String, Option<String>)> {
    let field = |key: &str, len: usize| {
        text.lines()
            .filter_map(|l| l.trim().strip_prefix(key))
            .find(|v| v.len() == len && v.chars().all(|c| c.is_ascii_uppercase()))
            .map(str::to_string)
    };
    Some((field("colo=", 3)?, field("loc=", 2)))
}
