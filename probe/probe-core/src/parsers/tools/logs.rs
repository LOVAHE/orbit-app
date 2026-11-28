use crate::frame::RawFrame;
use crate::calendar::{civil_from_days, days_from_civil};
use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct LogLine {
    pub ts: f64,
    pub prio: Option<u8>,
    pub source: String,
    pub pid: Option<u32>,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct LogsReport {
    pub error: Option<String>,
    pub limited: Option<String>,
    pub lines: Vec<LogLine>,
    pub kind: String,
    pub next: Option<String>,
    pub counts: Option<LogCounts>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct LogCount {
    pub k: String,
    pub n: u64,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct LogCounts {
    pub matched: u64,
    pub capped: bool,
    pub levels: Vec<LogCount>,
    pub sources: Vec<LogCount>,
}

pub const PAGE: u32 = 200;
pub const PAGE_MAX: u32 = 500;
pub const COUNT_MAX: u64 = 20_000;
pub const TEXT_WINDOW: u64 = 5_000;
pub const SOURCES_MAX: usize = 100;
pub const RANGES: &[&str] = &["15m", "1h", "today", "boot"];
pub const LEVELS: &[&str] = &["e", "w", "i"];

pub fn ident_name(name: &str) -> Option<&str> {
    let fine = !name.is_empty() && name.len() <= 64 && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'@' | b'_' | b'.' | b':' | b'-')) && !name.starts_with('-');
    fine.then_some(name)
}

pub fn source_ok(source: &str) -> bool {
    match source.split_once(':') {
        Some(("u", name)) => crate::actions::unit_name(name).is_some(),
        Some(("t", name)) => ident_name(name).is_some(),
        _ => false,
    }
}

pub fn cursor_ok(cursor: &str) -> bool {
    if !cursor.is_empty() && cursor.len() <= 6 && cursor.bytes().all(|b| b.is_ascii_digit()) {
        return cursor.parse::<u64>().is_ok_and(|n| n < TEXT_WINDOW);
    }
    cursor.len() <= 512
        && !cursor.is_empty()
        && cursor.split(';').all(|part| {
            let b = part.as_bytes();
            b.len() >= 3 && b[0].is_ascii_lowercase() && b[1] == b'=' && b[2..].iter().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(c))
        })
}

fn encode_cursor(cursor: &str) -> String {
    cursor.replace(';', ".").replace('=', ":")
}

pub fn logs_args(range: &str, level: &str, source: &str, cursor: &str, n: u32, counts: bool) -> Result<Vec<String>, &'static str> {
    let pick = |v: &str, set: &[&str]| -> Result<String, &'static str> {
        if v.is_empty() {
            Ok("_".into())
        } else if set.contains(&v) {
            Ok(v.into())
        } else {
            Err("bad_value")
        }
    };
    let source = if source.is_empty() {
        "_".to_string()
    } else if source_ok(source) {
        source.to_string()
    } else {
        return Err("bad_name");
    };
    let cursor = if cursor.is_empty() {
        "_".to_string()
    } else if cursor_ok(cursor) {
        encode_cursor(cursor)
    } else {
        return Err("bad_value");
    };
    Ok(vec![n.clamp(10, PAGE_MAX).to_string(), pick(level, LEVELS)?, source, pick(range, RANGES)?, cursor, if counts { "c" } else { "_" }.to_string()])
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct LogSpace {
    pub journalctl: bool,
    pub journal: Option<u64>,
    pub oldest: Option<f64>,
    pub limited: Option<String>,
    pub files: Option<u64>,
    pub partial: bool,
}

fn size_token(text: &str) -> Option<u64> {
    text.split_whitespace().find_map(|w| {
        let w = w.trim_end_matches(['.', ',']);
        let unit = w.chars().last()?;
        let mul: f64 = match unit {
            'B' => 1.0,
            'K' => 1024.0,
            'M' => 1024.0 * 1024.0,
            'G' => 1024.0 * 1024.0 * 1024.0,
            'T' => 1024.0 * 1024.0 * 1024.0 * 1024.0,
            _ => return None,
        };
        let num = &w[..w.len() - 1];
        (!num.is_empty() && num.bytes().all(|b| b.is_ascii_digit() || b == b'.')).then(|| num.parse::<f64>().ok()).flatten().map(|v| (v * mul).round() as u64)
    })
}

pub fn parse_space(frame: &RawFrame) -> LogSpace {
    let mut out = LogSpace { limited: frame.errors.get("space.journal").cloned(), ..Default::default() };
    if let Some(text) = frame.sections.get("space.journal") {
        out.journalctl = true;
        out.journal = size_token(text);
    }
    if out.journalctl && out.limited.is_some() {
        out.journal = None;
    }
    if let Some(first) = frame.sections.get("space.oldest").and_then(|t| t.lines().find_map(journal_line)) {
        out.oldest = (first.ts > 0.0).then_some(first.ts);
    }
    if let Some(text) = frame.sections.get("space.files") {
        let mut status = 0;
        for line in text.lines() {
            let mut w = line.split_whitespace();
            match (w.next(), w.next()) {
                (Some("status"), Some(v)) => status = v.parse().unwrap_or(1),
                (Some(kb), Some(_)) => {
                    if let Ok(kb) = kb.parse::<u64>() {
                        out.files = Some(kb * 1024);
                    }
                }
                _ => {}
            }
        }
        if status == 124 || status >= 126 {
            out.files = None;
        }
        out.partial = status != 0 && out.files.is_some();
    }
    out
}

fn field(v: &Value, key: &str) -> String {
    match v.get(key) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(bytes)) => String::from_utf8_lossy(&bytes.iter().filter_map(|b| b.as_u64().map(|n| n as u8)).collect::<Vec<u8>>()).into_owned(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn rfc3339(ts: &str) -> Option<f64> {
    let b = ts.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || (b[10] != b'T' && b[10] != b'_') || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let n = |a: usize, z: usize| ts.get(a..z)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, se) = (n(0, 4)?, n(5, 7)?, n(8, 10)?, n(11, 13)?, n(14, 16)?, n(17, 19)?);
    let rest = &ts[19..];
    let (frac, zone) = match rest.strip_prefix('.') {
        Some(r) => {
            let end = r.find(|c: char| !c.is_ascii_digit()).unwrap_or(r.len());
            (format!("0.{}", &r[..end]).parse::<f64>().unwrap_or(0.0), &r[end..])
        }
        None => (0.0, rest),
    };
    let offset = match zone {
        "" | "Z" => 0,
        z if z.len() == 6 && z.is_ascii() && (z.starts_with('+') || z.starts_with('-')) => {
            let v = z[1..3].parse::<i64>().ok()? * 3600 + z[4..6].parse::<i64>().ok()? * 60;
            if z.starts_with('-') { -v } else { v }
        }
        _ => return None,
    };
    Some((days_from_civil(y, mo, d) * 86400 + h * 3600 + mi * 60 + se - offset) as f64 + frac)
}

fn bsd_time(words: &[&str], now: f64, offset: i64) -> Option<f64> {
    let mo = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"].iter().position(|m| *m == words[0])? as i64 + 1;
    let d = words[1].parse::<i64>().ok().filter(|d| (1..=31).contains(d))?;
    let mut hms = words[2].split(':').map(|v| v.parse::<i64>().ok());
    let (h, mi, se) = (hms.next()??, hms.next()??, hms.next()??);
    if now <= 0.0 {
        return None;
    }
    let local_now = now as i64 + offset;
    let year = civil_from_days(local_now.div_euclid(86400)).0;
    let at = |y: i64| (days_from_civil(y, mo, d) * 86400 + h * 3600 + mi * 60 + se - offset) as f64;
    let ts = at(year);
    Some(if ts > now + 86400.0 { at(year - 1) } else { ts })
}

fn utc_offset(zone: &str) -> i64 {
    let z = zone.trim();
    if z.len() != 5 || !z.is_ascii() || !(z.starts_with('+') || z.starts_with('-')) {
        return 0;
    }
    let v = z[1..3].parse::<i64>().unwrap_or(0) * 3600 + z[3..5].parse::<i64>().unwrap_or(0) * 60;
    if z.starts_with('-') { -v } else { v }
}

fn text_line(line: &str, now: f64, offset: i64) -> LogLine {
    let starts: Vec<usize> = line.char_indices().filter(|&(i, c)| !c.is_whitespace() && (i == 0 || line[..i].ends_with(char::is_whitespace))).map(|(i, _)| i).collect();
    let words: Vec<&str> = line.split_whitespace().collect();
    let mut out = LogLine { text: line.to_string(), ..Default::default() };
    let (ts, skip) = match words.first().and_then(|w| rfc3339(w)) {
        Some(ts) => (ts, if words.get(1).is_some_and(|w| w.ends_with(':') && w.contains('.')) { 1 } else { 2 }),
        None if words.len() > 4 && words[0].len() == 3 && words[0].chars().all(|c| c.is_ascii_alphabetic()) && words[2].matches(':').count() == 2 => match bsd_time(&words, now, offset) {
            Some(ts) => (ts, 4),
            None => return out,
        },
        None => return out,
    };
    out.ts = ts;
    let mut used = skip;
    if let Some((fac, lvl)) = words.get(used).and_then(|w| w.trim_end_matches(':').split_once('.')) {
        let prio = ["emerg", "alert", "crit", "err", "warn", "notice", "info", "debug"].iter().position(|p| lvl.starts_with(p) && !fac.is_empty() && fac.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()));
        if let Some(p) = prio {
            out.prio = Some(p as u8);
            used += 1;
        }
    }
    if let Some(tag) = words.get(used).and_then(|w| w.strip_suffix(':')) {
        let (ident, pid) = match tag.split_once('[') {
            Some((i, p)) => (i, p.trim_end_matches(']').parse().ok()),
            None => (tag, None),
        };
        out.source = ident.to_string();
        out.pid = pid;
        used += 1;
    }
    out.text = starts.get(used).map(|&i| line[i..].trim_end().to_string()).unwrap_or_default();
    out
}

fn journal_line(line: &str) -> Option<LogLine> {
    let v = serde_json::from_str::<Value>(line).ok()?;
    let unit = field(&v, "_SYSTEMD_UNIT");
    let ident = field(&v, "SYSLOG_IDENTIFIER");
    let cursor = field(&v, "__CURSOR");
    Some(LogLine {
        ts: field(&v, "__REALTIME_TIMESTAMP").parse::<f64>().unwrap_or(0.0) / 1e6,
        prio: field(&v, "PRIORITY").parse().ok(),
        source: if ident.is_empty() { unit.clone() } else { ident },
        pid: field(&v, "_PID").parse().ok(),
        text: field(&v, "MESSAGE"),
        cursor: cursor_ok(&cursor).then_some(cursor),
        unit: (!unit.is_empty()).then_some(unit),
    })
}

fn parse_counts(text: &str, journal: bool) -> LogCounts {
    let mut out = LogCounts::default();
    let mut scanned = 0;
    for line in text.lines() {
        let mut w = line.splitn(3, ' ');
        match (w.next(), w.next(), w.next()) {
            (Some("scan"), Some(n), None) => scanned = n.parse().unwrap_or(0),
            (Some("match"), Some(n), None) => out.matched = n.parse().unwrap_or(0),
            (Some("level"), Some(k), Some(n)) if journal && LEVELS.contains(&k) => {
                if let Ok(n) = n.parse() {
                    out.levels.push(LogCount { k: k.to_string(), n });
                }
            }
            (Some("src"), Some(n), Some(k)) => {
                let k = if journal { k.to_string() } else { format!("t:{k}") };
                if let (Ok(n), true) = (n.parse(), source_ok(&k)) {
                    out.sources.push(LogCount { k, n });
                }
            }
            _ => {}
        }
    }
    out.levels.sort_by_key(|c| LEVELS.iter().position(|l| *l == c.k));
    out.sources.sort_by(|a, b| b.n.cmp(&a.n).then_with(|| a.k.cmp(&b.k)));
    out.sources.truncate(SOURCES_MAX);
    out.capped = journal && scanned >= COUNT_MAX;
    out
}

pub fn parse_logs(frame: &RawFrame) -> LogsReport {
    let mut report = LogsReport { error: frame.errors.get("logs").cloned(), limited: frame.errors.get("logs.access").cloned(), ..Default::default() };
    if let Some(journal) = frame.sections.get("logs.journal") {
        report.kind = "journal".into();
        for line in journal.lines() {
            let Some(entry) = journal_line(line) else { continue };
            report.lines.push(entry);
        }
        report.lines.sort_by(|a, b| b.ts.total_cmp(&a.ts));
    } else if let Some(text) = frame.sections.get("logs.text") {
        report.kind = "text".into();
        let offset = frame.sections.get("logs.clock").map(|z| utc_offset(z)).unwrap_or(0);
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            report.lines.push(text_line(line, frame.ts, offset));
        }
        report.lines.reverse();
    }
    let journal = report.kind == "journal";
    report.counts = frame.sections.get("logs.counts").map(|t| parse_counts(t, journal));
    report.next = if journal {
        let want = frame.sections.get("logs.page").and_then(|t| t.lines().find_map(|l| l.strip_prefix("want ")?.trim().parse::<usize>().ok()));
        match want {
            Some(n) if n > 0 && report.lines.len() >= n => report.lines.last().and_then(|l| l.cursor.clone()),
            _ => None,
        }
    } else {
        frame.sections.get("logs.page").and_then(|t| t.lines().find_map(|l| l.strip_prefix("next ").map(|v| v.trim().to_string()))).filter(|c| cursor_ok(c))
    };
    report
}

pub const FOLLOW_SECS: u64 = 900;
pub const FOLLOW_PER_SEC: u32 = 40;
pub const FOLLOW_TOTAL: u32 = 20_000;
const FOLLOW_LINE_MAX: usize = 16 * 1024;

pub fn follow_level(level: &str) -> &'static str {
    match level {
        "e" => "e",
        "w" => "w",
        "i" => "i",
        _ => "",
    }
}

fn prio_span(level: &str) -> Option<(u8, u8)> {
    match follow_level(level) {
        "e" => Some((0, 3)),
        "w" => Some((4, 4)),
        "i" => Some((5, 7)),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FollowSource {
    Journal,
    Text,
}

#[derive(Debug, Clone, Default)]
pub struct LogFollow {
    pub source: Option<FollowSource>,
    pub pid: Option<u32>,
    pub error: Option<String>,
    offset: i64,
    span: Option<(u8, u8)>,
    only: Option<String>,
    rest: Vec<u8>,
    head: String,
}

impl LogFollow {
    pub fn new(level: &str, token: &str) -> Self {
        let head = if token.len() >= 16 && token.bytes().all(|b| b.is_ascii_hexdigit()) { format!("@@follow {token} ") } else { String::new() };
        LogFollow { span: prio_span(level), head, ..Default::default() }
    }

    pub fn only(mut self, source: &str) -> Self {
        self.only = source.strip_prefix("t:").or_else(|| source.strip_prefix("u:")).filter(|_| source_ok(source)).map(String::from);
        self
    }

    pub fn push(&mut self, data: &[u8], now: f64) -> Vec<LogLine> {
        self.rest.extend_from_slice(data);
        let mut out = Vec::new();
        while let Some(at) = self.rest.iter().position(|b| *b == b'\n') {
            let raw: Vec<u8> = self.rest.drain(..=at).collect();
            let line = String::from_utf8_lossy(&raw[..raw.len() - 1]).trim_end_matches('\r').to_string();
            if let Some(entry) = self.line(&line, now) {
                out.push(entry);
            }
        }
        if self.rest.len() > FOLLOW_LINE_MAX {
            self.rest.clear();
        }
        out
    }

    fn line(&mut self, line: &str, now: f64) -> Option<LogLine> {
        if let Some(head) = line.strip_prefix(self.head.as_str()).filter(|_| !self.head.is_empty() && self.source.is_none()) {
            let mut words = head.split_whitespace();
            self.source = match words.next() {
                Some("journal") => Some(FollowSource::Journal),
                Some("text") => Some(FollowSource::Text),
                _ => None,
            };
            self.pid = words.next().and_then(|p| p.parse().ok()).filter(|p| *p > 1);
            self.offset = words.next().map(utc_offset).unwrap_or(0);
            return None;
        }
        if let Some(rest) = line.strip_prefix("@@err ") {
            let mut words = rest.split_whitespace();
            if words.next() == Some("logs") {
                self.error = words.next().map(String::from);
            }
            return None;
        }
        if line.trim().is_empty() || line.starts_with("@@") {
            return None;
        }
        let line = if line.len() > FOLLOW_LINE_MAX { &line[..line.floor_char_boundary(FOLLOW_LINE_MAX)] } else { line };
        let mut entry = match self.source? {
            FollowSource::Journal => journal_line(line)?,
            FollowSource::Text => text_line(line, now, self.offset),
        };
        if let (Some((lo, hi)), Some(prio)) = (self.span, entry.prio) {
            if prio < lo || prio > hi {
                return None;
            }
        }
        if let (Some(FollowSource::Text), Some(only)) = (self.source, &self.only) {
            if entry.source != *only {
                return None;
            }
        }
        if entry.ts <= 0.0 {
            entry.ts = now;
        }
        Some(entry)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Admit {
    Send,
    Skip,
    Stop,
}

#[derive(Debug, Clone, Default)]
pub struct FollowCap {
    pub sent: u32,
    pub skipped: u32,
    second: u64,
    in_second: u32,
}

impl FollowCap {
    pub fn admit(&mut self, elapsed_s: f64) -> Admit {
        if self.sent >= FOLLOW_TOTAL {
            return Admit::Stop;
        }
        let second = elapsed_s.max(0.0) as u64;
        if second != self.second {
            self.second = second;
            self.in_second = 0;
        }
        if self.in_second >= FOLLOW_PER_SEC {
            self.skipped += 1;
            return Admit::Skip;
        }
        self.in_second += 1;
        self.sent += 1;
        Admit::Send
    }
}
