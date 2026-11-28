use crate::model::{ProcEntry, Snapshot, TempSensor};
use crate::parsers::kube::KubeReport;
use crate::parsers::tools::Listener;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Rule {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub v: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Rules {
    #[serde(default)]
    pub base: BTreeMap<String, f64>,
    #[serde(default)]
    pub kinds: BTreeMap<String, Rule>,
    #[serde(default)]
    pub items: BTreeMap<String, Rule>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Resolved {
    pub on: bool,
    pub v: f64,
}

fn builtin(kind: &str) -> f64 {
    match kind {
        "cpu" | "mem" | "disk" => 90.0,
        "temp" => 10.0,
        _ => 0.0,
    }
}

impl Rules {
    pub fn resolve(&self, kind: &str, item: Option<&str>, usual: bool) -> Resolved {
        let own = item.and_then(|i| self.items.get(&format!("{kind}:{i}")));
        let kr = self.kinds.get(kind);
        let on = match own.and_then(|r| r.on) {
            Some(on) => on,
            None if kr.and_then(|r| r.on) == Some(false) => false,
            None => usual,
        };
        let v = own
            .and_then(|r| r.v)
            .or_else(|| kr.and_then(|r| r.v))
            .or_else(|| self.base.get(kind).copied())
            .unwrap_or_else(|| builtin(kind));
        Resolved { on, v }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Warn,
    Down,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Alert {
    pub k: String,
    pub level: Level,
    pub kind: String,
    pub item: Option<String>,
    pub label: Option<String>,
    pub value: f64,
    pub limit: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Bucket {
    pub t: u64,
    pub cpu: f64,
    pub mem: f64,
    pub rx: f64,
    pub dsk: f64,
    pub n: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(transparent)]
pub struct History {
    pub buckets: Vec<Bucket>,
}

const HISTORY_MAX: usize = 1440;

fn pct_of(a: f64, b: f64) -> f64 {
    if b != 0.0 {
        a / b * 100.0
    } else {
        0.0
    }
}

impl History {
    pub fn push(&mut self, now_ms: u64, snap: &Snapshot) {
        if snap.warming {
            return;
        }
        let m = now_ms / 60000;
        if self.buckets.last().map(|b| b.t) != Some(m) {
            self.buckets.push(Bucket { t: m, ..Bucket::default() });
            if self.buckets.len() > HISTORY_MAX {
                self.buckets.remove(0);
            }
        }
        let b = self.buckets.last_mut().unwrap();
        let k = b.n as f64;
        b.n += 1;
        let n = b.n as f64;
        let avg = |old: f64, v: f64| (old * k + v) / n;
        b.cpu = avg(b.cpu, snap.cpu.total.pct);
        b.mem = avg(b.mem, pct_of(snap.mem.used as f64, snap.mem.total as f64));
        b.rx = avg(b.rx, snap.net.rx_bps);
        let sum = &snap.storage.summary;
        if sum.total != 0 {
            b.dsk = pct_of(sum.used as f64, sum.total as f64);
        }
    }
}

fn truthy(v: Option<f64>) -> Option<f64> {
    v.filter(|x| *x != 0.0 && !x.is_nan())
}

fn limit_of(x: &TempSensor) -> f64 {
    truthy(x.crit)
        .or(truthy(Some(x.limit)))
        .or(truthy(x.max))
        .unwrap_or(95.0)
}

fn alert(k: String, level: Level, kind: &str, item: Option<String>, label: Option<String>, value: f64, limit: f64) -> Alert {
    Alert { k, level, kind: kind.to_string(), item, label, value, limit }
}

pub fn evaluate(snap: &Snapshot, rules: &Rules, history: &History) -> Vec<Alert> {
    let mut out = Vec::new();
    let cpu = rules.resolve("cpu", None, true);
    let n = history.buckets.len();
    let last = &history.buckets[n.saturating_sub(5)..];
    if cpu.on && last.len() == 5 && last.iter().all(|b| b.cpu >= cpu.v) {
        let low = last.iter().map(|b| b.cpu).fold(f64::INFINITY, f64::min);
        out.push(alert("cpu".into(), Level::Warn, "cpu", None, None, low, cpu.v));
    }
    let mem = rules.resolve("mem", None, true);
    let mp = pct_of(snap.mem.used as f64, snap.mem.total as f64);
    if mem.on && mp >= mem.v {
        out.push(alert("mem".into(), Level::Warn, "mem", None, None, mp, mem.v));
    }
    snap.storage
        .fs
        .iter()
        .filter_map(|f| {
            let r = rules.resolve("disk", Some(&f.mount), !f.network);
            let p = pct_of(f.used as f64, f.size as f64);
            (r.on && f.size > 0 && p >= r.v).then_some((f, p, r.v))
        })
        .take(2)
        .for_each(|(f, p, v)| {
            out.push(alert(format!("fs:{}", f.mount), Level::Warn, "disk", Some(f.mount.clone()), Some(f.mount.clone()), p, v))
        });
    if let Some(z) = &snap.storage.zfs {
        let pool = rules.resolve("pool", None, true);
        for p in z.pools.iter().filter(|p| pool.on && p.health != "ONLINE") {
            out.push(alert(format!("pool:{}", p.name), Level::Warn, "pool", Some(p.name.clone()), Some(p.name.clone()), 0.0, 0.0));
        }
    }
    let usual: BTreeSet<&str> = snap.sensors.temps.iter().map(|x| x.id.as_str()).collect();
    let list = if snap.sensors.all_temps.is_empty() { &snap.sensors.temps } else { &snap.sensors.all_temps };
    let mut hot: Vec<(&TempSensor, f64, f64)> = list
        .iter()
        .filter_map(|x| {
            let lim = limit_of(x);
            let gap = lim - x.c;
            let r = rules.resolve("temp", Some(&x.id), usual.contains(x.id.as_str()));
            (r.on && gap <= r.v).then_some((x, gap, lim))
        })
        .collect();
    hot.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
    for (x, gap, lim) in hot.into_iter().take(2) {
        let level = if gap <= 0.0 { Level::Down } else { Level::Warn };
        out.push(alert(format!("temp:{}", x.id), level, "temp", Some(x.id.clone()), Some(x.label.clone()), x.c, lim));
    }
    for f in snap.net.ifaces.iter().filter(|f| rules.resolve("iface", Some(&f.name), false).on && f.state != "up").take(2) {
        out.push(alert(format!("if:{}", f.name), Level::Warn, "iface", Some(f.name.clone()), Some(f.name.clone()), 0.0, 0.0));
    }
    for c in snap.containers.iter().flatten().filter(|c| rules.resolve("ctn", Some(&c.name), false).on && c.state != "running").take(2) {
        out.push(alert(format!("ctn:{}", c.name), Level::Warn, "ctn", Some(c.name.clone()), Some(c.name.clone()), 0.0, 0.0));
    }
    if let Some(svc) = &snap.services {
        let units: Vec<&str> = svc
            .failed
            .iter()
            .filter(|u| rules.resolve("svc", Some(&u.unit), true).on)
            .map(|u| u.unit.strip_suffix(".service").unwrap_or(&u.unit))
            .collect();
        if !units.is_empty() {
            let mut label = units.iter().take(3).copied().collect::<Vec<_>>().join(", ");
            if units.len() > 3 {
                label.push_str(" …");
            }
            out.push(alert("svc".into(), Level::Warn, "svc", None, Some(label), units.len() as f64, 0.0));
        }
    }
    out
}

pub const WATCHED: &[&str] = &["proc", "port", "pod", "work", "node"];

fn watched(key: &str) -> Option<(&str, &str)> {
    key.split_once(':').filter(|(kind, item)| WATCHED.contains(kind) && !item.is_empty())
}

pub fn wanted(rules: &Rules) -> Vec<String> {
    rules
        .items
        .keys()
        .filter(|k| watched(k).is_some_and(|(kind, item)| rules.resolve(kind, Some(item), false).on))
        .cloned()
        .collect()
}

#[derive(Clone, Copy, Default)]
pub struct Lists<'a> {
    pub procs: Option<&'a [ProcEntry]>,
    pub ports: Option<&'a [Listener]>,
    pub kube: Option<&'a KubeReport>,
}

pub fn seen<S: AsRef<str>>(wanted: &[S], lists: Lists) -> BTreeMap<String, bool> {
    let mut out = BTreeMap::new();
    for key in wanted {
        let key = key.as_ref();
        let Some((kind, item)) = watched(key) else { continue };
        let ok = match kind {
            "proc" => lists.procs.map(|l| l.iter().any(|p| p.comm == item)),
            "port" => lists.ports.map(|l| l.iter().any(|p| item.split_once('/').is_some_and(|(proto, port)| p.proto == proto && p.port.to_string() == port))),
            "pod" => lists.kube.map(|k| k.pods.iter().any(|p| p.level == "ok" && item.split_once('/') == Some((p.ns.as_str(), p.name.as_str())))),
            "work" => lists.kube.map(|k| k.workloads.iter().any(|w| w.ready >= w.desired && item == format!("{}/{}/{}", w.ns, w.kind, w.name))),
            _ => lists.kube.map(|k| k.nodes.iter().any(|n| n.ready && n.name == item)),
        };
        if let Some(ok) = ok {
            out.insert(key.to_string(), ok);
        }
    }
    out
}

pub fn watched_label(kind: &str, item: &str) -> String {
    match kind {
        "port" => item.split_once('/').map(|(proto, port)| format!("{port}/{proto}")).unwrap_or_else(|| item.to_string()),
        "work" => {
            let mut parts = item.splitn(3, '/');
            match (parts.next(), parts.next(), parts.next()) {
                (Some(ns), Some(_), Some(name)) => format!("{ns}/{name}"),
                _ => item.to_string(),
            }
        }
        _ => item.to_string(),
    }
}

pub fn missing(seen: &BTreeMap<String, bool>, rules: &Rules) -> Vec<Alert> {
    seen.iter()
        .filter(|(_, ok)| !**ok)
        .filter_map(|(key, _)| {
            let (kind, item) = watched(key)?;
            rules.resolve(kind, Some(item), false).on.then(|| alert(key.clone(), Level::Warn, kind, Some(item.to_string()), Some(watched_label(kind, item)), 0.0, 0.0))
        })
        .collect()
}

pub fn offline(error: Option<&str>) -> Alert {
    alert("off".into(), Level::Down, "off", None, error.map(str::to_string), 0.0, 0.0)
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Entry {
    pub at: u64,
    pub end: Option<u64>,
    pub k: String,
    pub level: Level,
    pub kind: String,
    pub item: Option<String>,
    pub label: Option<String>,
    pub value: f64,
    pub limit: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Opened(Entry),
    Reopened(Entry),
    Closed(Entry),
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Tracker {
    pub entries: Vec<Entry>,
}

const REOPEN_MS: i128 = 5 * 60000;
const LOG_MAX: usize = 300;

fn refresh(e: &mut Entry, a: &Alert) {
    e.level = a.level;
    e.kind = a.kind.clone();
    e.item = a.item.clone();
    e.label = a.label.clone();
    e.value = a.value;
    e.limit = a.limit;
}

impl Tracker {
    pub fn note(&mut self, now_ms: u64, alerts: &[Alert], live: bool) -> Vec<Change> {
        let mut changes = Vec::new();
        for a in alerts {
            if let Some(open) = self.entries.iter_mut().find(|e| e.k == a.k && e.end.is_none()) {
                refresh(open, a);
                continue;
            }
            let recent = self.entries.iter_mut().rev().find(|e| e.k == a.k);
            match recent {
                Some(e) if (now_ms as i128) - (e.end.unwrap_or(now_ms) as i128) < REOPEN_MS => {
                    e.end = None;
                    refresh(e, a);
                    changes.push(Change::Reopened(e.clone()));
                }
                _ => {
                    let e = Entry {
                        at: now_ms,
                        end: None,
                        k: a.k.clone(),
                        level: a.level,
                        kind: a.kind.clone(),
                        item: a.item.clone(),
                        label: a.label.clone(),
                        value: a.value,
                        limit: a.limit,
                    };
                    self.entries.push(e.clone());
                    if self.entries.len() > LOG_MAX {
                        self.entries.remove(0);
                    }
                    changes.push(Change::Opened(e));
                }
            }
        }
        if live {
            for e in self.entries.iter_mut() {
                if e.end.is_none() && !alerts.iter().any(|a| a.k == e.k) {
                    e.end = Some(now_ms);
                    changes.push(Change::Closed(e.clone()));
                }
            }
        }
        changes
    }
}
