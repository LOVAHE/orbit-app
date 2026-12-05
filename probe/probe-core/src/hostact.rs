use crate::actions::shown;
use crate::edit::steps_args;
use crate::safety::sudo_n;
use crate::parsers::tools::{port_match, FirewallReport, FwRule, FwService};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::net::IpAddr;

pub const KINDS: &[&str] = &["fw.add", "fw.svc", "fw.delete", "fw.enable", "fw.disable", "fw.reload", "host.reboot"];

pub const CONN_COMMAND: &str = r#"sh -c 'PATH="$PATH:/sbin:/usr/sbin"; set -- $SSH_CONNECTION; a=${3#::ffff:}; i=; if [ -n "$a" ]; then if command -v ip >/dev/null 2>&1; then i=$(ip -o addr show 2>/dev/null | grep -F -e "inet $a/" -e "inet6 $a/" -e "inet $a peer " -e "inet6 $a peer " | head -n 1 | { read -r _ n _; printf %s "${n%%@*}"; }); elif command -v ifconfig >/dev/null 2>&1; then for n in $(ifconfig -l 2>/dev/null); do if ifconfig "$n" 2>/dev/null | grep -qF -e "inet $a " -e "inet6 $a " -e "inet6 $a%"; then i=$n; break; fi; done; fi; fi; printf "%s %s %s\n" "$(id -u)" "$SSH_CONNECTION" "${i:--}"'"#;

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct FwReq {
    pub action: String,
    pub port: String,
    pub proto: String,
    pub source: String,
    pub dest: String,
    pub dir: String,
    pub iface: String,
    pub zone: String,
    pub family: String,
    pub service: String,
    pub rich: String,
    pub ssh: u16,
    pub entry: Option<SealedEntry>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct SealedEntry {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub v: Option<u64>,
    pub epk: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kct: Option<String>,
    pub iv: String,
    pub ct: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Conn {
    pub uid: Option<u32>,
    pub client: Option<IpAddr>,
    pub port: Option<u16>,
    pub server: Option<IpAddr>,
    pub iface: Option<String>,
}

pub fn parse_conn(text: &str) -> Conn {
    let mut words = text.split_whitespace();
    let uid = words.next().and_then(|u| u.parse().ok());
    let rest: Vec<&str> = words.collect();
    match rest.as_slice() {
        [client, _, server, port, rest @ ..] => Conn {
            uid,
            client: client.parse().ok().map(canonical),
            port: port.parse().ok().filter(|p| *p > 0),
            server: server.parse().ok().map(canonical),
            iface: rest.first().filter(|w| **w != "-" && !w.is_empty() && iface_ok(w)).map(|w| w.to_string()),
        },
        _ => Conn { uid, ..Default::default() },
    }
}

fn canonical(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(ip),
        v4 => v4,
    }
}

pub fn port_range(text: &str) -> Option<(u16, u16)> {
    let num = |t: &str| -> Option<u16> {
        let fine = !t.is_empty() && t.len() <= 5 && t.bytes().all(|b| b.is_ascii_digit()) && !t.starts_with('0');
        fine.then(|| t.parse::<u32>().ok()).flatten().filter(|n| (1..=65535).contains(n)).map(|n| n as u16)
    };
    match text.split_once('-') {
        Some((a, b)) => {
            let (a, b) = (num(a)?, num(b)?);
            (a < b).then_some((a, b))
        }
        None => num(text).map(|n| (n, n)),
    }
}

pub fn proto_of(text: &str) -> Option<&'static str> {
    match text {
        "tcp" => Some("tcp"),
        "udp" => Some("udp"),
        "" | "any" | "both" => Some(""),
        _ => None,
    }
}

pub fn address(text: &str) -> Option<(IpAddr, u8)> {
    if text.is_empty() || text.len() > 64 {
        return None;
    }
    let (ip, len) = match text.split_once('/') {
        Some((ip, len)) => (ip, Some(len)),
        None => (text, None),
    };
    let ip: IpAddr = ip.parse().ok()?;
    let max = if ip.is_ipv4() { 32 } else { 128 };
    let len = match len {
        Some(l) => {
            let fine = !l.is_empty() && l.len() <= 3 && l.bytes().all(|b| b.is_ascii_digit());
            fine.then(|| l.parse::<u8>().ok()).flatten().filter(|n| *n <= max)?
        }
        None => max,
    };
    Some((ip, len))
}

pub fn ufw_address(text: &str) -> Option<String> {
    if text.is_empty() {
        return Some(String::new());
    }
    let (ip, len) = address(text)?;
    Some(match ip {
        IpAddr::V4(a) => {
            let mask = if len == 0 { 0 } else { u32::MAX << (32 - len as u32) };
            let net = std::net::Ipv4Addr::from(u32::from(a) & mask);
            if len == 32 { net.to_string() } else { format!("{net}/{len}") }
        }
        IpAddr::V6(a) => {
            let mask = if len == 0 { 0 } else { u128::MAX << (128 - len as u32) };
            let net = std::net::Ipv6Addr::from(u128::from(a) & mask);
            if len == 128 { net.to_string() } else { format!("{net}/{len}") }
        }
    })
}

pub fn name_ok(text: &str) -> bool {
    !text.is_empty() && text.len() <= 64 && !text.starts_with('-') && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn contains(net: IpAddr, len: u8, ip: IpAddr) -> bool {
    let (net, len) = match net {
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) if len >= 96 => (IpAddr::V4(v4), len - 96),
            _ => (net, len),
        },
        v4 => (v4, len),
    };
    match (net, canonical(ip)) {
        (IpAddr::V4(n), IpAddr::V4(i)) => {
            let mask = if len == 0 { 0 } else { u32::MAX << (32 - len as u32) };
            u32::from(n) & mask == u32::from(i) & mask
        }
        (IpAddr::V6(n), IpAddr::V6(i)) => {
            let mask = if len == 0 { 0 } else { u128::MAX << (128 - len as u32) };
            u128::from(n) & mask == u128::from(i) & mask
        }
        _ => false,
    }
}

fn reaches(source: &str, client: Option<IpAddr>, allow: bool) -> bool {
    if source.is_empty() {
        return true;
    }
    match (client, address(source)) {
        (Some(ip), Some((net, len))) => contains(net, len, ip),
        _ => !allow,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Reach {
    Allowed,
    Unsure,
    Blocked,
    Closed,
}

type Services = BTreeMap<String, FwService>;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Fit {
    Yes,
    Maybe,
    No,
}

fn iface_fits(rule: &str, conn: &Option<String>) -> Fit {
    match (rule, conn) {
        ("", _) => Fit::Yes,
        (_, None) => Fit::Maybe,
        (r, Some(i)) if r.strip_suffix('+').map_or(i == r, |p| i.starts_with(p)) => Fit::Yes,
        _ => Fit::No,
    }
}

fn addr_fits(rule: &str, ip: Option<IpAddr>) -> Fit {
    if rule.is_empty() {
        return Fit::Yes;
    }
    if let Some(net) = rule.strip_prefix('!') {
        return match addr_fits(net, ip) {
            Fit::Yes => Fit::No,
            Fit::No => Fit::Yes,
            Fit::Maybe => Fit::Maybe,
        };
    }
    match (ip, address(rule)) {
        (Some(ip), Some((net, len))) if contains(net, len, ip) => Fit::Yes,
        (Some(_), Some(_)) => Fit::No,
        _ => Fit::Maybe,
    }
}

fn family_fits(family: &str, client: Option<IpAddr>) -> Fit {
    match (family, client) {
        ("v4", Some(IpAddr::V6(_))) | ("v6", Some(IpAddr::V4(_))) => Fit::No,
        _ => Fit::Yes,
    }
}

fn service_fits(name: &str, port: u16, svc: &Services, depth: u8) -> Fit {
    let Some(s) = svc.get(name) else { return Fit::Maybe };
    let mut out = Fit::No;
    let hit = s.protocols.iter().any(|p| p == "tcp")
        || s.ports.iter().any(|p| p.split_once('/').is_some_and(|(range, proto)| proto == "tcp" && port_range(range).is_some_and(|(a, b)| a <= port && port <= b)));
    if hit {
        out = Fit::Yes;
    }
    for inc in &s.includes {
        if out == Fit::Yes {
            break;
        }
        match if depth < 4 { service_fits(inc, port, svc, depth + 1) } else { Fit::Maybe } {
            Fit::Yes => out = Fit::Yes,
            Fit::Maybe => out = Fit::Maybe,
            Fit::No => {}
        }
    }
    if s.destination && out == Fit::Yes {
        Fit::Maybe
    } else {
        out
    }
}

fn ports_fit(r: &FwRule, port: u16, svc: Option<&Services>) -> Fit {
    let named = r.proto.is_empty() && name_ok(&r.port) && r.port.bytes().any(|b| b.is_ascii_alphabetic()) && (r.dir == "in" || r.dir.is_empty());
    match svc {
        Some(svc) if named => service_fits(&r.port, port, svc, 0),
        _ if port_match(r, "tcp", port) => Fit::Yes,
        _ => Fit::No,
    }
}

fn lo(conn: &Conn) -> bool {
    conn.iface.as_deref() == Some("lo") || conn.client.is_some_and(|c| c.is_loopback())
}

fn fit_in(r: &FwRule, port: u16, conn: &Conn, svc: Option<&Services>) -> Fit {
    let ports = ports_fit(r, port, svc);
    if ports == Fit::No {
        return Fit::No;
    }
    let all = [ports, family_fits(&r.family, conn.client), iface_fits(&r.iface, &conn.iface), addr_fits(&r.dest, conn.server), addr_fits(&r.source, conn.client)];
    if all.contains(&Fit::No) {
        Fit::No
    } else if all.contains(&Fit::Maybe) {
        Fit::Maybe
    } else {
        Fit::Yes
    }
}

fn judge(rules: &[FwRule], default_in: &str, port: u16, conn: &Conn, ordered: bool, svc: Option<&Services>) -> Reach {
    if lo(conn) {
        return Reach::Allowed;
    }
    let deny = |r: &FwRule| matches!(r.action.as_str(), "deny" | "reject");
    let mut list: Vec<&FwRule> = rules.iter().collect();
    if ordered {
        list.sort_by_key(|r| (r.priority.signum(), r.priority, !deny(r)));
    }
    let mut unsure = false;
    for r in list {
        match (r.action.as_str(), fit_in(r, port, conn, svc)) {
            ("allow" | "limit", Fit::Yes) => return if unsure { Reach::Unsure } else { Reach::Allowed },
            ("deny" | "reject", Fit::Yes) => return Reach::Blocked,
            ("deny" | "reject", Fit::Maybe) => unsure = true,
            _ => {}
        }
    }
    match (default_in == "allow", unsure) {
        (true, false) => Reach::Allowed,
        (false, false) => Reach::Closed,
        _ => Reach::Unsure,
    }
}

fn rank(r: Reach) -> u8 {
    match r {
        Reach::Allowed => 2,
        Reach::Unsure => 1,
        Reach::Blocked | Reach::Closed => 0,
    }
}

fn ordered(report: &FirewallReport, conn: &Conn) -> bool {
    report.backend == "firewalld" || (report.v6_after && conn.client.is_some_and(|c| c.is_ipv6()))
}

fn source_zone(report: &FirewallReport, conn: &Conn) -> Option<String> {
    let c = conn.client?;
    report.bound.iter().find(|z| z.sources.iter().any(|s| address(s).is_some_and(|(n, l)| contains(n, l, c)))).map(|z| z.name.clone())
}

fn maybe_zones(report: &FirewallReport) -> Vec<String> {
    report.bound.iter().filter(|z| z.sources.iter().any(|s| address(s).is_none())).map(|z| z.name.clone()).collect()
}

pub fn conn_zones(report: &FirewallReport, conn: &Conn, runtime: Option<&FirewallReport>) -> Vec<String> {
    if let Some(z) = source_zone(report, conn) {
        return vec![z];
    }
    match &conn.iface {
        Some(i) => {
            let bound = |r: &FirewallReport| r.bound.iter().find(|z| z.ifaces.contains(i)).map(|z| z.name.clone());
            let zone = bound(report).or_else(|| runtime.and_then(bound).filter(|z| report.bound.iter().any(|b| &b.name == z)));
            vec![zone.unwrap_or_else(|| report.zone.clone())]
        }
        None => {
            let live = |name: &str| runtime.is_some_and(|rt| rt.bound.iter().any(|b| b.name == name && !b.ifaces.is_empty()));
            let mut all: Vec<String> = report.bound.iter().filter(|z| !z.ifaces.is_empty() || z.name == report.zone || live(&z.name)).map(|z| z.name.clone()).collect();
            if all.is_empty() {
                all.push(report.zone.clone());
            }
            all
        }
    }
}

fn zone_scope(report: &FirewallReport, zone: Option<&str>) -> (Vec<FwRule>, String) {
    match zone {
        None => (report.rules.clone(), report.default_in.clone()),
        Some(z) => (
            report
                .rules
                .iter()
                .filter(|r| r.chain == z)
                .map(|r| {
                    let own = r.rich.is_empty() && report.bound.iter().any(|b| b.name == z && b.sources.contains(&r.source));
                    if own {
                        FwRule { source: String::new(), ..r.clone() }
                    } else {
                        r.clone()
                    }
                })
                .collect(),
            report.bound.iter().find(|b| b.name == z).map(|b| b.target.clone()).unwrap_or_else(|| report.default_in.clone()),
        ),
    }
}

fn reach_all(report: &FirewallReport, conn: &Conn, port: u16, runtime: Option<&FirewallReport>) -> Vec<(String, Reach)> {
    if report.backend != "firewalld" {
        return vec![(String::new(), judge(&report.rules, &report.default_in, port, conn, ordered(report, conn), None))];
    }
    conn_zones(report, conn, runtime)
        .into_iter()
        .map(|z| {
            let (rules, din) = zone_scope(report, Some(&z));
            let reach = judge(&rules, &din, port, conn, true, report.services.as_ref());
            (z, reach)
        })
        .collect()
}

fn zone_guarded(report: &FirewallReport, conn: &Conn, zone: &str) -> bool {
    report.backend != "firewalld" || conn_zones(report, conn, None).iter().any(|z| z == zone) || maybe_zones(report).iter().any(|z| z == zone)
}

fn worst(list: &[(String, Reach)]) -> u8 {
    list.iter().map(|(_, r)| rank(*r)).min().unwrap_or(0)
}

fn reload_ok(report: &FirewallReport, conn: &Conn, port: u16) -> bool {
    report.saved.as_deref().is_some_and(|saved| worst(&reach_all(saved, conn, port, Some(report))) >= worst(&reach_all(report, conn, port, None)))
}

fn saved_keeps(report: &FirewallReport, rule: &FwRule, conn: &Conn, port: u16) -> bool {
    let Some(saved) = report.saved.as_deref() else { return true };
    let zone = rule.chain.as_str();
    let applies = conn_zones(saved, conn, Some(report)).iter().any(|z| z == zone) || maybe_zones(saved).iter().any(|z| z == zone);
    if !applies || !saved.rules.iter().any(|r| twins(r, rule, "firewalld")) {
        return true;
    }
    let (scope, din) = zone_scope(saved, Some(zone));
    let before = judge(&scope, &din, port, conn, true, saved.services.as_ref());
    let rest: Vec<FwRule> = scope.into_iter().filter(|r| !twins(r, rule, "firewalld")).collect();
    before != Reach::Allowed || judge(&rest, &din, port, conn, true, saved.services.as_ref()) == Reach::Allowed
}

fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|w| w.to_string()).collect()
}

fn ufw_words(action: &str, dir: &str, iface: &str, proto: &str, source: &str, dest: &str, port: &str, app: &str) -> Vec<String> {
    let mut w = vec![action.to_string()];
    let simple = dir == "in" && iface.is_empty() && source.is_empty() && dest.is_empty() && (!port.is_empty() || !app.is_empty());
    if simple {
        w.push(if !app.is_empty() {
            app.to_string()
        } else if proto.is_empty() {
            port.to_string()
        } else {
            format!("{port}/{proto}")
        });
        return w;
    }
    if dir == "out" {
        w.push("out".into());
    } else if !iface.is_empty() {
        w.push("in".into());
    }
    if !iface.is_empty() {
        w.push("on".into());
        w.push(iface.into());
    }
    if !proto.is_empty() && app.is_empty() {
        w.push("proto".into());
        w.push(proto.into());
    }
    w.push("from".into());
    w.push(if source.is_empty() { "any".into() } else { source.to_string() });
    w.push("to".into());
    w.push(if dest.is_empty() { "any".into() } else { dest.to_string() });
    if !app.is_empty() {
        w.push("app".into());
        w.push(app.into());
    } else if !port.is_empty() {
        w.push("port".into());
        w.push(port.into());
    }
    w
}

fn ufw(sudo: bool, delete: bool, rule: Vec<String>) -> Vec<String> {
    let mut cmd = vec!["ufw".to_string()];
    if delete {
        cmd.push("delete".into());
    }
    cmd.extend(rule);
    sudo_n(sudo, cmd)
}

fn firewalld(report: &FirewallReport, sudo: bool, zone: &str, args: Vec<String>) -> Vec<Vec<String>> {
    let zone_arg = (!zone.is_empty()).then(|| format!("--zone={zone}"));
    if report.state == "inactive" {
        let mut cmd = vec!["firewall-offline-cmd".to_string()];
        cmd.extend(zone_arg);
        cmd.extend(args);
        return vec![sudo_n(sudo, cmd)];
    }
    let mut cmd = words(&["firewall-cmd", "--permanent"]);
    cmd.extend(zone_arg.clone());
    cmd.extend(args.clone());
    let mut now = words(&["firewall-cmd"]);
    now.extend(zone_arg);
    now.extend(args);
    vec![sudo_n(sudo, cmd), sudo_n(sudo, now)]
}

fn rich(source: &str, port: &str, proto: &str, verdict: &str) -> String {
    let mut s = String::from("rule");
    if let Some((ip, _)) = address(source) {
        s.push_str(&format!(" family=\"{}\" source address=\"{}\"", if ip.is_ipv4() { "ipv4" } else { "ipv6" }, source));
    }
    s.push_str(&format!(" port port=\"{port}\" protocol=\"{proto}\" {verdict}"));
    s
}

fn zone_for<'a>(report: &'a FirewallReport, asked: &'a str) -> Result<&'a str, &'static str> {
    if asked.is_empty() {
        return Ok(report.zone.as_str());
    }
    if !name_ok(asked) || (!report.zones.is_empty() && !report.zones.iter().any(|z| z == asked) && report.zone != asked) {
        return Err("bad_zone");
    }
    Ok(asked)
}

fn guarded(report: &FirewallReport) -> bool {
    report.state != "inactive"
}

fn ufw_port(port: &str) -> Option<String> {
    let fine = !port.is_empty() && port.split(',').all(|p| port_range(p).is_some());
    fine.then(|| port.replace('-', ":"))
}

fn app_ok(text: &str) -> bool {
    !text.is_empty() && text.len() <= 64 && text.bytes().any(|b| b.is_ascii_alphabetic()) && text.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b' ' | b'.' | b'_' | b'-')) && !text.starts_with(['-', ' '])
}

fn iface_ok(text: &str) -> bool {
    text.is_empty() || (text.len() <= 32 && !text.starts_with('-') && text.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'@' | b'-' | b'+')))
}

fn addr_ok(text: &str) -> bool {
    text.is_empty() || address(text).is_some()
}

fn same_rule(r: &FwRule, q: &FwReq) -> bool {
    r.action == q.action && r.dir == q.dir && r.proto == q.proto && r.port == q.port && r.source == q.source && r.dest == q.dest && r.iface == q.iface && r.chain == q.zone && r.family == q.family && r.rich == q.rich
}

fn twins(a: &FwRule, b: &FwRule, backend: &str) -> bool {
    if backend == "firewalld" {
        if !a.rich.is_empty() || !b.rich.is_empty() {
            return a.rich == b.rich && a.chain == b.chain;
        }
        return a.chain == b.chain && a.port == b.port && a.proto == b.proto && a.action == b.action;
    }
    a.action == b.action && a.dir == b.dir && a.proto == b.proto && a.port == b.port && a.source == b.source && a.dest == b.dest && a.iface == b.iface
}

pub fn ssh_port(req: &FwReq, conn: &Conn) -> u16 {
    conn.port.or((req.ssh > 0).then_some(req.ssh)).unwrap_or(22)
}

pub fn fw_plan(kind: &str, req: &FwReq, report: &FirewallReport, conn: &Conn, sudo: bool) -> Result<Vec<Vec<String>>, &'static str> {
    let backend = report.backend.as_str();
    if backend != "ufw" && backend != "firewalld" {
        return Err("bad_action");
    }
    let sudo = match conn.uid {
        Some(uid) => uid != 0,
        None => sudo,
    };
    let ssh = ssh_port(req, conn);
    match kind {
        "fw.add" => {
            if req.action != "allow" && req.action != "deny" {
                return Err("bad_action");
            }
            let (lo_p, hi) = port_range(&req.port).ok_or("bad_port")?;
            let proto = proto_of(&req.proto).ok_or("bad_proto")?;
            let source = ufw_address(&req.source).ok_or("bad_source")?;
            if req.action == "deny" && proto != "udp" && !lo(conn) && lo_p <= ssh && ssh <= hi && reaches(&source, conn.client, false) && zone_guarded(report, conn, zone_for(report, &req.zone).unwrap_or("")) {
                return Err("ssh_lockout");
            }
            let protos: Vec<&str> = if proto.is_empty() && (backend == "firewalld" || lo_p != hi) { vec!["tcp", "udp"] } else { vec![proto] };
            if backend == "ufw" {
                let port = ufw_port(&req.port).ok_or("bad_port")?;
                return Ok(protos.iter().map(|p| ufw(sudo, false, ufw_words(&req.action, "in", "", p, &source, "", &port, ""))).collect());
            }
            let zone = zone_for(report, &req.zone)?;
            let args = if req.action == "allow" && source.is_empty() {
                protos.iter().map(|p| format!("--add-port={}/{p}", req.port)).collect()
            } else {
                let verdict = if req.action == "allow" { "accept" } else { "drop" };
                protos.iter().map(|p| format!("--add-rich-rule={}", rich(&source, &req.port, p, verdict))).collect()
            };
            Ok(firewalld(report, sudo, zone, args))
        }
        "fw.svc" => {
            if backend != "firewalld" {
                return Err("bad_action");
            }
            if !name_ok(&req.service) {
                return Err("bad_service");
            }
            let zone = zone_for(report, &req.zone)?;
            Ok(firewalld(report, sudo, zone, vec![format!("--add-service={}", req.service)]))
        }
        "fw.delete" => {
            let rule = report.rules.iter().find(|r| same_rule(r, req)).ok_or("fw_gone")?;
            let svc = report.services.as_ref().filter(|_| backend == "firewalld");
            let covers = matches!(rule.action.as_str(), "allow" | "limit") && report.rules.iter().any(|r| twins(r, rule, backend) && fit_in(r, ssh, conn, svc) != Fit::No) && zone_guarded(report, conn, &rule.chain);
            if covers && guarded(report) {
                let (scope, din) = zone_scope(report, (backend == "firewalld").then_some(rule.chain.as_str()));
                let rest: Vec<FwRule> = scope.into_iter().filter(|r| !twins(r, rule, backend)).collect();
                if judge(&rest, &din, ssh, conn, ordered(report, conn), svc) != Reach::Allowed {
                    return Err("ssh_lockout");
                }
            }
            if backend == "firewalld" && guarded(report) && matches!(rule.action.as_str(), "allow" | "limit") && !saved_keeps(report, rule, conn, ssh) {
                return Err("ssh_lockout");
            }
            if backend == "firewalld" {
                let zone = rule.chain.as_str();
                if !name_ok(zone) {
                    return Err("bad_zone");
                }
                let arg = if !rule.rich.is_empty() {
                    if rule.rich.len() > 1024 || rule.rich.chars().any(char::is_control) || !rule.rich.starts_with("rule") {
                        return Err("bad_action");
                    }
                    format!("--remove-rich-rule={}", rule.rich)
                } else if !rule.proto.is_empty() && port_range(&rule.port).is_some() && proto_of(&rule.proto).is_some_and(|p| !p.is_empty()) {
                    format!("--remove-port={}/{}", rule.port, rule.proto)
                } else if rule.proto.is_empty() && name_ok(&rule.port) {
                    format!("--remove-service={}", rule.port)
                } else {
                    return Err("bad_action");
                };
                return Ok(firewalld(report, sudo, zone, vec![arg]));
            }
            if !matches!(rule.action.as_str(), "allow" | "deny" | "reject" | "limit") || !matches!(rule.dir.as_str(), "in" | "out") {
                return Err("bad_action");
            }
            let proto = proto_of(&rule.proto).ok_or("bad_action")?;
            if !iface_ok(&rule.iface) || !addr_ok(&rule.source) || !addr_ok(&rule.dest) {
                return Err("bad_action");
            }
            let (port, app) = if rule.port.is_empty() {
                (String::new(), "")
            } else if let Some(p) = ufw_port(&rule.port) {
                (p, "")
            } else if app_ok(&rule.port) && proto.is_empty() {
                (String::new(), rule.port.as_str())
            } else {
                return Err("bad_action");
            };
            if port.is_empty() && app.is_empty() && rule.source.is_empty() && rule.dest.is_empty() && rule.iface.is_empty() {
                return Err("bad_action");
            }
            Ok(vec![ufw(sudo, true, ufw_words(&rule.action, &rule.dir, &rule.iface, proto, &rule.source, &rule.dest, &port, app))])
        }
        "fw.enable" => {
            if !report.readable {
                return Err("ssh_lockout");
            }
            let reach = reach_all(report, conn, ssh, None);
            if reach.iter().any(|(_, r)| matches!(r, Reach::Blocked | Reach::Unsure)) {
                return Err("ssh_lockout");
            }
            let blind = backend == "firewalld" && conn.iface.is_none() && source_zone(report, conn).is_none();
            if blind && reach.iter().any(|(z, r)| *r == Reach::Closed && *z != report.zone) {
                return Err("ssh_lockout");
            }
            let mut steps = Vec::new();
            for (zone, _) in reach.iter().filter(|(_, r)| *r == Reach::Closed) {
                if backend == "ufw" {
                    steps.push(ufw(sudo, false, vec!["allow".into(), format!("{ssh}/tcp")]));
                } else {
                    steps.extend(firewalld(report, sudo, zone, vec![format!("--add-port={ssh}/tcp")]));
                }
            }
            steps.push(if backend == "ufw" { sudo_n(sudo, words(&["ufw", "--force", "enable"])) } else { sudo_n(sudo, words(&["systemctl", "enable", "--now", "firewalld"])) });
            Ok(steps)
        }
        "fw.disable" => Ok(vec![if backend == "ufw" { sudo_n(sudo, words(&["ufw", "disable"])) } else { sudo_n(sudo, words(&["systemctl", "disable", "--now", "firewalld"])) }]),
        "fw.reload" if backend == "firewalld" && !reload_ok(report, conn, ssh) => Err("ssh_lockout"),
        "fw.reload" => Ok(vec![if backend == "ufw" { sudo_n(sudo, words(&["ufw", "reload"])) } else { sudo_n(sudo, words(&["firewall-cmd", "--reload"])) }]),
        _ => Err("bad_action"),
    }
}

pub const UNDO_SECS: u64 = 60;

pub const CONFIRM_SECS: u64 = 20;

pub const KNOCKS: u32 = 3;

pub const ARM_FAILED: u32 = 3;

pub const ARMED: &str = "orbit-armed";

pub const TRY_SCRIPT: &str = r#"command -v setsid >/dev/null 2>&1 || exit 3
[ -r "/proc/$$/stat" ] || exit 3
s=$1
k=$2
shift 2
p=$(setsid sh -c 'w=$1
d=$2
n=$3
shift 3
echo "$$"
exec </dev/null >/dev/null 2>&1
trap "" HUP
st() {
  read -r l < "/proc/$w/stat" 2>/dev/null || return 0
  set -- ${l##*) }
  [ "$1" = Z ] || echo "${20}"
}
s0=$(st)
while [ -n "$s0" ] && [ "$(st)" = "$s0" ]; do sleep 1; done
sleep "$d"
trap "" TERM INT
c=
o=";"
r=0
i=0
for a do
  i=$((i + 1))
  [ "$i" -gt "$n" ] && break
  if [ "$a" = ";" ] || [ "$a" = "||" ]; then
    if [ -n "$c" ] && { [ "$o" = ";" ] || [ "$r" != 0 ]; }; then
      eval "$c"
      r=$?
    fi
    o=$a
    c=
  else
    c="$c \"\${$i}\""
  fi
done
if [ -n "$c" ] && { [ "$o" = ";" ] || [ "$r" != 0 ]; }; then eval "$c"; fi
exit 0' orbit-undo "$$" "$@" &)
case "$p" in ''|*[!0-9]*) exit 3 ;; esac
printf '\n%s %s %s\n' orbit-armed "$k" "$p"
shift
n=$1
shift
shift "$n"
exec sh -c "$s" orbit "$@"
"#;

pub const CANCEL_SCRIPT: &str = r#"p=$1
case "$p" in ''|*[!0-9]*) exit 2 ;; esac
alive() {
  for s in /proc/[0-9]*/stat; do
    read -r l < "$s" 2>/dev/null || continue
    set -- ${l##*) }
    [ "$3" = "$p" ] && [ "$1" != Z ] && return 0
  done
  return 1
}
mine() {
  [ -r "/proc/$p/cmdline" ] && tr '\0' ' ' < "/proc/$p/cmdline" | grep -q 'orbit-undo'
}
if mine; then
  kill -s TERM -- "-$p" 2>/dev/null
elif ! alive; then
  echo gone
  exit 0
fi
n=0
while alive; do
  n=$((n + 1))
  if [ "$n" -gt 10 ]; then
    echo left
    exit 1
  fi
  sleep 1
done
echo gone
"#;

pub const LOGIND_COMMAND: &str = r#"sh -c 'u=$(id -un 2>/dev/null); printf "user=%s\n" "$u"; sed "s/^/cgroup=/" /proc/self/cgroup 2>/dev/null; if command -v loginctl >/dev/null 2>&1; then loginctl show-session -p KillUserProcesses -p KillOnlyUsers -p KillExcludeUsers 2>/dev/null </dev/null; loginctl show-user "$u" -p Linger 2>/dev/null </dev/null; fi; me=$(id -u); n=0; for d in /proc/[0-9]*; do grep -qzx "orbit-und[o]" "$d/cmdline" 2>/dev/null || continue; [ "$(sed -n "s/^Uid:[[:space:]]*\([0-9]*\).*/\1/p" "$d/status" 2>/dev/null)" = "$me" ] && n=$((n + 1)); done; printf "armed=%s\n" "$n"; true'"#;

pub fn undo_armed(text: &str) -> bool {
    text.lines().filter_map(|l| l.strip_prefix("armed=")).any(|n| n.trim().parse::<u32>().is_ok_and(|n| n > 0))
}

pub fn scan_blocks(text: Option<&str>) -> bool {
    match text {
        Some(t) => undo_armed(t) || !t.lines().any(|l| l.strip_prefix("armed=").is_some_and(|n| n.trim().parse::<u32>().is_ok())),
        None => true,
    }
}

pub fn undo_survives(text: &str) -> bool {
    let mut user = "";
    let mut cgroups = Vec::new();
    let (mut kill, mut only, mut exclude, mut linger) = (None, Vec::new(), None, None);
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let v = v.trim();
        match k.trim() {
            "user" => user = v,
            "cgroup" => cgroups.push(v.rsplit(':').next().unwrap_or("")),
            "KillUserProcesses" => kill = Some(v == "yes"),
            "KillOnlyUsers" => only = v.split_whitespace().collect(),
            "KillExcludeUsers" => exclude = Some(v.split_whitespace().collect::<Vec<_>>()),
            "Linger" => linger = Some(v == "yes"),
            _ => {}
        }
    }
    let parts = |c: &&str| c.split('/').map(String::from).collect::<Vec<_>>();
    let scoped = cgroups.iter().map(parts).any(|p| p.last().is_some_and(|l| l.starts_with("session-") && l.ends_with(".scope")));
    let managed = cgroups.iter().map(parts).any(|p| p.iter().any(|l| l.starts_with("user@") && l.ends_with(".service")));
    if scoped {
        let Some(kill) = kill else { return false };
        let exclude = exclude.unwrap_or_default();
        let spared = exclude.contains(&user) || (exclude.is_empty() && user == "root");
        let killed = !spared && if only.is_empty() { kill } else { only.contains(&user) };
        if killed || user.is_empty() {
            return false;
        }
    }
    !managed || linger == Some(true)
}

pub const OR_ELSE: &str = "||";

pub fn undo_args(undo: &[Vec<String>]) -> Vec<String> {
    let mut out = Vec::new();
    let mut joined = true;
    for step in undo {
        if step.len() == 1 && step[0] == OR_ELSE {
            out.push(OR_ELSE.to_string());
            joined = true;
            continue;
        }
        if !joined {
            out.push(";".to_string());
        }
        out.extend(step.iter().cloned());
        joined = false;
    }
    out
}

pub fn try_args(undo: &[Vec<String>], apply: &[Vec<String>], token: &str) -> Vec<String> {
    let undo = undo_args(undo);
    let mut out = vec![crate::edit::STEPS_SCRIPT.to_string(), token.to_string(), UNDO_SECS.to_string(), undo.len().to_string()];
    out.extend(undo);
    out.extend(run_args(apply));
    out
}

#[derive(Debug, PartialEq)]
pub enum Armed<'a> {
    Yes(u32, &'a str),
    No,
    Unsure(&'a str),
}

pub fn tried_out<'a>(out: &'a str, status: Option<u32>, token: &str) -> Armed<'a> {
    let mut at = 0;
    for line in out.split_inclusive('\n') {
        let end = at + line.len();
        let mut w = line.split_whitespace();
        if (w.next(), w.next()) == (Some(ARMED), Some(token)) && !token.is_empty() {
            if let (Some(pid), None) = (w.next().and_then(|p| p.parse::<u32>().ok()).filter(|p| *p > 1), w.next()) {
                return Armed::Yes(pid, &out[end..]);
            }
        }
        at = end;
    }
    if status == Some(ARM_FAILED) {
        Armed::No
    } else {
        Armed::Unsure(out)
    }
}

fn swap_arg(step: &[String], from: &str, to: &str) -> Option<Vec<String>> {
    let mut hit = false;
    let out = step
        .iter()
        .map(|w| match w.strip_prefix(from) {
            Some(rest) if !hit => {
                hit = true;
                format!("{to}{rest}")
            }
            _ => w.clone(),
        })
        .collect();
    hit.then_some(out)
}

fn ufw_tail(step: &[String]) -> Option<(Vec<String>, Vec<String>)> {
    let at = step.iter().position(|w| w == "ufw")?;
    Some((step[..=at].to_vec(), step[at + 1..].to_vec()))
}

fn comment_ok(text: &str) -> bool {
    !text.is_empty() && text != ";" && text != OR_ELSE && text.len() <= 200 && !text.chars().any(char::is_control) && !text.contains('\'')
}

fn plan_protos(req: &FwReq, backend: &str) -> Vec<String> {
    let proto = proto_of(&req.proto).unwrap_or("");
    let one = port_range(&req.port).is_some_and(|(a, b)| a == b);
    if proto.is_empty() && (backend == "firewalld" || !one) {
        vec!["tcp".into(), "udp".into()]
    } else {
        vec![proto.into()]
    }
}

fn port_spans(text: &str) -> Option<Vec<(u16, u16)>> {
    text.split(',').map(|p| port_range(&p.replace(':', "-"))).collect()
}

fn may_be_same(r: &FwRule, proto: &str, ports: &[(u16, u16)]) -> bool {
    if r.dir != "in" || !r.iface.is_empty() {
        return false;
    }
    let proto_meets = r.proto.is_empty() || proto.is_empty() || r.proto == proto;
    let port_meets = r.port.is_empty() || port_spans(&r.port).is_some_and(|list| list.iter().any(|(a, b)| ports.iter().any(|(c, d)| a <= d && c <= b)));
    proto_meets && port_meets
}

fn deny_overlaps(req: &FwReq, report: &FirewallReport) -> bool {
    let Some(span) = port_range(&req.port) else { return true };
    let protos = plan_protos(req, &report.backend);
    let hit = |rules: &[FwRule], zone: Option<&str>| rules.iter().filter(|r| zone.is_none_or(|z| r.chain == z)).any(|r| protos.iter().any(|p| may_be_same(r, p, &[span])));
    if !report.readable {
        return true;
    }
    if report.backend == "ufw" {
        return hit(&report.rules, None);
    }
    let zone = Some(zone_for(report, &req.zone).unwrap_or(report.zone.as_str())).filter(|z| !z.is_empty());
    hit(&report.rules, zone) || report.saved.as_deref().is_none_or(|s| !s.readable || hit(&s.rules, zone))
}

pub fn fw_untried(kind: &str, req: &FwReq, report: &FirewallReport) -> Option<&'static str> {
    let fits = kind == "fw.add" && req.action == "deny" && guarded(report) && matches!(report.backend.as_str(), "ufw" | "firewalld");
    (fits && deny_overlaps(req, report)).then_some("rule")
}

fn add_undo(req: &FwReq, report: &FirewallReport, plan: &[Vec<String>]) -> Option<Vec<Vec<String>>> {
    if deny_overlaps(req, report) {
        return None;
    }
    let mut out = Vec::new();
    for step in plan {
        if report.backend == "ufw" {
            let (head, tail) = ufw_tail(step)?;
            let mut inv = head;
            inv.push("delete".into());
            inv.extend(tail);
            out.push(inv);
        } else {
            out.push(swap_arg(step, "--add-rich-rule=", "--remove-rich-rule=")?);
        }
    }
    out.reverse();
    Some(out)
}

fn delete_undo(req: &FwReq, report: &FirewallReport, plan: &[Vec<String>]) -> Option<Vec<Vec<String>>> {
    let rule = report.rules.iter().find(|r| same_rule(r, req))?;
    if report.backend == "ufw" {
        let [step] = plan else { return None };
        let (head, tail) = ufw_tail(step)?;
        let words = tail.strip_prefix(&["delete".to_string()][..])?.to_vec();
        let v4: Vec<&FwRule> = report.rules.iter().filter(|r| r.family != "v6").collect();
        let v6: Vec<&FwRule> = report.rules.iter().filter(|r| r.family == "v6").collect();
        let place = match (v4.iter().position(|r| twins(r, rule, "ufw")), v6.iter().position(|r| twins(r, rule, "ufw"))) {
            (Some(k), None) => (k + 1 < v4.len()).then_some(k + 1),
            (None, Some(m)) => (m + 1 < v6.len()).then_some(v4.len() + m + 1),
            (Some(k), Some(m)) => {
                let next6 = v4.get(k + 1).and_then(|f| v6.iter().position(|r| twins(r, f, "ufw")));
                let lands = match next6 {
                    Some(j) => j == m + 1,
                    None => m + 1 == v6.len(),
                };
                if !lands {
                    return None;
                }
                (k + 1 < v4.len()).then_some(k + 1)
            }
            (None, None) => return None,
        };
        let mut add = head.clone();
        add.extend(words);
        if comment_ok(&rule.comment) {
            add.push("comment".into());
            add.push(rule.comment.clone());
        }
        let Some(n) = place else { return Some(vec![add]) };
        let mut inv = head;
        inv.push("insert".into());
        inv.push(n.to_string());
        inv.extend(add[inv.len() - 2..].iter().cloned());
        return Some(vec![inv, vec![OR_ELSE.to_string()], add]);
    }
    let in_saved = report.saved.as_deref().is_none_or(|s| s.rules.iter().any(|r| twins(r, rule, "firewalld")));
    let mut out = Vec::new();
    for step in plan.iter().rev() {
        if step.iter().any(|w| w == "--permanent") && !in_saved {
            continue;
        }
        let inv = swap_arg(step, "--remove-rich-rule=", "--add-rich-rule=").or_else(|| swap_arg(step, "--remove-port=", "--add-port=")).or_else(|| swap_arg(step, "--remove-service=", "--add-service="))?;
        out.push(inv);
    }
    Some(out)
}

fn enable_undo(report: &FirewallReport, sudo: bool, plan: &[Vec<String>]) -> Option<Vec<Vec<String>>> {
    let (last, adds) = plan.split_last()?;
    let mut out = Vec::new();
    if report.backend == "ufw" {
        if !last.ends_with(&words(&["ufw", "--force", "enable"])) {
            return None;
        }
        if report.boot != Some(false) {
            return None;
        }
        out.push(sudo_n(sudo, words(&["ufw", "disable"])));
        for step in adds.iter().rev() {
            let (head, tail) = ufw_tail(step)?;
            let mut inv = head;
            inv.push("delete".into());
            inv.extend(tail);
            out.push(inv);
        }
    } else {
        if !last.ends_with(&words(&["systemctl", "enable", "--now", "firewalld"])) {
            return None;
        }
        let off = match report.boot {
            Some(true) => words(&["systemctl", "stop", "firewalld"]),
            Some(false) => words(&["systemctl", "disable", "--now", "firewalld"]),
            None => return None,
        };
        out.push(sudo_n(sudo, off));
        for step in adds.iter().rev() {
            out.push(swap_arg(step, "--add-port=", "--remove-port=")?);
        }
    }
    Some(out)
}

fn fwd_arg(r: &FwRule) -> Result<Option<(String, String)>, ()> {
    let fine_proto = |p: &str| matches!(p, "tcp" | "udp" | "sctp" | "dccp");
    if !r.rich.is_empty() {
        if r.rich.len() > 1024 || r.rich.chars().any(char::is_control) || !r.rich.starts_with("rule") {
            return Err(());
        }
        return Ok(Some(("rich-rule".into(), r.rich.clone())));
    }
    match (r.port.is_empty(), r.proto.is_empty()) {
        (true, true) => Ok(None),
        (false, false) if port_range(&r.port).is_some() && fine_proto(&r.proto) => Ok(Some(("port".into(), format!("{}/{}", r.port, r.proto)))),
        (false, true) if name_ok(&r.port) => Ok(Some(("service".into(), r.port.clone()))),
        (true, false) if name_ok(&r.proto) => Ok(Some(("protocol".into(), r.proto.clone()))),
        _ => Err(()),
    }
}

fn bindings_kept(now: &FirewallReport, saved: &FirewallReport) -> bool {
    let sorted = |v: &[String]| {
        let mut v = v.to_vec();
        v.sort();
        v
    };
    for s in &saved.bound {
        let live = now.bound.iter().find(|z| z.name == s.name);
        if s.ifaces.iter().any(|i| !live.is_some_and(|z| z.ifaces.contains(i))) {
            return false;
        }
        match live {
            Some(z) if z.target != s.target || sorted(&z.sources) != sorted(&s.sources) => return false,
            None if !s.sources.is_empty() => return false,
            _ => {}
        }
    }
    now.bound.iter().all(|z| z.sources.is_empty() || saved.bound.iter().any(|s| s.name == z.name))
}

fn entries(report: &FirewallReport, zones: &[String]) -> Option<std::collections::BTreeSet<(String, String, String)>> {
    let mut out = std::collections::BTreeSet::new();
    for r in report.rules.iter().filter(|r| zones.contains(&r.chain)) {
        if let Some((kind, val)) = fwd_arg(r).ok()? {
            out.insert((r.chain.clone(), kind, val));
        }
    }
    Some(out)
}

pub fn reload_undo(report: &FirewallReport, sudo: bool) -> Option<Vec<Vec<String>>> {
    if report.backend != "firewalld" || !guarded(report) {
        return None;
    }
    let saved = report.saved.as_deref()?;
    if !bindings_kept(report, saved) {
        return None;
    }
    let (now, after) = (entries(report, &report.zones)?, entries(saved, &report.zones)?);
    let mut out = Vec::new();
    for (zone, kind, val) in now.difference(&after) {
        out.push((zone, format!("--add-{kind}={val}")));
    }
    for (zone, kind, val) in after.difference(&now) {
        out.push((zone, format!("--remove-{kind}={val}")));
    }
    if out.iter().any(|(z, _)| !name_ok(z)) {
        return None;
    }
    let steps: Vec<Vec<String>> = out.into_iter().map(|(z, arg)| sudo_n(sudo, vec!["firewall-cmd".into(), format!("--zone={z}"), arg])).collect();
    (!steps.is_empty()).then_some(steps)
}

pub fn enable_tried(report: &FirewallReport) -> bool {
    report.state == "inactive" && report.readable && match report.backend.as_str() {
        "ufw" => report.boot == Some(false),
        "firewalld" => report.boot.is_some(),
        _ => false,
    }
}

pub fn fw_undo(kind: &str, req: &FwReq, report: &FirewallReport, conn: &Conn, sudo: bool, plan: &[Vec<String>]) -> Option<Vec<Vec<String>>> {
    let sudo = match conn.uid {
        Some(uid) => uid != 0,
        None => sudo,
    };
    let backend = report.backend.as_str();
    if backend != "ufw" && backend != "firewalld" {
        return None;
    }
    let out = match kind {
        "fw.add" if req.action == "deny" && guarded(report) => add_undo(req, report, plan)?,
        "fw.delete" if guarded(report) => delete_undo(req, report, plan)?,
        "fw.enable" => enable_undo(report, sudo, plan)?,
        "fw.reload" => reload_undo(report, sudo)?,
        _ => return None,
    };
    let marker = |s: &Vec<String>| s.len() == 1 && s[0] == OR_ELSE;
    if out.iter().any(|s| !marker(s) && s.iter().any(|w| w == ";" || w == OR_ELSE)) {
        return None;
    }
    (!out.is_empty()).then_some(out)
}

pub fn reboot_steps(how: &str, elevate: &str, conn: &Conn, sudo: bool) -> Result<Vec<Vec<String>>, &'static str> {
    let cmd = match how {
        "systemd" => words(&["systemctl", "reboot"]),
        "shutdown" => words(&["shutdown", "-r", "now"]),
        "reboot" => words(&["reboot"]),
        _ => return Err("bad_action"),
    };
    let root = match conn.uid {
        Some(uid) => uid == 0,
        None => !sudo,
    };
    if root {
        return Ok(vec![cmd]);
    }
    let mut out = words(&[if elevate == "doas" { "doas" } else { "sudo" }, "-n"]);
    out.extend(cmd);
    Ok(vec![out])
}

pub fn shown_plan(steps: &[Vec<String>]) -> String {
    steps.iter().map(|s| shown(s)).collect::<Vec<_>>().join(" && ")
}

pub fn run_args(steps: &[Vec<String>]) -> Vec<String> {
    let mut all = steps.to_vec();
    all.push(vec!["true".to_string()]);
    steps_args(&all)
}

pub fn reboot_result(status: Option<Option<u32>>) -> bool {
    match status {
        None => false,
        Some(None) => true,
        Some(Some(code)) => code == 0,
    }
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct PkgCommands {
    pub refresh: Option<String>,
    pub upgrade: Option<String>,
    pub one: Option<String>,
}

pub fn pkg_commands(manager: &str, elevate: &str) -> PkgCommands {
    let (refresh, upgrade, one): (Option<&str>, Option<&str>, Option<&str>) = match manager {
        "apt" => (Some("apt update"), Some("apt upgrade"), Some("apt install --only-upgrade")),
        "dnf" => (Some("dnf makecache"), Some("dnf upgrade"), Some("dnf upgrade")),
        "dnf5" => (Some("dnf5 makecache"), Some("dnf5 upgrade"), Some("dnf5 upgrade")),
        "yum" => (Some("yum makecache"), Some("yum update"), Some("yum update")),
        "tdnf" => (Some("tdnf makecache"), Some("tdnf upgrade"), Some("tdnf upgrade")),
        "zypper" => (Some("zypper refresh"), Some("zypper update"), Some("zypper update")),
        "pacman" => (None, Some("pacman -Syu"), None),
        "apk" => (Some("apk update"), Some("apk upgrade"), Some("apk upgrade")),
        "xbps" => (Some("xbps-install -S"), Some("xbps-install -Su"), Some("xbps-install -u")),
        "emerge" => (Some("emerge --sync"), Some("emerge --ask --update --deep --newuse @world"), Some("emerge --ask --oneshot --update")),
        "opkg" => (Some("opkg update"), None, Some("opkg upgrade")),
        "swupd" => (None, Some("swupd update"), None),
        "pkg" => (Some("pkg update"), Some("pkg upgrade"), Some("pkg upgrade")),
        _ => (None, None, None),
    };
    let lift = |c: &str| elevate_command(c, elevate);
    PkgCommands { refresh: refresh.map(lift), upgrade: upgrade.map(lift), one: one.map(String::from) }
}

pub fn elevate_command(command: &str, elevate: &str) -> String {
    match elevate {
        "root" => command.to_string(),
        "doas" => format!("doas {command}"),
        "none" => format!("su root -c '{command}'"),
        _ => format!("sudo {command}"),
    }
}

pub fn package_ok(name: &str) -> bool {
    !name.is_empty() && name.len() <= 200 && !name.starts_with('-') && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'+' | b':' | b'@' | b'/' | b'-'))
}

pub fn upgrade_one(manager: &str, elevate: &str, name: &str) -> Option<String> {
    let one = pkg_commands(manager, elevate).one?;
    package_ok(name).then(|| elevate_command(&format!("{one} {name}"), elevate))
}

pub fn firewall_command(allow: bool) -> &'static str {
    if allow { "sh -s" } else { "sh -s -- nosudo" }
}
