use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Thresholds {
    pub tcp_retrans_warn_pct: f64,
    pub tcp_listen_drops_warn_per_s: f64,
    pub conntrack_warn_pct: f64,
    pub sensor_warn_margin_c: f64,
    pub sensor_default_cpu_c: f64,
    pub sensor_default_gpu_c: f64,
    pub sensor_default_nvme_c: f64,
    pub sensor_default_hdd_c: f64,
    pub sensor_default_mem_c: f64,
    pub sensor_default_board_c: f64,
}

pub const THRESHOLDS: Thresholds = Thresholds {
    tcp_retrans_warn_pct: 2.0,
    tcp_listen_drops_warn_per_s: 0.0,
    conntrack_warn_pct: 80.0,
    sensor_warn_margin_c: 15.0,
    sensor_default_cpu_c: 95.0,
    sensor_default_gpu_c: 95.0,
    sensor_default_nvme_c: 80.0,
    sensor_default_hdd_c: 55.0,
    sensor_default_mem_c: 85.0,
    sensor_default_board_c: 75.0,
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AvailabilityState {
    Available,
    NeedsGroup(String),
    NeedsRoot,
    NeedsSudo,
    Absent,
    Unsupported,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Availability {
    pub state: AvailabilityState,
    pub reason: String,
    pub fix: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct LogSource {
    pub path: String,
    pub readable: bool,
    pub group: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct OsInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub codename: Option<String>,
    #[serde(default)]
    pub id_like: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct HostInfo {
    pub hostname: String,
    pub os: OsInfo,
    pub kernel: String,
    pub arch: String,
    pub virt: String,
    pub container: Option<String>,
    pub boot_time: u64,
    pub cpu_model: String,
    pub cores: u32,
    pub threads: u32,
    pub sys_vendor: Option<String>,
    pub product_name: Option<String>,
    pub board_vendor: Option<String>,
    pub board_name: Option<String>,
    #[serde(default)]
    pub timezone: Option<String>,
    #[serde(default)]
    pub kube: Option<String>,
    pub pve_version: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Capabilities {
    pub host: HostInfo,
    pub user: String,
    pub groups: Vec<String>,
    pub commands: BTreeMap<String, String>,
    pub access: BTreeMap<String, String>,
    pub cgroup_version: u8,
    pub zfs_version: Option<String>,
    pub zfs_supports_json: bool,
    pub availability: BTreeMap<String, Availability>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logs: Option<Vec<LogSource>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct CpuUsage {
    pub pct: f64,
    pub user: f64,
    pub nice: f64,
    pub system: f64,
    pub idle: f64,
    pub iowait: f64,
    pub irq: f64,
    pub softirq: f64,
    pub steal: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Psi {
    pub some_avg10: f64,
    pub some_avg60: f64,
    pub some_avg300: f64,
    pub full_avg10: Option<f64>,
    pub full_avg60: Option<f64>,
    pub full_avg300: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct CpuMetrics {
    pub total: CpuUsage,
    pub cores: Vec<CpuUsage>,
    pub freq_mhz: Vec<u32>,
    pub load: [f32; 3],
    pub psi: Option<Psi>,
    pub ctxt_rate: f64,
    pub intr_rate: f64,
    pub cgroup_limit_cores: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ArcStats {
    pub size: u64,
    pub target: u64,
    pub min: u64,
    pub max: u64,
    pub hit_ratio: f64,
    pub mru_size: u64,
    pub mfu_size: u64,
    pub l2_size: u64,
    pub l2_hit_ratio: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct MemMetrics {
    pub total: u64,
    pub available: u64,
    pub available_incl_arc: u64,
    pub used: u64,
    pub cache: u64,
    pub buffers: u64,
    pub shared: u64,
    pub slab: u64,
    pub dirty: u64,
    pub swap_total: u64,
    pub swap_used: u64,
    pub swap_in_rate: f64,
    pub swap_out_rate: f64,
    pub arc: Option<ArcStats>,
    pub psi: Option<Psi>,
    pub cgroup_used: Option<u64>,
    pub cgroup_max: Option<u64>,
    pub host_total: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SensorStatus {
    Ok,
    Warn,
    Down,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TempSensor {
    pub id: String,
    pub kind: String,
    pub group: String,
    pub chip: String,
    pub raw_label: String,
    pub label: String,
    pub c: f64,
    pub max: Option<f64>,
    pub crit: Option<f64>,
    pub limit: f64,
    pub status: SensorStatus,
    pub expandable: bool,
    pub parent: Option<String>,
    pub hidden_reason: Option<String>,
    pub session_min: f64,
    pub session_max: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FanSensor {
    pub id: String,
    pub chip: String,
    pub label: String,
    pub rpm: u32,
    pub status: SensorStatus,
    pub hidden: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PowerSensor {
    pub label: String,
    pub watts: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct SensorsMetrics {
    pub temps: Vec<TempSensor>,
    pub all_temps: Vec<TempSensor>,
    pub fans: Vec<FanSensor>,
    pub power: Vec<PowerSensor>,
    pub hero_label: Option<String>,
    pub hero_c: Option<f64>,
    pub hero_margin_c: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GpuProc {
    pub pid: u32,
    pub name: String,
    pub vram: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct GpuMetrics {
    pub vendor: String,
    pub model: String,
    pub util: Option<f64>,
    pub vram_used: Option<u64>,
    pub vram_total: Option<u64>,
    pub temp: Option<f64>,
    pub power_w: Option<f64>,
    pub clock_mhz: Option<u32>,
    pub fan_pct: Option<u32>,
    pub procs: Vec<GpuProc>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct FsEntry {
    pub mount: String,
    pub source: String,
    pub fs_type: String,
    pub size: u64,
    pub used: u64,
    pub free: u64,
    pub inodes_total: u64,
    pub inodes_used: u64,
    pub network: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct BlockDev {
    pub name: String,
    pub model: Option<String>,
    pub size: u64,
    pub rotational: bool,
    pub read_bps: f64,
    pub write_bps: f64,
    pub read_iops: f64,
    pub write_iops: f64,
    pub busy: f64,
    pub temp: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smart: Option<SmartInfo>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct SmartInfo {
    pub passed: Option<bool>,
    pub temp: Option<f64>,
    pub wear: Option<f64>,
    pub hours: Option<u64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub asleep: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_at: Option<f64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unchecked: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct LvmVg {
    pub name: String,
    pub size: u64,
    pub free: u64,
    pub pvs: u32,
    pub lvs: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct LvmLv {
    pub name: String,
    pub vg: String,
    pub size: u64,
    pub attr: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct LvmPv {
    pub name: String,
    pub vg: String,
    pub size: u64,
    pub free: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct LvmInfo {
    pub vgs: Vec<LvmVg>,
    pub lvs: Vec<LvmLv>,
    pub pvs: Vec<LvmPv>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct BtrfsFs {
    pub mount: String,
    pub size: u64,
    pub used: u64,
    pub free: u64,
    pub errors: u64,
    pub devices: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct RaidArray {
    pub name: String,
    pub level: String,
    pub state: String,
    pub members: Vec<String>,
    pub active_devices: u32,
    pub total_devices: u32,
    pub resync_pct: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ZfsScan {
    pub function: String,
    pub state: String,
    pub progress_pct: Option<f64>,
    pub rate_bps: Option<u64>,
    pub eta_s: Option<u64>,
    pub finished_ts: Option<u64>,
    pub repaired_bytes: u64,
    pub errors: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ZfsVdev {
    pub name: String,
    pub kind: String,
    pub state: String,
    pub read_errors: u64,
    pub write_errors: u64,
    pub cksum_errors: u64,
    pub model: Option<String>,
    pub size: Option<u64>,
    pub temp: Option<f64>,
    pub children: Vec<ZfsVdev>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ZPool {
    pub name: String,
    pub health: String,
    pub usable_used: u64,
    pub usable_avail: u64,
    pub raw_size: u64,
    pub frag: Option<u32>,
    pub cap: u32,
    pub dedup: f64,
    pub compressratio: f64,
    pub ashift: Option<u32>,
    pub autotrim: Option<String>,
    pub status: Option<String>,
    pub action: Option<String>,
    pub features_pending: bool,
    pub scan: Option<ZfsScan>,
    pub vdevs: Vec<ZfsVdev>,
    pub read_iops: f64,
    pub write_iops: f64,
    pub read_bps: f64,
    pub write_bps: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ZfsDataset {
    pub name: String,
    pub kind: String,
    pub used: u64,
    pub avail: u64,
    pub refer: u64,
    pub used_by_snapshots: u64,
    pub compression: String,
    pub compressratio: f64,
    pub quota: Option<u64>,
    pub recordsize: Option<u64>,
    pub mountpoint: String,
    pub encryption: String,
    pub key_status: Option<String>,
    pub read_iops: f64,
    pub write_iops: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ZfsMetrics {
    pub version: Option<String>,
    pub pools: Vec<ZPool>,
    pub datasets: Vec<ZfsDataset>,
    pub arc: Option<ArcStats>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct StorageSummary {
    pub used: u64,
    pub free: u64,
    pub total: u64,
    pub disks: u32,
    pub pools: u32,
    pub network_mounts: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct StorageMetrics {
    pub summary: StorageSummary,
    pub fs: Vec<FsEntry>,
    pub devices: Vec<BlockDev>,
    pub raid: Vec<RaidArray>,
    pub zfs: Option<ZfsMetrics>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lvm: Option<LvmInfo>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub btrfs: Vec<BtrfsFs>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum IfaceClass {
    Loopback,
    Physical,
    Wireless,
    Bond,
    Bridge,
    Vlan,
    Vpn,
    Vm,
    Container,
    Other,
}

impl Default for IfaceClass {
    fn default() -> Self {
        Self::Other
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct NetAddr {
    pub family: String,
    pub addr: String,
    pub prefix: u8,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct NetIface {
    pub name: String,
    pub class: IfaceClass,
    pub kind: String,
    pub state: String,
    pub speed: Option<u64>,
    pub duplex: Option<String>,
    pub mtu: Option<u32>,
    pub mac: Option<String>,
    pub driver: Option<String>,
    pub nic_model: Option<String>,
    pub master: Option<String>,
    pub members: Vec<String>,
    pub vm_id: Option<String>,
    pub docker_network: Option<String>,
    pub rx_bps: f64,
    pub tx_bps: f64,
    pub rx_total: u64,
    pub tx_total: u64,
    pub errs: u64,
    pub drops: u64,
    pub addrs: Vec<NetAddr>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct TcpStates {
    pub established: u32,
    pub syn_sent: u32,
    pub syn_recv: u32,
    pub fin_wait1: u32,
    pub fin_wait2: u32,
    pub time_wait: u32,
    pub close: u32,
    pub close_wait: u32,
    pub last_ack: u32,
    pub listen: u32,
    pub closing: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct TcpHealthTotals {
    pub active_opens: u64,
    pub passive_opens: u64,
    pub attempt_fails: u64,
    pub estab_resets: u64,
    pub out_rsts: u64,
    pub out_segs: u64,
    pub retrans_segs: u64,
    pub in_errs: u64,
    pub in_csum_errors: u64,
    pub listen_overflows: u64,
    pub listen_drops: u64,
    pub tcp_timeouts: u64,
    pub tcp_syn_retrans: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct TcpHealth {
    pub retrans_rate_1m: f64,
    pub retrans_rate_5m: f64,
    pub retrans_rate_boot: f64,
    pub retrans_warn: bool,
    pub active_opens_rate: f64,
    pub passive_opens_rate: f64,
    pub attempt_fails_rate: f64,
    pub resets_rate: f64,
    pub curr_estab: u64,
    pub in_errs_rate: f64,
    pub listen_overflows_rate: f64,
    pub listen_drops_rate: f64,
    pub listen_drops_warn: bool,
    pub timeouts_rate: f64,
    pub syn_retrans_rate: f64,
    pub totals: TcpHealthTotals,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct UdpHealth {
    pub in_errs_rate: f64,
    pub rcvbuf_errs_rate: f64,
    pub sndbuf_errs_rate: f64,
    pub in_errs_total: u64,
    pub rcvbuf_errs_total: u64,
    pub sndbuf_errs_total: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Conntrack {
    pub count: u64,
    pub max: u64,
    pub warn: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct VnstatMonthly {
    pub this_month_rx: u64,
    pub this_month_tx: u64,
    pub last_month_rx: u64,
    pub last_month_tx: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct NetMetrics {
    pub rx_bps: f64,
    pub tx_bps: f64,
    pub rx_total: u64,
    pub tx_total: u64,
    pub ifaces: Vec<NetIface>,
    pub tcp: TcpStates,
    pub tcp_health: TcpHealth,
    pub udp_health: UdpHealth,
    pub conntrack: Option<Conntrack>,
    pub vnstat: Option<VnstatMonthly>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ProcEntry {
    pub pid: u32,
    pub user: String,
    pub cpu_pct: f64,
    pub mem_pct: f64,
    pub rss: u64,
    pub elapsed_s: u64,
    pub comm: String,
    pub args: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ni: Option<i32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ProcsMetrics {
    pub count: u32,
    pub threads: u32,
    pub zombies: u32,
    pub top: Option<Vec<ProcEntry>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ContainerInfo {
    pub id: String,
    pub name: String,
    pub image: String,
    pub state: String,
    pub status: String,
    pub cpu_pct: Option<f64>,
    pub mem_used: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct FailedUnit {
    pub unit: String,
    pub load: String,
    pub active: String,
    pub sub: String,
    pub desc: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct UnitUsage {
    pub unit: String,
    pub mem_bytes: u64,
    pub cpu_pct: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ServicesMetrics {
    pub failed: Vec<FailedUnit>,
    pub top: Vec<UnitUsage>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct LoggedUser {
    pub user: String,
    pub tty: String,
    pub since: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct SystemMetrics {
    pub uptime: f64,
    pub time_synced: Option<bool>,
    pub reboot_required: bool,
    pub users: Vec<LoggedUser>,
    pub files_used: u64,
    pub files_max: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Snapshot {
    pub ts: f64,
    pub interval_ms: u64,
    #[serde(default)]
    pub warming: bool,
    pub host: HostInfo,
    pub cpu: CpuMetrics,
    pub mem: MemMetrics,
    pub sensors: SensorsMetrics,
    pub gpus: Vec<GpuMetrics>,
    pub storage: StorageMetrics,
    pub net: NetMetrics,
    pub procs: ProcsMetrics,
    pub containers: Option<Vec<ContainerInfo>>,
    pub services: Option<ServicesMetrics>,
    pub system: SystemMetrics,
    pub availability: BTreeMap<String, Availability>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rootread: Option<RootReadInfo>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct RootReadItem {
    pub code: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub msg: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct RootReadInfo {
    pub every_s: u64,
    pub via: String,
    pub items: BTreeMap<String, RootReadItem>,
}
