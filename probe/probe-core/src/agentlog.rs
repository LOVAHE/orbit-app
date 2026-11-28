use crate::safety::shq;
use crate::duplex::shortened;
use crate::agentchat::{s, text_of, tool_line, valid_dir, valid_resume, Agent, Event, Parser};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashSet;

pub const LOG_SCRIPT: &str = include_str!("../../scripts/ondemand/agentlog.sh");
pub const RECORD_MAX: usize = 2 * 1024 * 1024;
pub const OUTPUT_MAX: usize = 16 * 1024;
pub const LIST_MAX: usize = 20;
pub const TITLE_MAX: usize = 80;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Entry {
    pub at: Option<String>,
    pub ev: Event,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Record {
    pub found: bool,
    pub truncated: bool,
    pub items: Vec<Entry>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Listed {
    pub id: String,
    pub at: u64,
    pub title: String,
}

pub fn readable(agent: Agent) -> bool {
    matches!(agent, Agent::Claude | Agent::Codex)
}

pub fn valid_session(id: &str) -> bool {
    valid_resume(id) && !id.starts_with('.')
}

pub fn read_command(agent: Agent, session: &str) -> Result<String, &'static str> {
    if !valid_session(session) {
        return Err("bad_resume");
    }
    Ok(format!("sh -s -- read {} '~' {}", agent.id(), shq(session)))
}

pub fn list_command(agent: Agent, dir: &str) -> Result<String, &'static str> {
    if !valid_dir(dir) {
        return Err("bad_dir");
    }
    Ok(format!("sh -s -- list {} {}", agent.id(), shq(dir)))
}

pub fn parse_record(agent: Agent, out: &str) -> Record {
    let mut rest = out;
    let size = loop {
        if rest.is_empty() {
            return Record { found: false, truncated: false, items: Vec::new() };
        }
        let (l, after) = rest.split_once('\n').unwrap_or((rest, ""));
        rest = after;
        if let Some(n) = l.strip_prefix("@@record ") {
            break n.trim().parse::<usize>().unwrap_or(0);
        }
        if l.starts_with("@@none") {
            return Record { found: false, truncated: false, items: Vec::new() };
        }
    };
    let mut body = rest;
    let truncated = size > RECORD_MAX || body.len() >= RECORD_MAX;
    if truncated {
        body = body.split_once('\n').map(|x| x.1).unwrap_or("");
    }
    let legacy = body.lines().any(|l| l.contains("\"type\":\"event_msg\"") && (l.contains("\"type\":\"user_message\"") || l.contains("\"type\":\"agent_message\"")));
    let mut parser = Parser::new(agent);
    let mut items = Vec::new();
    for line in body.lines() {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() {
            continue;
        }
        let v: Value = match serde_json::from_str(line) {
            Ok(v @ Value::Object(_)) => v,
            _ => {
                items.push(Entry { at: None, ev: Event::Other { kind: "text".into(), raw: line.to_string() } });
                continue;
            }
        };
        let at = s(&v, "timestamp");
        let evs = if agent == Agent::Codex { codex_line(&v, line, legacy) } else { claude_line(&mut parser, &v, line) };
        items.extend(evs.into_iter().map(|ev| Entry { at: at.clone(), ev }));
    }
    Record { found: true, truncated, items }
}

fn flag(v: &Value, key: &str) -> bool {
    v.get(key).and_then(Value::as_bool) == Some(true)
}

fn typed(text: &str) -> bool {
    let t = text.trim_start();
    !t.is_empty() && !["<command-name>", "<command-message>", "<local-command-", "<task-notification>", "<system-reminder>"].iter().any(|p| t.starts_with(p))
}

fn claude_line(parser: &mut Parser, v: &Value, line: &str) -> Vec<Event> {
    if ["isSidechain", "isMeta", "isCompactSummary", "isVisibleInTranscriptOnly"].iter().any(|k| flag(v, k)) {
        return Vec::new();
    }
    match s(v, "type").as_deref() {
        Some("user") => match v.get("message").and_then(|m| m.get("content")) {
            Some(Value::String(text)) if typed(text) => vec![Event::Prompt { text: text.clone() }],
            Some(Value::Array(blocks)) => {
                let mut out = Vec::new();
                let mut said = Vec::new();
                for block in blocks {
                    match block.get("type").and_then(Value::as_str) {
                        Some("text") => said.extend(s(block, "text").filter(|t| typed(t))),
                        Some("tool_result") => out.push(Event::ToolResult {
                            id: s(block, "tool_use_id").unwrap_or_default(),
                            output: shortened(text_of(block.get("content").unwrap_or(&Value::Null)), OUTPUT_MAX),
                            error: flag(block, "is_error"),
                            exit: None,
                            done: true,
                        }),
                        _ => {}
                    }
                }
                if !said.is_empty() {
                    out.insert(0, Event::Prompt { text: said.join("\n") });
                }
                out
            }
            _ => Vec::new(),
        },
        Some("assistant") if v.get("message").and_then(|m| s(m, "model")).as_deref() != Some("<synthetic>") => parser.line(line).into_iter().filter(|e| !matches!(e, Event::Session { .. })).collect(),
        _ => Vec::new(),
    }
}

fn output_of(v: &Value) -> (String, Option<i64>) {
    match v {
        Value::String(text) => match serde_json::from_str::<Value>(text) {
            Ok(o @ Value::Object(_)) if o.get("output").is_some_and(Value::is_string) => {
                let exit = o.get("metadata").and_then(|m| m.get("exit_code")).and_then(Value::as_i64);
                (s(&o, "output").unwrap_or_default(), exit)
            }
            _ => (text.clone(), None),
        },
        Value::Array(a) => (a.iter().map(|b| b.get("text").and_then(Value::as_str).map(String::from).unwrap_or_else(|| b.to_string())).collect::<Vec<_>>().join("\n"), None),
        Value::Null => (String::new(), None),
        o => (o.get("content").map(output_of).map(|x| x.0).unwrap_or_else(|| o.to_string()), None),
    }
}

fn codex_tool(id: String, name: String, input: Value) -> Event {
    let show = tool_line(&name, &input);
    Event::Tool { id, name, show, input }
}

fn said(content: Option<&Value>, kind: &str) -> Vec<String> {
    content
        .and_then(Value::as_array)
        .map(|a| a.iter().filter(|b| b.get("type").and_then(Value::as_str) == Some(kind)).filter_map(|b| s(b, "text")).filter(|t| !t.trim().is_empty() && !t.trim_start().starts_with('<')).collect())
        .unwrap_or_default()
}

fn codex_line(v: &Value, line: &str, legacy: bool) -> Vec<Event> {
    let kind = s(v, "type").unwrap_or_default();
    let p = v.get("payload").cloned().unwrap_or(Value::Null);
    let pt = s(&p, "type").unwrap_or_default();
    let done = |ok: bool| Event::Done { ok, text: None, duration_ms: p.get("duration_ms").and_then(Value::as_u64), cost_usd: None, turns: None, tokens: None, usage: None };
    match (kind.as_str(), pt.as_str()) {
        ("event_msg", "user_message") if legacy => vec![Event::Prompt { text: s(&p, "message").unwrap_or_default() }],
        ("event_msg", "agent_message") if legacy => vec![Event::Text { id: None, text: s(&p, "message").unwrap_or_default(), delta: false }],
        ("event_msg", "agent_reasoning") if legacy => vec![Event::Reasoning { text: s(&p, "text").unwrap_or_default() }],
        ("event_msg", "task_complete" | "turn_complete") => vec![done(true)],
        ("event_msg", "turn_aborted") => vec![done(false)],
        ("event_msg", "error") => vec![Event::Error { text: s(&p, "message").unwrap_or_else(|| line.to_string()), code: None }],
        ("response_item", "message") if !legacy => match s(&p, "role").as_deref() {
            Some("user") => {
                let texts = said(p.get("content"), "input_text");
                if texts.is_empty() {
                    Vec::new()
                } else {
                    vec![Event::Prompt { text: texts.join("\n") }]
                }
            }
            Some("assistant") => said(p.get("content"), "output_text").into_iter().map(|text| Event::Text { id: None, text, delta: false }).collect(),
            _ => Vec::new(),
        },
        ("response_item", "reasoning") if !legacy => said(p.get("summary"), "summary_text").into_iter().map(|text| Event::Reasoning { text }).collect(),
        ("response_item", "function_call") => {
            let args = s(&p, "arguments").unwrap_or_default();
            let input = serde_json::from_str::<Value>(&args).unwrap_or(Value::String(args));
            vec![codex_tool(s(&p, "call_id").unwrap_or_default(), s(&p, "name").unwrap_or_default(), input)]
        }
        ("response_item", "custom_tool_call") => vec![codex_tool(s(&p, "call_id").unwrap_or_default(), s(&p, "name").unwrap_or_default(), json!({ "input": s(&p, "input").unwrap_or_default() }))],
        ("response_item", "local_shell_call") => {
            let command = p.get("action").and_then(|a| a.get("command")).cloned().unwrap_or(Value::Null);
            vec![codex_tool(s(&p, "call_id").or_else(|| s(&p, "id")).unwrap_or_default(), "shell".into(), json!({ "command": command }))]
        }
        ("response_item", "web_search_call") => vec![codex_tool(s(&p, "id").unwrap_or_default(), "web_search".into(), p.get("action").cloned().unwrap_or(Value::Null))],
        ("response_item", "function_call_output" | "custom_tool_call_output") => {
            let (output, exit) = output_of(p.get("output").unwrap_or(&Value::Null));
            vec![Event::ToolResult { id: s(&p, "call_id").unwrap_or_default(), output: shortened(output, OUTPUT_MAX), error: exit.is_some_and(|e| e != 0), exit, done: true }]
        }
        _ => Vec::new(),
    }
}

fn title_of(agent: Agent, line: &str) -> String {
    let text = match serde_json::from_str::<Value>(line) {
        Ok(v) => match agent {
            Agent::Codex => v.get("payload").and_then(|p| s(p, "message").or_else(|| said(p.get("content"), "input_text").into_iter().next())),
            _ => v.get("message").and_then(|m| m.get("content")).map(|c| match c {
                Value::String(t) => t.clone(),
                Value::Array(a) => a.iter().filter_map(|b| b.get("text").and_then(Value::as_str)).find(|t| typed(t)).map(String::from).unwrap_or_default(),
                _ => String::new(),
            }),
        },
        Err(_) if agent == Agent::Codex && !line.contains("\"message\":\"") => partials(line, "\"text\":\"").into_iter().find(|t| !t.trim_start().starts_with('<')),
        Err(_) => partials(line, if agent == Agent::Codex { "\"message\":\"" } else { "\"content\":\"" }).into_iter().next(),
    };
    let words = text.unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
    words.chars().take(TITLE_MAX).collect()
}

fn hex4(b: &[u8]) -> Option<u32> {
    let h = b.get(..4)?;
    if !h.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    u32::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok()
}

fn json_prefix(body: &str) -> String {
    let b = body.as_bytes();
    let mut out = String::new();
    let mut i = 0;
    let mut plain = 0;
    while i < b.len() {
        let c = b[i];
        if c < 0x20 {
            break;
        }
        if c != b'\\' {
            i += 1;
            continue;
        }
        out.push_str(&body[plain..i]);
        let step = match b.get(i + 1) {
            Some(b'"') => Some(('"', 2)),
            Some(b'\\') => Some(('\\', 2)),
            Some(b'/') => Some(('/', 2)),
            Some(b'b') => Some(('\u{8}', 2)),
            Some(b'f') => Some(('\u{c}', 2)),
            Some(b'n') => Some(('\n', 2)),
            Some(b'r') => Some(('\r', 2)),
            Some(b't') => Some(('\t', 2)),
            Some(b'u') => match hex4(&b[i + 2..]) {
                Some(hi @ 0xD800..=0xDBFF) => match (b.get(i + 6..i + 8), hex4(b.get(i + 8..).unwrap_or(&[]))) {
                    (Some(b"\\u"), Some(lo @ 0xDC00..=0xDFFF)) => char::from_u32(0x10000 + ((hi - 0xD800) << 10) + (lo - 0xDC00)).map(|ch| (ch, 12)),
                    _ => None,
                },
                Some(u) => char::from_u32(u).map(|ch| (ch, 6)),
                None => None,
            },
            _ => None,
        };
        let Some((ch, n)) = step else {
            plain = i;
            break;
        };
        out.push(ch);
        i += n;
        plain = i;
    }
    let stop = if i < b.len() { i } else { b.len() };
    if plain < stop {
        out.push_str(&body[plain..stop]);
    }
    out
}

fn partials(line: &str, key: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = line[from..].find(key) {
        let start = from + at + key.len();
        let rest = &line[start..];
        let mut end = rest.len();
        let mut esc = false;
        for (i, c) in rest.char_indices() {
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                end = i;
                break;
            }
        }
        found.push(json_prefix(&rest[..end]));
        from = start + end;
    }
    found
}

pub fn parse_list(agent: Agent, out: &str) -> Vec<Listed> {
    let mut seen = HashSet::new();
    let mut list = Vec::new();
    let mut lines = out.lines().peekable();
    while let Some(line) = lines.next() {
        let Some(rest) = line.strip_prefix("@@item ") else { continue };
        let mut parts = rest.split_whitespace();
        let id = parts.next().unwrap_or("").to_string();
        let at = parts.next().and_then(|n| n.parse::<u64>().ok()).unwrap_or(0) * 1000;
        let body = match lines.peek() {
            Some(next) if !next.starts_with("@@item ") => lines.next().unwrap_or(""),
            _ => "",
        };
        if !valid_session(&id) || !seen.insert(id.clone()) {
            continue;
        }
        list.push(Listed { id, at, title: title_of(agent, body) });
    }
    list.sort_by(|a, b| b.at.cmp(&a.at));
    list.truncate(LIST_MAX);
    list
}
