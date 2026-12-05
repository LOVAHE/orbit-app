use crate::frame::{parse_frames, RawFrame};
use crate::model::{Availability, AvailabilityState, BtrfsFs, LvmInfo, LvmLv, LvmPv, LvmVg, PowerSensor, RootReadInfo, RootReadItem, SmartInfo, Snapshot};
use crate::topology::{jstr, ju64, report};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

pub const SCRIPT: &str = include_str!("../../scripts/ondemand/rootread.sh");
pub const SCRIPT_SHA256: &str = "365c5ba0c95707260dcbc3a33f2ee3b93f7b899c74024bf8a4bee08d83de51f5";
pub const EVERY_SECS: u64 = 300;
pub const STOP_SECS: u64 = 3600;
pub const TIMEOUT_SECS: u64 = 150;
pub const MAX_OUTPUT: usize = 4 * 1024 * 1024;
pub const ASLEEP_RC: i32 = 7;
pub const UNCHECKED_RC: i32 = 9;
pub const IDS: [&str; 4] = ["sensors.rapl", "storage.smart", "storage.lvm", "storage.btrfs"];

pub fn script_hash(text: &str) -> String {
    Sha256::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

pub fn script() -> Option<&'static str> {
    (script_hash(SCRIPT) == SCRIPT_SHA256).then_some(SCRIPT)
}

pub fn steps(as_root: bool) -> Vec<Vec<String>> {
    let words: &[&str] = if as_root { &["sh", "-s"] } else { &["sudo", "-n", "sh", "-s"] };
    vec![words.iter().map(|w| w.to_string()).collect()]
}

pub fn command(steps: &[Vec<String>]) -> Option<String> {
    match steps {
        [one] if one == &steps_of(true) => Some("sh -c 'LC_ALL=C LANG=C exec sh -s 2>&1'".to_string()),
        [one] if one == &steps_of(false) => Some("sh -c 'LC_ALL=C LANG=C exec sudo -n sh -s 2>&1'".to_string()),
        _ => None,
    }
}

fn steps_of(as_root: bool) -> Vec<String> {
    steps(as_root).remove(0)
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Frame(RawFrame),
    Stop(&'static str, String),
    Fail(&'static str),
}

impl Outcome {
    pub fn stops(&self) -> bool {
        matches!(self, Outcome::Stop(..))
    }
}

pub fn classify(out: &[u8], status: Option<u32>, sudo: bool) -> Outcome {
    let text = String::from_utf8_lossy(out);
    if let Some(f) = parse_frames(&text).into_iter().next() {
        return Outcome::Frame(f);
    }
    if !sudo {
        return Outcome::Fail("failed");
    }
    let first: String = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").chars().filter(|c| !c.is_control()).take(200).collect();
    let low = text.to_ascii_lowercase();
    if ["password is required", "terminal is required", "askpass", "no tty present"].iter().any(|k| low.contains(k)) {
        return Outcome::Stop("password", first);
    }
    if ["sudoers", "not allowed", "may not run sudo", "must have a tty"].iter().any(|k| low.contains(k)) {
        return Outcome::Stop("refused", first);
    }
    if status == Some(127) || (low.contains("sudo") && low.contains("not found")) {
        return Outcome::Stop("nosudo", first);
    }
    Outcome::Fail("failed")
}

#[derive(Debug, Clone, Default)]
pub struct Pace {
    last: Option<Instant>,
    busy: Option<Instant>,
    stop_until: Option<Instant>,
}

impl Pace {
    pub fn claim(&mut self, now: Instant, every: Duration) -> Result<(), Duration> {
        if let Some(b) = self.busy {
            let held = Duration::from_secs(TIMEOUT_SECS + 30);
            if now < b + held {
                return Err(b + held - now);
            }
        }
        if let Some(s) = self.stop_until {
            if now < s {
                return Err(s - now);
            }
        }
        if let Some(l) = self.last {
            if now < l + every {
                return Err(l + every - now);
            }
        }
        self.last = Some(now);
        self.busy = Some(now);
        Ok(())
    }

    pub fn done(&mut self, now: Instant, stop: bool) {
        self.busy = None;
        self.stop_until = stop.then(|| now + Duration::from_secs(STOP_SECS));
    }

    pub fn clear_stop(&mut self) {
        self.stop_until = None;
    }

    pub fn release(&mut self) {
        self.busy = None;
    }

    pub fn stopped(&self, now: Instant) -> bool {
        self.stop_until.is_some_and(|s| now < s)
    }

    pub fn idle_for(&self, now: Instant) -> Duration {
        match (self.busy, self.last) {
            (Some(_), _) => Duration::ZERO,
            (None, Some(l)) => now.saturating_duration_since(l),
            (None, None) => Duration::MAX,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Zone {
    pub id: String,
    pub name: String,
    pub energy: u64,
    pub max: u64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Pass {
    pub watts: Vec<PowerSensor>,
    pub smart: Vec<(String, SmartInfo)>,
    pub lvm: Option<LvmInfo>,
    pub btrfs: Vec<BtrfsFs>,
    pub items: BTreeMap<String, String>,
}

fn body(text: &str) -> (Option<i32>, String) {
    let lines: Vec<&str> = text.lines().collect();
    let Some(last) = lines.iter().rposition(|l| !l.trim().is_empty()) else { return (None, String::new()) };
    match lines[last].trim().strip_prefix("#@rc ") {
        Some(v) => (v.trim().parse().ok(), lines[..last].iter().map(|l| format!("{l}\n")).collect()),
        None => (None, text.to_string()),
    }
}

fn fail_code(rcs: &[Option<i32>]) -> &'static str {
    if rcs.iter().any(|r| *r == Some(124)) {
        "timeout"
    } else {
        "failed"
    }
}

pub fn parse_rapl(text: &str) -> Vec<(Option<f64>, Vec<Zone>)> {
    let mut rounds: Vec<(Option<f64>, Vec<Zone>)> = Vec::new();
    for line in text.lines() {
        let mut w = line.split_whitespace();
        match w.next() {
            Some("round") => rounds.push((None, Vec::new())),
            Some("at") => rounds.push((w.next().and_then(|v| v.parse().ok()), Vec::new())),
            Some("zone") => {
                let Some(round) = rounds.last_mut() else { continue };
                let (Some(id), Some(e), Some(m)) = (w.next(), w.next(), w.next()) else { continue };
                let (Ok(energy), Ok(max)) = (e.parse::<u64>(), m.parse::<u64>()) else { continue };
                let name = w.collect::<Vec<_>>().join(" ");
                round.1.push(Zone { id: id.to_string(), name: if name.is_empty() { id.to_string() } else { name }, energy, max });
            }
            _ => {}
        }
    }
    rounds
}

pub fn zone_label(z: &Zone) -> String {
    let socket = z.id.split(':').nth(1).filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()));
    match socket {
        Some(n) if !z.name.ends_with(&format!("-{n}")) => format!("{}-{n}", z.name),
        _ => z.name.clone(),
    }
}

pub fn rapl_watts(first: (Option<f64>, &[Zone]), second: (Option<f64>, &[Zone])) -> Vec<PowerSensor> {
    let dt = match (first.0, second.0) {
        (Some(a), Some(b)) => b - a,
        _ => 1.0,
    };
    if !(0.2..=30.0).contains(&dt) {
        return Vec::new();
    }
    let mut out: Vec<(bool, PowerSensor)> = Vec::new();
    for z in second.1 {
        let Some(p) = first.1.iter().find(|p| p.id == z.id) else { continue };
        let delta = if z.energy >= p.energy {
            z.energy - p.energy
        } else if z.max > p.energy {
            z.max - p.energy + z.energy
        } else {
            continue;
        };
        let mmio = z.id.contains("mmio");
        out.push((mmio, PowerSensor { label: zone_label(z), watts: delta as f64 / 1e6 / dt }));
    }
    let plain: Vec<String> = out.iter().filter(|(m, _)| !m).map(|(_, s)| s.label.clone()).collect();
    out.into_iter().filter(|(m, s)| !m || !plain.contains(&s.label)).map(|(_, s)| s).collect()
}

fn num(v: Option<&Value>) -> Option<f64> {
    match v? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().split(|c: char| !(c.is_ascii_digit() || c == '.')).next().and_then(|x| x.parse().ok()),
        Value::Object(o) => num(o.get("value")),
        _ => None,
    }
}

pub fn parse_smartctl(text: &str) -> Option<(String, SmartInfo)> {
    let v: Value = serde_json::from_str(text).ok()?;
    let name = v.pointer("/device/name").and_then(Value::as_str)?.to_string();
    let passed = v.pointer("/smart_status/passed").and_then(Value::as_bool);
    let temp = num(v.pointer("/temperature/current"));
    let hours = num(v.pointer("/power_on_time/hours")).map(|h| h as u64);
    let attr = |ids: &[u64]| {
        let table = v.pointer("/ata_smart_attributes/table")?.as_array()?;
        ids.iter().find_map(|id| table.iter().find(|a| a.get("id").and_then(Value::as_u64) == Some(*id)).and_then(|a| num(a.get("value"))))
    };
    let wear = num(v.pointer("/nvme_smart_health_information_log/percentage_used"))
        .or_else(|| num(v.pointer("/endurance_used/current_percent")))
        .or_else(|| attr(&[231, 233, 177, 202, 169]).map(|left| (100.0 - left).clamp(0.0, 100.0)));
    if passed.is_none() && temp.is_none() && wear.is_none() {
        return None;
    }
    Some((name, SmartInfo { passed, temp, wear, hours, ..Default::default() }))
}

pub fn parse_nvme_log(name: &str, text: &str) -> Option<(String, SmartInfo)> {
    let v: Value = serde_json::from_str(text).ok()?;
    let warn = num(v.get("critical_warning"))?;
    let temp = match v.get("temperature") {
        Some(Value::String(s)) if s.contains('C') => num(v.get("temperature")),
        t => num(t).map(|k| if k > 200.0 { k - 273.15 } else { k }),
    };
    let wear = num(v.get("percent_used")).or_else(|| num(v.get("percentage_used")));
    let hours = num(v.get("power_on_hours")).map(|h| h as u64);
    Some((name.to_string(), SmartInfo { passed: Some(warn == 0.0), temp, wear, hours, ..Default::default() }))
}

fn rows(text: &str) -> Vec<Vec<String>> {
    text.lines().map(str::trim).filter(|l| !l.is_empty()).map(|l| l.split('|').map(|f| f.trim().to_string()).collect()).collect()
}

fn pu64(s: Option<&String>) -> u64 {
    s.and_then(|v| v.split('.').next()).and_then(|v| v.parse().ok()).unwrap_or(0)
}

pub fn parse_lvm(vgs: &str, lvs: &str, pvs: &str) -> Option<LvmInfo> {
    let mut out = LvmInfo::default();
    if let Ok(v) = serde_json::from_str::<Value>(vgs) {
        if v.get("report").is_none() {
            return None;
        }
        for g in report(&v, "vg") {
            if let Some(name) = jstr(g, "vg_name") {
                out.vgs.push(LvmVg { name, size: ju64(g, "vg_size"), free: ju64(g, "vg_free"), pvs: ju64(g, "pv_count") as u32, lvs: ju64(g, "lv_count") as u32 });
            }
        }
        if let Ok(v) = serde_json::from_str::<Value>(lvs) {
            for l in report(&v, "lv") {
                if let (Some(name), Some(vg)) = (jstr(l, "lv_name"), jstr(l, "vg_name")) {
                    out.lvs.push(LvmLv { name, vg, size: ju64(l, "lv_size"), attr: jstr(l, "lv_attr").unwrap_or_default() });
                }
            }
        }
        if let Ok(v) = serde_json::from_str::<Value>(pvs) {
            for p in report(&v, "pv") {
                if let Some(name) = jstr(p, "pv_name") {
                    out.pvs.push(LvmPv { name, vg: jstr(p, "vg_name").unwrap_or_default(), size: ju64(p, "pv_size"), free: ju64(p, "pv_free") });
                }
            }
        }
        return Some(out);
    }
    if vgs.trim().starts_with('{') {
        return None;
    }
    for r in rows(vgs) {
        if r.len() >= 5 && !r[0].is_empty() {
            out.vgs.push(LvmVg { name: r[0].clone(), size: pu64(r.get(1)), free: pu64(r.get(2)), pvs: pu64(r.get(3)) as u32, lvs: pu64(r.get(4)) as u32 });
        }
    }
    for r in rows(lvs) {
        if r.len() >= 4 && !r[0].is_empty() {
            out.lvs.push(LvmLv { name: r[0].clone(), vg: r[1].clone(), size: pu64(r.get(2)), attr: r[3].clone() });
        }
    }
    for r in rows(pvs) {
        if r.len() >= 4 && !r[0].is_empty() {
            out.pvs.push(LvmPv { name: r[0].clone(), vg: r[1].clone(), size: pu64(r.get(2)), free: pu64(r.get(3)) });
        }
    }
    Some(out)
}

pub fn parse_btrfs_stats(text: &str) -> Option<(u64, u32)> {
    let mut errors = 0u64;
    let mut devs: Vec<String> = Vec::new();
    let mut any = false;
    for line in text.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix('[') else { continue };
        let Some((dev, tail)) = rest.split_once("].") else { continue };
        let Some(n) = tail.split_whitespace().nth(1).and_then(|v| v.parse::<u64>().ok()) else { continue };
        any = true;
        errors += n;
        if !devs.iter().any(|d| d == dev) {
            devs.push(dev.to_string());
        }
    }
    any.then_some((errors, devs.len() as u32))
}

pub fn parse_btrfs_usage(text: &str) -> Option<(u64, u64, u64)> {
    let field = |key: &str| {
        text.lines().map(str::trim).find_map(|l| l.strip_prefix(key)).and_then(|v| v.trim().split_whitespace().next()).and_then(|v| v.parse::<u64>().ok())
    };
    let size = field("Device size:")?;
    let used = field("Used:")?;
    let free = field("Free (estimated):").unwrap_or(0);
    Some((size, used, free))
}

pub fn parse_pass(frame: &RawFrame) -> Pass {
    let mut pass = Pass::default();
    let sec = |k: &str| frame.sections.get(k).map(String::as_str);
    let err = |k: &str, why: &str| frame.errors.get(k).is_some_and(|r| r == why);
    if let Some(text) = sec("rapl") {
        let rounds = parse_rapl(text);
        let zones = rounds.iter().any(|(_, z)| !z.is_empty());
        if let [a, b] = &rounds[..] {
            pass.watts = rapl_watts((a.0, &a.1), (b.0, &b.1));
        }
        pass.items.insert("sensors.rapl".to_string(), if zones { "ok" } else { "absent" }.to_string());
    } else if err("rapl", "absent") {
        pass.items.insert("sensors.rapl".to_string(), "absent".to_string());
    }

    let mut smart_rcs = Vec::new();
    let mut smart_tried = 0;
    let mut smart = Vec::new();
    for (k, text) in &frame.sections {
        let (rc, out) = body(text);
        if let Some(dev) = k.strip_prefix("smart.nocheck ") {
            smart_tried += 1;
            smart.push((dev.to_string(), SmartInfo { unchecked: true, ..Default::default() }));
        } else if let Some(dev) = k.strip_prefix("smart.state ") {
            if frame.sections.contains_key(&format!("smart {dev}")) {
                continue;
            }
            if rc == Some(ASLEEP_RC) {
                smart_tried += 1;
                smart.push((dev.to_string(), SmartInfo { asleep: true, ..Default::default() }));
            } else if rc == Some(UNCHECKED_RC) || rc == Some(1) {
                smart_tried += 1;
                smart.push((dev.to_string(), SmartInfo { unchecked: true, ..Default::default() }));
            }
        } else if let Some(dev) = k.strip_prefix("smart ").filter(|d| d.starts_with('/')) {
            smart_tried += 1;
            if rc == Some(ASLEEP_RC) {
                smart.push((dev.to_string(), SmartInfo { asleep: true, ..Default::default() }));
                continue;
            }
            if rc == Some(UNCHECKED_RC) {
                smart.push((dev.to_string(), SmartInfo { unchecked: true, ..Default::default() }));
                continue;
            }
            match parse_smartctl(&out) {
                Some(found) => smart.push(found),
                None => smart_rcs.push(rc),
            }
        } else if let Some(dev) = k.strip_prefix("nvme ") {
            smart_tried += 1;
            match parse_nvme_log(dev, &out) {
                Some(found) => smart.push(found),
                None => smart_rcs.push(rc),
            }
        }
    }
    if err("smart", "absent") {
        pass.items.insert("storage.smart".to_string(), "absent".to_string());
    } else if let Some(scan) = sec("smart.scan") {
        let (rc, _) = body(scan);
        let code = if !smart.is_empty() || (smart_tried == 0 && (rc == Some(0) || rc.is_none())) {
            "ok"
        } else if smart_tried == 0 {
            fail_code(&[rc])
        } else {
            fail_code(&smart_rcs)
        };
        pass.items.insert("storage.smart".to_string(), code.to_string());
    } else if smart_tried > 0 {
        let code = if smart.is_empty() { fail_code(&smart_rcs) } else { "ok" };
        pass.items.insert("storage.smart".to_string(), code.to_string());
    }
    pass.smart = smart;

    if err("lvm", "absent") {
        pass.items.insert("storage.lvm".to_string(), "absent".to_string());
    } else if let Some(why) = frame.errors.get("lvm").filter(|w| ["asleep", "nosmart", "nocheck"].contains(&w.as_str())) {
        pass.items.insert("storage.lvm".to_string(), why.clone());
    } else if let Some(vgs) = sec("lvm.vgs") {
        let (rv, vgs) = body(vgs);
        let (rl, lvs) = sec("lvm.lvs").map(body).unwrap_or((None, String::new()));
        let (rp, pvs) = sec("lvm.pvs").map(body).unwrap_or((None, String::new()));
        let parsed = if rv == Some(0) { parse_lvm(&vgs, &lvs, &pvs) } else { None };
        match parsed {
            Some(l) => {
                pass.lvm = Some(l);
                pass.items.insert("storage.lvm".to_string(), "ok".to_string());
            }
            None => {
                pass.items.insert("storage.lvm".to_string(), fail_code(&[rv, rl, rp]).to_string());
            }
        }
    }

    if err("btrfs", "absent") {
        pass.items.insert("storage.btrfs".to_string(), "absent".to_string());
    } else if sec("btrfs").is_some() {
        let skip = frame.errors.get("btrfs.usage").filter(|w| ["asleep", "nosmart", "nocheck"].contains(&w.as_str())).cloned();
        let asleep = skip.is_some();
        let mut rcs = Vec::new();
        let mut bad = false;
        for (k, text) in &frame.sections {
            let Some(mount) = k.strip_prefix("btrfs.stats ") else { continue };
            let (rs, stats) = body(text);
            let (ru, usage) = sec(&format!("btrfs.usage {mount}")).map(body).unwrap_or((None, String::new()));
            let st = parse_btrfs_stats(&stats);
            match (parse_btrfs_usage(&usage), st) {
                (Some((size, used, free)), st) => {
                    let (errors, devices) = st.unwrap_or((0, 0));
                    pass.btrfs.push(BtrfsFs { mount: mount.to_string(), size, used, free, errors, devices });
                }
                (None, Some((errors, devices))) if asleep => {
                    pass.btrfs.push(BtrfsFs { mount: mount.to_string(), errors, devices, ..Default::default() });
                }
                _ => {
                    bad = true;
                    rcs.push(ru);
                    rcs.push(rs);
                }
            }
        }
        let code = if bad && pass.btrfs.is_empty() {
            fail_code(&rcs)
        } else if let Some(why) = skip.as_deref() {
            why
        } else {
            "ok"
        };
        pass.items.insert("storage.btrfs".to_string(), code.to_string());
    }
    pass
}

#[derive(Debug, Clone, Default)]
pub struct RootRead {
    as_root: bool,
    every_s: u64,
    items: BTreeMap<String, RootReadItem>,
    pass: Option<Pass>,
    smart_seen: BTreeMap<String, SmartInfo>,
    lvm_seen: Option<LvmInfo>,
    btrfs_seen: BTreeMap<String, BtrfsFs>,
}

fn collected(code: &str) -> bool {
    ["ok", "asleep", "nosmart", "nocheck"].contains(&code)
}

impl RootRead {
    pub fn new(as_root: bool, every_s: u64) -> Self {
        Self { as_root, every_s, ..Default::default() }
    }

    pub fn as_root(&self) -> bool {
        self.as_root
    }

    pub fn drop_data(&mut self) {
        self.pass = None;
        self.smart_seen.clear();
        self.lvm_seen = None;
        self.btrfs_seen.clear();
    }

    pub fn has_data(&self) -> bool {
        self.pass.is_some() || !self.smart_seen.is_empty() || self.lvm_seen.is_some() || !self.btrfs_seen.is_empty()
    }

    pub fn record(&mut self, outcome: Outcome, now_unix: f64) {
        match outcome {
            Outcome::Frame(f) => {
                let mut pass = parse_pass(&f);
                self.items = pass.items.iter().map(|(k, c)| (k.clone(), RootReadItem { code: c.clone(), msg: String::new() })).collect();
                for (dev, info) in pass.smart.iter_mut() {
                    if info.asleep || info.unchecked {
                        if let Some(old) = self.smart_seen.get(dev) {
                            *info = SmartInfo { asleep: info.asleep, unchecked: info.unchecked, ..old.clone() };
                        }
                    } else {
                        info.read_at = Some(now_unix);
                        self.smart_seen.insert(dev.clone(), info.clone());
                    }
                }
                match (&pass.lvm, pass.items.get("storage.lvm").map(String::as_str)) {
                    (Some(l), _) => self.lvm_seen = Some(l.clone()),
                    (None, Some("asleep" | "nosmart" | "nocheck")) => pass.lvm = self.lvm_seen.clone(),
                    _ => self.lvm_seen = None,
                }
                for fs in pass.btrfs.iter_mut() {
                    if fs.size == 0 {
                        if let Some(old) = self.btrfs_seen.get(&fs.mount) {
                            *fs = BtrfsFs { errors: fs.errors, devices: fs.devices, ..old.clone() };
                        }
                    } else {
                        self.btrfs_seen.insert(fs.mount.clone(), fs.clone());
                    }
                }
                pass.btrfs.retain(|fs| fs.size > 0);
                self.pass = Some(pass);
            }
            Outcome::Stop(code, msg) => {
                self.pass = None;
                self.items = IDS.iter().map(|id| (id.to_string(), RootReadItem { code: code.to_string(), msg: msg.clone() })).collect();
            }
            Outcome::Fail(code) => {
                self.pass = None;
                self.items = IDS.iter().map(|id| (id.to_string(), RootReadItem { code: code.to_string(), msg: String::new() })).collect();
            }
        }
    }

    pub fn apply(&self, snap: &mut Snapshot) {
        if self.items.is_empty() {
            return;
        }
        let mut shown = BTreeMap::new();
        for (id, it) in &self.items {
            if it.code == "absent" {
                continue;
            }
            let ok = collected(&it.code);
            let entry = snap.availability.get_mut(id.as_str());
            let a = match entry {
                Some(a) => a,
                None if ok => snap.availability.entry(id.clone()).or_insert(Availability { state: AvailabilityState::Available, reason: String::new(), fix: None }),
                None => continue,
            };
            if ok {
                let reason = match it.code.as_str() {
                    "asleep" => "Skipped while disks sleep",
                    "nosmart" => "Needs smartctl to tell whether disks are asleep",
                    "nocheck" => "Skipped: a disk's sleep state cannot be checked",
                    _ => "Read as root every 5 minutes",
                };
                *a = Availability { state: AvailabilityState::Available, reason: reason.to_string(), fix: None };
            } else {
                if matches!(a.state, AvailabilityState::Absent | AvailabilityState::Available | AvailabilityState::Unsupported) {
                    continue;
                }
                match it.code.as_str() {
                    "password" | "refused" => {
                        a.state = AvailabilityState::NeedsSudo;
                        a.reason = it.msg.clone();
                    }
                    "nosudo" => {
                        a.state = AvailabilityState::NeedsRoot;
                        a.reason = "sudo is not installed".to_string();
                    }
                    code => {
                        a.state = AvailabilityState::NeedsRoot;
                        a.reason = if code == "timeout" { "The root read timed out".to_string() } else { "The root read failed".to_string() };
                    }
                }
            }
            shown.insert(id.clone(), it.clone());
        }
        snap.rootread = Some(RootReadInfo { every_s: self.every_s, via: if self.as_root { "root" } else { "sudo" }.to_string(), items: shown });
        let Some(pass) = &self.pass else { return };
        snap.sensors.power.extend(pass.watts.iter().cloned());
        for (dev, info) in &pass.smart {
            let base = dev.strip_prefix("/dev/").unwrap_or(dev);
            let ctrl = base.starts_with("nvme") && base[4..].chars().all(|c| c.is_ascii_digit()) && base.len() > 4;
            for d in snap.storage.devices.iter_mut() {
                let hit = d.name == base || (ctrl && d.name.strip_prefix(base).is_some_and(|r| r.starts_with('n') && r[1..].chars().all(|c| c.is_ascii_digit()) && r.len() > 1));
                if hit {
                    if d.temp.is_none() && !info.asleep && !info.unchecked {
                        d.temp = info.temp;
                    }
                    d.smart = Some(info.clone());
                }
            }
        }
        if pass.lvm.is_some() {
            snap.storage.lvm = pass.lvm.clone();
        }
        if !pass.btrfs.is_empty() {
            snap.storage.btrfs = pass.btrfs.clone();
        }
    }
}
