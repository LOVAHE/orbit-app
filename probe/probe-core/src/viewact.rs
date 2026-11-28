use crate::actions::unit_name;
use crate::safety::{sudo_n, validate_pid};
use serde::Serialize;

pub const STEPS: &[(&str, bool)] = &[
    ("proc.term", true),
    ("proc.kill", true),
    ("proc.renice", false),
    ("unit.start", false),
    ("unit.stop:access", true),
    ("unit.stop", true),
    ("unit.restart:access", true),
    ("unit.restart", false),
    ("unit.reload:access", true),
    ("unit.reload", false),
    ("ctn.start", false),
    ("ctn.stop", true),
    ("ctn.restart", false),
    ("pod.delete", true),
    ("work.restart", false),
    ("work.scale:0", true),
    ("work.scale", false),
    ("node.cordon", false),
    ("node.uncordon", false),
    ("node.drain", true),
    ("file.rm", true),
    ("file.rename", false),
    ("file.move", false),
    ("file.mkdir", false),
    ("file.touch", false),
    ("save.rename", false),
    ("save.copy", false),
    ("save.install", false),
    ("fw.add:allow", false),
    ("fw.add:deny", true),
    ("fw.add", true),
    ("fw.svc", false),
    ("fw.delete", true),
    ("fw.enable", false),
    ("fw.disable", true),
    ("fw.reload", false),
    ("host.reboot", true),
    ("mon.install", false),
    ("mon.update", false),
    ("mon.remove", true),
    ("pkg.refresh", false),
    ("pkg.upgrade", false),
    ("pkg.one", false),
    ("pkg.stop", true),
    ("site.reload", false),
    ("site.renew", false),
    ("log.vacuum", true),
    ("log.logrotate", true),
    ("port.stop", true),
    ("port.restart:access", true),
    ("port.restart", false),
    ("timer.run", false),
    ("timer.enable", false),
    ("timer.disable", true),
    ("zfs.snap", false),
    ("zfs.destroy", true),
    ("zfs.rollback", true),
    ("pool.scrub", false),
    ("pool.scrubstop", true),
    ("md.check", false),
];

pub fn two_taps(kind: &str, qual: &str) -> bool {
    let full = format!("{kind}:{qual}");
    STEPS.iter().find(|(k, _)| *k == full).or_else(|| STEPS.iter().find(|(k, _)| *k == kind)).map(|(_, two)| *two).unwrap_or(true)
}

pub const KINDS: &[&str] = &[
    "site.reload", "site.renew", "log.vacuum", "log.logrotate", "port.stop", "port.restart", "timer.run", "timer.enable", "timer.disable", "zfs.snap", "zfs.destroy", "zfs.rollback",
    "pool.scrub", "pool.scrubstop", "md.check", "work.scale", "node.cordon", "node.uncordon", "node.drain",
];

pub const UNIT_KINDS: &[&str] = &["unit.start", "unit.stop", "unit.restart", "unit.reload"];
pub const PROC_KINDS: &[&str] = &["proc.term", "proc.kill", "proc.renice"];
pub const AGE_SLACK: u64 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Ssh,
    Net,
}

pub fn access_unit(unit: &str) -> Option<Access> {
    let name = unit_name(unit)?;
    let stem = name.strip_suffix(".service").or_else(|| name.strip_suffix(".socket")).unwrap_or(name);
    let base = stem.split('@').next().unwrap_or(stem);
    match base {
        "ssh" | "sshd" | "dropbear" => Some(Access::Ssh),
        "networking" | "network" | "NetworkManager" | "systemd-networkd" | "wpa_supplicant" | "tailscaled" | "wg-quick" | "dhcpcd" | "ifup" | "iwd" | "connman" | "wicked" | "wickedd" | "netctl" | "openvpn" | "openvpn-client" | "openvpn-server" | "zerotier-one" => Some(Access::Net),
        _ => None,
    }
}

fn ssh_tested(unit: &str) -> bool {
    access_unit(unit) == Some(Access::Ssh) && unit_name(unit).is_some_and(|n| !n.starts_with("dropbear"))
}

pub fn ssh_listener(p: &Proc) -> bool {
    let daemon = |c: &str| c == "sshd" || c == "dropbear";
    p.door || (daemon(&p.comm) && p.ppid == Some(1) && p.pcomm != p.comm)
}

pub fn routed(kind: &str, a: &str, c: &str) -> bool {
    (UNIT_KINDS.contains(&kind) && access_unit(a).is_some()) || (PROC_KINDS.contains(&kind) && (!c.is_empty() || kind != "proc.renice"))
}

pub fn qualifier(kind: &str, a: &str, b: &str, t: &HostTools) -> &'static str {
    match kind {
        "work.scale" if b.rsplit_once(':').is_some_and(|(_, n)| replicas(n) == Some(0)) => "0",
        "unit.stop" | "unit.restart" | "unit.reload" if access_unit(a).is_some() => "access",
        "port.restart" if validate_pid(a).ok().and_then(|pid| t.procs.iter().find(|p| p.pid == pid)).is_some_and(|p| access_unit(&p.unit).is_some()) => "access",
        _ => "",
    }
}

pub const KUBE_KINDS: &[&str] = &["work.scale", "node.cordon", "node.uncordon", "node.drain"];

pub const VACUUM_TIME: &[&str] = &["2d", "7d", "30d"];
pub const VACUUM_SIZE: &[&str] = &["100M", "500M", "1G"];
pub const CADDYFILE: &str = "/etc/caddy/Caddyfile";
pub const LOGROTATE_CONF: &str = "/etc/logrotate.conf";
pub const DRAIN_SECS: u64 = 300;

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Proc {
    pub pid: u32,
    pub owner: Option<u32>,
    pub unit: String,
    pub start: Option<u64>,
    pub age: Option<u64>,
    pub ppid: Option<u32>,
    pub door: bool,
    pub comm: String,
    pub pcomm: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Acme {
    pub name: String,
    pub ecc: bool,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Md {
    pub name: String,
    pub action: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct HostTools {
    pub uid: Option<u32>,
    pub systemd: bool,
    pub bins: Vec<String>,
    pub units: Vec<String>,
    pub certbot: Vec<String>,
    pub acme: Vec<Acme>,
    pub acme_sh: String,
    pub files: Vec<String>,
    pub md: Vec<Md>,
    pub procs: Vec<Proc>,
    pub timers: Vec<(String, String)>,
    pub snaps: Vec<String>,
    pub sshd: String,
}

impl HostTools {
    pub fn has(&self, bin: &str) -> bool {
        self.bins.iter().any(|b| b == bin)
    }
    fn unit(&self, name: &str) -> bool {
        self.systemd && self.units.iter().any(|u| u == name)
    }
    fn file(&self, path: &str) -> bool {
        self.files.iter().any(|f| f == path)
    }
    fn root(&self, sudo: bool) -> bool {
        match self.uid {
            Some(uid) => uid == 0,
            None => !sudo,
        }
    }
}

fn cert_name_ok(name: &str) -> bool {
    !name.is_empty() && name.len() <= 253 && !name.starts_with(['-', '.']) && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn acme_path_ok(path: &str) -> bool {
    path.starts_with('/') && path.ends_with("/.acme.sh/acme.sh") && path.len() <= 512 && !path.contains("/../") && path.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'_' | b'-' | b'@' | b'+'))
}

fn comm_ok(c: &str) -> bool {
    !c.is_empty() && c.len() <= 64 && c.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'@' | b':' | b'+' | b'-'))
}

fn proc_line_ok(line: &str) -> bool {
    let w: Vec<&str> = line.split(' ').collect();
    let num = |x: &str| x == "-" || (!x.is_empty() && x.len() <= 20 && x.bytes().all(|b| b.is_ascii_digit()));
    w.len() == 10 && w[0] == "proc" && num(w[1]) && w[1] != "-" && num(w[2]) && num(w[4]) && num(w[5]) && num(w[6]) && matches!(w[7], "0" | "1") && comm_ok(w[8]) && comm_ok(w[9])
}

pub fn parse_tools(text: &str) -> HostTools {
    let mut t = HostTools::default();
    let mut seen_proc = false;
    for line in text.lines() {
        if line.starts_with("proc ") {
            seen_proc = true;
            if !proc_line_ok(line) {
                continue;
            }
        }
        let mut w = line.split_whitespace();
        match (w.next(), w.next(), w.next(), w.next()) {
            (Some("uid"), Some(u), _, _) => t.uid = u.parse().ok(),
            (Some("systemd"), None, _, _) => t.systemd = true,
            (Some("bin"), Some(b), None, _) => t.bins.push(b.to_string()),
            (Some("unit"), Some(u), None, _) if unit_name(u).is_some() => t.units.push(u.to_string()),
            (Some("certbot"), Some(n), None, _) if cert_name_ok(n) => t.certbot.push(n.to_string()),
            (Some("acme"), Some(n), Some(e), None) if cert_name_ok(n) => t.acme.push(Acme { name: n.to_string(), ecc: e == "ecc" }),
            (Some("acmesh"), Some(p), None, _) if acme_path_ok(p) => t.acme_sh = p.to_string(),
            (Some("file"), Some(f), None, _) if f == CADDYFILE || f == LOGROTATE_CONF => t.files.push(f.to_string()),
            (Some("md"), Some(n), a, None) if md_ok(n) => t.md.push(Md { name: n.to_string(), action: a.unwrap_or("").to_string() }),
            (Some("proc"), Some(p), Some(o), Some(u)) => {
                if let Ok(pid) = validate_pid(p) {
                    let unit = if u != "-" && u.ends_with(".service") && unit_name(u).is_some() { u.to_string() } else { String::new() };
                    let start = w.next().and_then(|s| s.parse().ok());
                    let age = w.next().and_then(|s| s.parse().ok());
                    let ppid = w.next().and_then(|s| s.parse().ok());
                    let door = w.next() == Some("1");
                    let comm = w.next().filter(|c| *c != "-").unwrap_or("").to_string();
                    let pcomm = w.next().filter(|c| *c != "-").unwrap_or("").to_string();
                    t.procs.push(Proc { pid, owner: o.parse().ok(), unit, start, age, ppid, door, comm, pcomm });
                }
            }
            (Some("sshd"), Some(p), None, _) if !seen_proc && t.sshd.is_empty() && p.starts_with('/') && p.len() <= 256 && p.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'_' | b'-')) => t.sshd = p.to_string(),
            (Some("timer"), Some(n), Some(s), None) if unit_name(n).is_some() && unit_name(s).is_some() => t.timers.push((n.to_string(), s.to_string())),
            (Some("snap"), Some(s), None, _) if snap_ok(s) => t.snaps.push(s.to_string()),
            _ => {}
        }
    }
    t
}

pub fn dataset_ok(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 200
        && !name.starts_with(['-', '/', '.'])
        && !name.ends_with('/')
        && !name.contains("//")
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b':' | b'-' | b'/'))
        && name.split('/').all(|p| p != "." && p != "..")
}

pub fn snap_name_ok(name: &str) -> bool {
    !name.is_empty() && name.len() <= 64 && !name.starts_with(['-', '.']) && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b':' | b'-'))
}

pub fn snap_ok(full: &str) -> bool {
    match full.split_once('@') {
        Some((ds, snap)) => dataset_ok(ds) && snap_name_ok(snap),
        None => false,
    }
}

pub fn pool_ok(name: &str) -> bool {
    !name.is_empty() && name.len() <= 200 && name.as_bytes()[0].is_ascii_alphabetic() && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b':' | b'-'))
}

pub fn md_ok(name: &str) -> bool {
    let digits = name.strip_prefix("md").unwrap_or("");
    !digits.is_empty() && digits.len() <= 4 && digits.bytes().all(|b| b.is_ascii_digit())
}

fn kube_name(name: &str) -> Option<&str> {
    let fine = !name.is_empty() && name.len() <= 253 && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.') && name.as_bytes()[0].is_ascii_alphanumeric();
    fine.then_some(name)
}

fn kube_tool(c: &str) -> Option<Vec<String>> {
    let words: &[&str] = match c {
        "kubectl" => &["kubectl"],
        "k3s kubectl" => &["k3s", "kubectl"],
        "microk8s kubectl" => &["microk8s", "kubectl"],
        _ => return None,
    };
    Some(words.iter().map(|w| w.to_string()).collect())
}

pub fn replicas(text: &str) -> Option<u32> {
    let fine = !text.is_empty() && text.len() <= 3 && text.bytes().all(|b| b.is_ascii_digit()) && (text == "0" || !text.starts_with('0'));
    fine.then(|| text.parse().ok()).flatten()
}

fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|w| w.to_string()).collect()
}

pub fn kube_steps(kind: &str, a: &str, b: &str, c: &str, sudo: bool) -> Result<Vec<Vec<String>>, &'static str> {
    let mut cmd = kube_tool(c).ok_or("bad_action")?;
    match kind {
        "work.scale" => {
            let ns = kube_name(a).ok_or("bad_name")?;
            let (target, n) = b.rsplit_once(':').ok_or("bad_value")?;
            let n = replicas(n).ok_or("bad_value")?;
            let (res, name) = target.split_once('/').ok_or("bad_name")?;
            if res != "deployment" && res != "statefulset" {
                return Err("bad_action");
            }
            kube_name(name).ok_or("bad_name")?;
            cmd.extend(["scale".to_string(), target.to_string(), format!("--replicas={n}"), "-n".to_string(), ns.to_string()]);
        }
        "node.cordon" | "node.uncordon" => {
            cmd.extend([kind[5..].to_string(), kube_name(a).ok_or("bad_name")?.to_string()]);
        }
        "node.drain" => {
            cmd.extend(["drain".to_string(), kube_name(a).ok_or("bad_name")?.to_string(), "--ignore-daemonsets".to_string(), "--delete-emptydir-data".to_string(), format!("--timeout={DRAIN_SECS}s")]);
        }
        _ => return Err("bad_action"),
    }
    Ok(vec![sudo_n(sudo, cmd)])
}

pub fn stdin_for(kind: &str) -> &'static str {
    match kind {
        "md.check" => "check\n",
        _ => "",
    }
}

pub fn secs_for(kind: &str) -> u64 {
    match kind {
        "node.drain" => DRAIN_SECS + 30,
        "site.renew" => 300,
        "log.logrotate" | "log.vacuum" => 120,
        _ => 90,
    }
}

pub fn reads(kind: &str, a: &str) -> Vec<String> {
    match kind {
        "port.stop" | "port.restart" | "proc.term" | "proc.kill" | "proc.renice" if validate_pid(a).is_ok() => vec!["pid".into(), a.into()],
        "timer.run" if unit_name(a).is_some() => vec!["timer".into(), a.into()],
        "zfs.destroy" | "zfs.rollback" => vec!["snaps".into()],
        _ => Vec::new(),
    }
}

pub fn plan(kind: &str, a: &str, b: &str, c: &str, sudo: bool, t: &HostTools) -> Result<Vec<Vec<String>>, &'static str> {
    if KUBE_KINDS.contains(&kind) {
        return kube_steps(kind, a, b, c, sudo);
    }
    let up = !t.root(sudo);
    let systemctl = |verb: &str, unit: &str| sudo_n(up, words(&["systemctl", verb, unit]));
    let guard = |verb: &str, unit: &str| -> Result<Vec<Vec<String>>, &'static str> {
        match access_unit(unit) {
            Some(Access::Ssh) if verb == "stop" => Err("ssh_lockout"),
            Some(Access::Ssh) if (verb == "restart" || verb == "reload") && ssh_tested(unit) => {
                if t.sshd.is_empty() {
                    return Err("absent");
                }
                Ok(vec![sudo_n(up, vec![t.sshd.clone(), "-t".into()]), systemctl(verb, unit)])
            }
            _ => Ok(vec![systemctl(verb, unit)]),
        }
    };
    match kind {
        "unit.start" | "unit.stop" | "unit.restart" | "unit.reload" => {
            let unit = unit_name(a).ok_or("bad_name")?;
            if !t.systemd {
                return Err("absent");
            }
            guard(&kind[5..], unit)
        }
        "proc.term" | "proc.kill" | "proc.renice" => {
            let pid = validate_pid(a).ok().filter(|p| *p > 1).ok_or("bad_action")?;
            let p = t.procs.iter().find(|p| p.pid == pid).ok_or("act_gone")?;
            if !c.is_empty() || kind == "proc.renice" {
                let want: u64 = c.parse().map_err(|_| "bad_value")?;
                if !p.age.is_some_and(|age| age.abs_diff(want) <= AGE_SLACK) {
                    return Err("act_gone");
                }
            }
            if kind != "proc.renice" && ssh_listener(p) {
                return Err("ssh_lockout");
            }
            crate::actions::build_action(kind, a, b, "", sudo).map(|w| vec![w]).ok_or("bad_action")
        }
        "site.reload" => match a {
            "nginx" => {
                if !t.has("nginx") {
                    return Err("absent");
                }
                let reload = if t.unit("nginx") { systemctl("reload", "nginx") } else { sudo_n(up, words(&["nginx", "-s", "reload"])) };
                Ok(vec![sudo_n(up, words(&["nginx", "-t"])), reload])
            }
            "apache" => {
                let ctl = if t.has("apachectl") {
                    "apachectl"
                } else if t.has("apache2ctl") {
                    "apache2ctl"
                } else {
                    return Err("absent");
                };
                let reload = match ["apache2", "httpd"].into_iter().find(|u| t.unit(u)) {
                    Some(u) => systemctl("reload", u),
                    None => sudo_n(up, words(&[ctl, "graceful"])),
                };
                Ok(vec![sudo_n(up, words(&[ctl, "configtest"])), reload])
            }
            "caddy" => {
                if !t.has("caddy") || !t.file(CADDYFILE) {
                    return Err("absent");
                }
                let reload = if t.unit("caddy") { systemctl("reload", "caddy") } else { sudo_n(up, words(&["caddy", "reload", "--config", CADDYFILE])) };
                Ok(vec![sudo_n(up, words(&["caddy", "validate", "--config", CADDYFILE])), reload])
            }
            _ => Err("bad_action"),
        },
        "site.renew" => match c {
            "certbot" => {
                if !t.has("certbot") {
                    return Err("absent");
                }
                if a.is_empty() {
                    return Ok(vec![sudo_n(up, words(&["certbot", "renew", "--non-interactive"]))]);
                }
                if !t.certbot.iter().any(|n| n == a) {
                    return Err("act_gone");
                }
                Ok(vec![sudo_n(up, words(&["certbot", "renew", "--non-interactive", "--cert-name", a]))])
            }
            "acme.sh" => {
                if t.acme_sh.is_empty() {
                    return Err("absent");
                }
                if a.is_empty() {
                    return Ok(vec![words(&[&t.acme_sh, "--cron"])]);
                }
                let cert = t.acme.iter().find(|x| x.name == a).ok_or("act_gone")?;
                let mut cmd = words(&[&t.acme_sh, "--renew", "-d", a]);
                if cert.ecc {
                    cmd.push("--ecc".into());
                }
                Ok(vec![cmd])
            }
            _ => Err("bad_action"),
        },
        "log.vacuum" => {
            if !t.has("journalctl") {
                return Err("absent");
            }
            let arg = match a {
                "time" if VACUUM_TIME.contains(&b) => format!("--vacuum-time={b}"),
                "size" if VACUUM_SIZE.contains(&b) => format!("--vacuum-size={b}"),
                _ => return Err("bad_value"),
            };
            Ok(vec![sudo_n(up, words(&["journalctl", "--rotate"])), sudo_n(up, vec!["journalctl".into(), arg])])
        }
        "log.logrotate" => {
            if !t.has("logrotate") || !t.file(LOGROTATE_CONF) {
                return Err("absent");
            }
            Ok(vec![sudo_n(up, words(&["logrotate", "-f", LOGROTATE_CONF]))])
        }
        "port.stop" | "port.restart" => {
            let pid = validate_pid(a).ok().filter(|p| *p > 1).ok_or("bad_action")?;
            let p = t.procs.iter().find(|p| p.pid == pid).ok_or("act_gone")?;
            if p.start.is_none() || p.start.map(|s| s.to_string()).as_deref() != Some(b) {
                return Err("act_gone");
            }
            if kind == "port.stop" && ssh_listener(p) {
                return Err("ssh_lockout");
            }
            if !p.unit.is_empty() {
                return guard(if kind == "port.stop" { "stop" } else { "restart" }, &p.unit);
            }
            if kind == "port.restart" {
                return Err("no_unit");
            }
            let mine = t.uid.is_some() && p.owner == t.uid;
            Ok(vec![sudo_n(up && !mine, vec!["kill".into(), "-TERM".into(), pid.to_string()])])
        }
        "timer.run" => {
            let timer = unit_name(a).filter(|n| n.ends_with(".timer")).ok_or("bad_name")?;
            if !t.systemd {
                return Err("absent");
            }
            let (_, service) = t.timers.iter().find(|(n, _)| n == timer).ok_or("act_gone")?;
            if service.is_empty() || !service.ends_with(".service") {
                return Err("act_gone");
            }
            Ok(vec![sudo_n(up, words(&["systemctl", "start", "--no-block", service]))])
        }
        "timer.enable" | "timer.disable" => {
            let timer = unit_name(a).filter(|n| n.ends_with(".timer")).ok_or("bad_name")?;
            if !t.systemd {
                return Err("absent");
            }
            Ok(vec![sudo_n(up, words(&["systemctl", &kind[6..], "--now", timer]))])
        }
        "zfs.snap" => {
            if !t.has("zfs") {
                return Err("absent");
            }
            if !dataset_ok(a) {
                return Err("bad_name");
            }
            if !snap_name_ok(b) {
                return Err("bad_snap");
            }
            Ok(vec![sudo_n(up, vec!["zfs".into(), "snapshot".into(), format!("{a}@{b}")])])
        }
        "zfs.destroy" | "zfs.rollback" => {
            if !t.has("zfs") {
                return Err("absent");
            }
            if !snap_ok(a) {
                return Err("bad_name");
            }
            if !t.snaps.iter().any(|s| s == a) {
                return Err("act_gone");
            }
            Ok(vec![sudo_n(up, words(&["zfs", &kind[4..], a]))])
        }
        "pool.scrub" | "pool.scrubstop" => {
            if !t.has("zpool") {
                return Err("absent");
            }
            if !pool_ok(a) {
                return Err("bad_name");
            }
            let mut cmd = words(&["zpool", "scrub"]);
            if kind == "pool.scrubstop" {
                cmd.push("-s".into());
            }
            cmd.push(a.into());
            Ok(vec![sudo_n(up, cmd)])
        }
        "md.check" => {
            if !md_ok(a) {
                return Err("bad_name");
            }
            let md = t.md.iter().find(|m| m.name == a).ok_or("act_gone")?;
            if md.action != "idle" {
                return Err("md_busy");
            }
            Ok(vec![sudo_n(up, vec!["tee".into(), format!("/sys/block/{a}/md/sync_action")])])
        }
        _ => Err("bad_action"),
    }
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct PkgRuns {
    pub refresh: Option<String>,
    pub upgrade: Option<String>,
    pub one: Option<String>,
}

pub fn pkg_runs(manager: &str, elevate: &str) -> PkgRuns {
    let (refresh, upgrade, one): (Option<&str>, Option<&str>, Option<&str>) = match manager {
        "apt" => (
            Some("env DEBIAN_FRONTEND=noninteractive apt-get --no-remove update"),
            Some("env DEBIAN_FRONTEND=noninteractive apt-get -y --no-remove -o Dpkg::Options::=--force-confdef -o Dpkg::Options::=--force-confold upgrade"),
            Some("env DEBIAN_FRONTEND=noninteractive apt-get -y --no-remove -o Dpkg::Options::=--force-confdef -o Dpkg::Options::=--force-confold install --only-upgrade"),
        ),
        "dnf" => (Some("dnf -y makecache"), Some("dnf -y upgrade"), Some("dnf -y upgrade")),
        "dnf5" => (Some("dnf5 -y makecache"), Some("dnf5 -y upgrade"), Some("dnf5 -y upgrade")),
        "yum" => (Some("yum -y makecache"), Some("yum -y update"), Some("yum -y update")),
        "tdnf" => (Some("tdnf -y makecache"), Some("tdnf -y upgrade"), Some("tdnf -y upgrade")),
        "zypper" => (Some("zypper --non-interactive refresh"), Some("zypper --non-interactive update"), Some("zypper --non-interactive update")),
        "apk" => (Some("apk update"), Some("apk upgrade"), Some("apk upgrade")),
        "xbps" => (Some("xbps-install -S"), None, None),
        "opkg" => (Some("opkg update"), None, Some("opkg upgrade")),
        "swupd" => (None, Some("swupd update"), None),
        "pkg" => (Some("pkg update"), None, None),
        _ => (None, None, None),
    };
    let lift = |c: &str| batch_command(c, elevate);
    PkgRuns { refresh: refresh.and_then(lift), upgrade: upgrade.and_then(lift), one: one.filter(|_| batch_command("", elevate).is_some()).map(String::from) }
}

pub fn batch_command(command: &str, elevate: &str) -> Option<String> {
    match elevate {
        "root" => Some(command.to_string()),
        "doas" => Some(format!("doas -n {command}")),
        "sudo" => Some(format!("sudo -n {command}")),
        _ => None,
    }
}

pub fn run_one(manager: &str, elevate: &str, name: &str) -> Option<String> {
    let one = pkg_runs(manager, elevate).one?;
    crate::hostact::package_ok(name).then(|| batch_command(&format!("{one} {name}"), elevate)).flatten()
}
