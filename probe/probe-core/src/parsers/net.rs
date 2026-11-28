use crate::model::{Conntrack, IfaceClass, NetAddr, NetIface, TcpStates, VnstatMonthly};
use crate::parsers::pci_ids::lookup_nic;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default)]
pub struct RawNetDev {
    pub rx_bytes: u64,
    pub rx_errs: u64,
    pub rx_drop: u64,
    pub tx_bytes: u64,
    pub tx_errs: u64,
    pub tx_drop: u64,
}

#[derive(Debug, Clone, Default)]
pub struct RawLinkInfo {
    pub name: String,
    pub link_type: String,
    pub info_kind: String,
    pub operstate: String,
    pub mtu: Option<u32>,
    pub mac: Option<String>,
    pub master: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct RawSysNet {
    pub operstate: String,
    pub speed: Option<u64>,
    pub duplex: Option<String>,
    pub mtu: Option<u32>,
    pub mac: Option<String>,
    pub driver: Option<String>,
    pub subsystem: Option<String>,
    pub device_path: Option<String>,
    pub vendor: Option<String>,
    pub device: Option<String>,
    pub wireless: bool,
}

#[derive(Debug, Clone, Default)]
pub struct RawSnmp {
    pub active_opens: u64,
    pub passive_opens: u64,
    pub attempt_fails: u64,
    pub estab_resets: u64,
    pub curr_estab: u64,
    pub out_segs: u64,
    pub retrans_segs: u64,
    pub in_errs: u64,
    pub in_csum_errors: u64,
    pub out_rsts: u64,
    pub udp_in_errs: u64,
    pub udp_rcvbuf_errs: u64,
    pub udp_sndbuf_errs: u64,
}

#[derive(Debug, Clone, Default)]
pub struct RawNetstat {
    pub listen_overflows: u64,
    pub listen_drops: u64,
    pub tcp_timeouts: u64,
    pub tcp_syn_retrans: u64,
}

pub fn parse_net_dev(text: &str) -> BTreeMap<String, RawNetDev> {
    let mut map = BTreeMap::new();
    for line in text.lines() {
        let Some((name, rest)) = line.split_once(':') else { continue };
        let cols: Vec<u64> = rest
            .split_whitespace()
            .filter_map(|v| v.parse::<u64>().ok())
            .collect();
        if cols.len() < 12 {
            continue;
        }
        map.insert(
            name.trim().to_string(),
            RawNetDev {
                rx_bytes: cols[0],
                rx_errs: cols[2],
                rx_drop: cols[3],
                tx_bytes: cols[8],
                tx_errs: cols[10],
                tx_drop: cols[11],
            },
        );
    }
    map
}

pub fn parse_net_inv(text: &str) -> (BTreeMap<String, RawLinkInfo>, BTreeMap<String, RawSysNet>) {
    let mut targets: BTreeMap<String, String> = BTreeMap::new();
    let mut masters: BTreeMap<String, String> = BTreeMap::new();
    let mut kinds: BTreeMap<String, String> = BTreeMap::new();
    let mut links = BTreeMap::new();
    let mut sysmap = BTreeMap::new();
    let non_empty = |s: &str| {
        let t = s.trim();
        if t.is_empty() { None } else { Some(t.to_string()) }
    };
    for line in text.lines() {
        let p: Vec<&str> = line.split('|').collect();
        match (p.first().copied(), p.len()) {
            (Some("L"), 3) => {
                targets.insert(p[1].to_string(), p[2].to_string());
            }
            (Some("M"), 3) => {
                masters.insert(p[1].to_string(), p[2].to_string());
            }
            (Some("K"), 3) => {
                kinds.insert(p[1].to_string(), p[2].to_string());
            }
            _ => {}
        }
    }
    for line in text.lines() {
        let p: Vec<&str> = line.split('|').collect();
        if p.first().copied() != Some("I") || p.len() < 13 {
            continue;
        }
        let name = p[1].trim().to_string();
        if name.is_empty() {
            continue;
        }
        let operstate = p[3].trim().to_ascii_lowercase();
        let mtu = p[4].trim().parse::<u32>().ok();
        let mac = non_empty(p[5]);
        let link_type = match p[8].trim() {
            "772" => "loopback",
            "1" => "ether",
            _ => "none",
        };
        let info_kind = non_empty(p[9])
            .or_else(|| kinds.get(&name).cloned())
            .unwrap_or_default();
        let target = targets.get(&name).cloned();
        let subsystem = target.as_deref().and_then(|t| {
            if t == "virtual" {
                None
            } else if t.contains("/usb") {
                Some("usb".to_string())
            } else if t.contains("/virtio") {
                Some("virtio".to_string())
            } else if t.contains("/pci") {
                Some("pci".to_string())
            } else {
                Some("platform".to_string())
            }
        });
        let (vendor, device) = match p[11].trim().split_once(':') {
            Some((v, d)) if !v.is_empty() && !d.is_empty() => (Some(v.to_string()), Some(d.to_string())),
            _ => (None, None),
        };
        links.insert(
            name.clone(),
            RawLinkInfo {
                name: name.clone(),
                link_type: link_type.to_string(),
                info_kind,
                operstate: operstate.clone(),
                mtu,
                mac: mac.clone(),
                master: masters.get(&name).cloned(),
            },
        );
        sysmap.insert(
            name,
            RawSysNet {
                operstate,
                speed: p[6].trim().parse::<i64>().ok().filter(|&v| v > 0).map(|v| v as u64),
                duplex: non_empty(p[7]).filter(|d| d != "unknown"),
                mtu,
                mac,
                driver: non_empty(p[10]),
                subsystem,
                device_path: target,
                vendor,
                device,
                wireless: p[12].trim() == "1",
            },
        );
    }
    (links, sysmap)
}

pub fn parse_net_addrs(text: &str) -> BTreeMap<String, Vec<NetAddr>> {
    let mut map: BTreeMap<String, Vec<NetAddr>> = BTreeMap::new();
    for line in text.lines() {
        let p: Vec<&str> = line.split('|').collect();
        if p.len() != 3 || !(p[1] == "inet" || p[1] == "inet6") {
            continue;
        }
        let Some((addr, prefix)) = p[2].split_once('/') else { continue };
        let Ok(prefix) = prefix.parse::<u8>() else { continue };
        map.entry(p[0].to_string()).or_default().push(NetAddr {
            family: p[1].to_string(),
            addr: addr.to_string(),
            prefix,
        });
    }
    map
}

pub fn parse_docker_networks(text: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        let id = v.get("ID").and_then(|x| x.as_str()).unwrap_or("");
        let name = v.get("Name").and_then(|x| x.as_str()).unwrap_or("");
        if let Some(short) = id.get(..12).filter(|_| !name.is_empty()) {
            map.insert(format!("br-{}", short), name.to_string());
        }
        if name == "bridge" {
            map.insert("docker0".to_string(), "bridge".to_string());
        }
    }
    map
}

pub fn parse_proxmox_vm_id(name: &str) -> Option<String> {
    for prefix in ["tap", "fwbr", "fwpr", "fwln"] {
        if let Some(rest) = name.strip_prefix(prefix) {
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if !digits.is_empty() && rest[digits.len()..].starts_with('i') {
                return Some(digits);
            }
        }
    }
    None
}

pub fn parse_proxmox_ct_id(name: &str) -> Option<String> {
    if let Some(rest) = name.strip_prefix("veth") {
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() && rest[digits.len()..].starts_with('i') {
            return Some(digits);
        }
    }
    None
}

pub fn classify_iface(name: &str, link: Option<&RawLinkInfo>, sys: Option<&RawSysNet>) -> IfaceClass {
    let ltype = link.map(|l| l.link_type.as_str()).unwrap_or("");
    let kind = link.map(|l| l.info_kind.as_str()).unwrap_or("");
    if ltype == "loopback" || name == "lo" {
        return IfaceClass::Loopback;
    }
    if let Some(s) = sys {
        let is_virt = s.device_path.as_deref().map(|p| p == "virtual").unwrap_or(true);
        if !is_virt {
            return if s.wireless { IfaceClass::Wireless } else { IfaceClass::Physical };
        }
    }
    if kind == "bond" {
        return IfaceClass::Bond;
    }
    if parse_proxmox_vm_id(name).is_some() {
        return IfaceClass::Vm;
    }
    if kind == "bridge" {
        return IfaceClass::Bridge;
    }
    if kind == "vlan" {
        return IfaceClass::Vlan;
    }
    if matches!(
        kind,
        "wireguard" | "tun" | "gre" | "gretap" | "ipip" | "sit" | "vxlan" | "geneve"
    ) {
        return IfaceClass::Vpn;
    }
    if kind == "veth" || parse_proxmox_ct_id(name).is_some() || name.starts_with("veth") {
        return IfaceClass::Container;
    }
    IfaceClass::Other
}

pub fn build_ifaces(
    cur_dev: &BTreeMap<String, RawNetDev>,
    prev_dev: Option<&BTreeMap<String, RawNetDev>>,
    dt_s: f64,
    links: &BTreeMap<String, RawLinkInfo>,
    addrs: &BTreeMap<String, Vec<NetAddr>>,
    sysmap: &BTreeMap<String, RawSysNet>,
    docker_nets: &BTreeMap<String, String>,
) -> Vec<NetIface> {
    let mut members_by_master: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (name, link) in links {
        if let Some(m) = &link.master {
            members_by_master.entry(m.clone()).or_default().push(name.clone());
        }
    }

    let mut out = Vec::new();
    for (name, dev) in cur_dev {
        let link = links.get(name);
        let sys = sysmap.get(name);
        let class = classify_iface(name, link, sys);
        let (rx_bps, tx_bps) = match prev_dev.and_then(|m| m.get(name)) {
            Some(p) if dt_s > 0.0 => (
                crate::parsers::grew(dev.rx_bytes, p.rx_bytes) as f64 / dt_s,
                crate::parsers::grew(dev.tx_bytes, p.tx_bytes) as f64 / dt_s,
            ),
            _ => (0.0, 0.0),
        };
        let is_phys = matches!(class, IfaceClass::Physical | IfaceClass::Wireless);
        let nic_model = if is_phys {
            sys.and_then(|s| match (&s.vendor, &s.device) {
                (Some(v), Some(d)) => lookup_nic(v, d).map(String::from),
                _ => None,
            })
        } else {
            None
        };
        let state = link
            .map(|l| l.operstate.clone())
            .or_else(|| sys.map(|s| s.operstate.clone()))
            .unwrap_or_else(|| "unknown".to_string());
        let kind = link
            .map(|l| l.info_kind.clone())
            .filter(|k| !k.is_empty())
            .unwrap_or_else(|| format!("{:?}", class).to_ascii_lowercase());
        let vm_id = parse_proxmox_vm_id(name).or_else(|| parse_proxmox_ct_id(name));
        let docker_network = docker_nets.get(name).cloned();

        out.push(NetIface {
            name: name.clone(),
            class,
            kind,
            state,
            speed: if is_phys { sys.and_then(|s| s.speed) } else { None },
            duplex: if is_phys { sys.and_then(|s| s.duplex.clone()) } else { None },
            mtu: link.and_then(|l| l.mtu).or_else(|| sys.and_then(|s| s.mtu)),
            mac: link.and_then(|l| l.mac.clone()).or_else(|| sys.and_then(|s| s.mac.clone())),
            driver: sys.and_then(|s| s.driver.clone()),
            nic_model,
            master: link.and_then(|l| l.master.clone()),
            members: members_by_master.get(name).cloned().unwrap_or_default(),
            vm_id,
            docker_network,
            rx_bps,
            tx_bps,
            rx_total: dev.rx_bytes,
            tx_total: dev.tx_bytes,
            errs: dev.rx_errs.saturating_add(dev.tx_errs),
            drops: dev.rx_drop.saturating_add(dev.tx_drop),
            addrs: addrs.get(name).cloned().unwrap_or_default(),
        });
    }
    out
}

pub fn parse_snmp(text: &str) -> RawSnmp {
    let mut out = RawSnmp::default();
    let pairs = parse_header_value_pairs(text);
    if let Some(tcp) = pairs.get("Tcp") {
        out.active_opens = *tcp.get("ActiveOpens").unwrap_or(&0);
        out.passive_opens = *tcp.get("PassiveOpens").unwrap_or(&0);
        out.attempt_fails = *tcp.get("AttemptFails").unwrap_or(&0);
        out.estab_resets = *tcp.get("EstabResets").unwrap_or(&0);
        out.curr_estab = *tcp.get("CurrEstab").unwrap_or(&0);
        out.out_segs = *tcp.get("OutSegs").unwrap_or(&0);
        out.retrans_segs = *tcp.get("RetransSegs").unwrap_or(&0);
        out.in_errs = *tcp.get("InErrs").unwrap_or(&0);
        out.in_csum_errors = *tcp.get("InCsumErrors").unwrap_or(&0);
        out.out_rsts = *tcp.get("OutRsts").unwrap_or(&0);
    }
    if let Some(udp) = pairs.get("Udp") {
        out.udp_in_errs = *udp.get("InErrors").unwrap_or(&0);
        out.udp_rcvbuf_errs = *udp.get("RcvbufErrors").unwrap_or(&0);
        out.udp_sndbuf_errs = *udp.get("SndbufErrors").unwrap_or(&0);
    }
    out
}

pub fn parse_netstat(text: &str) -> RawNetstat {
    let mut out = RawNetstat::default();
    let pairs = parse_header_value_pairs(text);
    if let Some(ext) = pairs.get("TcpExt") {
        out.listen_overflows = *ext.get("ListenOverflows").unwrap_or(&0);
        out.listen_drops = *ext.get("ListenDrops").unwrap_or(&0);
        out.tcp_timeouts = *ext.get("TCPTimeouts").unwrap_or(&0);
        out.tcp_syn_retrans = *ext.get("TCPSynRetrans").unwrap_or(&0);
    }
    out
}

fn parse_header_value_pairs(text: &str) -> BTreeMap<String, BTreeMap<String, u64>> {
    let mut headers: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut result: BTreeMap<String, BTreeMap<String, u64>> = BTreeMap::new();
    for line in text.lines() {
        let Some((prefix, rest)) = line.split_once(':') else { continue };
        let key = prefix.trim().to_string();
        let toks: Vec<&str> = rest.split_whitespace().collect();
        if let Some(hdrs) = headers.remove(&key) {
            let mut m = BTreeMap::new();
            for (h, v) in hdrs.into_iter().zip(toks.into_iter()) {
                if let Ok(n) = v.parse::<u64>() {
                    m.insert(h, n);
                }
            }
            result.insert(key, m);
        } else {
            headers.insert(key, toks.into_iter().map(String::from).collect());
        }
    }
    result
}

pub fn parse_tcp_states(text: &str) -> TcpStates {
    let mut st = TcpStates::default();
    for line in text.lines() {
        let mut it = line.split_whitespace();
        let (Some(code), Some(cnt)) = (it.next(), it.next()) else { continue };
        let n = cnt.parse::<u32>().unwrap_or(0);
        match code {
            "01" => st.established += n,
            "02" => st.syn_sent += n,
            "03" => st.syn_recv += n,
            "04" => st.fin_wait1 += n,
            "05" => st.fin_wait2 += n,
            "06" => st.time_wait += n,
            "07" => st.close += n,
            "08" => st.close_wait += n,
            "09" => st.last_ack += n,
            "0A" | "0a" => st.listen += n,
            "0B" | "0b" => st.closing += n,
            _ => {}
        }
    }
    st
}

pub fn parse_conntrack(text: &str, warn_pct: f64) -> Option<Conntrack> {
    let mut count = None;
    let mut max = None;
    for line in text.lines() {
        if let Some((k, v)) = line.split_once('=') {
            match k.trim() {
                "count" => count = v.trim().parse::<u64>().ok(),
                "max" => max = v.trim().parse::<u64>().ok(),
                _ => {}
            }
        }
    }
    let (c, m) = (count?, max?);
    let warn = m > 0 && ((c as f64 / m as f64) * 100.0) > warn_pct;
    Some(Conntrack { count: c, max: m, warn })
}

pub fn parse_vnstat_json(text: &str) -> Option<VnstatMonthly> {
    let v: Value = serde_json::from_str(text).ok()?;
    let ifaces = v.get("interfaces")?.as_array()?;
    let mut this_rx = 0u64;
    let mut this_tx = 0u64;
    let mut last_rx = 0u64;
    let mut last_tx = 0u64;
    let mut found = false;
    for iface in ifaces {
        let Some(months) = iface.get("traffic").and_then(|t| t.get("month")).and_then(|m| m.as_array()) else { continue };
        if let Some(cur) = months.last() {
            this_rx += cur.get("rx").and_then(|x| x.as_u64()).unwrap_or(0);
            this_tx += cur.get("tx").and_then(|x| x.as_u64()).unwrap_or(0);
            found = true;
        }
        if months.len() >= 2 {
            let prev = &months[months.len() - 2];
            last_rx += prev.get("rx").and_then(|x| x.as_u64()).unwrap_or(0);
            last_tx += prev.get("tx").and_then(|x| x.as_u64()).unwrap_or(0);
        }
    }
    if found {
        Some(VnstatMonthly {
            this_month_rx: this_rx,
            this_month_tx: this_tx,
            last_month_rx: last_rx,
            last_month_tx: last_tx,
        })
    } else {
        None
    }
}
