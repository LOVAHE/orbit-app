use crate::frame::RawFrame;
use crate::model::{
    Availability, AvailabilityState, Capabilities, ContainerInfo, FsEntry, IfaceClass,
    NetAddr, NetMetrics, RaidArray, ServicesMetrics, Snapshot, StorageMetrics,
    SystemMetrics, TcpHealth, TcpHealthTotals, TcpStates, UdpHealth, VnstatMonthly, THRESHOLDS,
    ZfsMetrics,
};
use crate::parsers::cpu::{parse_cpu_freq, parse_loadavg, parse_proc_stat, parse_psi, RawProcStat};
use crate::parsers::gpu::{parse_drm, parse_nvidia};
use crate::parsers::mem::{
    compute_arc, parse_arcstats, parse_cgroup_v2, parse_meminfo, parse_vmstat, RawArc, RawVmstat,
};
use crate::parsers::net::{
    build_ifaces, parse_conntrack, parse_docker_networks, parse_net_addrs, parse_net_dev, parse_net_inv,
    parse_netstat, parse_snmp, parse_tcp_states, parse_vnstat_json,
    RawLinkInfo, RawNetDev, RawNetstat, RawSnmp, RawSysNet,
};
use crate::parsers::sensors::{parse_hwmon, parse_thermal_zones, SensorTracker};
use crate::parsers::storage::{
    compute_block_devs, compute_storage_summary, parse_blk_info, parse_df, parse_diskstats,
    parse_mdstat, parse_mounts, RawBlockInfo, RawDiskStat,
};
use crate::parsers::system::{
    parse_docker_ps, parse_file_nr, parse_podman_ps, parse_proc_fallback, parse_ps, parse_services, parse_system_meta,
    parse_uptime,
};
use crate::parsers::zfs::{parse_zfs_json, parse_zfs_objsets, parse_zfs_text, RawObjset};
use std::collections::{BTreeMap, VecDeque};

const MIN_RATE_DT: f64 = 0.15;

#[derive(Debug)]
pub struct ProbeEngine {
    pub caps: Capabilities,
    prev_ts: Option<f64>,
    prev_stat: Option<RawProcStat>,
    prev_vmstat: Option<RawVmstat>,
    prev_arc: Option<RawArc>,
    prev_net_dev: Option<BTreeMap<String, RawNetDev>>,
    prev_diskstats: Option<BTreeMap<String, RawDiskStat>>,
    prev_snmp: Option<RawSnmp>,
    prev_netstat: Option<RawNetstat>,
    prev_objsets: Option<BTreeMap<String, RawObjset>>,
    prev_cgroup_cpu: BTreeMap<String, u64>,
    retrans_window: VecDeque<(f64, u64, u64)>,
    sensors: SensorTracker,
    cached_freq: Vec<u32>,
    cached_fs: Vec<FsEntry>,
    cached_blk: Vec<RawBlockInfo>,
    cached_raid: Vec<RaidArray>,
    cached_links: BTreeMap<String, RawLinkInfo>,
    cached_addrs: BTreeMap<String, Vec<NetAddr>>,
    cached_sysnet: BTreeMap<String, RawSysNet>,
    cached_docker_nets: BTreeMap<String, String>,
    cached_tcp_states: TcpStates,
    cached_vnstat: Option<VnstatMonthly>,
    cached_zfs: Option<ZfsMetrics>,
    cached_containers: Option<Vec<ContainerInfo>>,
    cached_services: Option<ServicesMetrics>,
    cached_sys_meta: SystemMetrics,
    cached_hwmon_meta: String,
    cached_nv_procs: Option<String>,
    zfs_raw: [Option<String>; 3],
    zfs_json: bool,
    last: Snapshot,
    prev_core_ts: Option<f64>,
    sec_ts: BTreeMap<String, f64>,
    rates_ready: bool,
}

impl ProbeEngine {
    pub fn new(caps: Capabilities) -> Self {
        Self {
            caps,
            prev_ts: None,
            prev_stat: None,
            prev_vmstat: None,
            prev_arc: None,
            prev_net_dev: None,
            prev_diskstats: None,
            prev_snmp: None,
            prev_netstat: None,
            prev_objsets: None,
            prev_cgroup_cpu: BTreeMap::new(),
            retrans_window: VecDeque::new(),
            sensors: SensorTracker::default(),
            cached_freq: Vec::new(),
            cached_fs: Vec::new(),
            cached_blk: Vec::new(),
            cached_raid: Vec::new(),
            cached_links: BTreeMap::new(),
            cached_addrs: BTreeMap::new(),
            cached_sysnet: BTreeMap::new(),
            cached_docker_nets: BTreeMap::new(),
            cached_tcp_states: TcpStates::default(),
            cached_vnstat: None,
            cached_zfs: None,
            cached_containers: None,
            cached_services: None,
            cached_sys_meta: SystemMetrics::default(),
            cached_hwmon_meta: String::new(),
            cached_nv_procs: None,
            zfs_raw: [None, None, None],
            zfs_json: false,
            last: Snapshot::default(),
            prev_core_ts: None,
            sec_ts: BTreeMap::new(),
            rates_ready: false,
        }
    }

    fn sec_dt(&mut self, key: &str, ts: f64) -> f64 {
        let dt = self.sec_ts.get(key).map(|p| ts - p).unwrap_or(0.0);
        self.sec_ts.insert(key.to_string(), ts);
        if dt >= MIN_RATE_DT { dt } else { 0.0 }
    }

    pub fn set_caps(&mut self, caps: Capabilities) {
        self.caps = caps;
    }

    pub fn ingest(&mut self, frame: &RawFrame) -> Snapshot {
        let last = std::mem::take(&mut self.last);
        let has_core = frame.sections.contains_key("cpu.stat");
        let core_dt = if has_core {
            let d = self.prev_core_ts.map(|p| frame.ts - p).unwrap_or(0.0);
            self.prev_core_ts = Some(frame.ts);
            d
        } else {
            0.0
        };
        let dt_s = if core_dt >= MIN_RATE_DT { core_dt } else { 0.0 };
        if dt_s > 0.0 {
            self.rates_ready = true;
        }
        let interval_ms = self
            .prev_ts
            .map(|p| ((frame.ts - p).max(0.0) * 1000.0).round() as u64)
            .unwrap_or(0);

        let mut avail = self.caps.availability.clone();
        for (sec, reason) in &frame.errors {
            let state = if let Some(grp) = reason.strip_prefix("needs_group:") {
                AvailabilityState::NeedsGroup(grp.to_string())
            } else if reason == "permission_denied" {
                AvailabilityState::NeedsRoot
            } else {
                AvailabilityState::Absent
            };
            avail.insert(
                sec.clone(),
                Availability {
                    state,
                    reason: reason.clone(),
                    fix: None,
                },
            );
        }

        let mut host = self.caps.host.clone();

        host.boot_time = host.boot_time.max(last.host.boot_time);
        let mut cpu = last.cpu.clone();
        if let Some(txt) = frame.sections.get("cpu.stat") {
            let cur = parse_proc_stat(txt);
            if cur.btime > 0 {
                host.boot_time = cur.btime;
            }
            match &self.prev_stat {
                Some(prev) if dt_s > 0.0 => {
                    cpu.total = cur.total.delta_usage(&prev.total);
                    cpu.cores.clear();
                    for (idx, times) in &cur.cores {
                        if let Some(pt) = prev.cores.get(idx) {
                            cpu.cores.push(times.delta_usage(pt));
                        } else {
                            cpu.cores.push(Default::default());
                        }
                    }
                    cpu.ctxt_rate = crate::parsers::grew(cur.ctxt, prev.ctxt) as f64 / dt_s;
                    cpu.intr_rate = crate::parsers::grew(cur.intr, prev.intr) as f64 / dt_s;
                }
                _ => {
                    if cpu.cores.len() != cur.cores.len() {
                        cpu.cores = vec![Default::default(); cur.cores.len()];
                    }
                }
            }
            self.prev_stat = Some(cur);
        }

        let mut procs = last.procs.clone();
        if let Some(txt) = frame.sections.get("load") {
            let (load, _run, total_tasks) = parse_loadavg(txt);
            cpu.load = load;
            procs.threads = total_tasks;
            procs.count = total_tasks;
        }
        if let Some(txt) = frame.sections.get("cpu.freq") {
            self.cached_freq = parse_cpu_freq(txt);
        }
        cpu.freq_mhz = self.cached_freq.clone();
        if let Some(txt) = frame.sections.get("psi.cpu") {
            cpu.psi = parse_psi(txt);
        }

        let has_mem = frame.sections.contains_key("mem.info");
        let mut mem = frame
            .sections
            .get("mem.info")
            .map(|t| parse_meminfo(t))
            .unwrap_or_else(|| last.mem.clone());
        if has_mem {
            mem.swap_in_rate = last.mem.swap_in_rate;
            mem.swap_out_rate = last.mem.swap_out_rate;
        }
        if let Some(txt) = frame.sections.get("vmstat") {
            let cur = parse_vmstat(txt);
            if let Some(prev) = &self.prev_vmstat {
                if dt_s > 0.0 {
                    mem.swap_in_rate = (crate::parsers::grew(cur.pswpin, prev.pswpin) as f64 * 4096.0) / dt_s;
                    mem.swap_out_rate = (crate::parsers::grew(cur.pswpout, prev.pswpout) as f64 * 4096.0) / dt_s;
                }
            }
            self.prev_vmstat = Some(cur);
        }
        if let Some(txt) = frame.sections.get("psi.mem") {
            mem.psi = parse_psi(txt);
        }
        if let Some(txt) = frame.sections.get("zfs.arc") {
            if let Some(cur_arc) = parse_arcstats(txt) {
                let stats = compute_arc(&cur_arc, self.prev_arc.as_ref());
                let reclaim = stats.size.saturating_sub(stats.min);
                mem.available_incl_arc = mem.available.saturating_add(reclaim);
                mem.arc = Some(stats);
                self.prev_arc = Some(cur_arc);
            }
        }
        if let Some(txt) = frame.sections.get("cgroup.v2") {
            let cg = parse_cgroup_v2(txt);
            cpu.cgroup_limit_cores = cg.cpu_quota_cores;
            mem.cgroup_used = cg.mem_current;
            mem.cgroup_max = cg.mem_max;
            if host.container.is_some() {
                if let (Some(cmax), Some(cused)) = (cg.mem_max, cg.mem_current) {
                    if cmax < mem.total {
                        mem.host_total = Some(mem.total);
                        mem.total = cmax;
                        mem.used = cused;
                        mem.available = cmax.saturating_sub(cused);
                        mem.available_incl_arc = mem.available;
                    }
                }
            }
        }

        let mut raw_temps = Vec::new();
        let mut raw_fans = Vec::new();
        if let Some(meta) = frame.sections.get("hwmon.meta") {
            self.cached_hwmon_meta = meta.clone();
        }
        if let Some(txt) = frame.sections.get("hwmon") {
            let merged = format!("{}\n{}", self.cached_hwmon_meta, txt);
            let (t, f) = parse_hwmon(&merged);
            raw_temps.extend(t);
            raw_fans.extend(f);
        }
        if let Some(txt) = frame.sections.get("thermal") {
            raw_temps.extend(parse_thermal_zones(txt));
        }

        let mut gpus = Vec::new();
        if let Some(nv) = frame.sections.get("gpu.nvidia") {
            if let Some(p) = frame.sections.get("gpu.nvidia.procs") {
                self.cached_nv_procs = Some(p.clone());
            }
            let nv_gpus = parse_nvidia(nv, self.cached_nv_procs.as_deref());
            for (i, g) in nv_gpus.iter().enumerate() {
                if let Some(tc) = g.temp {
                    raw_temps.push(crate::parsers::sensors::RawTempReading {
                        id: format!("nvidia:{}", i),
                        chip: "nvidia".to_string(),
                        device_model: Some(g.model.clone()),
                        raw_label: "temperature.gpu".to_string(),
                        c: tc,
                        max: Some(85.0),
                        crit: Some(95.0),
                        is_thermal_zone: false,
                    });
                }
            }
            gpus.extend(nv_gpus);
        }
        if let Some(drm) = frame.sections.get("gpu.drm") {
            let mut drm_gpus = parse_drm(drm);
            for g in &mut drm_gpus {
                if g.vendor == "AMD" {
                    if let Some(t) = raw_temps.iter().find(|r| r.chip == "amdgpu" && r.raw_label == "edge") {
                        g.temp = Some(t.c);
                    }
                }
            }
            gpus.extend(drm_gpus);
        }

        let has_sensors = ["hwmon", "thermal", "gpu.nvidia", "gpu.drm"]
            .iter()
            .any(|k| frame.sections.contains_key(*k));
        let sensors = if has_sensors {
            self.sensors
                .process(&raw_temps, &raw_fans, &host.arch, &THRESHOLDS)
        } else {
            gpus = last.gpus.clone();
            last.sensors.clone()
        };

        let mut nvme_temps = BTreeMap::new();
        for t in &sensors.temps {
            if t.chip == "nvme" && !t.expandable {
                if let Some(start) = t.label.rfind("(nvme") {
                    let dev = t.label[start + 1..].trim_end_matches(')');
                    nvme_temps.insert(dev.to_string(), t.c);
                    nvme_temps.insert(format!("{}n1", dev), t.c);
                }
            }
        }

        if let Some(df_k) = frame.sections.get("fs.df") {
            let mounts = frame
                .sections
                .get("fs.mounts")
                .map(|m| parse_mounts(m))
                .unwrap_or_default();
            self.cached_fs = parse_df(df_k, frame.sections.get("fs.dfi").map(String::as_str), &mounts);
        }
        if let Some(blk) = frame.sections.get("blk.info") {
            self.cached_blk = parse_blk_info(blk);
        }
        if let Some(md) = frame.sections.get("md.stat") {
            self.cached_raid = parse_mdstat(md);
        }

        let mut zfs_changed = false;
        for (i, key) in ["zfs.list", "zfs.status", "zfs.datasets"].iter().enumerate() {
            for (fmt, is_json) in [("json", true), ("text", false)] {
                if let Some(txt) = frame.sections.get(&format!("{}.{}", key, fmt)) {
                    self.zfs_raw[i] = Some(txt.clone());
                    self.zfs_json = is_json;
                    zfs_changed = true;
                }
            }
        }
        if zfs_changed {
            let parse = if self.zfs_json { parse_zfs_json } else { parse_zfs_text };
            let old = self.cached_zfs.take();
            self.cached_zfs = parse(
                self.zfs_raw[0].as_deref(),
                self.zfs_raw[1].as_deref(),
                self.zfs_raw[2].as_deref(),
                self.caps.zfs_version.clone(),
            );
            if let (Some(new), Some(old)) = (&mut self.cached_zfs, &old) {
                for p in &mut new.pools {
                    if let Some(o) = old.pools.iter().find(|o| o.name == p.name) {
                        p.read_iops = o.read_iops;
                        p.write_iops = o.write_iops;
                        p.read_bps = o.read_bps;
                        p.write_bps = o.write_bps;
                    }
                }
                for d in &mut new.datasets {
                    if let Some(o) = old.datasets.iter().find(|o| o.name == d.name) {
                        d.read_iops = o.read_iops;
                        d.write_iops = o.write_iops;
                    }
                }
            }
        }

        if let Some(obj_txt) = frame.sections.get("zfs.objset") {
            let cur_obj = parse_zfs_objsets(obj_txt);
            let dt_s = self.sec_dt("zfs.objset", frame.ts);
            if let (Some(zfs), Some(prev_obj)) = (&mut self.cached_zfs, &self.prev_objsets) {
                if dt_s > 0.0 {
                    let mut pool_io: BTreeMap<String, (f64, f64, f64, f64)> = BTreeMap::new();
                    for (ds_name, cur) in &cur_obj {
                        if let Some(prev) = prev_obj.get(ds_name) {
                            let ri = crate::parsers::grew(cur.reads, prev.reads) as f64 / dt_s;
                            let wi = crate::parsers::grew(cur.writes, prev.writes) as f64 / dt_s;
                            let rb = crate::parsers::grew(cur.nread, prev.nread) as f64 / dt_s;
                            let wb = crate::parsers::grew(cur.nwritten, prev.nwritten) as f64 / dt_s;
                            let entry = pool_io.entry(cur.pool.clone()).or_default();
                            entry.0 += ri;
                            entry.1 += wi;
                            entry.2 += rb;
                            entry.3 += wb;
                            if let Some(ds) = zfs.datasets.iter_mut().find(|d| d.name == *ds_name) {
                                ds.read_iops = ri;
                                ds.write_iops = wi;
                            }
                        }
                    }
                    for p in &mut zfs.pools {
                        if let Some((ri, wi, rb, wb)) = pool_io.get(&p.name) {
                            p.read_iops = *ri;
                            p.write_iops = *wi;
                            p.read_bps = *rb;
                            p.write_bps = *wb;
                        }
                    }
                }
            }
            self.prev_objsets = Some(cur_obj);
        }
        if let Some(zfs) = &mut self.cached_zfs {
            zfs.arc = mem.arc.clone();
        }

        let devices = if let Some(ds_txt) = frame.sections.get("disk.stats") {
            let cur_ds = parse_diskstats(ds_txt);
            let devs = if dt_s > 0.0 || last.storage.devices.is_empty() {
                compute_block_devs(
                    &self.cached_blk,
                    &cur_ds,
                    self.prev_diskstats.as_ref(),
                    dt_s,
                    &nvme_temps,
                )
            } else {
                last.storage.devices.clone()
            };
            self.prev_diskstats = Some(cur_ds);
            devs
        } else {
            last.storage.devices.clone()
        };

        let storage_summary =
            compute_storage_summary(&self.cached_fs, &devices, self.cached_zfs.as_ref());
        let storage = StorageMetrics {
            summary: storage_summary,
            fs: self.cached_fs.clone(),
            devices,
            raid: self.cached_raid.clone(),
            zfs: self.cached_zfs.clone(),
            lvm: None,
            btrfs: Vec::new(),
        };

        if let Some(txt) = frame.sections.get("net.inv") {
            let (links, sysnet) = parse_net_inv(txt);
            self.cached_links = links;
            self.cached_sysnet = sysnet;
        }
        if let Some(txt) = frame.sections.get("net.addrs") {
            self.cached_addrs = parse_net_addrs(txt);
        }
        if let Some(txt) = frame.sections.get("docker.networks") {
            self.cached_docker_nets = parse_docker_networks(txt);
        }
        if let Some(txt) = frame.sections.get("tcp.states") {
            self.cached_tcp_states = parse_tcp_states(txt);
        }
        if let Some(txt) = frame.sections.get("net.vnstat") {
            self.cached_vnstat = parse_vnstat_json(txt);
        }

        let inv_changed = ["net.inv", "net.addrs", "docker.networks"]
            .iter()
            .any(|k| frame.sections.contains_key(*k));
        let keep_rates = |mut list: Vec<crate::model::NetIface>| {
            for i in &mut list {
                if let Some(o) = last.net.ifaces.iter().find(|o| o.name == i.name) {
                    i.rx_bps = o.rx_bps;
                    i.tx_bps = o.tx_bps;
                }
            }
            list
        };
        let ifaces = if let Some(txt) = frame.sections.get("net.dev") {
            let cur_dev = parse_net_dev(txt);
            let list = build_ifaces(
                &cur_dev,
                self.prev_net_dev.as_ref(),
                dt_s,
                &self.cached_links,
                &self.cached_addrs,
                &self.cached_sysnet,
                &self.cached_docker_nets,
            );
            self.prev_net_dev = Some(cur_dev);
            if dt_s > 0.0 { list } else { keep_rates(list) }
        } else if inv_changed && self.prev_net_dev.is_some() {
            keep_rates(build_ifaces(
                self.prev_net_dev.as_ref().unwrap(),
                None,
                0.0,
                &self.cached_links,
                &self.cached_addrs,
                &self.cached_sysnet,
                &self.cached_docker_nets,
            ))
        } else {
            last.net.ifaces.clone()
        };

        let mut total_rx_bps = 0.0;
        let mut total_tx_bps = 0.0;
        let mut total_rx = 0u64;
        let mut total_tx = 0u64;
        let has_phys = ifaces
            .iter()
            .any(|i| matches!(i.class, IfaceClass::Physical | IfaceClass::Wireless));
        for i in &ifaces {
            if matches!(i.class, IfaceClass::Loopback) {
                continue;
            }
            if has_phys && !matches!(i.class, IfaceClass::Physical | IfaceClass::Wireless) {
                continue;
            }
            total_rx_bps += i.rx_bps;
            total_tx_bps += i.tx_bps;
            total_rx = total_rx.saturating_add(i.rx_total);
            total_tx = total_tx.saturating_add(i.tx_total);
        }

        let (tcp_health, udp_health) =
            self.compute_tcp_udp_health(frame, dt_s, &last.net.tcp_health, &last.net.udp_health);
        let conntrack = match frame.sections.get("conntrack") {
            Some(t) => parse_conntrack(t, THRESHOLDS.conntrack_warn_pct),
            None => last.net.conntrack.clone(),
        };

        let net = NetMetrics {
            rx_bps: total_rx_bps,
            tx_bps: total_tx_bps,
            rx_total: total_rx,
            tx_total: total_tx,
            ifaces,
            tcp: self.cached_tcp_states.clone(),
            tcp_health,
            udp_health,
            conntrack,
            vnstat: self.cached_vnstat.clone(),
        };

        if let Some(ps_txt) = frame.sections.get("procs.ps") {
            let top = parse_ps(ps_txt);
            procs.top = Some(top);
        } else if let Some(raw) = frame.sections.get("procs.proc") {
            procs.top = Some(parse_proc_fallback(
                raw,
                frame.sections.get("procs.passwd").map(String::as_str),
            ));
        }

        if let Some(dk) = frame.sections.get("containers.docker") {
            self.cached_containers = Some(parse_docker_ps(dk));
        } else if let Some(pm) = frame.sections.get("containers.podman") {
            self.cached_containers = Some(parse_podman_ps(pm));
        }

        if frame.sections.contains_key("services.failed") || frame.sections.contains_key("services.cgroup") {
            let dt_s = self.sec_dt("services.cgroup", frame.ts);
            self.cached_services = parse_services(
                frame.sections.get("services.failed").map(String::as_str),
                frame.sections.get("services.cgroup").map(String::as_str),
                &mut self.prev_cgroup_cpu,
                dt_s,
            );
        }

        if let Some(meta) = frame.sections.get("system.meta") {
            let mut sm = SystemMetrics::default();
            parse_system_meta(meta, &mut sm);
            self.cached_sys_meta = sm;
        }
        let mut system = self.cached_sys_meta.clone();
        system.uptime = last.system.uptime;
        system.files_used = last.system.files_used;
        system.files_max = last.system.files_max;
        if let Some(up) = frame.sections.get("uptime") {
            system.uptime = parse_uptime(up);
        }
        if let Some(fnr) = frame.sections.get("file.nr") {
            let (used, max) = parse_file_nr(fnr);
            system.files_used = used;
            system.files_max = max;
        }

        self.prev_ts = Some(frame.ts);

        let snap = Snapshot {
            ts: frame.ts,
            interval_ms,
            warming: !self.rates_ready,
            host,
            cpu,
            mem,
            sensors,
            gpus,
            storage,
            net,
            procs,
            containers: self.cached_containers.clone(),
            services: self.cached_services.clone(),
            system,
            availability: avail,
            rootread: None,
        };
        self.last = snap.clone();
        snap
    }

    fn compute_tcp_udp_health(
        &mut self,
        frame: &RawFrame,
        dt_s: f64,
        last_th: &TcpHealth,
        last_uh: &UdpHealth,
    ) -> (TcpHealth, UdpHealth) {
        let cur_snmp = frame.sections.get("net.snmp").map(|t| parse_snmp(t));
        let cur_ns = frame.sections.get("net.netstat").map(|t| parse_netstat(t));
        let mut th = last_th.clone();
        let mut uh = last_uh.clone();

        if let Some(s) = &cur_snmp {
            th.curr_estab = s.curr_estab;
            th.retrans_rate_boot = if s.out_segs > 0 {
                (s.retrans_segs as f64 / s.out_segs as f64) * 100.0
            } else {
                0.0
            };
            th.totals = TcpHealthTotals {
                active_opens: s.active_opens,
                passive_opens: s.passive_opens,
                attempt_fails: s.attempt_fails,
                estab_resets: s.estab_resets,
                out_rsts: s.out_rsts,
                out_segs: s.out_segs,
                retrans_segs: s.retrans_segs,
                in_errs: s.in_errs,
                in_csum_errors: s.in_csum_errors,
                ..Default::default()
            };
            uh.in_errs_total = s.udp_in_errs;
            uh.rcvbuf_errs_total = s.udp_rcvbuf_errs;
            uh.sndbuf_errs_total = s.udp_sndbuf_errs;

            if let Some(p) = &self.prev_snmp {
                if dt_s > 0.0 {
                    let dr = crate::parsers::grew(s.retrans_segs, p.retrans_segs);
                    let dout = crate::parsers::grew(s.out_segs, p.out_segs);
                    self.retrans_window.push_back((frame.ts, dr, dout));
                    while let Some(&(t0, _, _)) = self.retrans_window.front() {
                        if frame.ts - t0 > 300.0 {
                            self.retrans_window.pop_front();
                        } else {
                            break;
                        }
                    }
                    let (r1, o1) = self
                        .retrans_window
                        .iter()
                        .filter(|&&(t, _, _)| frame.ts - t <= 60.0)
                        .fold((0u64, 0u64), |acc, &(_, r, o)| (acc.0.saturating_add(r), acc.1.saturating_add(o)));
                    let (r5, o5) = self
                        .retrans_window
                        .iter()
                        .fold((0u64, 0u64), |acc, &(_, r, o)| (acc.0.saturating_add(r), acc.1.saturating_add(o)));
                    th.retrans_rate_1m = if o1 > 0 { (r1 as f64 / o1 as f64) * 100.0 } else { 0.0 };
                    th.retrans_rate_5m = if o5 > 0 { (r5 as f64 / o5 as f64) * 100.0 } else { 0.0 };
                    th.retrans_warn = th.retrans_rate_5m > THRESHOLDS.tcp_retrans_warn_pct;
                    th.active_opens_rate = crate::parsers::grew(s.active_opens, p.active_opens) as f64 / dt_s;
                    th.passive_opens_rate = crate::parsers::grew(s.passive_opens, p.passive_opens) as f64 / dt_s;
                    th.attempt_fails_rate = crate::parsers::grew(s.attempt_fails, p.attempt_fails) as f64 / dt_s;
                    th.resets_rate = (crate::parsers::grew(s.estab_resets, p.estab_resets) as f64
                        + crate::parsers::grew(s.out_rsts, p.out_rsts) as f64)
                        / dt_s;
                    th.in_errs_rate = (crate::parsers::grew(s.in_errs, p.in_errs) as f64
                        + crate::parsers::grew(s.in_csum_errors, p.in_csum_errors) as f64)
                        / dt_s;
                    uh.in_errs_rate = crate::parsers::grew(s.udp_in_errs, p.udp_in_errs) as f64 / dt_s;
                    uh.rcvbuf_errs_rate = crate::parsers::grew(s.udp_rcvbuf_errs, p.udp_rcvbuf_errs) as f64 / dt_s;
                    uh.sndbuf_errs_rate = crate::parsers::grew(s.udp_sndbuf_errs, p.udp_sndbuf_errs) as f64 / dt_s;
                }
            }
        }

        if let Some(ns) = &cur_ns {
            th.totals.listen_overflows = ns.listen_overflows;
            th.totals.listen_drops = ns.listen_drops;
            th.totals.tcp_timeouts = ns.tcp_timeouts;
            th.totals.tcp_syn_retrans = ns.tcp_syn_retrans;
            if let Some(p) = &self.prev_netstat {
                if dt_s > 0.0 {
                    th.listen_overflows_rate = crate::parsers::grew(ns.listen_overflows, p.listen_overflows) as f64 / dt_s;
                    th.listen_drops_rate = crate::parsers::grew(ns.listen_drops, p.listen_drops) as f64 / dt_s;
                    th.listen_drops_warn = th.listen_drops_rate > THRESHOLDS.tcp_listen_drops_warn_per_s;
                    th.timeouts_rate = crate::parsers::grew(ns.tcp_timeouts, p.tcp_timeouts) as f64 / dt_s;
                    th.syn_retrans_rate = crate::parsers::grew(ns.tcp_syn_retrans, p.tcp_syn_retrans) as f64 / dt_s;
                }
            }
        }

        if cur_snmp.is_some() {
            self.prev_snmp = cur_snmp;
        }
        if cur_ns.is_some() {
            self.prev_netstat = cur_ns;
        }
        (th, uh)
    }
}
