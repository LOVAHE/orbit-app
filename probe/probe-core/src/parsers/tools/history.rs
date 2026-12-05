use crate::frame::RawFrame;
use serde::Serialize;

pub const HISTORY_LINES: usize = 2000;
pub const HISTORY_LINE_MAX: usize = 4096;

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct HistoryReport {
    pub lines: Vec<String>,
    pub tools: Vec<String>,
}

fn body(text: &str) -> (u64, Vec<&str>) {
    let mut mtime = 0;
    let mut out = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix('=') {
            mtime = rest.trim().parse().unwrap_or(0);
        } else if let Some(rest) = line.strip_prefix(':') {
            out.push(rest);
        }
    }
    (mtime, out)
}

fn joined(lines: &[&str], each: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let mut out = Vec::new();
    let mut held: Option<String> = None;
    for line in lines {
        let piece = match &mut held {
            Some(h) => {
                h.push('\n');
                h.push_str(line);
                None
            }
            None => each(line),
        };
        if let Some(p) = piece {
            held = Some(p);
        }
        let open = held.as_ref().is_some_and(|h| h.ends_with('\\') && !h.ends_with("\\\\"));
        if open {
            let h = held.as_mut().unwrap();
            h.pop();
        } else if let Some(h) = held.take() {
            out.push(h);
        }
    }
    if let Some(h) = held {
        out.push(h);
    }
    out
}

pub fn parse_bash(text: &str) -> Vec<String> {
    let (_, lines) = body(text);
    lines
        .into_iter()
        .filter(|l| !(l.len() > 1 && l.starts_with('#') && l[1..].bytes().all(|b| b.is_ascii_digit())))
        .map(str::to_string)
        .collect()
}

pub fn parse_zsh(text: &str) -> Vec<String> {
    let (_, lines) = body(text);
    joined(&lines, |l| {
        if let Some(rest) = l.strip_prefix(": ") {
            if let Some(semi) = rest.find(';') {
                let stamp = &rest[..semi];
                if stamp.split(':').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())) {
                    return Some(rest[semi + 1..].to_string());
                }
            }
        }
        Some(l.to_string())
    })
}

pub fn parse_fish(text: &str) -> Vec<String> {
    let (_, lines) = body(text);
    lines
        .into_iter()
        .filter_map(|l| l.strip_prefix("- cmd: "))
        .map(|cmd| {
            let mut out = String::with_capacity(cmd.len());
            let mut it = cmd.chars();
            while let Some(c) = it.next() {
                if c != '\\' {
                    out.push(c);
                    continue;
                }
                match it.next() {
                    Some('n') => out.push('\n'),
                    Some('\\') => out.push('\\'),
                    Some(o) => {
                        out.push('\\');
                        out.push(o);
                    }
                    None => out.push('\\'),
                }
            }
            out
        })
        .collect()
}

pub fn hidden(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{600}'..='\u{605}' | '\u{61c}' | '\u{6dd}' | '\u{70f}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}')
}

pub fn parse_history(frame: &RawFrame) -> HistoryReport {
    let mut parts: Vec<(u64, usize, Vec<String>)> = Vec::new();
    for (i, (name, parse)) in [("history.bash", parse_bash as fn(&str) -> Vec<String>), ("history.zsh", parse_zsh), ("history.fish", parse_fish)].into_iter().enumerate() {
        if let Some(text) = frame.sections.get(name) {
            parts.push((body(text).0, i, parse(text)));
        }
    }
    parts.sort_by_key(|(t, i, _)| (*t, *i));
    let mut lines: Vec<String> = parts
        .into_iter()
        .flat_map(|(_, _, l)| l)
        .map(|l| l.chars().filter(|c| !hidden(*c)).map(|c| if c == '\t' { ' ' } else { c }).collect::<String>().trim().to_string())
        .filter(|l| !l.is_empty() && l.len() <= HISTORY_LINE_MAX && !l.contains('\u{fffd}') && !l.chars().any(|c| c.is_control() && c != '\n' && c != '\t'))
        .collect();
    if lines.len() > HISTORY_LINES {
        lines.drain(..lines.len() - HISTORY_LINES);
    }
    let tools = frame
        .sections
        .get("history.tools")
        .map(String::as_str)
        .unwrap_or("")
        .lines()
        .map(str::trim)
        .filter(|t| !t.is_empty() && t.len() <= 32 && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.'))
        .map(str::to_string)
        .collect();
    HistoryReport { lines, tools }
}
