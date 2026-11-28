use crate::frame::RawFrame;
use serde::Serialize;

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Listener {
    pub proto: String,
    pub addr: String,
    pub port: u16,
    pub scope: String,
    pub process: String,
    pub pid: Option<u32>,
}

fn scope_of(addr: &str) -> &'static str {
    let bare = addr.split('%').next().unwrap_or(addr);
    if bare == "*" || bare == "0.0.0.0" || bare == "::" {
        "all"
    } else if bare.starts_with("127.") || bare == "::1" {
        "local"
    } else {
        "addr"
    }
}

fn split_port(local: &str) -> Option<(String, u16)> {
    let (addr, port) = local.rsplit_once(':')?;
    Some((addr.trim_matches(|c| c == '[' || c == ']').to_string(), port.parse().ok()?))
}

fn hex_addr(hex: &str) -> String {
    let bytes: Vec<u8> = (0..hex.len() / 2).filter_map(|i| hex.get(i * 2..i * 2 + 2).and_then(|h| u8::from_str_radix(h, 16).ok())).collect();
    if bytes.len() == 4 {
        return format!("{}.{}.{}.{}", bytes[3], bytes[2], bytes[1], bytes[0]);
    }
    if bytes.len() == 16 {
        let mut fixed = [0u8; 16];
        for (i, word) in bytes.chunks(4).enumerate() {
            for (j, b) in word.iter().rev().enumerate() {
                fixed[i * 4 + j] = *b;
            }
        }
        return std::net::Ipv6Addr::from(fixed).to_string();
    }
    String::new()
}

pub fn parse_ports(frame: &RawFrame) -> Vec<Listener> {
    let mut out: Vec<Listener> = Vec::new();
    if let Some(ss) = frame.sections.get("net.ss") {
        for line in ss.lines() {
            let mut f: Vec<&str> = line.split_whitespace().collect();
            if let Some(first) = f.first().copied() {
                if let Some(proto) = ["tcp", "udp"].into_iter().find(|p| first.len() > p.len() && first.starts_with(p) && first[p.len()..].starts_with(|c: char| c.is_ascii_uppercase())) {
                    f.splice(0..1, [proto, &first[proto.len()..]]);
                }
            }
            if f.len() < 5 || (f[0] == "tcp" && f[1] != "LISTEN") {
                continue;
            }
            let Some((addr, port)) = split_port(f[4]) else { continue };
            let addr = if addr == "*" { "0.0.0.0".to_string() } else { addr };
            let users = f.iter().find_map(|x| x.strip_prefix("users:((")).unwrap_or("");
            let process = users.split('"').nth(1).unwrap_or("").to_string();
            let pid = users
                .split("pid=")
                .nth(1)
                .or_else(|| users.split('"').nth(2).and_then(|r| r.strip_prefix(',')))
                .and_then(|r| r.split(|c: char| !c.is_ascii_digit()).next())
                .and_then(|n| n.parse().ok());
            out.push(Listener { proto: f[0].to_string(), scope: scope_of(&addr).to_string(), addr, port, process, pid });
        }
    } else {
        let mut owners: std::collections::HashMap<&str, (u32, &str)> = std::collections::HashMap::new();
        let mut cur: Option<(u32, &str)> = None;
        for line in frame.sections.get("net.sockpids").map(String::as_str).unwrap_or("").lines() {
            let mut p = line.split('|');
            match (p.next(), p.next(), p.next()) {
                (Some("P"), Some(pid), Some(comm)) => cur = pid.parse().ok().map(|n| (n, comm)),
                (Some("S"), Some(inode), _) => {
                    if let Some(owner) = cur {
                        owners.entry(inode).or_insert(owner);
                    }
                }
                _ => {}
            }
        }
        for (key, proto, state) in [("net.tcp", "tcp", "0A"), ("net.tcp6", "tcp", "0A"), ("net.udp", "udp", "07"), ("net.udp6", "udp", "07")] {
            for line in frame.sections.get(key).map(String::as_str).unwrap_or("").lines().skip(1) {
                let f: Vec<&str> = line.split_whitespace().collect();
                if f.len() < 4 || !f[3].eq_ignore_ascii_case(state) {
                    continue;
                }
                let Some((hex, port)) = f[1].rsplit_once(':') else { continue };
                let addr = hex_addr(hex);
                let Ok(port) = u16::from_str_radix(port, 16) else { continue };
                let owner = f.get(9).and_then(|i| owners.get(i));
                out.push(Listener {
                    proto: proto.to_string(),
                    scope: scope_of(&addr).to_string(),
                    addr,
                    port,
                    process: owner.map(|o| o.1.to_string()).unwrap_or_default(),
                    pid: owner.map(|o| o.0),
                });
            }
        }
    }
    out.sort_by(|a, b| a.port.cmp(&b.port).then_with(|| a.proto.cmp(&b.proto)).then_with(|| a.addr.cmp(&b.addr)));
    out.dedup();
    out
}
