use crate::calendar::days_from_civil;
use crate::agentchat::{failure_code, s, tool_line, valid_model, valid_resume, Agent, Choice, Event, ModelChoice, MODELS_MAX};
use crate::agentlog::{Entry, Listed, Record, LIST_MAX, OUTPUT_MAX, RECORD_MAX};
use crate::codex::{Got, QStep};
use crate::duplex::{shortened, text_line, title, Answer, Driver, Early, Phase, Probe, Step, ANSWER_MAX};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};

pub const CLIENT: &str = "orbit";
pub const PROTOCOL: u64 = 1;
pub const START_SECS: u64 = 30;
pub const OPEN_SECS: u64 = 90;
pub const AUTH_REQUIRED: i64 = -32000;
const NOT_FOUND: i64 = -32601;
const OUTPUT_LIVE_MAX: usize = 1024 * 1024;
const TOOLS_BYTES: usize = 2 * 1024 * 1024;
const TOOLS_MAX: usize = 4096;
const THOUGHT_MAX: usize = 256 * 1024;
const PENDING_MAX: usize = 8;

pub fn argv(path: &str) -> Vec<String> {
    vec![path.to_string(), "acp".to_string()]
}

fn request(id: u64, method: &str, params: Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }).to_string()
}

fn notify(method: &str, params: Value) -> String {
    json!({ "jsonrpc": "2.0", "method": method, "params": params }).to_string()
}

fn reply(id: &Value, result: Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string()
}

fn refuse(id: &Value, code: i64, message: &str) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }).to_string()
}

pub fn initialize(id: u64) -> String {
    request(
        id,
        "initialize",
        json!({
            "protocolVersion": PROTOCOL,
            "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false },
            "clientInfo": { "name": CLIENT, "title": "Orbit", "version": env!("CARGO_PKG_VERSION") }
        }),
    )
}

fn err_code(v: &Value) -> Option<i64> {
    v.get("error").and_then(|e| e.get("code")).and_then(Value::as_i64)
}

fn err_text(v: &Value) -> String {
    v.get("error").and_then(|e| s(e, "message")).filter(|m| !m.trim().is_empty()).unwrap_or_else(|| v.get("error").map(|e| e.to_string()).unwrap_or_default())
}

fn err_event(v: &Value) -> Event {
    let text = err_text(v);
    let code = match err_code(v) {
        Some(AUTH_REQUIRED) => Some("unauthorized".to_string()),
        _ => failure_code(&text),
    };
    Event::Error { text, code }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Caps {
    pub load: bool,
    pub resume: bool,
    pub list: bool,
}

pub fn caps(init: &Value) -> Caps {
    let a = init.get("agentCapabilities").unwrap_or(&Value::Null);
    let sc = a.get("sessionCapabilities").unwrap_or(&Value::Null);
    let has = |k: &str| sc.get(k).is_some_and(|x| !x.is_null() && x != &Value::Bool(false));
    Caps { load: a.get("loadSession").and_then(Value::as_bool).unwrap_or(false), resume: has("resume"), list: has("list") }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Setter {
    Config(String),
    Model,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Models {
    pub list: Vec<ModelChoice>,
    pub current: Option<String>,
    pub setter: Setter,
}

fn select_values(options: &Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for o in options.as_array().cloned().unwrap_or_default() {
        if let Some(group) = o.get("options").filter(|g| g.is_array()) {
            out.extend(select_values(group));
            continue;
        }
        if let Some(v) = s(&o, "value") {
            let name = s(&o, "name").unwrap_or_else(|| v.clone());
            out.push((v, name));
        }
    }
    out
}

fn tidy(name: &str, id: &str) -> String {
    let n: String = name.trim().chars().take(60).collect();
    if n.is_empty() || n.chars().any(char::is_control) {
        id.to_string()
    } else {
        n
    }
}

pub fn models_of(result: &Value) -> Option<Models> {
    let build = |pairs: Vec<(String, String)>, current: Option<String>, setter: Setter| {
        let mut list: Vec<ModelChoice> = Vec::new();
        for (id, name) in pairs {
            if !valid_model(Agent::Agy, &id) || list.iter().any(|m| m.id == id) {
                continue;
            }
            list.push(ModelChoice { default: current.as_deref() == Some(id.as_str()), name: tidy(&name, &id), id, efforts: Vec::new() });
        }
        list.truncate(MODELS_MAX);
        (!list.is_empty()).then_some(Models { list, current, setter })
    };
    if let Some(opts) = result.get("configOptions").and_then(Value::as_array) {
        let found = opts.iter().find(|o| s(o, "category").as_deref() == Some("model")).or_else(|| opts.iter().find(|o| s(o, "id").as_deref() == Some("model")));
        if let Some(o) = found.filter(|o| s(o, "type").as_deref().is_none_or(|t| t == "select")) {
            if let Some(id) = s(o, "id") {
                return build(select_values(o.get("options").unwrap_or(&Value::Null)), s(o, "currentValue"), Setter::Config(id));
            }
        }
    }
    let m = result.get("models").filter(|m| m.is_object())?;
    let pairs = m.get("availableModels").and_then(Value::as_array).cloned().unwrap_or_default().iter().filter_map(|x| s(x, "modelId").map(|id| (id.clone(), s(x, "name").unwrap_or(id)))).collect();
    build(pairs, s(m, "currentModelId"), Setter::Model)
}

fn models_event(m: &Models) -> Event {
    Event::Models { list: Value::Array(m.list.iter().map(|x| json!({ "id": x.id, "name": x.name })).collect()) }
}

fn path_of(v: &Value) -> String {
    s(v, "path").unwrap_or_default()
}

pub fn diff_text(path: &str, old: Option<&str>, new: &str) -> String {
    let a: Vec<&str> = old.map(|o| o.lines().collect()).unwrap_or_default();
    let b: Vec<&str> = new.lines().collect();
    let mut head = 0;
    while head < a.len() && head < b.len() && a[head] == b[head] {
        head += 1;
    }
    let mut tail = 0;
    while tail < a.len() - head && tail < b.len() - head && a[a.len() - 1 - tail] == b[b.len() - 1 - tail] {
        tail += 1;
    }
    let mut out = vec![format!("--- {}", if old.is_some() { path } else { "/dev/null" }), format!("+++ {path}"), format!("@@ -{},{} +{},{} @@", head + 1, a.len() - head - tail, head + 1, b.len() - head - tail)];
    out.extend(a[head..a.len() - tail].iter().map(|l| format!("-{l}")));
    out.extend(b[head..b.len() - tail].iter().map(|l| format!("+{l}")));
    out.join("\n")
}

fn content_text(content: &Value) -> String {
    let mut parts = Vec::new();
    for c in content.as_array().cloned().unwrap_or_default() {
        match s(&c, "type").as_deref() {
            Some("content") => {
                let block = c.get("content").cloned().unwrap_or(Value::Null);
                let t = match s(&block, "type").as_deref() {
                    Some("text") => s(&block, "text").unwrap_or_default(),
                    Some("resource_link") => s(&block, "uri").unwrap_or_default(),
                    Some("resource") => block.get("resource").and_then(|r| s(r, "text").or_else(|| s(r, "uri"))).unwrap_or_default(),
                    _ => String::new(),
                };
                if !t.is_empty() {
                    parts.push(t);
                }
            }
            Some("diff") => parts.push(diff_text(&path_of(&c), c.get("oldText").and_then(Value::as_str), &s(&c, "newText").unwrap_or_default())),
            _ => {}
        }
    }
    parts.join("\n")
}

fn commandish(input: &Value) -> bool {
    ["command", "cmd", "CommandLine"].iter().any(|k| input.get(*k).is_some_and(|v| v.is_string() || v.is_array()))
}

#[derive(Debug, Clone, Default)]
struct ToolState {
    title: String,
    kind: String,
    input: Value,
    content: Value,
    output: Value,
    locations: Vec<String>,
    status: String,
    shown: bool,
    done: bool,
    size: usize,
}

fn heft(v: &Value) -> usize {
    match v {
        Value::String(t) => t.len() + 2,
        Value::Array(a) => a.iter().map(heft).sum::<usize>() + 2,
        Value::Object(o) => o.iter().map(|(k, v)| k.len() + 4 + heft(v)).sum::<usize>() + 2,
        _ => 8,
    }
}

impl ToolState {
    fn merge(&mut self, u: &Value) {
        if let Some(t) = s(u, "title").filter(|t| !t.is_empty()) {
            self.title = t;
        }
        if let Some(k) = s(u, "kind") {
            self.kind = k;
        }
        if let Some(i) = u.get("rawInput").filter(|i| !i.is_null()) {
            self.input = i.clone();
        }
        if let Some(c) = u.get("content").filter(|c| !c.is_null()) {
            self.content = c.clone();
        }
        if let Some(o) = u.get("rawOutput").filter(|o| !o.is_null()) {
            self.output = o.clone();
        }
        if let Some(l) = u.get("locations").and_then(Value::as_array) {
            self.locations = l.iter().map(path_of).filter(|p| !p.is_empty()).collect();
        }
        if let Some(st) = s(u, "status") {
            self.status = st;
        }
    }

    fn name(&self) -> String {
        if self.kind.is_empty() {
            "tool".into()
        } else {
            self.kind.clone()
        }
    }

    fn input(&self) -> Value {
        match &self.input {
            Value::Null if !self.locations.is_empty() => json!({ "path": self.locations.join(" ") }),
            Value::Null => json!({}),
            v => v.clone(),
        }
    }

    fn show(&self) -> String {
        let input = self.input();
        if commandish(&input) || self.title.is_empty() {
            tool_line(&self.name(), &input)
        } else {
            self.title.clone()
        }
    }

    fn weigh(&self) -> usize {
        self.title.len() + self.kind.len() + self.status.len() + heft(&self.input) + heft(&self.content) + heft(&self.output) + self.locations.iter().map(String::len).sum::<usize>()
    }

    fn result(&self) -> String {
        let text = content_text(&self.content);
        if !text.is_empty() {
            return text;
        }
        match &self.output {
            Value::Null => String::new(),
            Value::String(t) => t.clone(),
            v => v.get("output").or_else(|| v.get("stdout")).and_then(Value::as_str).map(String::from).unwrap_or_else(|| v.to_string()),
        }
    }
}

#[derive(Default)]
pub struct Updates {
    tools: HashMap<String, ToolState>,
    order: VecDeque<String>,
    held: usize,
    thought: String,
    msg: u32,
    plan: String,
    tokens: Option<u64>,
    cost: Option<f64>,
    usage: Option<Value>,
    models: Option<Models>,
}

impl Updates {
    fn flush(&mut self, out: &mut Vec<Event>) {
        if !self.thought.trim().is_empty() {
            out.push(Event::Reasoning { text: std::mem::take(&mut self.thought) });
        }
        self.thought.clear();
    }

    fn forget(&mut self, id: &str) {
        if let Some(t) = self.tools.remove(id) {
            self.held -= t.size + 2 * id.len();
        }
        if let Some(i) = self.order.iter().position(|k| k == id) {
            self.order.remove(i);
        }
    }

    fn tool(&mut self, u: &Value, first: bool, max: usize, out: &mut Vec<Event>) {
        let Some(id) = s(u, "toolCallId").filter(|i| !i.is_empty()) else { return };
        if !self.tools.contains_key(&id) {
            if self.tools.len() >= TOOLS_MAX {
                if let Some(old) = self.order.front().cloned() {
                    self.forget(&old);
                }
            }
            self.order.push_back(id.clone());
            self.held += 2 * id.len();
        }
        let t = self.tools.entry(id.clone()).or_default();
        let before = t.size;
        if first {
            *t = ToolState::default();
        } else if t.done {
            return;
        }
        t.merge(u);
        if !t.shown {
            t.shown = true;
            out.push(Event::Tool { id: id.clone(), name: t.name(), show: t.show(), input: t.input() });
        }
        if !t.done && matches!(t.status.as_str(), "completed" | "failed") {
            t.done = true;
            out.push(Event::ToolResult { id: id.clone(), output: shortened(t.result(), max), error: t.status == "failed", exit: None, done: true });
        }
        if t.done {
            t.title.clear();
            t.input = Value::Null;
            t.locations.clear();
            t.kind.clear();
            t.status.clear();
            t.content = Value::Null;
            t.output = Value::Null;
        }
        t.size = t.weigh();
        let size = t.size;
        self.held = self.held + size - before;
        while self.held > TOOLS_BYTES && self.order.len() > 1 {
            let Some(old) = self.order.pop_front() else { break };
            if old == id {
                self.order.push_back(old);
                continue;
            }
            self.order.push_front(old.clone());
            self.forget(&old);
        }
    }

    pub fn update(&mut self, u: &Value, max: usize, out: &mut Vec<Event>) {
        let kind = s(u, "sessionUpdate").unwrap_or_default();
        if kind != "agent_thought_chunk" {
            self.flush(out);
        }
        match kind.as_str() {
            "agent_message_chunk" => {
                let text = match u.get("content") {
                    Some(c) if s(c, "type").as_deref() == Some("text") => s(c, "text").unwrap_or_default(),
                    _ => String::new(),
                };
                if !text.is_empty() {
                    let id = s(u, "messageId").unwrap_or_else(|| format!("m{}", self.msg));
                    out.push(Event::Text { id: Some(id), text, delta: true });
                }
                return;
            }
            "agent_thought_chunk" => {
                if let Some(c) = u.get("content").filter(|c| s(c, "type").as_deref() == Some("text")) {
                    self.thought.push_str(&s(c, "text").unwrap_or_default());
                }
                if self.thought.len() >= THOUGHT_MAX {
                    self.flush(out);
                }
                return;
            }
            "user_message_chunk" => {
                if let Some(c) = u.get("content").filter(|c| s(c, "type").as_deref() == Some("text")) {
                    out.push(Event::Prompt { text: s(c, "text").unwrap_or_default() });
                }
            }
            "tool_call" => self.tool(u, true, max, out),
            "tool_call_update" => self.tool(u, false, max, out),
            "plan" => {
                let text = u
                    .get("entries")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().map(|e| format!("- [{}] {}", if s(e, "status").as_deref() == Some("completed") { "x" } else { " " }, s(e, "content").unwrap_or_default())).collect::<Vec<_>>().join("\n"))
                    .unwrap_or_default();
                if !text.is_empty() && text != self.plan {
                    self.plan = text.clone();
                    out.push(Event::Text { id: Some(format!("plan{}", self.msg)), text, delta: false });
                }
            }
            "usage_update" => {
                if let Some(used) = u.get("used").and_then(Value::as_u64) {
                    self.tokens = Some(used);
                }
                if let Some(c) = u.get("cost").filter(|c| s(c, "currency").is_none_or(|x| x.eq_ignore_ascii_case("USD"))) {
                    self.cost = c.get("amount").and_then(Value::as_f64).or(self.cost);
                }
                let mut usage = u.clone();
                if let Some(o) = usage.as_object_mut() {
                    o.remove("sessionUpdate");
                }
                self.usage = Some(usage);
            }
            "config_option_update" => {
                if let Some(m) = models_of(u) {
                    if self.models.as_ref() != Some(&m) {
                        out.push(models_event(&m));
                        self.models = Some(m);
                    }
                }
            }
            _ => {}
        }
        self.msg += 1;
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Out {
    Init,
    Session,
    Model,
    Prompt,
}

#[derive(Debug, Clone)]
struct Pending {
    rpc: Value,
    ask: String,
    keys: Vec<String>,
    labels: Vec<String>,
    answered: bool,
}

pub struct Acp {
    resume: Option<String>,
    model: Option<String>,
    prompt: String,
    next: u64,
    out: HashMap<u64, Out>,
    phase: Phase,
    session: Option<String>,
    prompted: bool,
    stop_asked: bool,
    cancel_sent: bool,
    replaying: bool,
    pending: Vec<Pending>,
    seq: u32,
    early: Early,
    cwd: Option<String>,
    inited: bool,
    caps: Caps,
    shown: bool,
    up: Updates,
}

pub type Agy = Acp;

impl Acp {
    pub fn new(resume: Option<String>, model: Option<String>, prompt: String) -> Acp {
        Acp {
            resume: resume.filter(|r| valid_resume(r)),
            model: model.filter(|m| valid_model(Agent::Agy, m)),
            prompt,
            next: 0,
            out: HashMap::new(),
            phase: Phase::Starting,
            session: None,
            prompted: false,
            stop_asked: false,
            cancel_sent: false,
            replaying: false,
            pending: Vec::new(),
            seq: 0,
            early: Early::default(),
            cwd: None,
            inited: false,
            caps: Caps::default(),
            shown: false,
            up: Updates::default(),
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

    fn settle_all(&mut self, step: &mut Step, answer: bool) {
        for p in self.pending.iter_mut().filter(|p| !p.answered) {
            p.answered = true;
            if answer {
                step.send(reply(&p.rpc, json!({ "outcome": { "outcome": "cancelled" } })));
            }
            step.events.push(Event::Settled { id: p.ask.clone(), key: None, label: None, gone: true });
        }
        self.pending.clear();
    }

    fn finish(&mut self, phase: Phase, step: &mut Step) {
        let mut evs = Vec::new();
        self.up.flush(&mut evs);
        step.events.extend(evs);
        self.phase = phase;
        step.close = true;
        self.settle_all(step, false);
    }

    fn done(&mut self, ok: bool, step: &mut Step) {
        let ev = Event::Done { ok, text: None, duration_ms: None, cost_usd: self.up.cost, turns: None, tokens: self.up.tokens, usage: self.up.usage.clone() };
        let mut evs = Vec::new();
        self.up.flush(&mut evs);
        for e in evs {
            self.emit(step, e);
        }
        self.emit(step, ev);
        self.finish(Phase::Done, step);
    }

    fn fail(&mut self, ev: Event, step: &mut Step) {
        self.emit(step, ev);
        self.done(false, step);
    }

    fn fallback(&mut self, step: &mut Step) {
        self.phase = Phase::Fallback;
        step.close = true;
    }

    fn open(&mut self, step: &mut Step) {
        let cwd = self.cwd.clone().unwrap_or_else(|| "/".into());
        match self.resume.clone() {
            Some(id) if self.caps.resume => {
                self.session = Some(id.clone());
                self.ask("session/resume", json!({ "sessionId": id, "cwd": cwd, "mcpServers": [] }), Out::Session, step);
            }
            Some(id) if self.caps.load => {
                self.session = Some(id.clone());
                self.replaying = true;
                self.ask("session/load", json!({ "sessionId": id, "cwd": cwd, "mcpServers": [] }), Out::Session, step);
            }
            Some(_) => self.fallback(step),
            None => self.ask("session/new", json!({ "cwd": cwd, "mcpServers": [] }), Out::Session, step),
        }
    }

    fn send_prompt(&mut self, step: &mut Step) {
        let Some(id) = self.session.clone() else { return };
        self.prompted = true;
        let text = self.prompt.clone();
        self.ask("session/prompt", json!({ "sessionId": id, "prompt": [{ "type": "text", "text": text }] }), Out::Prompt, step);
    }

    fn response(&mut self, v: &Value, step: &mut Step) {
        let Some(kind) = v.get("id").and_then(Value::as_u64).and_then(|id| self.out.remove(&id)) else { return };
        let failed = v.get("error").is_some();
        match kind {
            Out::Init => {
                if failed {
                    self.fallback(step);
                    return;
                }
                self.inited = true;
                self.caps = caps(v.get("result").unwrap_or(&Value::Null));
                for raw in self.early.take() {
                    let ev = text_line(&raw);
                    self.emit(step, ev);
                }
                if self.stop_asked {
                    self.finish(Phase::Stopped, step);
                    return;
                }
                self.open(step);
            }
            Out::Session => {
                self.replaying = false;
                if failed {
                    if err_code(v) == Some(NOT_FOUND) && self.resume.is_some() && !self.stop_asked {
                        self.fallback(step);
                    } else {
                        self.fail(err_event(v), step);
                    }
                    return;
                }
                let result = v.get("result").cloned().unwrap_or(Value::Null);
                if self.session.is_none() {
                    match s(&result, "sessionId").filter(|id| valid_resume(id)) {
                        Some(id) => self.session = Some(id),
                        None => {
                            self.fail(Event::Error { text: "session/new".into(), code: None }, step);
                            return;
                        }
                    }
                }
                self.phase = Phase::Running;
                let id = self.session.clone().unwrap_or_default();
                self.emit(step, Event::Session { id: id.clone() });
                let models = models_of(&result);
                if let Some(m) = &models {
                    let ev = models_event(m);
                    self.emit(step, ev);
                }
                self.up.models = models.clone();
                if self.stop_asked {
                    self.finish(Phase::Stopped, step);
                    return;
                }
                match (self.model.clone(), models) {
                    (Some(want), Some(m)) if m.current.as_deref() != Some(want.as_str()) => match m.setter {
                        Setter::Config(config) => self.ask("session/set_config_option", json!({ "sessionId": id, "configId": config, "value": want }), Out::Model, step),
                        Setter::Model => self.ask("session/set_model", json!({ "sessionId": id, "modelId": want }), Out::Model, step),
                    },
                    _ => self.send_prompt(step),
                }
            }
            Out::Model => {
                if failed {
                    self.fail(err_event(v), step);
                    return;
                }
                if let Some(m) = v.get("result").and_then(models_of) {
                    let ev = models_event(&m);
                    self.emit(step, ev);
                    self.up.models = Some(m);
                }
                if self.stop_asked {
                    self.finish(Phase::Stopped, step);
                    return;
                }
                self.send_prompt(step);
            }
            Out::Prompt => {
                if failed {
                    if self.stop_asked && err_code(v) == Some(-32800) {
                        self.finish(Phase::Stopped, step);
                    } else {
                        self.fail(err_event(v), step);
                    }
                    return;
                }
                let result = v.get("result").cloned().unwrap_or(Value::Null);
                if let Some(u) = result.get("usage").filter(|u| u.is_object()) {
                    self.up.tokens = u.get("totalTokens").and_then(Value::as_u64).or(self.up.tokens);
                    self.up.usage = Some(u.clone());
                }
                match s(&result, "stopReason").unwrap_or_default().as_str() {
                    "cancelled" => self.finish(Phase::Stopped, step),
                    "end_turn" | "" => self.done(true, step),
                    other => {
                        let other = other.to_string();
                        self.fail(Event::Error { text: other.clone(), code: Some(other) }, step);
                    }
                }
            }
        }
    }

    fn notification(&mut self, method: &str, params: &Value, raw: &str, step: &mut Step) {
        match method {
            "session/update" => {
                if self.replaying || self.session.is_none() || s(params, "sessionId").as_deref() != self.session.as_deref() {
                    return;
                }
                let u = params.get("update").cloned().unwrap_or(Value::Null);
                let mut evs = Vec::new();
                self.up.update(&u, OUTPUT_LIVE_MAX, &mut evs);
                for e in evs {
                    if let Event::Prompt { .. } = e {
                        continue;
                    }
                    self.emit(step, e);
                }
            }
            m if m.starts_with('_') => {}
            _ => self.emit(step, Event::Other { kind: method.to_string(), raw: raw.to_string() }),
        }
    }

    fn server_request(&mut self, method: &str, id: Value, params: &Value, step: &mut Step) {
        if method != "session/request_permission" || s(params, "sessionId").as_deref() != self.session.as_deref() || self.session.is_none() {
            step.send(refuse(&id, NOT_FOUND, "not supported by this client"));
            if method != "session/request_permission" {
                self.emit(step, Event::Other { kind: method.to_string(), raw: params.to_string() });
            }
            return;
        }
        if self.stop_asked {
            step.send(reply(&id, json!({ "outcome": { "outcome": "cancelled" } })));
            return;
        }
        let call = params.get("toolCall").cloned().unwrap_or(Value::Null);
        let mut t = s(&call, "toolCallId").and_then(|i| self.up.tools.get(&i).cloned()).unwrap_or_default();
        t.merge(&call);
        let kind = match t.kind.as_str() {
            "execute" => "command",
            "edit" | "delete" | "move" => "file",
            _ => "permission",
        };
        let input = t.input();
        let shown = tool_line(&t.name(), &input);
        let title = if t.title.is_empty() { shown.clone() } else { t.title.clone() };
        let mut detail = Vec::new();
        if commandish(&input) && shown != title {
            detail.push(shown);
        }
        let body = content_text(&t.content);
        if !body.is_empty() {
            detail.push(body);
        } else if !t.locations.is_empty() {
            detail.push(t.locations.join("\n"));
        }
        let mut options = Vec::new();
        let mut keys = Vec::new();
        let mut labels = Vec::new();
        for o in params.get("options").and_then(Value::as_array).cloned().unwrap_or_default() {
            let Some(key) = s(&o, "optionId").filter(|k| !k.is_empty()) else { continue };
            if keys.contains(&key) {
                continue;
            }
            let label = s(&o, "name").map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| key.clone());
            let tone = match s(&o, "kind").as_deref() {
                Some("allow_once") | Some("allow_always") => "allow",
                _ => "deny",
            };
            options.push(Choice { key: key.clone(), label: Some(label.clone()), note: None, tone: tone.into() });
            keys.push(key);
            labels.push(label);
        }
        self.seq += 1;
        let ask = format!("q{}", self.seq);
        if self.pending.len() >= PENDING_MAX {
            let old = self.pending.remove(0);
            if !old.answered {
                step.push(Event::Settled { id: old.ask, key: None, label: None, gone: true });
            }
        }
        self.pending.push(Pending { rpc: id, ask: ask.clone(), keys, labels, answered: false });
        let detail = detail.into_iter().filter(|d| !d.is_empty()).collect::<Vec<_>>().join("\n\n");
        self.emit(step, Event::Ask { id: ask, kind: kind.into(), title, text: String::new(), detail: Some(detail).filter(|d| !d.is_empty()), options, questions: Vec::new() });
    }
}

impl Driver for Acp {
    fn start(&mut self) -> Step {
        let mut step = Step::default();
        self.next = 1;
        self.out.insert(0, Out::Init);
        step.send(initialize(0));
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
        let c = answer.choice.filter(|n| *n < p.keys.len()).ok_or("bad_answer")?;
        let mut step = Step::default();
        step.send(reply(&p.rpc, json!({ "outcome": { "outcome": "selected", "optionId": p.keys[c] } })));
        self.pending.remove(i);
        step.push(Event::Settled { id: p.ask, key: Some(p.keys[c].clone()), label: Some(p.labels[c].clone()), gone: false });
        Ok(step)
    }

    fn interrupt(&mut self) -> Step {
        let mut step = Step::default();
        if self.phase.over() || self.stop_asked {
            return step;
        }
        self.stop_asked = true;
        if self.prompted {
            if !self.cancel_sent {
                self.cancel_sent = true;
                if let Some(id) = self.session.clone() {
                    step.send(notify("session/cancel", json!({ "sessionId": id })));
                }
            }
            self.settle_all(&mut step, true);
        } else if self.phase == Phase::Starting && !self.shown && !self.inited {
            self.phase = Phase::Stopped;
            step.close = true;
        } else if self.out.values().all(|o| !matches!(o, Out::Session | Out::Model | Out::Init)) {
            self.finish(Phase::Stopped, &mut step);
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
            } else {
                let mut evs = Vec::new();
                self.up.flush(&mut evs);
                step.events.extend(evs);
                self.settle_all(&mut step, false);
            }
        }
        step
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
        self.session.as_deref().filter(|_| self.phase != Phase::Starting)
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

pub struct Query {
    what: Look,
    session: String,
    cwd: Option<String>,
    stage: u8,
    updates: VecDeque<Value>,
    bytes: usize,
    cut: bool,
}

impl Query {
    pub fn list() -> Query {
        Query { what: Look::List, session: String::new(), cwd: None, stage: 0, updates: VecDeque::new(), bytes: 0, cut: false }
    }

    pub fn read(session: &str) -> Option<Query> {
        valid_resume(session).then(|| Query { what: Look::Read, session: session.to_string(), cwd: None, stage: 0, updates: VecDeque::new(), bytes: 0, cut: false })
    }

    fn give_up() -> QStep {
        QStep { write: Vec::new(), close: true, got: Some(Got::Unusable) }
    }

    fn keep(&mut self, u: Value) {
        let size = u.to_string().len();
        self.updates.push_back(u);
        self.bytes += size;
        while self.bytes > RECORD_MAX && self.updates.len() > 1 {
            if let Some(old) = self.updates.pop_front() {
                self.bytes -= old.to_string().len();
                self.cut = true;
            }
        }
    }
}

impl Probe for Query {
    fn start(&mut self) -> QStep {
        QStep { write: vec![initialize(0)], ..QStep::default() }
    }

    fn cwd(&mut self, dir: &str) {
        self.cwd = Some(dir.to_string());
    }

    fn line(&mut self, line: &str) -> QStep {
        let Ok(v @ Value::Object(_)) = serde_json::from_str::<Value>(line.trim()) else { return QStep::default() };
        if let Some(m) = s(&v, "method") {
            if let Some(id) = v.get("id").filter(|i| !i.is_null()) {
                let answer = if m == "session/request_permission" { reply(id, json!({ "outcome": { "outcome": "cancelled" } })) } else { refuse(id, NOT_FOUND, "not supported by this client") };
                return QStep { write: vec![answer], ..QStep::default() };
            }
            if m == "session/update" && self.stage == 1 && self.what == Look::Read {
                let params = v.get("params").cloned().unwrap_or(Value::Null);
                if s(&params, "sessionId").as_deref() == Some(self.session.as_str()) {
                    self.keep(params.get("update").cloned().unwrap_or(Value::Null));
                }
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
                let c = caps(v.get("result").unwrap_or(&Value::Null));
                let Some(cwd) = self.cwd.clone() else { return Query::give_up() };
                self.stage = 1;
                let write = match self.what {
                    Look::List if c.list => request(1, "session/list", json!({ "cwd": cwd })),
                    Look::Read if c.load => request(1, "session/load", json!({ "sessionId": self.session, "cwd": cwd, "mcpServers": [] })),
                    _ => return Query::give_up(),
                };
                QStep { write: vec![write], ..QStep::default() }
            }
            (1, 1) => {
                if failed {
                    return Query::give_up();
                }
                self.stage = 2;
                let got = match self.what {
                    Look::List => json!({ "sessions": v.get("result").and_then(|r| r.get("sessions")).cloned().unwrap_or(json!([])), "cwd": self.cwd }),
                    Look::Read => json!({ "updates": Vec::from(std::mem::take(&mut self.updates)), "cut": self.cut }),
                };
                QStep { write: Vec::new(), close: true, got: Some(Got::Value(got)) }
            }
            _ => QStep::default(),
        }
    }

    fn exited(&mut self) -> Got {
        Got::Unusable
    }
}

fn digits(t: &str) -> Option<i64> {
    (!t.is_empty() && t.bytes().all(|b| b.is_ascii_digit())).then(|| t.parse().ok()).flatten()
}

pub fn iso_ms(t: &str) -> Option<u64> {
    let t = t.trim();
    if t.len() < 19 || !t.as_bytes()[..19].is_ascii() {
        return None;
    }
    let (date, rest) = t.split_at(10);
    let mut d = date.split('-');
    let (y, m, day) = (digits(d.next()?)?, digits(d.next()?)?, digits(d.next()?)?);
    let rest = rest.strip_prefix(['T', ' '])?;
    let (clock, mut zone) = rest.split_at(8);
    let mut c = clock.split(':');
    let (hh, mm, ss) = (digits(c.next()?)?, digits(c.next()?)?, digits(c.next()?)?);
    let mut ms = 0i64;
    if let Some(frac) = zone.strip_prefix('.') {
        let n = frac.bytes().take_while(u8::is_ascii_digit).count();
        let f = &frac[..n];
        ms = digits(&format!("{:0<3}", &f[..f.len().min(3)])).unwrap_or(0);
        zone = &frac[n..];
    }
    let offset = match zone {
        "" | "Z" | "z" => 0,
        z if z.len() == 6 && z.is_ascii() && (z.starts_with('+') || z.starts_with('-')) && &z[3..4] == ":" => {
            let o = digits(&z[1..3])? * 3600 + digits(&z[4..6])? * 60;
            if z.starts_with('+') {
                o
            } else {
                -o
            }
        }
        _ => return None,
    };
    if !(1..=12).contains(&m) || !(1..=31).contains(&day) || hh > 23 || mm > 59 || ss > 60 {
        return None;
    }
    let secs = days_from_civil(y, m, day) * 86_400 + hh * 3600 + mm * 60 + ss - offset;
    (secs >= 0).then(|| secs as u64 * 1000 + ms as u64)
}

pub fn parse_sessions(v: &Value) -> Vec<Listed> {
    let cwd = s(v, "cwd");
    let mut out: Vec<Listed> = Vec::new();
    for x in v.get("sessions").and_then(Value::as_array).cloned().unwrap_or_default() {
        let Some(id) = s(&x, "sessionId").filter(|id| valid_resume(id) && !id.starts_with('.')) else { continue };
        if let (Some(want), Some(got)) = (cwd.as_deref(), s(&x, "cwd")) {
            if want.trim_end_matches('/') != got.trim_end_matches('/') {
                continue;
            }
        }
        if out.iter().any(|o| o.id == id) {
            continue;
        }
        let at = s(&x, "updatedAt").and_then(|t| iso_ms(&t)).unwrap_or(0);
        out.push(Listed { id, at, title: title(&s(&x, "title").unwrap_or_default()) });
    }
    out.sort_by(|a, b| b.at.cmp(&a.at));
    out.truncate(LIST_MAX);
    out
}

pub fn parse_replay(v: &Value) -> Record {
    let mut up = Updates::default();
    let mut evs: Vec<Event> = Vec::new();
    for u in v.get("updates").and_then(Value::as_array).cloned().unwrap_or_default() {
        let mut got = Vec::new();
        up.update(&u, OUTPUT_MAX, &mut got);
        for e in got {
            match (evs.last_mut(), e) {
                (Some(Event::Prompt { text }), Event::Prompt { text: more }) => text.push_str(&more),
                (Some(Event::Text { id: a, text, .. }), Event::Text { id: b, text: more, delta: true }) if *a == b => text.push_str(&more),
                (_, Event::Text { id, text, .. }) => evs.push(Event::Text { id, text, delta: false }),
                (_, Event::Models { .. }) => {}
                (_, e) => evs.push(e),
            }
        }
    }
    up.flush(&mut evs);
    let items: Vec<Entry> = evs.into_iter().filter(|e| !matches!(e, Event::Prompt { text } if text.trim().is_empty())).map(|ev| Entry { at: None, ev }).collect();
    Record { found: !items.is_empty(), truncated: v.get("cut").and_then(Value::as_bool).unwrap_or(false), items }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_tools_and_reasoning_are_capped_in_total() {
        let mut up = Updates::default();
        let mut out = Vec::new();
        let big = "z".repeat(256 * 1024);
        for i in 0..64 {
            up.update(&json!({ "sessionUpdate": "tool_call", "toolCallId": format!("t{i}"), "title": "run", "kind": "execute", "rawInput": { "command": big } }), OUTPUT_MAX, &mut out);
            up.update(&json!({ "sessionUpdate": "tool_call_update", "toolCallId": format!("t{i}"), "content": [{ "type": "content", "content": { "type": "text", "text": big } }] }), OUTPUT_MAX, &mut out);
        }
        let held: usize = up.tools.iter().map(|(k, t)| t.size + 2 * k.len()).sum();
        assert_eq!(held, up.held);
        assert!(up.held <= TOOLS_BYTES, "{}", up.held);
        assert!(up.tools.contains_key("t63"));
        up.update(&json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t63", "status": "completed" }), OUTPUT_MAX, &mut out);
        assert!(matches!(out.last(), Some(Event::ToolResult { output, .. }) if output.starts_with("zzz")));
        assert!(up.tools["t63"].size < 64);
        for i in 0..10_000 {
            up.update(&json!({ "sessionUpdate": "tool_call", "toolCallId": format!("n{i}"), "status": "completed" }), OUTPUT_MAX, &mut out);
        }
        assert!(up.tools.len() <= TOOLS_MAX && up.order.len() == up.tools.len());
        out.clear();
        for _ in 0..40 {
            up.update(&json!({ "sessionUpdate": "agent_thought_chunk", "content": { "type": "text", "text": "w".repeat(16 * 1024) } }), OUTPUT_MAX, &mut out);
        }
        assert!(up.thought.len() < THOUGHT_MAX);
        assert_eq!(out.iter().filter(|e| matches!(e, Event::Reasoning { .. })).count(), 2);
    }
}
