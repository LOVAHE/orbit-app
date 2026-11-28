use crate::safety::{strip_ansi, MAX_SECTION_BYTES};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct RawFrame {
    pub ts: f64,
    pub sections: BTreeMap<String, String>,
    pub errors: BTreeMap<String, String>,
    pub truncated: Vec<String>,
}

#[derive(Debug)]
pub struct FrameStream {
    limit: usize,
    current: Option<RawFrame>,
    active_sec: Option<String>,
    active_buf: String,
    active_truncated: bool,
}

impl FrameStream {
    pub fn new() -> Self {
        Self::with_limit(MAX_SECTION_BYTES)
    }

    pub fn with_limit(limit: usize) -> Self {
        Self { limit, current: None, active_sec: None, active_buf: String::new(), active_truncated: false }
    }

    pub fn push_line(&mut self, raw_line: &str) -> Option<RawFrame> {
        let line = strip_ansi(raw_line);
        let trimmed = line.trim_end_matches('\n');
        if let Some(rest) = trimmed.strip_prefix("@@frame ") {
            self.finish_section();
            let ts = rest.trim().parse::<f64>().unwrap_or(0.0);
            self.current = Some(RawFrame {
                ts,
                ..Default::default()
            });
            return None;
        }
        if trimmed == "@@end" {
            self.finish_section();
            return self.current.take();
        }
        if self.current.is_none() {
            return None;
        }
        if let Some(rest) = trimmed.strip_prefix("@@sec ") {
            self.finish_section();
            self.active_sec = Some(rest.trim().to_string());
            self.active_buf.clear();
            self.active_truncated = false;
            return None;
        }
        if let Some(rest) = trimmed.strip_prefix("@@err ") {
            self.finish_section();
            let mut parts = rest.trim().splitn(2, ' ');
            if let (Some(sec), Some(reason)) = (parts.next(), parts.next()) {
                if let Some(frame) = &mut self.current {
                    frame.errors.insert(sec.to_string(), reason.to_string());
                }
            }
            return None;
        }
        if self.active_sec.is_some() && !self.active_truncated {
            let add_len = trimmed.len() + 1;
            if self.active_buf.len() + add_len <= self.limit {
                if !self.active_buf.is_empty() {
                    self.active_buf.push('\n');
                }
                self.active_buf.push_str(trimmed);
            } else {
                self.active_truncated = true;
            }
        }
        None
    }

    fn finish_section(&mut self) {
        if let (Some(sec), Some(frame)) = (self.active_sec.take(), &mut self.current) {
            if self.active_truncated {
                frame.truncated.push(sec.clone());
            }
            frame
                .sections
                .insert(sec, std::mem::take(&mut self.active_buf));
            self.active_truncated = false;
        }
    }
}

impl Default for FrameStream {
    fn default() -> Self {
        Self::new()
    }
}

pub fn parse_frames(input: &str) -> Vec<RawFrame> {
    parse_frames_limit(input, MAX_SECTION_BYTES)
}

pub fn parse_frames_limit(input: &str, limit: usize) -> Vec<RawFrame> {
    let mut stream = FrameStream::with_limit(limit);
    let mut out = Vec::new();
    for line in input.lines() {
        if let Some(frame) = stream.push_line(line) {
            out.push(frame);
        }
    }
    out
}
