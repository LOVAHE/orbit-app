use crate::frame::RawFrame;
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Upgrade {
    pub name: String,
    pub version: String,
    pub from: String,
    pub security: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub command: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub run: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct SecurityReport {
    pub sshd_readable: bool,
    pub password_login: Option<bool>,
    pub root_login: Option<String>,
    pub ssh_ports: Vec<u16>,
    pub apt: bool,
    pub upgrades: Vec<Upgrade>,
    pub reboot: bool,
    pub auto_upgrades: Option<bool>,
    pub apt_updated: Option<u64>,
    pub fail2ban: Option<bool>,
    pub manager: Option<String>,
    pub updates_error: Option<String>,
    pub elevate: Option<String>,
    pub reboot_with: String,
    pub refresh_command: Option<String>,
    pub upgrade_command: Option<String>,
    pub refresh_run: Option<String>,
    pub upgrade_run: Option<String>,
}

pub fn parse_security(frame: &RawFrame) -> SecurityReport {
    let mut report = SecurityReport::default();
    if let Some(conf) = frame.sections.get("sec.sshd") {
        report.sshd_readable = true;
        let mut password = None;
        let mut root = None;
        for line in conf.lines() {
            let mut words = line.split(|c: char| c.is_whitespace() || c == '=').filter(|w| !w.is_empty());
            let Some(key) = words.next() else { continue };
            if key.starts_with('#') {
                continue;
            }
            let key = key.to_ascii_lowercase();
            if key == "match" {
                break;
            }
            let value = words.next().unwrap_or("").trim_matches('"').to_ascii_lowercase();
            match key.as_str() {
                "passwordauthentication" if password.is_none() => password = Some(value != "no"),
                "permitrootlogin" if root.is_none() => root = Some(value),
                "port" => {
                    if let Ok(port) = value.parse() {
                        report.ssh_ports.push(port);
                    }
                }
                _ => {}
            }
        }
        report.password_login = Some(password.unwrap_or(true));
        report.root_login = Some(root.unwrap_or_else(|| "prohibit-password".to_string()));
        if report.ssh_ports.is_empty() {
            report.ssh_ports.push(22);
        }
    }
    if let Some(list) = frame.sections.get("sec.apt") {
        report.apt = true;
        for line in list.lines() {
            let Some((head, rest)) = line.split_once(' ') else { continue };
            let Some((name, suites)) = head.split_once('/') else { continue };
            report.upgrades.push(Upgrade {
                name: name.to_string(),
                version: rest.split_whitespace().next().unwrap_or("").to_string(),
                from: rest.split("upgradable from: ").nth(1).unwrap_or("").trim_end_matches(']').to_string(),
                security: suites.contains("security"),
                command: String::new(),
                run: String::new(),
            });
        }
    }
    for line in frame.sections.get("sec.meta").map(String::as_str).unwrap_or("").lines() {
        match line.split_once('=') {
            Some(("reboot", v)) => report.reboot = v == "1",
            Some(("auto", v)) => report.auto_upgrades = Some(v == "1"),
            Some(("apt_updated", v)) => report.apt_updated = v.trim().parse().ok(),
            Some(("fail2ban", v)) => report.fail2ban = Some(v.trim() == "active"),
            Some(("manager", v)) if !v.trim().is_empty() => report.manager = Some(v.trim().to_string()),
            Some(("elevate", v)) if matches!(v.trim(), "root" | "sudo" | "doas" | "none") => report.elevate = Some(v.trim().to_string()),
            Some(("init", v)) if v.trim() == "systemd" => report.reboot_with = "systemd".to_string(),
            Some(("init", v)) if v.trim() == "reboot" => report.reboot_with = "reboot".to_string(),
            _ => {}
        }
    }
    if report.manager.is_none() && report.apt {
        report.manager = Some("apt".to_string());
    }
    if let Some(list) = frame.sections.get("sec.updates") {
        report.apt = true;
        let section = |name: &str| frame.sections.get(name).map(String::as_str).unwrap_or("");
        report.upgrades = match report.manager.as_deref() {
            Some("dnf5") => dnf5_upgrades(list, section("sec.updinfo"), section("sec.installed")),
            Some("tdnf") => tdnf_upgrades(list, section("sec.updinfo"), section("sec.installed")),
            Some("apk") => apk_upgrades(list),
            Some("xbps") => xbps_upgrades(list, section("sec.installed")),
            Some("emerge") => emerge_upgrades(list),
            _ => arrow_upgrades(list),
        };
    }
    report.updates_error = frame.errors.get("sec.updates").map(|e| e.trim().to_string());
    report.upgrades.sort_by(|a, b| b.security.cmp(&a.security).then_with(|| a.name.cmp(&b.name)));
    if report.reboot_with.is_empty() {
        report.reboot_with = "shutdown".to_string();
    }
    if let (Some(manager), Some(elevate)) = (report.manager.clone(), report.elevate.clone()) {
        let cmds = crate::hostact::pkg_commands(&manager, &elevate);
        report.refresh_command = cmds.refresh;
        report.upgrade_command = cmds.upgrade;
        let runs = crate::viewact::pkg_runs(&manager, &elevate);
        report.refresh_run = runs.refresh;
        report.upgrade_run = runs.upgrade;
        for u in report.upgrades.iter_mut() {
            u.command = crate::hostact::upgrade_one(&manager, &elevate, &u.name).unwrap_or_default();
            u.run = crate::viewact::run_one(&manager, &elevate, &u.name).unwrap_or_default();
        }
    }
    report
}

fn upgrade(name: &str, from: &str, version: &str, security: bool) -> Upgrade {
    Upgrade { name: name.to_string(), version: version.to_string(), from: from.to_string(), security, command: String::new(), run: String::new() }
}

fn arrow_upgrades(list: &str) -> Vec<Upgrade> {
    list.lines()
        .filter_map(|line| {
            let words: Vec<&str> = line.split_whitespace().collect();
            match words.as_slice() {
                [name, from, "->", version, rest @ ..] => Some(upgrade(name, from, version, rest.contains(&"[security]"))),
                _ => None,
            }
        })
        .collect()
}

fn dnf5_rows(list: &str) -> Vec<(&str, &str)> {
    list.lines()
        .filter_map(|line| match line.split_whitespace().collect::<Vec<_>>().as_slice() {
            [nevra, version, _repo] if nevra.contains('.') => Some((*nevra, *version)),
            _ => None,
        })
        .collect()
}

fn dnf5_upgrades(list: &str, security: &str, installed: &str) -> Vec<Upgrade> {
    let secure: HashSet<&str> = dnf5_rows(security).into_iter().map(|(n, _)| n).collect();
    let mut have: HashMap<&str, &str> = HashMap::new();
    for line in installed.lines() {
        if let Some((nevra, evr)) = line.split_once(' ') {
            have.insert(nevra, evr.trim());
            if let Some((name, _)) = nevra.rsplit_once('.') {
                have.entry(name).or_insert(evr.trim());
            }
        }
    }
    dnf5_rows(list)
        .into_iter()
        .map(|(nevra, version)| {
            let name = nevra.rsplit_once('.').map_or(nevra, |(n, _)| n);
            let from = have.get(nevra).or_else(|| have.get(name)).copied().unwrap_or("");
            upgrade(name, from, version, secure.contains(nevra))
        })
        .collect()
}

fn json_rows(text: &str) -> Vec<Value> {
    serde_json::from_str::<Value>(text.trim()).ok().and_then(|v| v.as_array().cloned()).unwrap_or_default()
}

fn field<'a>(row: &'a Value, key: &str) -> &'a str {
    row.get(key).and_then(Value::as_str).unwrap_or("")
}

fn tdnf_upgrades(list: &str, security: &str, installed: &str) -> Vec<Upgrade> {
    let installed = json_rows(installed);
    let have: HashMap<(&str, &str), &str> = installed.iter().map(|r| ((field(r, "Name"), field(r, "Arch")), field(r, "Evr"))).collect();
    let advisories = json_rows(security);
    let secure: HashSet<&str> = advisories
        .iter()
        .filter(|a| field(a, "Type").eq_ignore_ascii_case("security"))
        .flat_map(|a| a.get("Packages").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str))
        .collect();
    json_rows(list)
        .iter()
        .map(|r| {
            let (name, arch, evr) = (field(r, "Name"), field(r, "Arch"), field(r, "Evr"));
            let file = format!("{name}-{}.{arch}.rpm", evr.split_once(':').map_or(evr, |(_, v)| v));
            let from = have.get(&(name, arch)).copied().unwrap_or("");
            upgrade(name, from, evr, secure.contains(file.as_str()))
        })
        .collect()
}

fn split_pkgver(pkgver: &str, sep: char) -> Option<(&str, &str)> {
    let mut cut = None;
    let mut fallback = None;
    for (i, c) in pkgver.char_indices() {
        if c == sep && pkgver[i + 1..].starts_with(|c: char| c.is_ascii_digit()) {
            fallback = Some(i);
            if pkgver[i + 1..].contains(|c: char| c == '-' || c == '_') {
                cut = Some(i);
            }
        }
    }
    let i = cut.or(fallback)?;
    Some((&pkgver[..i], &pkgver[i + 1..]))
}

fn apk_upgrades(list: &str) -> Vec<Upgrade> {
    list.lines()
        .filter_map(|line| {
            let words: Vec<&str> = line.split_whitespace().collect();
            match words.as_slice() {
                [pkgver, "<", version, ..] => {
                    let (name, from) = split_pkgver(pkgver, '-')?;
                    Some(upgrade(name, from, version, false))
                }
                _ => None,
            }
        })
        .collect()
}

fn xbps_upgrades(list: &str, installed: &str) -> Vec<Upgrade> {
    let have: HashMap<&str, &str> = installed
        .lines()
        .filter_map(|line| line.split_whitespace().find_map(|w| split_pkgver(w, '-')))
        .collect();
    list.lines()
        .filter_map(|line| {
            let words: Vec<&str> = line.split_whitespace().collect();
            match words.as_slice() {
                [pkgver, "update", ..] => {
                    let (name, version) = split_pkgver(pkgver, '-')?;
                    Some(upgrade(name, have.get(name).copied().unwrap_or(""), version, false))
                }
                _ => None,
            }
        })
        .collect()
}

fn emerge_upgrades(list: &str) -> Vec<Upgrade> {
    list.lines()
        .filter_map(|line| {
            let (flags, rest) = line.strip_prefix('[')?.split_once(']')?;
            let mut flags = flags.split_whitespace();
            flags.next()?;
            if !flags.any(|f| f.contains('U') && !f.contains('D')) {
                return None;
            }
            let mut words = rest.split_whitespace();
            let atom = words.next()?;
            let atom = atom.split("::").next().unwrap_or(atom);
            let (name, version) = split_pkgver(atom, '-')?;
            let from = words.next().filter(|w| w.starts_with('[')).map_or("", |w| w.trim_matches(|c| c == '[' || c == ']').split("::").next().unwrap_or(""));
            Some(upgrade(name, from, version, false))
        })
        .collect()
}
