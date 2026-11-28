use crate::model::{FanSensor, SensorStatus, SensorsMetrics, TempSensor, Thresholds};
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub struct RawTempReading {
    pub id: String,
    pub chip: String,
    pub device_model: Option<String>,
    pub raw_label: String,
    pub c: f64,
    pub max: Option<f64>,
    pub crit: Option<f64>,
    pub is_thermal_zone: bool,
}

#[derive(Debug, Clone)]
pub struct RawFanReading {
    pub id: String,
    pub chip: String,
    pub label: String,
    pub rpm: u32,
}

#[derive(Debug, Default)]
pub struct SensorTracker {
    history: BTreeMap<String, Vec<f64>>,
    min_val: BTreeMap<String, f64>,
    max_val: BTreeMap<String, f64>,
    fan_ever_nonzero: BTreeMap<String, bool>,
}

pub fn parse_hwmon(text: &str) -> (Vec<RawTempReading>, Vec<RawFanReading>) {
    let mut chips: BTreeMap<String, String> = BTreeMap::new();
    let mut models: BTreeMap<String, String> = BTreeMap::new();
    let mut temp_vals: BTreeMap<(String, String), f64> = BTreeMap::new();
    let mut temp_labels: BTreeMap<(String, String), String> = BTreeMap::new();
    let mut temp_max: BTreeMap<(String, String), f64> = BTreeMap::new();
    let mut temp_crit: BTreeMap<(String, String), f64> = BTreeMap::new();
    let mut fan_vals: BTreeMap<(String, String), u32> = BTreeMap::new();
    let mut fan_labels: BTreeMap<(String, String), String> = BTreeMap::new();

    for line in text.lines() {
        let Some((path, val)) = line.split_once('=') else { continue };
        let val = val.trim();
        let segs: Vec<&str> = path.split('/').collect();
        let Some(pos) = segs.iter().position(|s| s.starts_with("hwmon") && s.len() > 5) else { continue };
        let hw = segs[pos].to_string();
        let rest = segs[pos + 1..].join("/");
        if rest == "name" {
            chips.insert(hw, val.to_string());
        } else if rest == "device/model" {
            models.insert(hw, val.trim().to_string());
        } else if let Some(prefix) = rest.strip_suffix("_input") {
            if prefix.starts_with("temp") {
                if let Ok(milli) = val.parse::<f64>() {
                    temp_vals.insert((hw, prefix.to_string()), milli / 1000.0);
                }
            } else if prefix.starts_with("fan") {
                if let Ok(rpm) = val.parse::<u32>() {
                    fan_vals.insert((hw, prefix.to_string()), rpm);
                }
            }
        } else if let Some(prefix) = rest.strip_suffix("_label") {
            if prefix.starts_with("temp") {
                temp_labels.insert((hw, prefix.to_string()), val.to_string());
            } else if prefix.starts_with("fan") {
                fan_labels.insert((hw, prefix.to_string()), val.to_string());
            }
        } else if let Some(prefix) = rest.strip_suffix("_max") {
            if let Ok(milli) = val.parse::<f64>() {
                temp_max.insert((hw, prefix.to_string()), milli / 1000.0);
            }
        } else if let Some(prefix) = rest.strip_suffix("_crit") {
            if let Ok(milli) = val.parse::<f64>() {
                temp_crit.insert((hw, prefix.to_string()), milli / 1000.0);
            }
        }
    }

    let mut nvme_idx: BTreeMap<String, usize> = BTreeMap::new();
    let mut next_nvme = 0usize;
    for (hw, name) in &chips {
        if name == "nvme" {
            nvme_idx.insert(hw.clone(), next_nvme);
            next_nvme += 1;
        }
    }

    let mut temps = Vec::new();
    for ((hw, key), c) in temp_vals {
        let chip = chips.get(&hw).cloned().unwrap_or_else(|| hw.clone());
        let raw_label = temp_labels
            .get(&(hw.clone(), key.clone()))
            .cloned()
            .unwrap_or_else(|| key.clone());
        let model = models.get(&hw).cloned().map(|m| {
            if let Some(n) = nvme_idx.get(&hw) {
                format!("{} (nvme{})", m, n)
            } else {
                m
            }
        });
        temps.push(RawTempReading {
            id: format!("{}:{}", hw, key),
            chip,
            device_model: model,
            raw_label,
            c,
            max: valid_threshold(temp_max.get(&(hw.clone(), key.clone())).copied()),
            crit: valid_threshold(temp_crit.get(&(hw.clone(), key.clone())).copied()),
            is_thermal_zone: false,
        });
    }

    let mut fans = Vec::new();
    for ((hw, key), rpm) in fan_vals {
        let chip = chips.get(&hw).cloned().unwrap_or_else(|| hw.clone());
        let label = fan_labels
            .get(&(hw.clone(), key.clone()))
            .cloned()
            .unwrap_or_else(|| key.to_uppercase());
        fans.push(RawFanReading {
            id: format!("{}:{}", hw, key),
            chip,
            label,
            rpm,
        });
    }

    (temps, fans)
}

pub fn parse_thermal_zones(text: &str) -> Vec<RawTempReading> {
    let mut types: BTreeMap<String, String> = BTreeMap::new();
    let mut vals: BTreeMap<String, f64> = BTreeMap::new();
    for line in text.lines() {
        let Some((path, val)) = line.split_once('=') else { continue };
        let segs: Vec<&str> = path.split('/').collect();
        let Some(pos) = segs.iter().position(|s| s.starts_with("thermal_zone")) else { continue };
        let zone = segs[pos].to_string();
        match segs.get(pos + 1).copied() {
            Some("type") => { types.insert(zone, val.trim().to_string()); }
            Some("temp") => {
                if let Ok(m) = val.trim().parse::<f64>() {
                    vals.insert(zone, m / 1000.0);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for (zone, c) in vals {
        let t = types.get(&zone).cloned().unwrap_or_else(|| zone.clone());
        out.push(RawTempReading {
            id: format!("thermal:{}", zone),
            chip: "thermal_zone".to_string(),
            device_model: None,
            raw_label: t,
            c,
            max: None,
            crit: None,
            is_thermal_zone: true,
        });
    }
    out
}

fn valid_threshold(v: Option<f64>) -> Option<f64> {
    v.filter(|&x| x > 0.0 && x < 200.0)
}

fn is_super_io(chip: &str) -> bool {
    chip.starts_with("nct")
        || chip.starts_with("it87")
        || chip.starts_with("f71")
        || chip.starts_with("w83")
}

fn classify_sensor(r: &RawTempReading, th: &Thresholds) -> (String, String, String, f64, bool, Option<String>) {
    let chip = r.chip.as_str();
    let rl = r.raw_label.as_str();
    if chip == "k10temp" || chip == "zenpower" {
        if rl.eq_ignore_ascii_case("Tctl") || rl.eq_ignore_ascii_case("Tdie") {
            return ("cpu_pkg".into(), "cpu".into(), "CPU".into(), th.sensor_default_cpu_c, false, None);
        }
        if let Some(n) = rl.strip_prefix("Tccd") {
            return ("cpu_core".into(), "cpu".into(), format!("CPU die {}", n), th.sensor_default_cpu_c, true, Some("CPU".into()));
        }
        return ("cpu_pkg".into(), "cpu".into(), format!("CPU ({})", rl), th.sensor_default_cpu_c, false, None);
    }
    if chip == "coretemp" {
        if let Some(n) = rl.strip_prefix("Package id ") {
            return ("cpu_pkg".into(), "cpu".into(), format!("CPU package {}", n), th.sensor_default_cpu_c, false, None);
        }
        if let Some(n) = rl.strip_prefix("Core ") {
            return ("cpu_core".into(), "cpu".into(), format!("Core {}", n), th.sensor_default_cpu_c, true, Some("CPU".into()));
        }
    }
    if chip == "amdgpu" {
        let (lbl, exp) = match rl {
            "edge" => ("GPU".to_string(), false),
            "junction" => ("GPU hotspot".to_string(), true),
            "mem" => ("VRAM".to_string(), true),
            _ => (format!("GPU ({})", rl), true),
        };
        return ("gpu".into(), "gpu".into(), lbl, th.sensor_default_gpu_c, exp, if exp { Some("GPU".into()) } else { None });
    }
    if chip == "nvidia" {
        return ("gpu".into(), "gpu".into(), "GPU".into(), th.sensor_default_gpu_c, false, None);
    }
    if chip == "nvme" {
        let drive = r.device_model.clone().unwrap_or_else(|| "NVMe drive".to_string());
        if rl.eq_ignore_ascii_case("Composite") {
            return ("nvme".into(), "storage".into(), drive, th.sensor_default_nvme_c, false, None);
        }
        if let Some(n) = rl.strip_prefix("Sensor ") {
            return ("nvme".into(), "storage".into(), format!("Sensor {}", n), th.sensor_default_nvme_c, true, Some(drive));
        }
        return ("nvme".into(), "storage".into(), format!("{} {}", drive, rl), th.sensor_default_nvme_c, true, Some(drive));
    }
    if chip == "drivetemp" {
        let drive = r.device_model.clone().unwrap_or_else(|| "Drive".to_string());
        return ("hdd".into(), "storage".into(), drive, th.sensor_default_hdd_c, false, None);
    }
    if chip.starts_with("spd5118") || chip.starts_with("jc42") {
        return ("memory".into(), "memory".into(), format!("Memory DIMM ({})", rl), th.sensor_default_mem_c, false, None);
    }
    if is_super_io(chip) {
        if rl.eq_ignore_ascii_case("SYSTIN") {
            return ("board".into(), "board".into(), "Motherboard".into(), th.sensor_default_board_c, false, None);
        }
        if rl.eq_ignore_ascii_case("CPUTIN") {
            return ("board".into(), "board".into(), "CPU socket".into(), th.sensor_default_board_c, false, None);
        }
        return ("board".into(), "board".into(), rl.to_string(), th.sensor_default_board_c, false, None);
    }
    if chip == "acpitz" {
        return ("board".into(), "board".into(), "ACPI zone".into(), th.sensor_default_board_c, false, None);
    }
    if chip.starts_with("iwlwifi") || chip.starts_with("mt7921") {
        return ("other".into(), "other".into(), "Wi-Fi".into(), th.sensor_default_board_c, false, None);
    }
    if r.is_thermal_zone {
        let nice = rl
            .split(['-', '_'])
            .filter(|s| !s.is_empty())
            .map(|w| {
                let mut c = w.chars();
                match c.next() {
                    Some(first) => first.to_uppercase().collect::<String>() + c.as_str(),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        let low = rl.to_ascii_lowercase();
        let (kind, grp, def) = if low.contains("cpu") || low.contains("soc") {
            ("cpu_pkg", "cpu", th.sensor_default_cpu_c)
        } else if low.contains("gpu") {
            ("gpu", "gpu", th.sensor_default_gpu_c)
        } else {
            ("board", "board", th.sensor_default_board_c)
        };
        return (kind.into(), grp.into(), nice, def, false, None);
    }
    ("other".into(), "other".into(), format!("{} {}", chip, rl), th.sensor_default_board_c, false, None)
}

impl SensorTracker {
    pub fn process(
        &mut self,
        raw_temps: &[RawTempReading],
        raw_fans: &[RawFanReading],
        arch: &str,
        th: &Thresholds,
    ) -> SensorsMetrics {
        let is_arm = arch.contains("aarch64") || arch.contains("arm");

        for r in raw_temps {
            let entry = self.history.entry(r.id.clone()).or_default();
            entry.push(r.c);
            if entry.len() > 12 {
                entry.remove(0);
            }
            self.min_val
                .entry(r.id.clone())
                .and_modify(|m| { if r.c < *m { *m = r.c; } })
                .or_insert(r.c);
            self.max_val
                .entry(r.id.clone())
                .and_modify(|m| { if r.c > *m { *m = r.c; } })
                .or_insert(r.c);
        }

        let k10_tctl_hist = raw_temps
            .iter()
            .find(|r| r.chip == "k10temp" && (r.raw_label.eq_ignore_ascii_case("Tctl") || r.raw_label.eq_ignore_ascii_case("Tdie")))
            .and_then(|r| self.history.get(&r.id).cloned());

        let mut all_temps = Vec::new();
        for r in raw_temps {
            let (kind, group, label, default_lim, expandable, parent) = classify_sensor(r, th);
            let limit = r.crit.or(r.max).unwrap_or(default_lim);
            let hist = self.history.get(&r.id).map(Vec::as_slice).unwrap_or(&[]);

            let mut hidden_reason: Option<String> = None;
            if r.c == 0.0 && hist.iter().all(|&v| v == 0.0) {
                hidden_reason = Some("constant_zero".to_string());
            } else if r.c < -20.0 || r.c > 150.0 {
                hidden_reason = Some("out_of_range".to_string());
            } else if !is_arm && r.c < 10.0 {
                hidden_reason = Some("below_ambient".to_string());
            } else if is_super_io(&r.chip)
                && (r.raw_label.starts_with("AUXTIN") || r.raw_label.starts_with("PCH_"))
            {
                let constant = hist.len() >= 10
                    && hist.windows(2).all(|w| (w[0] - w[1]).abs() < 0.01);
                let suspicious_cold = !is_arm && r.c < 18.0;
                if constant || suspicious_cold {
                    hidden_reason = Some("constant_auxiliary".to_string());
                }
            } else if is_super_io(&r.chip) && r.raw_label.starts_with("TSI") {
                if let Some(ref kh) = k10_tctl_hist {
                    let same_now = kh.last().map(|&kv| (kv - r.c).abs() <= 0.5).unwrap_or(false);
                    let same_hist = hist.len() >= 10
                        && kh.len() >= 10
                        && hist.iter().rev().take(10).zip(kh.iter().rev().take(10)).all(|(a, b)| (a - b).abs() <= 0.5);
                    if same_hist || (hist.len() < 10 && same_now) {
                        hidden_reason = Some("duplicate_alias".to_string());
                    }
                }
            }

            let status = if r.c >= limit {
                SensorStatus::Down
            } else if r.c >= limit - th.sensor_warn_margin_c {
                SensorStatus::Warn
            } else {
                SensorStatus::Ok
            };

            all_temps.push(TempSensor {
                id: r.id.clone(),
                kind,
                group,
                chip: r.chip.clone(),
                raw_label: r.raw_label.clone(),
                label,
                c: r.c,
                max: r.max,
                crit: r.crit,
                limit,
                status,
                expandable,
                parent,
                hidden_reason,
                session_min: *self.min_val.get(&r.id).unwrap_or(&r.c),
                session_max: *self.max_val.get(&r.id).unwrap_or(&r.c),
            });
        }

        let temps: Vec<TempSensor> = all_temps
            .iter()
            .filter(|t| t.hidden_reason.is_none())
            .cloned()
            .collect();

        let primary_hero = temps
            .iter()
            .filter(|t| !t.expandable)
            .min_by(|a, b| {
                let ma = a.limit - a.c;
                let mb = b.limit - b.c;
                ma.partial_cmp(&mb).unwrap_or(std::cmp::Ordering::Equal)
            })
            .or_else(|| {
                temps.iter().min_by(|a, b| {
                    (a.limit - a.c)
                        .partial_cmp(&(b.limit - b.c))
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
            });

        let mut fans = Vec::new();
        for f in raw_fans {
            let ever = self.fan_ever_nonzero.entry(f.id.clone()).or_insert(false);
            if f.rpm > 0 {
                *ever = true;
            }
            let hidden = f.rpm == 0 && !*ever;
            let status = if f.rpm == 0 && *ever {
                SensorStatus::Warn
            } else {
                SensorStatus::Ok
            };
            fans.push(FanSensor {
                id: f.id.clone(),
                chip: f.chip.clone(),
                label: f.label.clone(),
                rpm: f.rpm,
                status,
                hidden,
            });
        }

        SensorsMetrics {
            hero_label: primary_hero.map(|t| t.label.clone()),
            hero_c: primary_hero.map(|t| t.c),
            hero_margin_c: primary_hero.map(|t| t.limit - t.c),
            temps,
            all_temps,
            fans,
            power: Vec::new(),
        }
    }
}
