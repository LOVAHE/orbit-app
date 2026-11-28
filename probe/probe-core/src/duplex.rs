use crate::agentchat::{failure_code, failure_line, Event};
use serde::Deserialize;
use std::collections::BTreeMap;

pub const ANSWER_MAX: usize = 64 * 1024;
pub const EARLY_MAX: usize = 40;
pub const EARLY_BYTES: usize = 64 * 1024;

#[derive(Debug, Default)]
pub struct Early {
    lines: Vec<String>,
    bytes: usize,
}

impl Early {
    pub fn keep(&mut self, line: &str) {
        if self.lines.len() < EARLY_MAX && self.bytes < EARLY_BYTES {
            let mut end = line.len().min(EARLY_BYTES - self.bytes);
            while !line.is_char_boundary(end) {
                end -= 1;
            }
            self.bytes += end;
            self.lines.push(line[..end].to_string());
        }
    }

    pub fn take(&mut self) -> Vec<String> {
        self.bytes = 0;
        std::mem::take(&mut self.lines)
    }
}

pub fn text_line(line: &str) -> Event {
    if failure_line(line) {
        Event::Error { text: line.trim().to_string(), code: failure_code(line) }
    } else {
        Event::Other { kind: "text".into(), raw: line.to_string() }
    }
}

pub fn shortened(mut text: String, max: usize) -> String {
    if text.len() > max {
        let mut end = max;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text.push_str("\n…");
    }
    text
}

pub fn title(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(crate::agentlog::TITLE_MAX).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Starting,
    Running,
    Done,
    Stopped,
    Fallback,
}

impl Phase {
    pub fn over(self) -> bool {
        matches!(self, Phase::Done | Phase::Stopped | Phase::Fallback)
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Step {
    pub events: Vec<Event>,
    pub write: Vec<String>,
    pub close: bool,
}

impl Step {
    pub fn push(&mut self, ev: Event) {
        self.events.push(ev);
    }

    pub fn send(&mut self, line: String) {
        self.write.push(line);
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Answer {
    #[serde(default)]
    pub choice: Option<usize>,
    #[serde(default)]
    pub answers: BTreeMap<String, Vec<String>>,
}

impl Answer {
    pub fn size(&self) -> usize {
        self.answers.iter().map(|(k, v)| k.len() + v.iter().map(|x| x.len() + 4).sum::<usize>()).sum()
    }
}

pub trait Driver: Send {
    fn start(&mut self) -> Step;
    fn cwd(&mut self, _dir: &str) {}
    fn line(&mut self, line: &str) -> Step;
    fn answer(&mut self, request: &str, answer: &Answer) -> Result<Step, &'static str>;
    fn interrupt(&mut self) -> Step;
    fn exited(&mut self) -> Step;
    fn phase(&self) -> Phase;
    #[cfg(feature = "testing")]
    fn session(&self) -> Option<&str>;
    #[cfg(feature = "testing")]
    fn waiting(&self) -> usize;
    fn failure(&self) -> Option<&'static str> {
        None
    }
    fn start_limit(&self) -> u64 {
        30
    }
}

pub trait Probe: Send {
    fn start(&mut self) -> crate::codex::QStep;
    fn cwd(&mut self, _dir: &str) {}
    fn line(&mut self, line: &str) -> crate::codex::QStep;
    fn exited(&mut self) -> crate::codex::Got;
}

impl Probe for crate::codex::Query {
    fn start(&mut self) -> crate::codex::QStep {
        crate::codex::Query::start(self)
    }

    fn cwd(&mut self, dir: &str) {
        crate::codex::Query::cwd(self, dir)
    }

    fn line(&mut self, line: &str) -> crate::codex::QStep {
        crate::codex::Query::line(self, line)
    }

    fn exited(&mut self) -> crate::codex::Got {
        crate::codex::Query::exited(self)
    }
}
