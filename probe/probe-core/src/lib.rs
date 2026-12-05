pub mod actions;
pub mod agentchat;
pub mod agentlog;
pub mod claude;
pub mod codex;
pub mod agy;
pub mod duplex;
pub mod alerts;
pub mod cast;
pub mod grants;
pub mod catalogue;
pub mod delta;
pub mod edit;
pub mod cfglift;
pub mod cfgform;
pub mod files;
pub mod hostact;
pub mod detect;
pub mod frame;
pub mod model;
pub mod parsers;
pub mod safety;
pub mod topology;
pub mod rootread;
pub mod viewact;
pub mod pkgrun;
pub mod calendar;

pub use delta::ProbeEngine;

pub fn parse_detect(frame: &RawFrame) -> Capabilities {
    let mut caps = detect::parse_detect(frame);
    parsers::bsd::adjust_caps(frame, &mut caps);
    caps
}
pub use frame::{parse_frames, parse_frames_limit, FrameStream, RawFrame};
pub use model::{Capabilities, Snapshot, Thresholds};

macro_rules! dispatch {
    ($bsd:literal, $linux:literal) => {
        concat!("case \"$(uname -s 2>/dev/null)\" in\n  Linux|'') ;;\n  *)\n", include_str!($bsd), "exit\n  ;;\nesac\n", include_str!($linux))
    };
}

pub const DETECT_SCRIPT: &str = dispatch!("../../scripts/bsd/detect.sh", "../../scripts/detect.sh");
pub const SAMPLE_SCRIPT: &str = dispatch!("../../scripts/bsd/sample.sh", "../../scripts/sample.sh");
pub const ONDEMAND_PROCS_SCRIPT: &str = dispatch!("../../scripts/bsd/ondemand/procs.sh", "../../scripts/ondemand/procs.sh");
pub const ONDEMAND_CONTAINERS_SCRIPT: &str = dispatch!("../../scripts/bsd/ondemand/containers.sh", "../../scripts/ondemand/containers.sh");
pub const ONDEMAND_ZFS_SNAPSHOTS_SCRIPT: &str = include_str!("../../scripts/ondemand/zfs_snapshots.sh");
pub const ONDEMAND_SOCKETS_SCRIPT: &str = dispatch!("../../scripts/bsd/ondemand/sockets.sh", "../../scripts/ondemand/sockets.sh");
pub const ONDEMAND_AGENTS_SCRIPT: &str = include_str!("../../scripts/ondemand/agents.sh");
pub const ONDEMAND_WHERE_SCRIPT: &str = include_str!("../../scripts/ondemand/where.sh");
pub const ONDEMAND_K8S_SCRIPT: &str = include_str!("../../scripts/ondemand/k8s.sh");
pub const ONDEMAND_LOGS_SCRIPT: &str = dispatch!("../../scripts/bsd/ondemand/logs.sh", "../../scripts/ondemand/logs.sh");
pub const ONDEMAND_LOGS_FOLLOW_SCRIPT: &str = include_str!("../../scripts/ondemand/logs_follow.sh");
pub const ONDEMAND_LOGS_SPACE_SCRIPT: &str = include_str!("../../scripts/ondemand/logs_space.sh");
pub const ONDEMAND_SECURITY_SCRIPT: &str = dispatch!("../../scripts/bsd/ondemand/security.sh", "../../scripts/ondemand/security.sh");
pub const ONDEMAND_CRON_SCRIPT: &str = dispatch!("../../scripts/bsd/ondemand/cron.sh", "../../scripts/ondemand/cron.sh");
pub const ONDEMAND_PUT_SCRIPT: &str = dispatch!("../../scripts/bsd/ondemand/put.sh", "../../scripts/ondemand/put.sh");
pub const ONDEMAND_FILES_SCRIPT: &str = dispatch!("../../scripts/bsd/ondemand/files.sh", "../../scripts/ondemand/files.sh");
pub const ONDEMAND_SITES_SCRIPT: &str = include_str!("../../scripts/ondemand/sites.sh");
pub const ONDEMAND_FIREWALL_SCRIPT: &str = include_str!("../../scripts/ondemand/firewall.sh");
pub const ONDEMAND_TOPOLOGY_SCRIPT: &str = include_str!("../../scripts/ondemand/topology.sh");
pub const ONDEMAND_ACTHOST_SCRIPT: &str = include_str!("../../scripts/ondemand/acthost.sh");
pub const ONDEMAND_CONFIGS_SCRIPT: &str = include_str!("../../scripts/ondemand/configs.sh");
pub const ONDEMAND_HISTORY_SCRIPT: &str = include_str!("../../scripts/ondemand/history.sh");
pub use parsers::agents::{parse_agents, AgentInfo, AgentsReport};
pub use parsers::containers::{parse_containers, ContainerDetail, ContainersReport};
pub use parsers::kube::{parse_kube, KubeReport};
