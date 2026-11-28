use serde::{Deserialize, Serialize};
use serde_json::json;
use crate::safety::shq;

pub const MAX_OUTPUT: usize = 256 * 1024;
pub const MAX_COMMAND: usize = 64 * 1024;
pub const QUIET_MAX: u64 = 600;
pub const RUN_MAX: u64 = 3600;
pub const TICK_SECS: u64 = 2;
const MARK: &str = "@@orbit-cast ";
const MAX_HEAD: usize = 128;

pub fn limit(secs: u64) -> Option<u64> {
    (1..=QUIET_MAX).contains(&secs).then_some(secs)
}

pub fn check(command: &str) -> Result<(), &'static str> {
    if command.trim().is_empty() {
        Err("empty_command")
    } else if command.len() > MAX_COMMAND {
        Err("command_too_long")
    } else if command.contains('\0') {
        Err("bad_command")
    } else {
        Ok(())
    }
}


pub fn script(command: &str) -> String {
    format!(
        "exec 2>&1\ng=$(awk '$5==$6{{print $5}}' /proc/$$/stat 2>/dev/null)\n[ -d /proc/$$ ] || g=$(ps -o pgid= -p $$ 2>/dev/null)\nprintf '{}%s %s\\n' \"$$\" $g\nunset g\nc={}\neval \"unset c\n$c\" </dev/null\n",
        MARK,
        shq(command)
    )
}

pub fn stop_script(pid: u32, group: Option<u32>) -> Option<String> {
    if pid <= 1 || group.is_some_and(|g| g <= 1) {
        return None;
    }
    Some(match group {
        Some(g) => format!("kill -s TERM -- -{g} 2>/dev/null || kill -s TERM -{g} 2>/dev/null || kill -s TERM {pid} 2>/dev/null\nsleep 1\nkill -s KILL -- -{g} 2>/dev/null || kill -s KILL -{g} 2>/dev/null\nexit 0\n"),
        None => format!("kill -s TERM {pid} 2>/dev/null\nsleep 1\nkill -s KILL {pid} 2>/dev/null\nexit 0\n"),
    })
}

#[derive(Debug, Default)]
pub struct Output {
    head: Vec<u8>,
    headed: bool,
    pid: Option<u32>,
    group: Option<u32>,
    carry: Vec<u8>,
    sent: usize,
    truncated: bool,
}

fn incomplete_tail(bytes: &[u8]) -> usize {
    let n = bytes.len();
    for back in 1..=n.min(3) {
        let b = bytes[n - back];
        if b & 0xC0 == 0x80 {
            continue;
        }
        let need = if b >= 0xF0 { 4 } else if b >= 0xE0 { 3 } else if b >= 0xC0 { 2 } else { 1 };
        return if need > back { back } else { 0 };
    }
    0
}

impl Output {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn pid(&self) -> Option<u32> {
        self.pid
    }

    pub fn group(&self) -> Option<u32> {
        self.group
    }

    pub fn bytes(&self) -> usize {
        self.sent
    }

    pub fn truncated(&self) -> bool {
        self.truncated
    }

    pub fn stop_script(&self) -> Option<String> {
        stop_script(self.pid?, self.group)
    }

    pub fn feed(&mut self, data: &[u8]) -> String {
        if self.headed {
            return self.take(data);
        }
        self.head.extend_from_slice(data);
        let Some(nl) = self.head.iter().position(|b| *b == b'\n') else {
            if self.head.len() > MAX_HEAD || !MARK.as_bytes().starts_with(&self.head[..self.head.len().min(MARK.len())]) {
                self.headed = true;
                let head = std::mem::take(&mut self.head);
                return self.take(&head);
            }
            return String::new();
        };
        self.headed = true;
        let head = std::mem::take(&mut self.head);
        let line = String::from_utf8_lossy(&head[..nl]).to_string();
        match line.strip_prefix(MARK) {
            Some(ids) => {
                let mut it = ids.split_whitespace().map(|w| w.parse::<u32>().ok());
                self.pid = it.next().flatten();
                self.group = it.next().flatten();
                self.take(&head[nl + 1..])
            }
            None => self.take(&head),
        }
    }

    fn take(&mut self, data: &[u8]) -> String {
        if self.truncated || data.is_empty() {
            return String::new();
        }
        let room = MAX_OUTPUT - self.sent;
        let keep = data.len().min(room);
        if data.len() > room {
            self.truncated = true;
        }
        self.sent += keep;
        let mut bytes = std::mem::take(&mut self.carry);
        bytes.extend_from_slice(&data[..keep]);
        let cut = if self.truncated { 0 } else { incomplete_tail(&bytes) };
        self.carry = bytes.split_off(bytes.len() - cut);
        String::from_utf8_lossy(&bytes).into_owned()
    }

    pub fn finish(&mut self) -> String {
        let mut text = String::new();
        if !self.headed {
            self.headed = true;
            let head = std::mem::take(&mut self.head);
            text = self.take(&head);
        }
        text.push_str(&String::from_utf8_lossy(&std::mem::take(&mut self.carry)));
        text
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Done,
    Failed,
    Stopped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Finish {
    Exited(Option<u32>),
    TimeLimit,
    Full,
    Dropped,
    Lost,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct End {
    pub state: State,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub ms: u64,
    pub bytes: usize,
    pub truncated: bool,
}

pub fn end(how: Finish, ms: u64, out: &Output) -> End {
    let (state, code, reason) = match how {
        Finish::Exited(Some(c)) => (State::Done, Some(c), None),
        Finish::Exited(None) => (State::Failed, None, Some("signal")),
        Finish::TimeLimit => (State::Failed, None, Some("time_limit")),
        Finish::Full => (State::Failed, None, Some("output_limit")),
        Finish::Dropped => (State::Stopped, None, None),
        Finish::Lost => (State::Failed, None, Some("unreachable")),
    };
    End { state, code, reason: reason.map(str::to_string), ms, bytes: out.bytes(), truncated: out.truncated() || how == Finish::Full }
}

pub fn chunk_line(text: &str) -> String {
    json!({ "o": text }).to_string()
}

pub fn tick_line(ms: u64) -> String {
    json!({ "t": ms }).to_string()
}

pub fn end_line(end: &End) -> String {
    json!({ "end": end }).to_string()
}
