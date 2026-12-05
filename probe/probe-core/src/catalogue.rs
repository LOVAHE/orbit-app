#[derive(Debug, Clone, Copy)]
pub struct MetricSpec {
    pub area: &'static str,
    pub id: &'static str,
    pub metric: &'static str,
    pub section: &'static str,
    pub source: &'static str,
    pub tier: &'static str,
    pub loop_kind: &'static str,
    pub platforms: &'static str,
}

pub const METRICS: &[MetricSpec] = &[
    MetricSpec { area: "Host", id: "host.os", metric: "OS, kernel, arch, hostname", section: "uname, os.release, hostname", source: "uname -srm, /etc/os-release (or /usr/lib/os-release, /etc/lsb-release, /etc/openwrt_release), /proc/sys/kernel/hostname (or uname -n)", tier: "U", loop_kind: "detect", platforms: "Linux" },
    MetricSpec { area: "Host", id: "host.dmi", metric: "System/board vendor and model", section: "dmi", source: "/sys/class/dmi/id/{sys_vendor,product_name,board_vendor,board_name}", tier: "U", loop_kind: "detect", platforms: "Linux (x86_64/arm64)" },
    MetricSpec { area: "Host", id: "host.tz", metric: "Time zone name", section: "tz", source: "readlink /etc/localtime, /etc/timezone, /etc/sysconfig/clock, /etc/conf.d/clock, OpenWrt /etc/config/system, zoneinfo match of a copied /etc/localtime, UTC when no zone is configured", tier: "U", loop_kind: "detect", platforms: "Linux" },
    MetricSpec { area: "Host", id: "host.where", metric: "Nearest Cloudflare datacenter and country, asked once when a server has no location", section: "where", source: "curl or wget https://www.cloudflare.com/cdn-cgi/trace", tier: "T", loop_kind: "on demand", platforms: "Linux with outbound HTTPS" },
    MetricSpec { area: "Host", id: "host.pve", metric: "Proxmox VE version", section: "pve", source: "/etc/pve, pveversion", tier: "U + T", loop_kind: "detect", platforms: "Proxmox VE (Debian)" },
    MetricSpec { area: "Host", id: "host.virt", metric: "Virtualisation and container detection", section: "virt", source: "/.dockerenv, /run/.containerenv, /proc/1/cgroup, DMI, cpuinfo", tier: "U", loop_kind: "detect", platforms: "Linux" },
    MetricSpec { area: "CPU", id: "cpu.usage", metric: "Total and per-core usage, ctxt/intr rates", section: "cpu.stat", source: "/proc/stat deltas", tier: "U", loop_kind: "fast", platforms: "Linux" },
    MetricSpec { area: "CPU", id: "cpu.load", metric: "Load average 1/5/15 and task counts", section: "load", source: "/proc/loadavg", tier: "U", loop_kind: "fast", platforms: "Linux" },
    MetricSpec { area: "CPU", id: "cpu.freq", metric: "Current frequency per core (MHz)", section: "cpu.freq", source: "/sys/devices/system/cpu/cpu*/cpufreq/scaling_cur_freq", tier: "U", loop_kind: "slow", platforms: "Linux" },
    MetricSpec { area: "CPU", id: "cpu.psi", metric: "CPU pressure stall (some/full)", section: "psi.cpu", source: "/proc/pressure/cpu", tier: "U", loop_kind: "fast", platforms: "Linux >= 4.20" },
    MetricSpec { area: "Memory", id: "mem.info", metric: "Total, available, used, cache, buffers, shared, slab, swap", section: "mem.info", source: "/proc/meminfo", tier: "U", loop_kind: "fast", platforms: "Linux" },
    MetricSpec { area: "Memory", id: "mem.swap_io", metric: "Swap in/out rate (bytes/s)", section: "vmstat", source: "/proc/vmstat (pswpin, pswpout) deltas", tier: "U", loop_kind: "fast", platforms: "Linux" },
    MetricSpec { area: "Memory", id: "mem.psi", metric: "Memory pressure stall (some/full)", section: "psi.mem", source: "/proc/pressure/memory", tier: "U", loop_kind: "fast", platforms: "Linux >= 4.20" },
    MetricSpec { area: "Memory", id: "mem.cgroup", metric: "Container cgroup v2 memory/CPU limits", section: "cgroup.v2", source: "/sys/fs/cgroup/{memory.current,memory.max,cpu.max,cpu.stat}", tier: "U", loop_kind: "fast", platforms: "Linux containers" },
    MetricSpec { area: "Memory", id: "mem.zfs_arc", metric: "ZFS ARC/L2ARC size, target, hit ratio, available incl. ARC", section: "zfs.arc", source: "/proc/spl/kstat/zfs/arcstats deltas", tier: "U", loop_kind: "fast", platforms: "Linux (OpenZFS)" },
    MetricSpec { area: "Sensors", id: "sensors.hwmon", metric: "Filtered component temperatures and fan RPM", section: "hwmon", source: "/sys/class/hwmon/hwmon* (validity filter + friendly naming)", tier: "U", loop_kind: "fast", platforms: "Linux" },
    MetricSpec { area: "Sensors", id: "sensors.thermal", metric: "Thermal zones (ARM/SBC/VMs)", section: "thermal", source: "/sys/class/thermal/thermal_zone*/{type,temp}", tier: "U", loop_kind: "fast", platforms: "Linux" },
    MetricSpec { area: "Sensors", id: "sensors.rapl", metric: "CPU package power (RAPL)", section: "rapl", source: "/sys/class/powercap/*/energy_uj read twice one second apart (root read)", tier: "R", loop_kind: "root read", platforms: "Linux" },
    MetricSpec { area: "Sensors", id: "sensors.ipmi", metric: "IPMI/BMC sensors", section: "commands", source: "ipmitool sensor (allow-listed sudo -n)", tier: "R + T", loop_kind: "optional", platforms: "Linux" },
    MetricSpec { area: "GPU", id: "gpu.drm", metric: "AMD busy %, VRAM, clocks; Intel GT frequency", section: "gpu.drm", source: "/sys/class/drm/card*/device/*", tier: "U", loop_kind: "fast", platforms: "Linux" },
    MetricSpec { area: "GPU", id: "gpu.nvidia", metric: "NVIDIA util, VRAM, temp, power, clocks, fan, processes", section: "gpu.nvidia, gpu.nvidia.procs", source: "nvidia-smi --query-gpu / --query-compute-apps", tier: "T", loop_kind: "fast", platforms: "Linux" },
    MetricSpec { area: "Storage", id: "storage.fs", metric: "Local filesystems and network mounts (non-double-counted summary)", section: "fs.df, fs.dfi, fs.mounts", source: "df -kP, df -iP, /proc/self/mounts", tier: "U", loop_kind: "slow", platforms: "Linux" },
    MetricSpec { area: "Storage", id: "storage.block", metric: "Block device model, size, rotational, throughput, IOPS, busy %", section: "blk.info, disk.stats", source: "/sys/block/*, /proc/diskstats deltas", tier: "U", loop_kind: "fast + slow", platforms: "Linux" },
    MetricSpec { area: "Storage", id: "storage.mdraid", metric: "mdraid level, members, state, resync %", section: "md.stat", source: "/proc/mdstat", tier: "U", loop_kind: "slow", platforms: "Linux" },
    MetricSpec { area: "Storage", id: "storage.zfs", metric: "ZFS pools, vdev tree, scrub/resilver, datasets, pool/dataset I/O", section: "zfs.{list,status,datasets}.{json,text}, zfs.objset", source: "OpenZFS >=2.3 JSON or 2.1/2.2 -Hp text, /proc/spl/kstat/zfs/*/objset-*", tier: "T", loop_kind: "slow", platforms: "Linux (OpenZFS)" },
    MetricSpec { area: "Storage", id: "storage.zfs_snapshots", metric: "Per-dataset snapshot count and space", section: "zfs.snapshots", source: "zfs list -t snapshot -Hp (on-demand only)", tier: "T", loop_kind: "on-demand", platforms: "Linux (OpenZFS)" },
    MetricSpec { area: "Storage", id: "storage.smart", metric: "SMART health, temperature and wear", section: "smart.scan, smart <device>, nvme <device>", source: "disks and device types from /sys/block, smartctl -n standby,7,9 -d TYPE -i first, then -j -H -A -i (never wakes or reads a sleeping or uncheckable disk) / nvme smart-log -o json (root read)", tier: "R + T", loop_kind: "root read", platforms: "Linux" },
    MetricSpec { area: "Storage", id: "storage.lvm", metric: "LVM volume groups, logical and physical volumes", section: "lvm.vgs, lvm.lvs, lvm.pvs", source: "vgs, lvs, pvs --readonly --reportformat json (root read)", tier: "R + T", loop_kind: "root read", platforms: "Linux" },
    MetricSpec { area: "Storage", id: "storage.btrfs", metric: "Btrfs usage and device error counters", section: "btrfs.usage <mount>, btrfs.stats <mount>", source: "btrfs filesystem usage -b, btrfs device stats (root read)", tier: "R + T", loop_kind: "root read", platforms: "Linux" },
    MetricSpec { area: "Network", id: "net.traffic", metric: "Per-interface rx/tx bytes/s, totals, errors, drops", section: "net.dev", source: "/proc/net/dev deltas", tier: "U", loop_kind: "fast", platforms: "Linux" },
    MetricSpec { area: "Network", id: "net.inventory", metric: "Interface classes, links, addresses, MAC, MTU, speed, PCI NIC model", section: "net.inv, net.addrs, docker.networks", source: "/sys/class/net (builtin reads), ip -o link show type veth, ip -o addr", tier: "U", loop_kind: "inventory", platforms: "Linux" },
    MetricSpec { area: "Network", id: "net.tcp_udp_health", metric: "Retransmission rate (1m/5m/boot), opens/s, drops/s, timeouts, UDP errors", section: "net.snmp, net.netstat", source: "/proc/net/snmp (Tcp/Udp), /proc/net/netstat (TcpExt) deltas", tier: "U", loop_kind: "fast", platforms: "Linux" },
    MetricSpec { area: "Network", id: "net.tcp_states", metric: "TCP connection counts by state", section: "tcp.states", source: "/proc/net/tcp, /proc/net/tcp6", tier: "U", loop_kind: "slow", platforms: "Linux" },
    MetricSpec { area: "Network", id: "net.conntrack", metric: "Conntrack count and max", section: "conntrack", source: "/proc/sys/net/netfilter/nf_conntrack_{count,max}", tier: "U", loop_kind: "fast", platforms: "Linux" },
    MetricSpec { area: "Network", id: "net.vnstat", metric: "Monthly traffic totals (this/last month)", section: "net.vnstat", source: "vnstat --json", tier: "T", loop_kind: "inventory", platforms: "Linux" },
    MetricSpec { area: "Processes", id: "procs.top", metric: "Top processes (CPU, memory, RSS, user, elapsed, args)", section: "procs.ps, procs.proc", source: "ps -eo pid,user,pcpu,pmem,rss,etimes,comm,args (procps) or /proc/[pid]/{stat,status,cmdline} (BusyBox)", tier: "U", loop_kind: "on-demand", platforms: "Linux" },
    MetricSpec { area: "Agents", id: "agents.detect", metric: "Installed coding agent CLIs (Claude Code, Codex CLI, OpenCode CLI, Antigravity CLI) with path and version; tmux presence", section: "agents, agents.mux", source: "command -v on the login-shell PATH and common user bin directories; <cli> --version", tier: "U", loop_kind: "on-demand", platforms: "Linux" },
    MetricSpec { area: "Containers", id: "containers.list", metric: "Docker / Podman containers and stats", section: "containers.docker, containers.podman", source: "docker ps/stats (docker group) or podman ps/stats", tier: "G / U + T", loop_kind: "inventory", platforms: "Linux" },
    MetricSpec { area: "Containers", id: "containers.detail", metric: "Container details (ports, networks, mounts, compose project, health, CPU, memory, network and block I/O, PIDs) and log tail", section: "containers.engine, containers.docker, containers.docker.stats, containers.podman, containers.podman.stats", source: "docker ps -a / stats / logs (docker group) or podman ps / stats / logs", tier: "G / U + T", loop_kind: "on-demand", platforms: "Linux" },
    MetricSpec { area: "Kubernetes", id: "k8s.objects", metric: "Nodes, pods, deployments, stateful sets and daemon sets; node and pod usage; pod log tail and description", section: "k8s.tool, k8s.objects, k8s.error, k8s.top.nodes, k8s.top.pods", source: "kubectl (or k3s kubectl, microk8s kubectl) get / top / logs / describe with the user's kubeconfig", tier: "U + T", loop_kind: "on-demand", platforms: "Linux" },
    MetricSpec { area: "Services", id: "services.systemd", metric: "Failed systemd units, stopped or crashed OpenRC services of the current runlevel, runit services that are down but normally up (root only), and per-service cgroup v2 CPU/memory", section: "services.failed, services.cgroup", source: "systemctl --failed, rc-status, sv status, /sys/fs/cgroup/system.slice/*.service", tier: "U + T", loop_kind: "slow", platforms: "Linux (systemd, OpenRC, runit)" },
    MetricSpec { area: "System", id: "system.meta", metric: "Uptime, NTP sync, reboot required, logged-in users, open files", section: "uptime, file.nr, system.meta", source: "/proc/uptime, /proc/sys/fs/file-nr, timedatectl, who, /var/run/reboot-required", tier: "U", loop_kind: "fast + slow", platforms: "Linux" },
];

pub fn render_markdown() -> String {
    let mut out = String::new();
    out.push_str("# Orbit Agentless Collection Catalogue\n\n");
    out.push_str("Generated directly from `probe-core::catalogue::METRICS`.\n\n");
    out.push_str("Legend: **U** user-level, **G** needs a group, **R** allow-listed `sudo -n` only (root read: `scripts/ondemand/rootread.sh` through one `sudo -n` call every 5 minutes while a page has the server open with Allow sudo on), **T** optional tool used only if already installed.\n\n");
    out.push_str("## v1 Platforms (Debian 12/13, Ubuntu 22.04/24.04 — x86_64 & arm64)\n\n");
    out.push_str("| Area | Metric ID | Description | Wire section(s) | Source | Tier | Schedule | Platforms |\n");
    out.push_str("|------|-----------|-------------|-----------------|--------|------|----------|-----------|\n");
    for m in METRICS {
        out.push_str(&format!(
            "| {} | `{}` | {} | `{}` | {} | **{}** | {} | {} |\n",
            m.area, m.id, m.metric, m.section, m.source, m.tier, m.loop_kind, m.platforms
        ));
    }
    out.push_str("\n## Optional Read-Only `sudo -n` Allow-List\n\n```\n");
    for cmd in crate::safety::SUDO_ALLOWLIST {
        out.push_str(cmd);
        out.push('\n');
    }
    out.push_str("```\n\n");
    let th = crate::model::THRESHOLDS;
    out.push_str("## Warning Thresholds (`probe-core::model::Thresholds`)\n\n");
    out.push_str("| Signal | Threshold |\n|--------|-----------|\n");
    out.push_str(&format!("| TCP retransmission rate (5m) | > {:.1}% |\n", th.tcp_retrans_warn_pct));
    out.push_str(&format!("| TCP listen drops | > {:.1}/s |\n", th.tcp_listen_drops_warn_per_s));
    out.push_str(&format!("| Conntrack utilisation | > {:.0}% |\n", th.conntrack_warn_pct));
    out.push_str(&format!("| Sensor warning margin below limit | <= {:.0} °C |\n", th.sensor_warn_margin_c));
    out
}
