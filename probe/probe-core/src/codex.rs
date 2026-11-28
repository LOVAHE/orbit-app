use crate::agentchat::{failure_code, s, text_of, tool_line, valid_model, valid_resume, Agent, Choice, Event, ModelChoice, QOption, Question, MODELS_MAX};
use crate::agentlog::{Entry, Listed, Record, LIST_MAX, OUTPUT_MAX};
use crate::duplex::{shortened, text_line, title, Answer, Driver, Early, Phase, Step, ANSWER_MAX};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet, VecDeque};

pub const CLIENT: &str = "orbit";
pub const QUERY_OUT_MAX: usize = 32 * 1024 * 1024;
pub const READ_TURNS: u32 = 20;
pub const START_SECS: u64 = 30;
pub const OPEN_SECS: u64 = 90;
const OUTPUT_LIVE_MAX: usize = 1024 * 1024;
const FILES_MAX: usize = 64;
const FILES_BYTES: usize = 2 * 1024 * 1024;
const OUTPUTS_MAX: usize = 64;
const OUTPUTS_BYTES: usize = 2 * 1024 * 1024;
const TOOLS_MAX: usize = 65536;
const PENDING_MAX: usize = 8;
const SOURCES: [&str; 4] = ["cli", "vscode", "exec", "appServer"];
const NOT_FOUND: i64 = -32601;
const INVALID: i64 = -32600;
pub const NO_START: &str = "nostart";

pub fn argv(path: &str) -> Vec<String> {
    vec![path.to_string(), "app-server".to_string()]
}

fn request(id: u64, method: &str, params: Value) -> String {
    json!({ "id": id, "method": method, "params": params }).to_string()
}

fn initialize(id: u64, experimental: bool) -> String {
    let mut params = json!({ "clientInfo": { "name": CLIENT, "title": "Orbit", "version": env!("CARGO_PKG_VERSION") } });
    if experimental {
        params["capabilities"] = json!({ "experimentalApi": true });
    }
    request(id, "initialize", params)
}

fn unknown_method(v: &Value, method: &str) -> bool {
    match err_code(v) {
        Some(NOT_FOUND) => true,
        Some(INVALID) => {
            let text = err_text(v);
            text.contains(&format!("unknown variant `{method}`")) || text.contains(&format!("unknown method `{method}`"))
        }
        _ => false,
    }
}

fn initialized() -> String {
    json!({ "method": "initialized" }).to_string()
}

fn reply(id: &Value, result: Value) -> String {
    json!({ "id": id, "result": result }).to_string()
}

fn refuse(id: &Value, code: i64, message: &str) -> String {
    json!({ "id": id, "error": { "code": code, "message": message } }).to_string()
}

fn err_code(v: &Value) -> Option<i64> {
    v.get("error").and_then(|e| e.get("code")).and_then(Value::as_i64)
}

fn err_text(v: &Value) -> String {
    v.get("error").and_then(|e| s(e, "message")).unwrap_or_else(|| v.to_string())
}

fn info_code(e: Option<&Value>) -> Option<String> {
    match e?.get("codexErrorInfo")? {
        Value::String(k) => Some(k.clone()),
        Value::Object(o) => o.keys().next().cloned(),
        _ => None,
    }
}

fn collab(item: &Value) -> (String, Value, String) {
    let name = match s(item, "tool").as_deref() {
        Some("spawnAgent") => "spawn_agent",
        Some("sendInput") => "send_input",
        Some("resumeAgent") => "resume_agent",
        Some("closeAgent") => "close_agent",
        Some("wait") => "wait",
        _ => "agent",
    };
    let input = json!({ "description": s(item, "prompt").unwrap_or_default(), "receivers": item.get("receiverThreadIds").cloned().unwrap_or(Value::Null) });
    let output = item
        .get("agentsStates")
        .and_then(Value::as_object)
        .map(|m| m.iter().map(|(k, v)| format!("{k} {} {}", s(v, "status").unwrap_or_default(), s(v, "message").unwrap_or_default()).trim_end().to_string()).collect::<Vec<_>>().join("\n"))
        .unwrap_or_default();
    (name.to_string(), input, output)
}

fn n(v: &Value, key: &str) -> Option<u64> {
    v.get(key).and_then(|x| x.as_u64().or_else(|| x.as_i64().filter(|i| *i >= 0).map(|i| i as u64)))
}

fn lines_of(v: Option<&Value>) -> String {
    match v {
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("\n"),
        Some(Value::String(t)) => t.clone(),
        _ => String::new(),
    }
}

fn kind_word(kind: &Value) -> String {
    match kind {
        Value::String(k) => k.clone(),
        Value::Object(o) => o.get("type").and_then(Value::as_str).unwrap_or("").to_string(),
        _ => String::new(),
    }
}

fn changes_of(item: &Value) -> Vec<Value> {
    item.get("changes").and_then(Value::as_array).cloned().unwrap_or_default()
}

fn diff_text(changes: &[Value]) -> String {
    changes
        .iter()
        .map(|c| {
            let head = format!("{} {}", kind_word(c.get("kind").unwrap_or(&Value::Null)), s(c, "path").unwrap_or_default());
            match s(c, "diff").filter(|d| !d.is_empty()) {
                Some(d) => format!("{head}\n{}", d.trim_end_matches('\n')),
                None => head,
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn pretty(v: &Value) -> String {
    serde_json::to_string_pretty(v).unwrap_or_default()
}

fn choice(key: &str, tone: &str) -> Choice {
    Choice { key: key.to_string(), label: None, note: None, tone: tone.to_string() }
}

fn tone_of(key: &str) -> &'static str {
    match key {
        "decline" | "deny" => "deny",
        "cancel" => "stop",
        "dismiss" => "deny",
        _ => "allow",
    }
}

fn decision_choice(d: &Value) -> Option<Choice> {
    match d {
        Value::String(k) => Some(choice(k, tone_of(k))),
        Value::Object(o) if o.len() == 1 => {
            let (k, body) = o.iter().next()?;
            let note = match k.as_str() {
                "acceptWithExecpolicyAmendment" => body.get("execpolicy_amendment").map(|a| lines_of(Some(a)).replace('\n', " ")),
                "applyNetworkPolicyAmendment" => body.get("network_policy_amendment").map(|a| format!("{} {}", s(a, "action").unwrap_or_default(), s(a, "host").unwrap_or_default()).trim().to_string()),
                _ => None,
            };
            let tone = if k == "applyNetworkPolicyAmendment" && body.get("network_policy_amendment").and_then(|a| s(a, "action")).as_deref() == Some("deny") { "deny" } else { tone_of(k) };
            Some(Choice { key: k.clone(), label: None, note: note.filter(|x| !x.is_empty()), tone: tone.to_string() })
        }
        _ => None,
    }
}

fn offered(params: &Value) -> Vec<Value> {
    let set = |key: &str| params.get(key).filter(|v| !v.is_null());
    if set("networkApprovalContext").is_some() {
        let mut list = vec![json!("accept"), json!("acceptForSession")];
        if let Some(a) = set("proposedNetworkPolicyAmendments").and_then(Value::as_array).and_then(|a| a.iter().find(|x| s(x, "action").as_deref() == Some("allow"))) {
            list.push(json!({ "applyNetworkPolicyAmendment": { "network_policy_amendment": a } }));
        }
        list.push(json!("cancel"));
        return list;
    }
    if set("additionalPermissions").is_some() {
        return vec![json!("accept"), json!("cancel")];
    }
    let mut list = vec![json!("accept")];
    if let Some(a) = set("proposedExecpolicyAmendment").filter(|a| a.as_array().is_some_and(|x| !x.is_empty())) {
        list.push(json!({ "acceptWithExecpolicyAmendment": { "execpolicy_amendment": a } }));
    }
    list.push(json!("cancel"));
    list
}

#[derive(Debug, Clone)]
enum Field {
    Text,
    Number,
    Integer,
    Bool,
    Multi { options: Vec<String>, min: Option<u64>, max: Option<u64> },
}

#[derive(Debug, Clone)]
enum Want {
    Decisions(Vec<Value>),
    Grants(Value),
    Questions(Vec<String>),
    Elicit { fields: Vec<(String, Field, bool)>, choices: Vec<(String, Option<Value>)> },
}

#[derive(Debug, Clone)]
struct Pending {
    rpc: Value,
    ask: String,
    want: Want,
    keys: Vec<String>,
    answered: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Out {
    Init,
    Thread,
    Turn,
    Interrupt,
    Models,
}

pub struct Codex {
    resume: Option<String>,
    model: Option<String>,
    prompt: String,
    next: u64,
    out: HashMap<u64, Out>,
    phase: Phase,
    thread: Option<String>,
    turn: Option<String>,
    turn_asked: bool,
    stop_asked: bool,
    stop_sent: bool,
    pending: Vec<Pending>,
    seq: u32,
    files: HashMap<String, Vec<Value>>,
    files_order: VecDeque<(String, usize)>,
    files_bytes: usize,
    outputs: HashMap<String, String>,
    outputs_order: VecDeque<String>,
    outputs_bytes: usize,
    tools: HashSet<u64>,
    early: Early,
    cwd: Option<String>,
    inited: bool,
    broke: Option<&'static str>,
    shown: bool,
    last_error: Option<String>,
    tokens: Option<u64>,
    usage: Option<Value>,
    models_asked: bool,
}

const MODELS_ID: u64 = 900_000;

impl Codex {
    pub fn new(resume: Option<String>, model: Option<String>, prompt: String) -> Codex {
        Codex {
            resume: resume.filter(|r| valid_resume(r)),
            model: model.filter(|m| valid_model(Agent::Codex, m)),
            prompt,
            next: 0,
            out: HashMap::new(),
            phase: Phase::Starting,
            thread: None,
            turn: None,
            turn_asked: false,
            stop_asked: false,
            stop_sent: false,
            pending: Vec::new(),
            seq: 0,
            files: HashMap::new(),
            files_order: VecDeque::new(),
            files_bytes: 0,
            outputs: HashMap::new(),
            outputs_order: VecDeque::new(),
            outputs_bytes: 0,
            tools: HashSet::new(),
            early: Early::default(),
            cwd: None,
            inited: false,
            broke: None,
            shown: false,
            last_error: None,
            tokens: None,
            usage: None,
            models_asked: false,
        }
    }

    fn ask(&mut self, method: &str, params: Value, kind: Out, step: &mut Step) {
        let id = self.next;
        self.next += 1;
        self.out.insert(id, kind);
        step.send(request(id, method, params));
    }

    fn emit(&mut self, step: &mut Step, ev: Event) {
        self.shown = true;
        step.push(ev);
    }

    fn finish(&mut self, phase: Phase, step: &mut Step) {
        self.phase = phase;
        step.close = true;
        for p in self.pending.iter_mut().filter(|p| !p.answered) {
            p.answered = true;
            step.events.push(Event::Settled { id: p.ask.clone(), key: None, label: None, gone: true });
        }
        self.pending.clear();
    }

    fn fail(&mut self, text: String, step: &mut Step) {
        let code = failure_code(&text);
        self.emit(step, Event::Error { text, code });
        self.emit(step, Event::Done { ok: false, text: None, duration_ms: None, cost_usd: None, turns: None, tokens: None, usage: None });
        self.finish(Phase::Done, step);
    }

    fn broken(&mut self, code: &'static str, step: &mut Step) {
        self.broke = Some(code);
        self.finish(Phase::Done, step);
    }

    fn keep_files(&mut self, id: String, changes: Vec<Value>) {
        if id.is_empty() || changes.is_empty() {
            return;
        }
        let size: usize = changes.iter().map(|c| c.to_string().len()).sum();
        if size > FILES_BYTES {
            return;
        }
        if let Some(i) = self.files_order.iter().position(|(k, _)| *k == id) {
            let (_, old) = self.files_order.remove(i).unwrap_or_default();
            self.files_bytes -= old;
        }
        while self.files_order.len() >= FILES_MAX || self.files_bytes + size > FILES_BYTES {
            let Some((k, n)) = self.files_order.pop_front() else { break };
            self.files.remove(&k);
            self.files_bytes -= n;
        }
        self.files_order.push_back((id.clone(), size));
        self.files_bytes += size;
        self.files.insert(id, changes);
    }

    fn note_files(&mut self, method: &str, params: &Value) {
        match method {
            "item/started" | "item/completed" => {
                let item = params.get("item").unwrap_or(&Value::Null);
                if s(item, "type").as_deref() == Some("fileChange") {
                    self.keep_files(s(item, "id").unwrap_or_default(), changes_of(item));
                }
            }
            "item/fileChange/patchUpdated" => self.keep_files(s(params, "itemId").unwrap_or_default(), changes_of(params)),
            _ => {}
        }
    }

    fn forget_output(&mut self, id: &str) -> Option<String> {
        let text = self.outputs.remove(id)?;
        if let Some(i) = self.outputs_order.iter().position(|k| k == id) {
            self.outputs_order.remove(i);
        }
        self.outputs_bytes -= text.len() + 2 * id.len();
        Some(text)
    }

    fn keep_output(&mut self, id: &str, text: &str) -> bool {
        if !self.outputs.contains_key(id) {
            if self.outputs.len() >= OUTPUTS_MAX {
                if let Some(old) = self.outputs_order.front().cloned() {
                    self.forget_output(&old);
                }
            }
            self.outputs.insert(id.to_string(), String::new());
            self.outputs_order.push_back(id.to_string());
            self.outputs_bytes += 2 * id.len();
        }
        let Some(seen) = self.outputs.get_mut(id) else { return false };
        if seen.len() >= OUTPUT_LIVE_MAX {
            return false;
        }
        seen.push_str(text);
        self.outputs_bytes += text.len();
        while self.outputs_bytes > OUTPUTS_BYTES && self.outputs_order.len() > 1 {
            let Some(old) = self.outputs_order.front().cloned() else { break };
            self.forget_output(&old);
        }
        true
    }

    fn tool(&mut self, id: &str, name: &str, input: Value, step: &mut Step) {
        if self.tools.len() >= TOOLS_MAX {
            self.tools.clear();
        }
        let key = std::hash::BuildHasher::hash_one(&std::hash::BuildHasherDefault::<std::collections::hash_map::DefaultHasher>::default(), id);
        if self.tools.insert(key) {
            let show = tool_line(name, &input);
            self.emit(step, Event::Tool { id: id.to_string(), name: name.to_string(), show, input });
        }
    }

    fn ours(&self, params: &Value) -> bool {
        match (params.get("threadId").and_then(Value::as_str), self.thread.as_deref()) {
            (Some(t), Some(mine)) => t == mine,
            _ => true,
        }
    }

    fn response(&mut self, v: &Value, step: &mut Step) {
        let Some(kind) = v.get("id").and_then(Value::as_u64).and_then(|id| self.out.remove(&id)) else { return };
        let failed = v.get("error").is_some();
        match kind {
            Out::Init => {
                if failed {
                    self.phase = Phase::Fallback;
                    step.close = true;
                    return;
                }
                self.inited = true;
                for raw in self.early.take() {
                    self.emit(step, text_line(&raw));
                }
                step.send(initialized());
                match self.resume.clone() {
                    Some(id) => {
                        let mut params = json!({ "threadId": id, "excludeTurns": true });
                        if let Some(dir) = &self.cwd {
                            params["cwd"] = json!(dir);
                        }
                        self.ask("thread/resume", params, Out::Thread, step)
                    }
                    None => self.ask("thread/start", json!({}), Out::Thread, step),
                }
            }
            Out::Thread => {
                if failed {
                    let method = if self.resume.is_some() { "thread/resume" } else { "thread/start" };
                    if unknown_method(v, method) && !self.stop_asked {
                        self.phase = Phase::Fallback;
                        step.close = true;
                    } else {
                        self.fail(err_text(v), step);
                    }
                    return;
                }
                let result = v.get("result").cloned().unwrap_or(Value::Null);
                let Some(id) = result.get("thread").and_then(|t| s(t, "id")).filter(|id| valid_resume(id)) else {
                    self.broken(NO_START, step);
                    return;
                };
                self.thread = Some(id.clone());
                self.phase = Phase::Running;
                self.emit(step, Event::Session { id: id.clone() });
                if self.stop_asked {
                    self.finish(Phase::Stopped, step);
                    return;
                }
                let mut params = json!({ "threadId": id, "input": [{ "type": "text", "text": self.prompt }] });
                if let Some(m) = &self.model {
                    params["model"] = json!(m);
                }
                self.turn_asked = true;
                self.ask("turn/start", params, Out::Turn, step);
            }
            Out::Turn => {
                if failed {
                    self.fail(err_text(v), step);
                    return;
                }
                if let Some(t) = v.get("result").and_then(|r| r.get("turn")).and_then(|t| s(t, "id")) {
                    self.turn.get_or_insert(t);
                }
                if !self.models_asked {
                    self.models_asked = true;
                    self.out.insert(MODELS_ID, Out::Models);
                    step.send(request(MODELS_ID, "model/list", json!({})));
                }
                if self.stop_asked {
                    self.send_interrupt(step);
                }
            }
            Out::Interrupt => {}
            Out::Models => {
                let list = v.get("result").filter(|_| !failed).map(parse_model_list).unwrap_or_default();
                if !list.is_empty() {
                    step.push(Event::Models { list: json!(list) });
                }
            }
        }
    }

    fn send_interrupt(&mut self, step: &mut Step) {
        if self.stop_sent {
            return;
        }
        if let (Some(thread), Some(turn)) = (self.thread.clone(), self.turn.clone()) {
            self.stop_sent = true;
            self.ask("turn/interrupt", json!({ "threadId": thread, "turnId": turn }), Out::Interrupt, step);
        }
    }

    fn item(&mut self, item: &Value, done: bool, step: &mut Step) {
        let id = s(item, "id").unwrap_or_default();
        let status = s(item, "status").unwrap_or_default();
        match s(item, "type").unwrap_or_default().as_str() {
            "agentMessage" => {
                if done {
                    self.emit(step, Event::Text { id: Some(id), text: s(item, "text").unwrap_or_default(), delta: false });
                }
            }
            "plan" => {
                if done {
                    self.emit(step, Event::Text { id: Some(id), text: s(item, "text").unwrap_or_default(), delta: false });
                }
            }
            "reasoning" => {
                if done {
                    let mut text = lines_of(item.get("summary"));
                    if text.trim().is_empty() {
                        text = lines_of(item.get("content"));
                    }
                    if !text.trim().is_empty() {
                        self.emit(step, Event::Reasoning { text });
                    }
                }
            }
            "commandExecution" => {
                let command = s(item, "command").unwrap_or_default();
                self.tool(&id, "command", json!({ "command": command }), step);
                if done {
                    let exit = item.get("exitCode").and_then(Value::as_i64);
                    let kept = self.forget_output(&id);
                    let output = s(item, "aggregatedOutput").unwrap_or_else(|| kept.unwrap_or_default());
                    let error = matches!(status.as_str(), "failed" | "declined") || exit.is_some_and(|e| e != 0);
                    self.emit(step, Event::ToolResult { id, output, error, exit, done: true });
                }
            }
            "fileChange" => {
                let changes = changes_of(item);
                let brief: Vec<Value> = changes.iter().map(|c| json!({ "path": s(c, "path").unwrap_or_default(), "kind": kind_word(c.get("kind").unwrap_or(&Value::Null)) })).collect();
                self.tool(&id, "file_change", json!({ "changes": brief }), step);
                if done {
                    let output = diff_text(&changes);
                    self.emit(step, Event::ToolResult { id, output, error: matches!(status.as_str(), "failed" | "declined"), exit: None, done: true });
                }
            }
            "mcpToolCall" | "dynamicToolCall" => {
                let name = match s(item, "server") {
                    Some(server) => format!("{}/{}", server, s(item, "tool").unwrap_or_default()),
                    None => s(item, "tool").unwrap_or_default(),
                };
                self.tool(&id, &name, item.get("arguments").cloned().unwrap_or(Value::Null), step);
                if done {
                    let err = item.get("error").and_then(|e| s(e, "message").or_else(|| e.as_str().map(String::from)));
                    let output = err.clone().unwrap_or_else(|| match item.get("result") {
                        Some(r) => r.get("content").map(text_of).unwrap_or_else(|| r.to_string()),
                        None => item.get("contentItems").map(text_of).unwrap_or_default(),
                    });
                    let error = err.is_some() || status == "failed" || item.get("success").and_then(Value::as_bool) == Some(false);
                    self.emit(step, Event::ToolResult { id, output, error, exit: None, done: true });
                }
            }
            "webSearch" => {
                self.tool(&id, "web_search", json!({ "query": s(item, "query").unwrap_or_default() }), step);
                if done {
                    let output = item.get("action").filter(|a| !a.is_null()).map(|a| a.to_string()).unwrap_or_default();
                    self.emit(step, Event::ToolResult { id, output, error: false, exit: None, done: true });
                }
            }
            "collabAgentToolCall" => {
                let (name, input, output) = collab(item);
                self.tool(&id, &name, input, step);
                if done {
                    self.emit(step, Event::ToolResult { id, output, error: status == "failed", exit: None, done: true });
                }
            }
            "imageView" => {
                self.tool(&id, "image_view", json!({ "path": s(item, "path").unwrap_or_default() }), step);
                if done {
                    self.emit(step, Event::ToolResult { id, output: String::new(), error: false, exit: None, done: true });
                }
            }
            "exitedReviewMode" => {
                if done {
                    self.emit(step, Event::Text { id: Some(id), text: s(item, "review").unwrap_or_default(), delta: false });
                }
            }
            "userMessage" | "hookPrompt" | "contextCompaction" | "enteredReviewMode" | "sleep" | "subAgentActivity" | "imageGeneration" => {}
            _ => {
                if done {
                    self.emit(step, Event::Other { kind: format!("item/{}", s(item, "type").unwrap_or_default()), raw: item.to_string() });
                }
            }
        }
    }

    fn notification(&mut self, method: &str, params: &Value, raw: &str, step: &mut Step) {
        self.note_files(method, params);
        if (method.starts_with("item/") || method.starts_with("turn/")) && !self.ours(params) {
            return;
        }
        match method {
            "item/started" | "item/completed" => {
                let item = params.get("item").cloned().unwrap_or(Value::Null);
                self.item(&item, method == "item/completed", step);
            }
            "item/agentMessage/delta" => {
                let text = s(params, "delta").unwrap_or_default();
                if !text.is_empty() {
                    self.emit(step, Event::Text { id: s(params, "itemId"), text, delta: true });
                }
            }
            "item/commandExecution/outputDelta" => {
                let id = s(params, "itemId").unwrap_or_default();
                let text = s(params, "delta").unwrap_or_default();
                if text.is_empty() || !self.keep_output(&id, &text) {
                    return;
                }
                self.emit(step, Event::Output { id, text });
            }
            "turn/started" => {
                if let Some(t) = params.get("turn").and_then(|t| s(t, "id")) {
                    self.turn.get_or_insert(t);
                }
            }
            "turn/completed" => {
                let turn = params.get("turn").cloned().unwrap_or(Value::Null);
                if let (Some(mine), Some(id)) = (self.turn.as_deref(), s(&turn, "id")) {
                    if mine != id {
                        return;
                    }
                }
                let duration_ms = n(&turn, "durationMs");
                match s(&turn, "status").unwrap_or_default().as_str() {
                    "interrupted" => self.finish(Phase::Stopped, step),
                    "failed" => {
                        let text = turn.get("error").and_then(|e| s(e, "message")).unwrap_or_default();
                        if !text.is_empty() && self.last_error.as_deref() != Some(text.as_str()) {
                            let code = info_code(turn.get("error")).or_else(|| failure_code(&text));
                            self.emit(step, Event::Error { text, code });
                        }
                        self.emit(step, Event::Done { ok: false, text: None, duration_ms, cost_usd: None, turns: None, tokens: self.tokens, usage: self.usage.clone() });
                        self.finish(Phase::Done, step);
                    }
                    _ => {
                        self.emit(step, Event::Done { ok: true, text: None, duration_ms, cost_usd: None, turns: None, tokens: self.tokens, usage: self.usage.clone() });
                        self.finish(Phase::Done, step);
                    }
                }
            }
            "error" => {
                let text = params.get("error").and_then(|e| s(e, "message")).unwrap_or_else(|| raw.to_string());
                if params.get("willRetry").and_then(Value::as_bool) == Some(true) {
                    self.emit(step, Event::Notice { kind: "retry".into(), text });
                } else {
                    self.last_error = Some(text.clone());
                    let code = info_code(params.get("error")).or_else(|| failure_code(&text));
                    self.emit(step, Event::Error { text, code });
                }
            }
            "thread/tokenUsage/updated" => {
                if !self.ours(params) {
                    return;
                }
                let usage = params.get("tokenUsage").cloned().unwrap_or(Value::Null);
                self.tokens = usage.get("total").and_then(|t| n(t, "totalTokens")).or(self.tokens);
                self.usage = Some(usage).filter(Value::is_object);
            }
            "serverRequest/resolved" => {
                let rid = params.get("requestId").cloned().unwrap_or(Value::Null);
                if let Some(i) = self.pending.iter().position(|p| p.rpc == rid) {
                    let p = self.pending.remove(i);
                    if !p.answered {
                        step.push(Event::Settled { id: p.ask, key: None, label: None, gone: true });
                    }
                }
            }
            "model/rerouted" => {
                let text = format!("{} → {}", s(params, "fromModel").unwrap_or_default(), s(params, "toModel").unwrap_or_default());
                self.emit(step, Event::Notice { kind: "rerouted".into(), text });
            }
            "warning" => {
                if self.ours(params) {
                    let text = s(params, "message").unwrap_or_default();
                    self.emit(step, Event::Notice { kind: "warning".into(), text });
                }
            }
            "configWarning" => {
                let text = [s(params, "summary"), s(params, "details")].into_iter().flatten().collect::<Vec<_>>().join("\n");
                self.emit(step, Event::Notice { kind: "warning".into(), text });
            }
            m if m.starts_with("item/")
                || m.starts_with("thread/")
                || m.starts_with("turn/")
                || m.starts_with("account/")
                || m.starts_with("hook/")
                || m.starts_with("mcpServer/")
                || m.starts_with("skills/")
                || m.starts_with("app/")
                || m.starts_with("rawResponseItem/")
                || m.starts_with("model/")
                || m.starts_with("remoteControl/")
                || m.starts_with("windowsSandbox/")
                || m.starts_with("fuzzyFileSearch/")
                || m.starts_with("externalAgentConfig/")
                || m.starts_with("fs/")
                || m.starts_with("process/")
                || m.starts_with("command/") => {}
            _ => self.emit(step, Event::Other { kind: method.to_string(), raw: raw.to_string() }),
        }
    }

    fn new_ask(&mut self) -> String {
        self.seq += 1;
        format!("q{}", self.seq)
    }

    fn server_request(&mut self, method: &str, id: Value, params: &Value, step: &mut Step) {
        let ask = self.new_ask();
        let reason = s(params, "reason").unwrap_or_default();
        let (kind, title, text, detail, options, questions, want) = match method {
            "item/commandExecution/requestApproval" => {
                let decisions: Vec<Value> = match params.get("availableDecisions").and_then(Value::as_array) {
                    Some(list) if !list.is_empty() => list.clone(),
                    _ => offered(params),
                };
                let decisions: Vec<Value> = decisions.into_iter().filter(|d| decision_choice(d).is_some()).collect();
                let options = decisions.iter().filter_map(decision_choice).collect();
                let net = params.get("networkApprovalContext").filter(|c| !c.is_null());
                let title = s(params, "command").or_else(|| net.and_then(|c| s(c, "host"))).unwrap_or_default();
                let mut detail = Vec::new();
                if let Some(cwd) = s(params, "cwd") {
                    detail.push(cwd);
                }
                if let Some(c) = net {
                    detail.push(pretty(c));
                }
                if let Some(p) = params.get("additionalPermissions").filter(|p| !p.is_null()) {
                    detail.push(pretty(p));
                }
                ("command", title, reason, detail, options, Vec::new(), Want::Decisions(decisions))
            }
            "item/fileChange/requestApproval" => {
                let changes = s(params, "itemId").and_then(|i| self.files.get(&i).cloned()).unwrap_or_default();
                let title = changes.iter().filter_map(|c| s(c, "path")).collect::<Vec<_>>().join(" ");
                let mut detail = Vec::new();
                if let Some(root) = s(params, "grantRoot") {
                    detail.push(root);
                }
                if !changes.is_empty() {
                    detail.push(diff_text(&changes));
                }
                let decisions: Vec<Value> = ["accept", "acceptForSession", "decline", "cancel"].iter().map(|d| json!(d)).collect();
                let options = decisions.iter().filter_map(decision_choice).collect();
                ("file", title, reason, detail, options, Vec::new(), Want::Decisions(decisions))
            }
            "item/permissions/requestApproval" => {
                let asked = params.get("permissions").cloned().unwrap_or(json!({}));
                let options = vec![choice("grantTurn", "allow"), choice("grantSession", "allow"), choice("deny", "deny")];
                let detail = vec![pretty(&asked)];
                ("permission", s(params, "cwd").unwrap_or_default(), reason, detail, options, Vec::new(), Want::Grants(asked))
            }
            "item/tool/requestUserInput" => {
                let mut ids = Vec::new();
                let questions: Vec<Question> = params
                    .get("questions")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|q| {
                        let qid = s(q, "id")?;
                        ids.push(qid.clone());
                        let options: Vec<QOption> = q
                            .get("options")
                            .and_then(Value::as_array)
                            .map(|a| a.iter().map(|o| QOption { label: s(o, "label").unwrap_or_default(), description: s(o, "description").unwrap_or_default() }).collect())
                            .unwrap_or_default();
                        let other = q.get("isOther").and_then(Value::as_bool).unwrap_or(false) || options.is_empty();
                        Some(Question { id: qid, title: s(q, "header").unwrap_or_default(), text: s(q, "question").unwrap_or_default(), options, other, secret: q.get("isSecret").and_then(Value::as_bool).unwrap_or(false), input: "text".into(), required: false })
                    })
                    .collect();
                ("question", String::new(), String::new(), Vec::new(), Vec::new(), questions, Want::Questions(ids))
            }
            "mcpServer/elicitation/request" => {
                let server = s(params, "serverName").unwrap_or_default();
                let message = s(params, "message").unwrap_or_default();
                let url = s(params, "url");
                let schema = params.get("requestedSchema").cloned().unwrap_or(Value::Null);
                let required: HashSet<String> = schema.get("required").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect()).unwrap_or_default();
                let mut fields = Vec::new();
                let mut questions = Vec::new();
                if let Some(props) = schema.get("properties").and_then(Value::as_object) {
                    for (name, p) in props {
                        let ty = s(p, "type").unwrap_or_else(|| "string".into());
                        let multi = ty == "array";
                        let src = if multi { p.get("items").unwrap_or(&Value::Null) } else { p };
                        let mut options: Vec<QOption> = Vec::new();
                        let enums = src.get("enum").and_then(Value::as_array).cloned().unwrap_or_default();
                        let names = p.get("enumNames").and_then(Value::as_array).cloned().unwrap_or_default();
                        for (i, e) in enums.iter().enumerate() {
                            if let Some(v) = e.as_str() {
                                options.push(QOption { label: v.to_string(), description: names.get(i).and_then(Value::as_str).unwrap_or("").to_string() });
                            }
                        }
                        let consts = if multi { src.get("anyOf").or_else(|| src.get("oneOf")) } else { src.get("oneOf") };
                        for o in consts.and_then(Value::as_array).cloned().unwrap_or_default() {
                            if let Some(v) = s(&o, "const") {
                                options.push(QOption { label: v, description: s(&o, "title").unwrap_or_default() });
                            }
                        }
                        let field = match ty.as_str() {
                            "number" => Field::Number,
                            "integer" => Field::Integer,
                            "boolean" => Field::Bool,
                            "array" => Field::Multi { options: options.iter().map(|o| o.label.clone()).collect(), min: n(p, "minItems"), max: n(p, "maxItems") },
                            _ => Field::Text,
                        };
                        if matches!(field, Field::Bool) {
                            options = vec![QOption { label: "true".into(), description: String::new() }, QOption { label: "false".into(), description: String::new() }];
                        }
                        let input = match field {
                            Field::Number | Field::Integer => "number",
                            Field::Bool => "bool",
                            Field::Multi { .. } => "multi",
                            Field::Text => "text",
                        };
                        let need = required.contains(name);
                        questions.push(Question { id: name.clone(), title: s(p, "title").unwrap_or_else(|| name.clone()), text: s(p, "description").unwrap_or_default(), other: options.is_empty(), options, secret: false, input: input.into(), required: need });
                        fields.push((name.clone(), field, need));
                    }
                }
                let meta = params.get("_meta").cloned().unwrap_or(Value::Null);
                let tool_call = s(&meta, "codex_approval_kind").as_deref() == Some("mcp_tool_call") && fields.is_empty();
                let persist: Vec<String> = match meta.get("persist").filter(|_| tool_call) {
                    Some(Value::String(p)) => vec![p.clone()],
                    Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).map(String::from).collect(),
                    _ => Vec::new(),
                };
                let mut choices: Vec<(String, Option<Value>)> = vec![("accept".into(), None)];
                for p in persist.iter().filter(|p| matches!(p.as_str(), "session" | "always")) {
                    choices.push((format!("accept:{p}"), Some(json!({ "persist": p }))));
                }
                choices.push(("decline".into(), None));
                choices.push(("cancel".into(), None));
                let options = choices
                    .iter()
                    .map(|(k, _)| {
                        let key = match k.as_str() {
                            "accept:session" => "acceptForSession",
                            "accept:always" => "acceptAlways",
                            "cancel" => "dismiss",
                            other => other,
                        };
                        choice(key, tone_of(key))
                    })
                    .collect();
                let kind = if url.is_some() { "link" } else { "input" };
                let detail = url.into_iter().collect();
                (kind, server, message, detail, options, questions, Want::Elicit { fields, choices })
            }
            _ => {
                step.send(refuse(&id, NOT_FOUND, "not supported by this client"));
                self.emit(step, Event::Other { kind: method.to_string(), raw: params.to_string() });
                return;
            }
        };
        let keys = options.iter().map(|o: &Choice| o.key.clone()).collect();
        let detail = detail.into_iter().filter(|d: &String| !d.is_empty()).collect::<Vec<_>>().join("\n\n");
        if self.pending.len() >= PENDING_MAX {
            let old = self.pending.remove(0);
            if !old.answered {
                step.push(Event::Settled { id: old.ask, key: None, label: None, gone: true });
            }
        }
        self.pending.push(Pending { rpc: id, ask: ask.clone(), want, keys, answered: false });
        self.emit(step, Event::Ask { id: ask, kind: kind.into(), title, text, detail: Some(detail).filter(|d| !d.is_empty()), options, questions });
    }
}

fn elicited(fields: &[(String, Field, bool)], answers: &Answer) -> Result<Value, &'static str> {
    let mut content = Map::new();
    for (name, field, need) in fields {
        if let Field::Multi { options, min, max } = field {
            let mut picked: Vec<String> = Vec::new();
            for x in answers.answers.get(name).into_iter().flatten().map(|x| x.trim()).filter(|x| !x.is_empty()) {
                if !options.iter().any(|o| o == x) {
                    return Err("bad_answer");
                }
                if !picked.iter().any(|p| p == x) {
                    picked.push(x.to_string());
                }
            }
            if picked.is_empty() && !*need {
                continue;
            }
            let count = picked.len() as u64;
            if (*need && picked.is_empty()) || min.is_some_and(|m| count < m) || max.is_some_and(|m| count > m) {
                return Err("bad_answer");
            }
            content.insert(name.clone(), json!(picked));
            continue;
        }
        let got = answers.answers.get(name).and_then(|v| v.first()).map(|x| x.trim()).filter(|x| !x.is_empty());
        let Some(text) = got else {
            if *need {
                return Err("bad_answer");
            }
            continue;
        };
        let value = match field {
            Field::Text => json!(text),
            Field::Number => json!(text.parse::<f64>().map_err(|_| "bad_answer")?),
            Field::Integer => json!(text.parse::<i64>().map_err(|_| "bad_answer")?),
            Field::Bool => json!(match text {
                "true" => true,
                "false" => false,
                _ => return Err("bad_answer"),
            }),
            Field::Multi { .. } => continue,
        };
        content.insert(name.clone(), value);
    }
    Ok(Value::Object(content))
}

impl Driver for Codex {
    fn start(&mut self) -> Step {
        let mut step = Step::default();
        self.next = 1;
        self.out.insert(0, Out::Init);
        step.send(initialize(0, true));
        step
    }

    fn cwd(&mut self, dir: &str) {
        self.cwd = Some(dir.to_string());
    }

    fn line(&mut self, line: &str) -> Step {
        let mut step = Step::default();
        let line = line.trim_end_matches(['\r', '\n']);
        if line.trim().is_empty() || self.phase == Phase::Fallback {
            return step;
        }
        let v: Value = match serde_json::from_str(line) {
            Ok(v @ Value::Object(_)) => v,
            _ => {
                if !self.inited && self.phase == Phase::Starting {
                    self.early.keep(line);
                } else {
                    let ev = text_line(line);
                    self.emit(&mut step, ev);
                }
                return step;
            }
        };
        let method = s(&v, "method");
        match (method, v.get("id").filter(|i| !i.is_null()).cloned()) {
            (Some(m), Some(id)) => {
                let params = v.get("params").cloned().unwrap_or(Value::Null);
                self.server_request(&m, id, &params, &mut step);
            }
            (Some(m), None) => {
                let params = v.get("params").cloned().unwrap_or(Value::Null);
                self.notification(&m, &params, line, &mut step);
            }
            (None, Some(_)) => self.response(&v, &mut step),
            (None, None) => self.emit(&mut step, Event::Other { kind: "rpc".into(), raw: line.to_string() }),
        }
        step
    }

    fn answer(&mut self, request: &str, answer: &Answer) -> Result<Step, &'static str> {
        if answer.size() > ANSWER_MAX {
            return Err("bad_answer");
        }
        let i = self.pending.iter().position(|p| p.ask == request && !p.answered).ok_or("no_request")?;
        let p = self.pending[i].clone();
        let pick = |n: Option<usize>| n.filter(|n| *n < p.keys.len()).ok_or("bad_answer");
        let (payload, key, label) = match &p.want {
            Want::Decisions(list) => {
                let c = pick(answer.choice)?;
                (json!({ "decision": list[c] }), Some(p.keys[c].clone()), None)
            }
            Want::Grants(asked) => {
                let c = pick(answer.choice)?;
                let payload = match p.keys[c].as_str() {
                    "grantTurn" => json!({ "permissions": asked, "scope": "turn" }),
                    "grantSession" => json!({ "permissions": asked, "scope": "session" }),
                    _ => json!({ "permissions": {}, "scope": "turn" }),
                };
                (payload, Some(p.keys[c].clone()), None)
            }
            Want::Questions(ids) => {
                let mut map = Map::new();
                let mut said = Vec::new();
                for q in ids {
                    let got: Vec<String> = answer.answers.get(q).cloned().unwrap_or_default().into_iter().map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
                    said.extend(got.iter().cloned());
                    map.insert(q.clone(), json!({ "answers": got }));
                }
                if said.is_empty() {
                    return Err("bad_answer");
                }
                (json!({ "answers": map }), None, None)
            }
            Want::Elicit { fields, choices } => {
                let c = pick(answer.choice)?;
                let (k, meta) = &choices[c];
                let payload = if k.starts_with("accept") {
                    json!({ "action": "accept", "content": elicited(fields, answer)?, "_meta": meta })
                } else {
                    json!({ "action": k, "content": null, "_meta": null })
                };
                (payload, Some(p.keys[c].clone()), None)
            }
        };
        let mut step = Step::default();
        step.send(reply(&p.rpc, payload));
        self.pending[i].answered = true;
        step.push(Event::Settled { id: p.ask, key, label, gone: false });
        Ok(step)
    }

    fn interrupt(&mut self) -> Step {
        let mut step = Step::default();
        if self.phase.over() || self.stop_asked {
            return step;
        }
        self.stop_asked = true;
        if self.turn.is_some() {
            self.send_interrupt(&mut step);
        } else if !self.turn_asked {
            if self.phase == Phase::Starting && !self.shown {
                self.phase = Phase::Stopped;
                step.close = true;
            } else if self.out.values().all(|o| *o != Out::Thread) {
                self.finish(Phase::Stopped, &mut step);
            }
        }
        step
    }

    fn exited(&mut self) -> Step {
        let mut step = Step::default();
        if self.phase == Phase::Starting && !self.inited && !self.stop_asked {
            self.phase = Phase::Fallback;
            return step;
        }
        if !self.phase.over() {
            if self.stop_asked {
                self.finish(Phase::Stopped, &mut step);
            } else if self.phase == Phase::Starting {
                self.broken(NO_START, &mut step);
            } else {
                for p in self.pending.iter_mut().filter(|p| !p.answered) {
                    p.answered = true;
                    step.events.push(Event::Settled { id: p.ask.clone(), key: None, label: None, gone: true });
                }
                self.pending.clear();
            }
        }
        step
    }

    fn failure(&self) -> Option<&'static str> {
        self.broke
    }

    fn start_limit(&self) -> u64 {
        if self.inited {
            OPEN_SECS
        } else {
            START_SECS
        }
    }

    fn phase(&self) -> Phase {
        self.phase
    }

    #[cfg(feature = "testing")]
    fn session(&self) -> Option<&str> {
        self.thread.as_deref()
    }

    #[cfg(feature = "testing")]
    fn waiting(&self) -> usize {
        self.pending.iter().filter(|p| !p.answered).count()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Look {
    List,
    Read,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Got {
    Value(Value),
    Unusable,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct QStep {
    pub write: Vec<String>,
    pub close: bool,
    pub got: Option<Got>,
}

pub struct Query {
    what: Look,
    session: String,
    cwd: Option<String>,
    stage: u8,
}

impl Query {
    pub fn list() -> Query {
        Query { what: Look::List, session: String::new(), cwd: None, stage: 0 }
    }

    pub fn read(session: &str) -> Option<Query> {
        valid_resume(session).then(|| Query { what: Look::Read, session: session.to_string(), cwd: None, stage: 0 })
    }

    pub fn start(&mut self) -> QStep {
        QStep { write: vec![initialize(0, false)], ..QStep::default() }
    }

    pub fn cwd(&mut self, dir: &str) {
        self.cwd = Some(dir.to_string());
    }

    fn give_up() -> QStep {
        QStep { write: Vec::new(), close: true, got: Some(Got::Unusable) }
    }

    pub fn line(&mut self, line: &str) -> QStep {
        let Ok(v @ Value::Object(_)) = serde_json::from_str::<Value>(line.trim()) else { return QStep::default() };
        if v.get("method").is_some() {
            if let Some(id) = v.get("id").filter(|i| !i.is_null()) {
                return QStep { write: vec![refuse(id, NOT_FOUND, "not supported by this client")], ..QStep::default() };
            }
            return QStep::default();
        }
        let Some(id) = v.get("id").and_then(Value::as_u64) else { return QStep::default() };
        let failed = v.get("error").is_some();
        match (self.stage, id) {
            (0, 0) => {
                if failed {
                    return Query::give_up();
                }
                self.stage = 1;
                let (method, params) = match self.what {
                    Look::List => {
                        let Some(cwd) = self.cwd.clone() else { return Query::give_up() };
                        ("thread/list", json!({ "cwd": cwd, "sourceKinds": SOURCES, "sortKey": "updated_at", "limit": LIST_MAX * 2 }))
                    }
                    Look::Read => ("thread/turns/list", json!({ "threadId": self.session, "limit": READ_TURNS, "sortDirection": "desc", "itemsView": "full" })),
                };
                QStep { write: vec![initialized(), request(1, method, params)], ..QStep::default() }
            }
            (1, 1) if failed && self.what == Look::Read => {
                self.stage = 2;
                QStep { write: vec![request(2, "thread/read", json!({ "threadId": self.session, "includeTurns": true }))], ..QStep::default() }
            }
            (1, 1) | (2, 2) => {
                if failed {
                    return Query::give_up();
                }
                let mut got = v.get("result").cloned().unwrap_or(Value::Null);
                if self.stage == 2 {
                    let turns = got.get("thread").and_then(|t| t.get("turns")).cloned().unwrap_or(json!([]));
                    let mut list = turns.as_array().cloned().unwrap_or_default();
                    let cut = list.len() > READ_TURNS as usize;
                    if cut {
                        list.drain(..list.len() - READ_TURNS as usize);
                    }
                    list.reverse();
                    got = json!({ "data": list, "nextCursor": if cut { json!("more") } else { Value::Null } });
                }
                self.stage = 3;
                QStep { write: Vec::new(), close: true, got: Some(Got::Value(got)) }
            }
            _ => QStep::default(),
        }
    }

    pub fn exited(&mut self) -> Got {
        Got::Unusable
    }
}

fn subagent(t: &Value) -> bool {
    t.get("parentThreadId").is_some_and(|p| !p.is_null()) || t.get("source").is_some_and(|src| src.get("subAgent").is_some() || src.get("subagent").is_some() || src.as_str().is_some_and(|x| x.to_ascii_lowercase().starts_with("subagent")))
}

pub fn parse_threads(v: &Value) -> Vec<Listed> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for t in v.get("data").and_then(Value::as_array).cloned().unwrap_or_default() {
        let Some(id) = s(&t, "id").filter(|id| valid_resume(id) && !id.starts_with('.')) else { continue };
        if subagent(&t) || t.get("ephemeral").and_then(Value::as_bool) == Some(true) || !seen.insert(id.clone()) {
            continue;
        }
        let name = s(&t, "name").map(|x| title(&x)).filter(|x| !x.is_empty());
        let at = n(&t, "updatedAt").or_else(|| n(&t, "createdAt")).unwrap_or(0);
        out.push(Listed { id, at: secs_ms(at), title: name.unwrap_or_else(|| title(&s(&t, "preview").unwrap_or_default())) });
    }
    out.sort_by(|a, b| b.at.cmp(&a.at));
    out.truncate(LIST_MAX);
    out
}

fn secs_ms(t: u64) -> u64 {
    if t < 100_000_000_000 {
        t * 1000
    } else {
        t
    }
}

pub fn iso(ms: u64) -> String {
    crate::calendar::iso_utc(ms / 1000)
}

fn typed(text: &str) -> bool {
    let t = text.trim_start();
    !t.is_empty() && !t.starts_with('<') && !t.starts_with("# AGENTS.md instructions")
}

pub fn parse_turns(v: &Value) -> Record {
    let mut turns = v.get("data").and_then(Value::as_array).cloned().unwrap_or_default();
    turns.reverse();
    let truncated = v.get("nextCursor").is_some_and(|c| !c.is_null());
    let mut items = Vec::new();
    for turn in turns {
        let at = n(&turn, "startedAt").map(|t| iso(secs_ms(t)));
        let push = |items: &mut Vec<Entry>, ev: Event| items.push(Entry { at: at.clone(), ev });
        for item in turn.get("items").and_then(Value::as_array).cloned().unwrap_or_default() {
            let id = s(&item, "id").unwrap_or_default();
            let status = s(&item, "status").unwrap_or_default();
            match s(&item, "type").unwrap_or_default().as_str() {
                "userMessage" => {
                    let text = item
                        .get("content")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().filter(|c| s(c, "type").as_deref() == Some("text")).filter_map(|c| s(c, "text")).filter(|t| typed(t)).collect::<Vec<_>>().join("\n"))
                        .unwrap_or_default();
                    if !text.trim().is_empty() {
                        push(&mut items, Event::Prompt { text });
                    }
                }
                "agentMessage" | "plan" => push(&mut items, Event::Text { id: Some(id), text: s(&item, "text").unwrap_or_default(), delta: false }),
                "reasoning" => {
                    let mut text = lines_of(item.get("summary"));
                    if text.trim().is_empty() {
                        text = lines_of(item.get("content"));
                    }
                    if !text.trim().is_empty() {
                        push(&mut items, Event::Reasoning { text });
                    }
                }
                "commandExecution" => {
                    let input = json!({ "command": s(&item, "command").unwrap_or_default() });
                    push(&mut items, Event::Tool { id: id.clone(), name: "command".into(), show: tool_line("command", &input), input });
                    let exit = item.get("exitCode").and_then(Value::as_i64);
                    let error = matches!(status.as_str(), "failed" | "declined") || exit.is_some_and(|e| e != 0);
                    push(&mut items, Event::ToolResult { id, output: shortened(s(&item, "aggregatedOutput").unwrap_or_default(), OUTPUT_MAX), error, exit, done: true });
                }
                "fileChange" => {
                    let changes = changes_of(&item);
                    let brief: Vec<Value> = changes.iter().map(|c| json!({ "path": s(c, "path").unwrap_or_default(), "kind": kind_word(c.get("kind").unwrap_or(&Value::Null)) })).collect();
                    let input = json!({ "changes": brief });
                    push(&mut items, Event::Tool { id: id.clone(), name: "file_change".into(), show: tool_line("file_change", &input), input });
                    push(&mut items, Event::ToolResult { id, output: shortened(diff_text(&changes), OUTPUT_MAX), error: matches!(status.as_str(), "failed" | "declined"), exit: None, done: true });
                }
                "mcpToolCall" | "dynamicToolCall" => {
                    let name = match s(&item, "server") {
                        Some(server) => format!("{}/{}", server, s(&item, "tool").unwrap_or_default()),
                        None => s(&item, "tool").unwrap_or_default(),
                    };
                    let input = item.get("arguments").cloned().unwrap_or(Value::Null);
                    push(&mut items, Event::Tool { id: id.clone(), show: tool_line(&name, &input), name, input });
                    let err = item.get("error").and_then(|e| s(e, "message").or_else(|| e.as_str().map(String::from)));
                    let output = err.clone().unwrap_or_else(|| item.get("result").map(|r| r.get("content").map(text_of).unwrap_or_else(|| r.to_string())).unwrap_or_default());
                    push(&mut items, Event::ToolResult { id, output: shortened(output, OUTPUT_MAX), error: err.is_some() || status == "failed", exit: None, done: true });
                }
                "webSearch" => {
                    let input = json!({ "query": s(&item, "query").unwrap_or_default() });
                    push(&mut items, Event::Tool { id: id.clone(), name: "web_search".into(), show: tool_line("web_search", &input), input });
                }
                "collabAgentToolCall" => {
                    let (name, input, output) = collab(&item);
                    push(&mut items, Event::Tool { id: id.clone(), show: tool_line(&name, &input), name, input });
                    push(&mut items, Event::ToolResult { id, output: shortened(output, OUTPUT_MAX), error: status == "failed", exit: None, done: true });
                }
                _ => {}
            }
        }
        match s(&turn, "status").unwrap_or_default().as_str() {
            "completed" => push(&mut items, Event::Done { ok: true, text: None, duration_ms: n(&turn, "durationMs"), cost_usd: None, turns: None, tokens: None, usage: None }),
            "failed" => {
                if let Some(text) = turn.get("error").and_then(|e| s(e, "message")) {
                    push(&mut items, Event::Error { code: info_code(turn.get("error")), text });
                }
                push(&mut items, Event::Done { ok: false, text: None, duration_ms: n(&turn, "durationMs"), cost_usd: None, turns: None, tokens: None, usage: None });
            }
            _ => {}
        }
    }
    Record { found: !items.is_empty(), truncated, items }
}

pub fn parse_model_list(v: &Value) -> Vec<ModelChoice> {
    let mut out: Vec<ModelChoice> = Vec::new();
    for m in v.get("data").and_then(Value::as_array).cloned().unwrap_or_default() {
        if m.get("hidden").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let Some(id) = s(&m, "model").or_else(|| s(&m, "id")).filter(|id| valid_model(Agent::Codex, id)) else { continue };
        if out.iter().any(|o| o.id == id) {
            continue;
        }
        let name = s(&m, "displayName").map(|n| n.trim().chars().take(60).collect::<String>()).filter(|n| !n.is_empty() && !n.chars().any(char::is_control)).unwrap_or_else(|| id.clone());
        let efforts = m
            .get("supportedReasoningEfforts")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|e| s(e, "reasoningEffort").or_else(|| e.as_str().map(String::from))).filter(|e| e.len() <= 20 && e.bytes().all(|b| b.is_ascii_alphanumeric())).collect())
            .unwrap_or_default();
        out.push(ModelChoice { id, name, default: m.get("isDefault").and_then(Value::as_bool).unwrap_or(false), efforts });
        if out.len() >= MODELS_MAX {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_command_output_is_capped_in_total() {
        let mut c = Codex::new(None, None, "x".into());
        let chunk = "y".repeat(64 * 1024);
        for i in 0..300 {
            for _ in 0..24 {
                c.keep_output(&format!("cmd{i}"), &chunk);
            }
        }
        let held: usize = c.outputs.iter().map(|(k, v)| v.len() + 2 * k.len()).sum();
        assert_eq!(held, c.outputs_bytes);
        assert!(c.outputs_bytes <= OUTPUTS_BYTES, "{}", c.outputs_bytes);
        assert!(c.outputs.len() <= OUTPUTS_MAX && c.outputs_order.len() == c.outputs.len());
        assert_eq!(c.outputs.get("cmd299").map(String::len), Some(OUTPUT_LIVE_MAX));
        assert!(!c.keep_output("cmd299", "more"));
        assert_eq!(c.forget_output("cmd299").map(|t| t.len()), Some(OUTPUT_LIVE_MAX));
        assert!(c.outputs_bytes < OUTPUTS_BYTES - OUTPUT_LIVE_MAX + 1);
        for i in 0..100_000 {
            let mut step = Step::default();
            c.tool(&format!("t{i}"), "command", json!({}), &mut step);
        }
        assert!(c.tools.len() <= TOOLS_MAX);
    }
}
