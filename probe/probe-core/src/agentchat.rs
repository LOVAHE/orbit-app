use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use crate::safety::shq;

pub use crate::duplex::{Answer, Driver, Phase, Step};

pub const STOP_SCRIPT: &str = include_str!("../../scripts/ondemand/agentstop.sh");

pub const MAX_PROMPT: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Agent {
    Claude,
    Codex,
    Agy,
}

impl Agent {
    pub fn from_id(id: &str) -> Option<Agent> {
        match id {
            "claude" => Some(Agent::Claude),
            "codex" => Some(Agent::Codex),
            "agy" => Some(Agent::Agy),
            _ => None,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Agent::Claude => "claude",
            Agent::Codex => "codex",
            Agent::Agy => "agy",
        }
    }
}

pub fn supported(id: &str) -> bool {
    Agent::from_id(id).is_some()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub agent: Agent,
    pub argv: Vec<String>,
    pub command: String,
    pub stdin: Vec<u8>,
}

const LAUNCH: &str = r##"ORBIT_RUN=$1; export ORBIT_RUN; t="${TMPDIR:-/tmp}"; p="$t/.orbit-exec-$$"; if (umask 077; set -C; printf "#!/bin/sh\n" > "$p" && chmod u+x "$p") 2>/dev/null; then if ! "$p" 2>/dev/null; then d="$HOME/.cache/orbit-tmp"; mkdir -p "$d" 2>/dev/null && chmod 700 "$d" && TMPDIR="$d" && export TMPDIR; fi; rm -f "$p"; fi; q=$(printf "\047"); exec "${SHELL:-sh}" -lc "sh -c ${q}eval \"exec \$ORBIT_RUN\"${q}""##;

const RUN: &str = r##"d=$1; shift; case $d in "~") d=$HOME ;; "~/"*) d=$HOME/${d#"~/"} ;; esac; cd -- "$d" 2>/dev/null || { printf "@@nodir\n"; exit 0; }; g=$(ps -o pgid= -p $$ 2>/dev/null | tr -d " "); case $g in ""|*[!0-9]*) g=""; if [ -r /proc/$$/stat ]; then read -r _ _ _ _ g _ < /proc/$$/stat; fi ;; esac; printf "@@run %s\n" "$g"; exec "$@" 2>&1"##;

const RUN_AT: &str = r##"d=$1; shift; case $d in "~") d=$HOME ;; "~/"*) d=$HOME/${d#"~/"} ;; esac; cd -- "$d" 2>/dev/null || { printf "@@nodir\n"; exit 0; }; g=$(ps -o pgid= -p $$ 2>/dev/null | tr -d " "); case $g in ""|*[!0-9]*) g=""; if [ -r /proc/$$/stat ]; then read -r _ _ _ _ g _ < /proc/$$/stat; fi ;; esac; printf "@@cwd %s\n" "$(pwd -P)"; printf "@@run %s\n" "$g"; exec "$@" 2>&1"##;


fn clean(text: &str) -> bool {
    !text.chars().any(|c| c.is_control() || c == '\'' || c == '\\')
}

pub fn valid_path(agent: Agent, path: &str) -> bool {
    path.starts_with('/') && path.len() <= 1024 && clean(path) && path.rsplit('/').next() == Some(agent.id())
}

pub fn valid_dir(dir: &str) -> bool {
    (dir == "~" || dir.starts_with("~/") || dir.starts_with('/')) && dir.len() <= 4096 && clean(dir)
}

pub fn valid_resume(id: &str) -> bool {
    !id.is_empty() && id.len() <= 200 && id.as_bytes()[0].is_ascii_alphanumeric() && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}

pub fn valid_model(_agent: Agent, model: &str) -> bool {
    !model.is_empty() && model.len() <= 80 && model.as_bytes()[0].is_ascii_alphanumeric() && model.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':' | b'/' | b'[' | b']'))
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ModelChoice {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub default: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub efforts: Vec<String>,
}

pub const MODELS_MAX: usize = 40;

pub fn argv(agent: Agent, path: &str, resume: Option<&str>, model: Option<&str>) -> Vec<String> {
    let mut a: Vec<&str> = vec![path];
    match agent {
        Agent::Claude => {
            a.extend(["-p", "--output-format", "stream-json", "--verbose"]);
            if let Some(m) = model {
                a.extend(["--model", m]);
            }
            if let Some(id) = resume {
                a.extend(["--resume", id]);
            }
        }
        Agent::Codex => {
            a.extend(["exec", "--json", "--skip-git-repo-check"]);
            if let Some(m) = model {
                a.extend(["-m", m]);
            }
            if let Some(id) = resume {
                a.extend(["resume", id]);
            }
            a.push("-");
        }
        Agent::Agy => {
            a.extend(["--input-format", "stream-json", "--output-format", "stream-json"]);
            if let Some(id) = resume {
                a.extend(["--conversation", id]);
            }
        }
    }
    a.into_iter().map(String::from).collect()
}

pub fn stdin_for(agent: Agent, prompt: &str) -> Vec<u8> {
    match agent {
        Agent::Agy => format!("{}\n", json!({ "event": "user", "message": { "content": prompt } })).into_bytes(),
        _ => prompt.as_bytes().to_vec(),
    }
}

pub fn build(agent_id: &str, path: &str, dir: &str, resume: Option<&str>, model: Option<&str>, prompt: &str) -> Result<Run, &'static str> {
    let agent = Agent::from_id(agent_id).ok_or("unsupported")?;
    if !valid_path(agent, path) {
        return Err("bad_path");
    }
    if !valid_dir(dir) {
        return Err("bad_dir");
    }
    let resume = resume.filter(|r| !r.is_empty());
    if resume.is_some_and(|r| !valid_resume(r)) {
        return Err("bad_resume");
    }
    let model = model.filter(|m| !m.is_empty());
    if model.is_some_and(|m| !valid_model(agent, m)) {
        return Err("bad_model");
    }
    if prompt.trim().is_empty() || prompt.len() > MAX_PROMPT {
        return Err("bad_prompt");
    }
    let argv = argv(agent, path, resume, model);
    let command = wrap(RUN, dir, &argv);
    Ok(Run { agent, argv, command, stdin: stdin_for(agent, prompt) })
}

fn wrap(script: &str, dir: &str, argv: &[String]) -> String {
    let run = format!("sh -c {} orbit {} {}", shq(script), shq(dir), argv.iter().map(|a| shq(a)).collect::<Vec<_>>().join(" "));
    format!("sh -c {} orbit {}", shq(LAUNCH), shq(&run))
}

pub fn launch(dir: &str, argv: &[String]) -> String {
    wrap(RUN_AT, dir, argv)
}

pub struct Duplex {
    pub argv: Vec<String>,
    pub command: String,
    pub driver: Box<dyn Driver>,
}

pub fn duplex(agent_id: &str, path: &str, dir: &str, resume: Option<&str>, model: Option<&str>, prompt: &str) -> Result<Duplex, &'static str> {
    let run = build(agent_id, path, dir, resume, model, prompt)?;
    let resume = resume.filter(|r| !r.is_empty()).map(String::from);
    let model = model.filter(|m| !m.is_empty()).map(String::from);
    let argv = match run.agent {
        Agent::Codex => crate::codex::argv(path),
        Agent::Claude => crate::claude::argv(path, resume.as_deref(), model.as_deref()),
        Agent::Agy => crate::agy::argv(path),
    };
    let driver: Box<dyn Driver> = match run.agent {
        Agent::Codex => Box::new(crate::codex::Codex::new(resume, model, prompt.to_string())),
        Agent::Claude => Box::new(crate::claude::Claude::new(prompt.to_string())),
        Agent::Agy => Box::new(crate::agy::Agy::new(resume, model, prompt.to_string())),
    };
    Ok(Duplex { command: launch(dir, &argv), argv, driver })
}

pub fn stop_command(pgid: u32) -> Option<String> {
    (pgid > 1).then(|| format!("sh -s {pgid}"))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "k", rename_all = "snake_case")]
pub enum Event {
    Session { id: String },
    Prompt { text: String },
    Text { id: Option<String>, text: String, delta: bool },
    Reasoning { text: String },
    Tool { id: String, name: String, show: String, input: Value },
    ToolResult { id: String, output: String, error: bool, exit: Option<i64>, done: bool },
    Permission { tool: String, text: String, input: Option<Value> },
    Error {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<String>,
    },
    Done { ok: bool, text: Option<String>, duration_ms: Option<u64>, cost_usd: Option<f64>, turns: Option<u64>, tokens: Option<u64>, usage: Option<Value> },
    Other { kind: String, raw: String },
    Output { id: String, text: String },
    Notice { kind: String, text: String },
    Ask { id: String, kind: String, title: String, text: String, detail: Option<String>, options: Vec<Choice>, questions: Vec<Question> },
    Settled { id: String, key: Option<String>, label: Option<String>, gone: bool },
    Models { list: Value },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    pub key: String,
    pub label: Option<String>,
    pub note: Option<String>,
    pub tone: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Question {
    pub id: String,
    pub title: String,
    pub text: String,
    pub options: Vec<QOption>,
    pub other: bool,
    pub secret: bool,
    pub input: String,
    pub required: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QOption {
    pub label: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Marker {
    Started(u32),
    NoDir,
    Cwd(String),
}

pub fn marker(line: &str) -> Option<Marker> {
    let line = line.trim_end_matches(['\r', '\n']);
    if line == "@@nodir" {
        return Some(Marker::NoDir);
    }
    if let Some(dir) = line.strip_prefix("@@cwd ") {
        return dir.starts_with('/').then(|| Marker::Cwd(dir.to_string()));
    }
    let rest = line.strip_prefix("@@run")?;
    if !rest.is_empty() && !rest.starts_with(' ') {
        return None;
    }
    Some(Marker::Started(rest.trim().parse().unwrap_or(0)))
}

pub fn tool_line(name: &str, input: &Value) -> String {
    let pick = |v: &Value| -> Option<String> {
        match v {
            Value::String(s) if !s.is_empty() => Some(s.clone()),
            Value::Array(a) if !a.is_empty() && a.iter().all(Value::is_string) => Some(a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ")),
            _ => None,
        }
    };
    for key in ["command", "cmd", "CommandLine", "file_path", "path", "notebook_path", "AbsolutePath", "TargetFile", "url", "pattern", "query", "description"] {
        if let Some(s) = input.get(key).and_then(pick) {
            return s;
        }
    }
    if let Some(changes) = input.get("changes").and_then(Value::as_array) {
        let files: Vec<String> = changes.iter().filter_map(|c| c.get("path").and_then(Value::as_str).map(String::from)).collect();
        if !files.is_empty() {
            return files.join(" ");
        }
    }
    match input {
        Value::Null => name.to_string(),
        Value::Object(o) if o.is_empty() => name.to_string(),
        v => v.to_string(),
    }
}

pub(crate) fn s(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(String::from)
}

fn u(v: &Value, key: &str) -> Option<u64> {
    v.get(key).and_then(|x| x.as_u64().or_else(|| x.as_f64().filter(|f| *f >= 0.0).map(|f| f.round() as u64)))
}

fn tokens(usage: &Value) -> Option<u64> {
    if let Some(t) = u(usage, "total_tokens") {
        return Some(t);
    }
    let parts = ["input_tokens", "output_tokens", "cache_creation_input_tokens", "cache_read_input_tokens"];
    let found: Vec<u64> = parts.iter().filter_map(|k| u(usage, k)).collect();
    (!found.is_empty()).then(|| found.iter().sum())
}

pub(crate) fn text_of(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .map(|b| match (b.get("type").and_then(Value::as_str), b.get("text").and_then(Value::as_str)) {
                (Some("text"), Some(t)) => t.to_string(),
                _ => b.to_string(),
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Null => String::new(),
        v => v.to_string(),
    }
}

pub fn failure_code(line: &str) -> Option<String> {
    let l = line.to_ascii_lowercase();
    if ["not logged in", "not signed in", "please log in", "codex login", "401 unauthorized", "unauthorized"].iter().any(|k| l.contains(k)) {
        return Some("unauthorized".into());
    }
    if l.contains("usage limit") {
        return Some("usageLimitExceeded".into());
    }
    None
}

pub fn failure_line(line: &str) -> bool {
    let t = line.trim();
    let l = t.to_ascii_lowercase();
    l.starts_with("error") || l.starts_with("fatal") || l.contains("panicked at") || t.split_whitespace().nth(1) == Some("ERROR") || failure_code(t).is_some()
}

pub struct Parser {
    agent: Agent,
    session: Option<String>,
    tools: HashSet<u64>,
    denied: HashSet<u64>,
}

const SEEN_MAX: usize = 65536;

fn first_sight(set: &mut HashSet<u64>, key: &str) -> bool {
    if set.len() >= SEEN_MAX {
        set.clear();
    }
    set.insert(std::hash::BuildHasher::hash_one(&std::hash::BuildHasherDefault::<std::collections::hash_map::DefaultHasher>::default(), key))
}

impl Parser {
    pub fn new(agent: Agent) -> Parser {
        Parser { agent, session: None, tools: HashSet::new(), denied: HashSet::new() }
    }

    #[cfg(feature = "testing")]
    pub fn session(&self) -> Option<&str> {
        self.session.as_deref()
    }

    pub fn line(&mut self, line: &str) -> Vec<Event> {
        let line = line.trim_end_matches(['\r', '\n']);
        if line.trim().is_empty() {
            return Vec::new();
        }
        let v: Value = match serde_json::from_str(line) {
            Ok(v @ Value::Object(_)) => v,
            _ if self.agent == Agent::Codex && failure_line(line) => return vec![Event::Error { text: line.trim().to_string(), code: failure_code(line) }],
            _ => return vec![Event::Other { kind: "text".into(), raw: line.to_string() }],
        };
        let mut out = Vec::new();
        match self.agent {
            Agent::Claude => self.claude(&v, line, &mut out),
            Agent::Codex => self.codex(&v, line, &mut out),
            Agent::Agy => self.agy(&v, line, &mut out),
        }
        out
    }

    fn started(&mut self, id: Option<String>, out: &mut Vec<Event>) {
        if let Some(id) = id.filter(|i| !i.is_empty()) {
            if self.session.as_deref() != Some(id.as_str()) {
                self.session = Some(id.clone());
                out.push(Event::Session { id });
            }
        }
    }

    fn other(kind: &str, raw: &str, out: &mut Vec<Event>) {
        out.push(Event::Other { kind: kind.to_string(), raw: raw.to_string() });
    }

    fn tool(&mut self, id: String, name: String, input: Value, out: &mut Vec<Event>) {
        if first_sight(&mut self.tools, &id) {
            let show = tool_line(&name, &input);
            out.push(Event::Tool { id, name, show, input });
        }
    }

    fn deny(&mut self, key: Option<String>, ev: Event, out: &mut Vec<Event>) {
        if let Some(k) = key {
            if !first_sight(&mut self.denied, &k) {
                return;
            }
        }
        out.push(ev);
    }

    fn claude(&mut self, v: &Value, raw: &str, out: &mut Vec<Event>) {
        let kind = s(v, "type").unwrap_or_default();
        let sub = s(v, "subtype").unwrap_or_default();
        match kind.as_str() {
            "system" => {
                self.started(s(v, "session_id"), out);
                match sub.as_str() {
                    "init" => {}
                    "permission_denied" => {
                        let tool = s(v, "tool_name").unwrap_or_default();
                        let text = s(v, "message").or_else(|| s(v, "decision_reason")).unwrap_or_default();
                        self.deny(s(v, "tool_use_id"), Event::Permission { tool, text, input: None }, out);
                    }
                    _ => Self::other(&format!("system/{sub}"), raw, out),
                }
            }
            "assistant" => {
                self.started(s(v, "session_id"), out);
                let msg = v.get("message").cloned().unwrap_or(Value::Null);
                let mid = s(&msg, "id");
                for block in msg.get("content").and_then(Value::as_array).cloned().unwrap_or_default() {
                    match block.get("type").and_then(Value::as_str).unwrap_or("") {
                        "text" => out.push(Event::Text { id: mid.clone(), text: s(&block, "text").unwrap_or_default(), delta: false }),
                        "thinking" => {
                            let text = s(&block, "thinking").unwrap_or_default();
                            if !text.is_empty() {
                                out.push(Event::Reasoning { text });
                            }
                        }
                        "tool_use" | "server_tool_use" => {
                            let id = s(&block, "id").unwrap_or_default();
                            let name = s(&block, "name").unwrap_or_default();
                            self.tool(id, name, block.get("input").cloned().unwrap_or(Value::Null), out);
                        }
                        "redacted_thinking" => {}
                        other => Self::other(&format!("assistant/{other}"), &block.to_string(), out),
                    }
                }
                if let Some(err) = v.get("error").and_then(Value::as_str) {
                    out.push(Event::Error { text: err.to_string(), code: None });
                }
            }
            "user" => {
                self.started(s(v, "session_id"), out);
                let content = v.get("message").and_then(|m| m.get("content")).cloned().unwrap_or(Value::Null);
                match content {
                    Value::Array(blocks) => {
                        for block in blocks {
                            if block.get("type").and_then(Value::as_str) == Some("tool_result") {
                                out.push(Event::ToolResult {
                                    id: s(&block, "tool_use_id").unwrap_or_default(),
                                    output: text_of(block.get("content").unwrap_or(&Value::Null)),
                                    error: block.get("is_error").and_then(Value::as_bool).unwrap_or(false),
                                    exit: None,
                                    done: true,
                                });
                            } else {
                                Self::other("user", &block.to_string(), out);
                            }
                        }
                    }
                    _ => Self::other("user", raw, out),
                }
            }
            "stream_event" => {
                let ev = v.get("event").cloned().unwrap_or(Value::Null);
                let delta = ev.get("delta").cloned().unwrap_or(Value::Null);
                if ev.get("type").and_then(Value::as_str) == Some("content_block_delta") && delta.get("type").and_then(Value::as_str) == Some("text_delta") {
                    out.push(Event::Text { id: None, text: s(&delta, "text").unwrap_or_default(), delta: true });
                } else {
                    Self::other("stream_event", raw, out);
                }
            }
            "result" => {
                self.started(s(v, "session_id"), out);
                for d in v.get("permission_denials").and_then(Value::as_array).cloned().unwrap_or_default() {
                    let tool = s(&d, "tool_name").unwrap_or_default();
                    let input = d.get("tool_input").cloned();
                    let text = input.as_ref().map(|i| tool_line(&tool, i)).unwrap_or_default();
                    self.deny(s(&d, "tool_use_id"), Event::Permission { tool, text, input }, out);
                }
                for e in v.get("errors").and_then(Value::as_array).cloned().unwrap_or_default() {
                    out.push(Event::Error { text: e.as_str().map(String::from).unwrap_or_else(|| e.to_string()), code: None });
                }
                let is_error = v.get("is_error").and_then(Value::as_bool).unwrap_or(false);
                let usage = v.get("usage").cloned().filter(|u| u.is_object());
                out.push(Event::Done {
                    ok: sub == "success" && !is_error,
                    text: s(v, "result"),
                    duration_ms: u(v, "duration_ms"),
                    cost_usd: v.get("total_cost_usd").and_then(Value::as_f64),
                    turns: u(v, "num_turns"),
                    tokens: usage.as_ref().and_then(tokens),
                    usage,
                });
            }
            _ => Self::other(&kind, raw, out),
        }
    }

    fn codex(&mut self, v: &Value, raw: &str, out: &mut Vec<Event>) {
        let kind = s(v, "type").unwrap_or_default();
        match kind.as_str() {
            "thread.started" => self.started(s(v, "thread_id"), out),
            "turn.started" => {}
            "turn.completed" => {
                let usage = v.get("usage").cloned().filter(|u| u.is_object());
                out.push(Event::Done { ok: true, text: None, duration_ms: None, cost_usd: None, turns: None, tokens: usage.as_ref().and_then(tokens), usage });
            }
            "turn.failed" => {
                let text = v.get("error").and_then(|e| s(e, "message")).unwrap_or_else(|| raw.to_string());
                out.push(Event::Error { code: failure_code(&text), text });
                out.push(Event::Done { ok: false, text: None, duration_ms: None, cost_usd: None, turns: None, tokens: None, usage: None });
            }
            "error" => {
                let text = s(v, "message").unwrap_or_else(|| raw.to_string());
                out.push(Event::Error { code: failure_code(&text), text });
            }
            "item.started" | "item.updated" | "item.completed" => {
                let item = v.get("item").cloned().unwrap_or(Value::Null);
                self.codex_item(&kind, &item, raw, out);
            }
            _ => Self::other(&kind, raw, out),
        }
    }

    fn codex_item(&mut self, phase: &str, item: &Value, raw: &str, out: &mut Vec<Event>) {
        let id = s(item, "id").unwrap_or_default();
        let ty = s(item, "type").unwrap_or_default();
        let done = phase == "item.completed";
        let status = s(item, "status").unwrap_or_default();
        match ty.as_str() {
            "agent_message" => {
                if done {
                    out.push(Event::Text { id: Some(id), text: s(item, "text").unwrap_or_default(), delta: false });
                }
            }
            "reasoning" => {
                if done {
                    out.push(Event::Reasoning { text: s(item, "text").unwrap_or_default() });
                }
            }
            "command_execution" => {
                let command = s(item, "command").unwrap_or_default();
                self.tool(id.clone(), "command".into(), json!({ "command": command }), out);
                let output = s(item, "aggregated_output").unwrap_or_default();
                let exit = item.get("exit_code").and_then(Value::as_i64);
                if done || !output.is_empty() {
                    out.push(Event::ToolResult { id: id.clone(), output, error: matches!(status.as_str(), "failed" | "declined") || exit.is_some_and(|e| e != 0), exit, done });
                }
                if done && status == "declined" {
                    self.deny(Some(id), Event::Permission { tool: "command".into(), text: command, input: None }, out);
                }
            }
            "file_change" => {
                let changes = item.get("changes").cloned().unwrap_or(Value::Null);
                self.tool(id.clone(), "file_change".into(), json!({ "changes": changes }), out);
                if done {
                    let output = changes
                        .as_array()
                        .map(|a| a.iter().map(|c| format!("{} {}", s(c, "kind").unwrap_or_default(), s(c, "path").unwrap_or_default())).collect::<Vec<_>>().join("\n"))
                        .unwrap_or_default();
                    out.push(Event::ToolResult { id, output, error: status == "failed", exit: None, done });
                }
            }
            "mcp_tool_call" => {
                let name = format!("{}/{}", s(item, "server").unwrap_or_default(), s(item, "tool").unwrap_or_default());
                self.tool(id.clone(), name, item.get("arguments").cloned().unwrap_or(Value::Null), out);
                if done {
                    let err = item.get("error").and_then(|e| s(e, "message"));
                    let output = err.clone().unwrap_or_else(|| item.get("result").map(|r| r.get("content").map(text_of).unwrap_or_else(|| r.to_string())).unwrap_or_default());
                    out.push(Event::ToolResult { id, output, error: err.is_some() || status == "failed", exit: None, done });
                }
            }
            "web_search" => {
                self.tool(id.clone(), "web_search".into(), json!({ "query": s(item, "query").unwrap_or_default() }), out);
                if done {
                    let output = item.get("results").map(|r| r.to_string()).unwrap_or_default();
                    out.push(Event::ToolResult { id, output, error: false, exit: None, done });
                }
            }
            "collab_tool_call" => {
                let input = json!({ "description": s(item, "prompt").unwrap_or_default(), "receivers": item.get("receiver_thread_ids").cloned().unwrap_or(Value::Null) });
                self.tool(id.clone(), s(item, "tool").unwrap_or_else(|| "agent".into()), input, out);
                if done {
                    let states = item.get("agents_states").and_then(Value::as_object).map(|m| m.iter().map(|(k, v)| format!("{k} {} {}", s(v, "status").unwrap_or_default(), s(v, "message").unwrap_or_default()).trim_end().to_string()).collect::<Vec<_>>().join("\n")).unwrap_or_default();
                    out.push(Event::ToolResult { id, output: states, error: status == "failed", exit: None, done });
                }
            }
            "error" => {
                if done || phase == "item.started" {
                    out.push(Event::Error { text: s(item, "message").unwrap_or_else(|| raw.to_string()), code: None });
                }
            }
            _ => Self::other(&format!("{phase}/{ty}"), raw, out),
        }
    }

    fn agy(&mut self, v: &Value, raw: &str, out: &mut Vec<Event>) {
        let kind = s(v, "event").unwrap_or_default();
        match kind.as_str() {
            "init" => self.started(s(v, "conversation_id"), out),
            "step_update" => {
                let st = v.get("step_update").cloned().unwrap_or(Value::Null);
                self.started(s(&st, "conversation_id"), out);
                let step = st.get("step_index").map(|i| i.to_string()).unwrap_or_default();
                let state = s(&st, "state").unwrap_or_default();
                match s(&st, "step_type").unwrap_or_default().as_str() {
                    "agent_response" => {
                        if let Some(text) = s(&st, "text_delta").filter(|t| !t.is_empty()) {
                            out.push(Event::Text { id: Some(format!("step-{step}")), text, delta: true });
                        }
                    }
                    "tool" => {
                        let info = st.get("tool_info").cloned().unwrap_or(Value::Null);
                        let id = format!("step-{step}");
                        let name = s(&info, "name").unwrap_or_default();
                        self.tool(id.clone(), name, info.get("parameters").cloned().unwrap_or(Value::Null), out);
                        if state == "DONE" {
                            let err = info.get("error").and_then(|e| s(e, "message").or_else(|| s(e, "type")));
                            let output = err.clone().unwrap_or_else(|| info.get("output").map(text_of).unwrap_or_default());
                            out.push(Event::ToolResult { id, output, error: err.is_some(), exit: None, done: true });
                        }
                    }
                    "user_input" => {}
                    other => Self::other(&format!("step_update/{other}"), raw, out),
                }
            }
            "result" => {
                let r = v.get("result").cloned().unwrap_or(Value::Null);
                self.started(s(&r, "conversation_id"), out);
                let status = s(&r, "status").unwrap_or_default();
                let usage = r.get("usage").cloned().filter(|u| u.is_object());
                if status != "SUCCESS" && !status.is_empty() {
                    out.push(Event::Error { text: status.clone(), code: None });
                }
                out.push(Event::Done {
                    ok: status == "SUCCESS",
                    text: s(&r, "response"),
                    duration_ms: r.get("duration_seconds").and_then(Value::as_f64).map(|f| (f * 1000.0).round() as u64),
                    cost_usd: None,
                    turns: u(&r, "num_turns"),
                    tokens: usage.as_ref().and_then(tokens),
                    usage,
                });
            }
            _ => Self::other(&kind, raw, out),
        }
    }
}

pub fn parent_of(agent: Agent, line: &str) -> Option<String> {
    if agent != Agent::Claude || !line.contains("parent_tool_use_id") {
        return None;
    }
    let v: Value = serde_json::from_str(line.trim()).ok()?;
    s(&v, "parent_tool_use_id").filter(|p| !p.is_empty())
}
