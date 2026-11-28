use crate::agentchat::{failure_code, s, text_of, tool_line, valid_model, Agent, Choice, Event, ModelChoice, Parser, QOption, Question, MODELS_MAX};
use crate::duplex::{shortened, text_line, Answer, Driver, Early, Phase, Step, ANSWER_MAX};
use serde_json::{json, Map, Value};

pub const PROMPT_TOOL: &str = "stdio";
pub const START_SECS: u64 = 30;
const INIT_ID: &str = "orbit-init";
const STOP_ID: &str = "orbit-stop";
const PENDING_MAX: usize = 8;
const DETAIL_MAX: usize = 64 * 1024;
const NOTE: &str = "message";

fn base(path: &str) -> Vec<String> {
    [path, "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose"].iter().map(|x| x.to_string()).collect()
}

pub fn argv(path: &str, resume: Option<&str>, model: Option<&str>) -> Vec<String> {
    let mut a = base(path);
    a.extend(["--include-partial-messages", "--permission-prompt-tool", PROMPT_TOOL].iter().map(|x| x.to_string()));
    if let Some(m) = model.filter(|m| !m.is_empty()) {
        a.extend(["--model".to_string(), m.to_string()]);
    }
    if let Some(id) = resume.filter(|r| !r.is_empty()) {
        a.extend(["--resume".to_string(), id.to_string()]);
    }
    a
}

fn request(id: &str, body: Value) -> String {
    json!({ "type": "control_request", "request_id": id, "request": body }).to_string()
}

fn initialize() -> String {
    request(INIT_ID, json!({ "subtype": "initialize", "hooks": null }))
}

fn reply(id: &str, body: Value) -> String {
    json!({ "type": "control_response", "response": { "subtype": "success", "request_id": id, "response": body } }).to_string()
}

fn refuse(id: &str) -> String {
    json!({ "type": "control_response", "response": { "subtype": "error", "request_id": id, "error": "not supported by this client" } }).to_string()
}

fn user(prompt: &str) -> String {
    json!({ "type": "user", "message": { "role": "user", "content": prompt }, "parent_tool_use_id": null, "session_id": "default" }).to_string()
}

fn pick<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().find_map(|k| v.get(*k).filter(|x| !x.is_null()))
}

fn word(v: &Value, keys: &[&str]) -> Option<String> {
    match pick(v, keys)? {
        Value::String(t) if !t.trim().is_empty() => Some(t.clone()),
        Value::String(_) | Value::Null => None,
        other => Some(other.to_string()),
    }
}

fn marked(prefix: char, text: &str) -> String {
    text.lines().map(|l| format!("{prefix}{l}")).collect::<Vec<_>>().join("\n")
}

fn edit_diff(e: &Value) -> String {
    let old = s(e, "old_string").unwrap_or_default();
    let new = s(e, "new_string").unwrap_or_default();
    [marked('-', &old), marked('+', &new)].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("\n")
}

fn file_diff(name: &str, input: &Value) -> String {
    match name {
        "Edit" => edit_diff(input),
        "MultiEdit" => input.get("edits").and_then(Value::as_array).map(|a| a.iter().map(edit_diff).collect::<Vec<_>>().join("\n")).unwrap_or_default(),
        "Write" => marked('+', &s(input, "content").unwrap_or_default()),
        "NotebookEdit" => marked('+', &s(input, "new_source").unwrap_or_default()),
        _ => String::new(),
    }
}

fn mcp_name(name: &str) -> Option<String> {
    let rest = name.strip_prefix("mcp__")?;
    let (server, tool) = rest.split_once("__")?;
    Some(format!("{server}/{tool}"))
}

fn rule_text(r: &Value) -> String {
    let tool = s(r, "toolName").unwrap_or_default();
    match s(r, "ruleContent").filter(|c| !c.is_empty()) {
        Some(c) => format!("{tool}({c})"),
        None => tool,
    }
}

fn update_text(u: &Value) -> String {
    let ty = s(u, "type").unwrap_or_default();
    let what = match ty.as_str() {
        "addRules" | "replaceRules" | "removeRules" => u.get("rules").and_then(Value::as_array).map(|a| a.iter().map(rule_text).collect::<Vec<_>>().join(", ")).unwrap_or_default(),
        "setMode" => s(u, "mode").unwrap_or_default(),
        "addDirectories" | "removeDirectories" => u.get("directories").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")).unwrap_or_default(),
        _ => String::new(),
    };
    let mut parts = vec![ty];
    if let Some(b) = s(u, "behavior") {
        parts.push(b);
    }
    parts.push(what);
    if let Some(d) = s(u, "destination") {
        parts.push(format!("→ {d}"));
    }
    parts.into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ")
}

fn remembers(u: &Value) -> bool {
    match s(u, "type").as_deref() {
        Some("addRules") => s(u, "behavior").as_deref() == Some("allow") && u.get("rules").and_then(Value::as_array).is_some_and(|a| !a.is_empty()),
        Some("addDirectories") => u.get("directories").and_then(Value::as_array).is_some_and(|a| !a.is_empty()),
        _ => false,
    }
}

fn switches_mode(u: &Value) -> bool {
    s(u, "type").as_deref() == Some("setMode") && s(u, "mode").is_some_and(|m| !m.is_empty()) && s(u, "destination").is_some()
}

fn shown_keys(name: &str) -> &'static [&'static str] {
    match name {
        "Bash" => &["command", "description"],
        "Edit" => &["file_path", "old_string", "new_string"],
        "MultiEdit" => &["file_path", "edits"],
        "Write" => &["file_path", "content"],
        "NotebookEdit" => &["notebook_path", "new_source"],
        "WebFetch" => &["url", "prompt"],
        "WebSearch" => &["query"],
        "ExitPlanMode" => &["plan"],
        _ => &[],
    }
}

fn value_text(v: &Value) -> String {
    match v {
        Value::String(t) => t.clone(),
        other => other.to_string(),
    }
}

fn widens(key: &str, v: &Value) -> bool {
    key.to_ascii_lowercase().starts_with("dangerously") && !matches!(v, Value::Bool(false) | Value::Null)
}

fn field_lines(name: &str, input: &Value) -> Vec<String> {
    let shown = shown_keys(name);
    let (mut first, mut rest) = (Vec::new(), Vec::new());
    match input {
        Value::Object(o) => {
            for (k, v) in o {
                if shown.contains(&k.as_str()) {
                    continue;
                }
                let line = format!("{k}: {}", value_text(v));
                if widens(k, v) {
                    first.push(line);
                } else {
                    rest.push(line);
                }
            }
        }
        Value::Null => {}
        other => rest.push(value_text(other)),
    }
    if name == "MultiEdit" {
        for (i, e) in input.get("edits").and_then(Value::as_array).cloned().unwrap_or_default().iter().enumerate() {
            match e {
                Value::Object(o) => {
                    for (k, v) in o.iter().filter(|(k, _)| !matches!(k.as_str(), "old_string" | "new_string")) {
                        let line = format!("edits[{i}].{k}: {}", value_text(v));
                        if widens(k, v) {
                            first.push(line);
                        } else {
                            rest.push(line);
                        }
                    }
                }
                other => rest.push(format!("edits[{i}]: {}", value_text(other))),
            }
        }
    }
    first.extend(rest);
    first
}

fn choice(key: &str, tone: &str, note: Option<String>) -> Choice {
    Choice { key: key.to_string(), label: None, note, tone: tone.to_string() }
}

fn error_code(kind: &str, text: &str) -> Option<String> {
    match kind {
        "authentication_failed" | "oauth_org_not_allowed" => Some("unauthorized".into()),
        _ => failure_code(text).or_else(|| Some(kind.to_string()).filter(|k| !k.is_empty())),
    }
}

#[derive(Debug, Clone)]
enum Want {
    Tool { input: Value, grants: Vec<Option<Vec<Value>>> },
    Questions { input: Value, list: Vec<(String, String, Option<Vec<String>>)> },
}

#[derive(Debug, Clone)]
struct Pending {
    rid: String,
    ask: String,
    want: Want,
    keys: Vec<String>,
    answered: bool,
}

pub struct Claude {
    prompt: String,
    parser: Parser,
    phase: Phase,
    inited: bool,
    stop_asked: bool,
    stop_sent: bool,
    shown: bool,
    seq: u32,
    pending: Vec<Pending>,
    early: Early,
    mid: Option<String>,
    input_closed: bool,
}

impl Claude {
    pub fn new(prompt: String) -> Claude {
        Claude {
            prompt,
            parser: Parser::new(Agent::Claude),
            phase: Phase::Starting,
            inited: false,
            stop_asked: false,
            stop_sent: false,
            shown: false,
            seq: 0,
            pending: Vec::new(),
            early: Early::default(),
            mid: None,
            input_closed: false,
        }
    }

    fn emit(&mut self, step: &mut Step, ev: Event) {
        self.shown = true;
        step.push(ev);
    }

    fn emit_all(&mut self, step: &mut Step, evs: Vec<Event>) {
        for ev in evs {
            self.emit(step, ev);
        }
    }

    fn settle_all(&mut self, step: &mut Step) {
        for p in self.pending.iter_mut().filter(|p| !p.answered) {
            p.answered = true;
            step.events.push(Event::Settled { id: p.ask.clone(), key: None, label: None, gone: true });
        }
        self.pending.clear();
    }

    fn finish(&mut self, phase: Phase, step: &mut Step) {
        self.phase = phase;
        step.close = true;
        self.settle_all(step);
    }

    fn send_interrupt(&mut self, step: &mut Step) {
        if !self.stop_sent {
            self.stop_sent = true;
            step.send(request(STOP_ID, json!({ "subtype": "interrupt" })));
        }
    }

    fn response(&mut self, v: &Value, step: &mut Step) {
        let r = v.get("response").cloned().unwrap_or(Value::Null);
        if s(&r, "request_id").as_deref() != Some(INIT_ID) || self.inited || self.phase != Phase::Starting {
            return;
        }
        if s(&r, "subtype").as_deref() != Some("success") {
            if self.shown {
                let text = s(&r, "error").unwrap_or_else(|| v.to_string());
                let code = failure_code(&text);
                self.emit(step, Event::Error { text, code });
                self.finish(Phase::Done, step);
            } else {
                self.phase = Phase::Fallback;
                step.close = true;
            }
            return;
        }
        self.inited = true;
        let list = r.get("response").map(parse_models).unwrap_or_default();
        if !list.is_empty() {
            step.push(Event::Models { list: json!(list) });
        }
        for raw in self.early.take() {
            self.emit(step, text_line(&raw));
        }
        if self.stop_asked {
            self.finish(Phase::Stopped, step);
            return;
        }
        self.phase = Phase::Running;
        step.send(user(&self.prompt));
    }

    fn new_ask(&mut self) -> String {
        self.seq += 1;
        format!("q{}", self.seq)
    }

    fn control(&mut self, v: &Value, raw: &str, step: &mut Step) {
        let rid = s(v, "request_id").unwrap_or_default();
        let req = v.get("request").cloned().unwrap_or(Value::Null);
        if s(&req, "subtype").as_deref() != Some("can_use_tool") || rid.is_empty() {
            if !self.input_closed {
                step.send(refuse(&rid));
            }
            self.emit(step, Event::Other { kind: format!("control_request/{}", s(&req, "subtype").unwrap_or_default()), raw: raw.to_string() });
            return;
        }
        let name = s(&req, "tool_name").unwrap_or_default();
        let input = req.get("input").cloned().unwrap_or(json!({}));
        let ask = self.new_ask();
        let said = word(&req, &["title"]).or_else(|| word(&req, &["description"]));
        let reason = word(&req, &["decision_reason", "decisionReason"]);
        let blocked = word(&req, &["blocked_path", "blockedPath"]);
        if name == "AskUserQuestion" {
            let mut list = Vec::new();
            let mut questions = Vec::new();
            for (i, q) in input.get("questions").and_then(Value::as_array).cloned().unwrap_or_default().iter().enumerate() {
                let text = s(q, "question").unwrap_or_default();
                if text.is_empty() {
                    continue;
                }
                let options: Vec<QOption> = q.get("options").and_then(Value::as_array).map(|a| a.iter().map(|o| QOption { label: s(o, "label").unwrap_or_default(), description: s(o, "description").unwrap_or_default() }).filter(|o| !o.label.is_empty()).collect()).unwrap_or_default();
                let multi = q.get("multiSelect").and_then(Value::as_bool).unwrap_or(false) && !options.is_empty();
                let id = format!("q{i}");
                list.push((id.clone(), text.clone(), multi.then(|| options.iter().map(|o| o.label.clone()).collect())));
                questions.push(Question { id, title: s(q, "header").unwrap_or_default(), text, other: !multi, options, secret: false, input: if multi { "multi" } else { "text" }.into(), required: true });
            }
            self.emit(step, Event::Ask { id: ask.clone(), kind: "question".into(), title: String::new(), text: said.unwrap_or_default(), detail: None, options: Vec::new(), questions });
            self.hold(Pending { rid, ask, want: Want::Questions { input, list }, keys: Vec::new(), answered: false }, step);
            return;
        }
        let line = tool_line(&name, &input);
        let plain = line != name && !line.starts_with('{');
        let (kind, title, body) = match name.as_str() {
            "Bash" => ("command", s(&input, "command").unwrap_or_default(), s(&input, "description").filter(|d| Some(d) != said.as_ref())),
            "Edit" | "MultiEdit" | "Write" | "NotebookEdit" => ("file", s(&input, "file_path").or_else(|| s(&input, "notebook_path")).unwrap_or_default(), Some(file_diff(&name, &input))),
            "WebFetch" => ("web", s(&input, "url").unwrap_or_default(), s(&input, "prompt")),
            "WebSearch" => ("web", s(&input, "query").unwrap_or_default(), None),
            "ExitPlanMode" => ("plan", String::new(), s(&input, "plan")),
            _ => match mcp_name(&name) {
                Some(n) => ("tool", n, None),
                None if plain => ("tool", format!("{name} {line}"), None),
                None => ("tool", name.clone(), None),
            },
        };
        let fields = field_lines(&name, &input).join("\n");
        let mut detail: Vec<String> = [Some(fields), reason.filter(|r| Some(r) != said.as_ref()), blocked.filter(|b| *b != title)].into_iter().flatten().filter(|d| !d.trim().is_empty()).collect();
        if let Some(b) = body.filter(|b| !b.trim().is_empty()) {
            detail.push(shortened(b, DETAIL_MAX));
        }
        let suggestions: Vec<Value> = pick(&req, &["permission_suggestions", "suggestions"]).and_then(Value::as_array).cloned().unwrap_or_default();
        let no_rule = pick(&req, &["suppress_always_allow_rule", "suppressAlwaysAllowRule"]).and_then(Value::as_bool).unwrap_or(false);
        let suggestions = if no_rule { Vec::new() } else { suggestions };
        let mut options = vec![choice("accept", "allow", None)];
        let mut grants: Vec<Option<Vec<Value>>> = vec![None];
        let remember: Vec<Value> = suggestions.iter().filter(|u| remembers(u)).cloned().collect();
        if !remember.is_empty() {
            let note = remember.iter().map(update_text).collect::<Vec<_>>().join("\n");
            options.push(choice("acceptSuggested", "allow", Some(note)));
            grants.push(Some(remember));
        }
        for u in suggestions.iter().filter(|u| switches_mode(u)) {
            options.push(choice("acceptMode", "allow", Some(update_text(u))));
            grants.push(Some(vec![u.clone()]));
        }
        options.push(choice("decline", "deny", None));
        options.push(choice("cancel", "stop", None));
        grants.extend([None, None]);
        let keys = options.iter().map(|o| o.key.clone()).collect();
        let note = Question { id: NOTE.into(), title: String::new(), text: String::new(), options: Vec::new(), other: true, secret: false, input: "note".into(), required: false };
        self.emit(step, Event::Ask { id: ask.clone(), kind: kind.into(), title, text: said.unwrap_or_default(), detail: Some(detail.join("\n\n")).filter(|d| !d.is_empty()), options, questions: vec![note] });
        self.hold(Pending { rid, ask, want: Want::Tool { input, grants }, keys, answered: false }, step);
    }

    fn hold(&mut self, p: Pending, step: &mut Step) {
        if self.input_closed {
            step.push(Event::Settled { id: p.ask, key: None, label: None, gone: true });
        } else {
            if self.pending.len() >= PENDING_MAX {
                let old = self.pending.remove(0);
                if !old.answered {
                    step.push(Event::Settled { id: old.ask, key: None, label: None, gone: true });
                }
            }
            self.pending.push(p);
        }
    }

    fn cancel(&mut self, v: &Value, step: &mut Step) {
        let rid = s(v, "request_id").unwrap_or_default();
        if let Some(i) = self.pending.iter().position(|p| p.rid == rid) {
            let p = self.pending.remove(i);
            if !p.answered {
                step.push(Event::Settled { id: p.ask, key: None, label: None, gone: true });
            }
        }
    }

    fn stream(&mut self, v: &Value, step: &mut Step) {
        let ev = v.get("event").cloned().unwrap_or(Value::Null);
        match s(&ev, "type").unwrap_or_default().as_str() {
            "message_start" => self.mid = ev.get("message").and_then(|m| s(m, "id")),
            "content_block_delta" => {
                let d = ev.get("delta").cloned().unwrap_or(Value::Null);
                if s(&d, "type").as_deref() == Some("text_delta") {
                    let text = s(&d, "text").unwrap_or_default();
                    if !text.is_empty() {
                        let id = self.mid.clone();
                        self.emit(step, Event::Text { id, text, delta: true });
                    }
                }
            }
            _ => {}
        }
    }

    fn assistant_error(&mut self, v: &Value, line: &str, kind: &str, step: &mut Step) {
        let evs: Vec<Event> = self.parser.line(line).into_iter().filter(|e| !matches!(e, Event::Text { .. } | Event::Error { .. })).collect();
        self.emit_all(step, evs);
        let content = v.get("message").and_then(|m| m.get("content")).cloned().unwrap_or(Value::Null);
        let said = text_of(&content);
        let text = if said.trim().is_empty() { kind.to_string() } else { said.trim().to_string() };
        let code = error_code(kind, &text);
        self.emit(step, Event::Error { text, code });
    }
}

impl Driver for Claude {
    fn start(&mut self) -> Step {
        let mut step = Step::default();
        step.send(initialize());
        step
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
        let kind = s(&v, "type").unwrap_or_default();
        match kind.as_str() {
            "control_response" => self.response(&v, &mut step),
            "control_request" => self.control(&v, line, &mut step),
            "control_cancel_request" => self.cancel(&v, &mut step),
            "stream_event" => self.stream(&v, &mut step),
            "keep_alive" | "tool_progress" => {}
            "rate_limit_event" if v.get("rate_limit_info").and_then(|i| s(i, "status")).is_some_and(|x| x != "rejected") => {}
            "assistant" if v.get("error").and_then(Value::as_str).is_some() => {
                let k = s(&v, "error").unwrap_or_default();
                self.assistant_error(&v, line, &k, &mut step);
            }
            "system" if s(&v, "subtype").as_deref() == Some("api_retry") => {
                let evs: Vec<Event> = self.parser.line(line).into_iter().filter(|e| !matches!(e, Event::Other { .. })).collect();
                self.emit_all(&mut step, evs);
                let what = word(&v, &["error"]).or_else(|| word(&v, &["error_status"])).unwrap_or_default();
                let count = match (v.get("attempt").and_then(Value::as_u64), v.get("max_retries").and_then(Value::as_u64)) {
                    (Some(a), Some(m)) => format!("{a}/{m}"),
                    _ => String::new(),
                };
                let text = [what, count].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ");
                self.emit(&mut step, Event::Notice { kind: "retry".into(), text });
            }
            "result" => {
                let evs = self.parser.line(line);
                if self.stop_asked {
                    let keep: Vec<Event> = evs.into_iter().filter(|e| matches!(e, Event::Session { .. } | Event::Permission { .. })).collect();
                    self.emit_all(&mut step, keep);
                    self.finish(Phase::Stopped, &mut step);
                } else {
                    self.emit_all(&mut step, evs);
                    self.input_closed = true;
                    step.close = true;
                    self.settle_all(&mut step);
                }
            }
            _ => {
                let evs = self.parser.line(line);
                self.emit_all(&mut step, evs);
            }
        }
        step
    }

    fn answer(&mut self, request: &str, answer: &Answer) -> Result<Step, &'static str> {
        if answer.size() > ANSWER_MAX {
            return Err("bad_answer");
        }
        if self.input_closed || self.phase.over() {
            return Err("no_request");
        }
        let i = self.pending.iter().position(|p| p.ask == request && !p.answered).ok_or("no_request")?;
        let p = self.pending[i].clone();
        let (body, key) = match &p.want {
            Want::Tool { input, grants } => {
                let c = answer.choice.filter(|c| *c < p.keys.len()).ok_or("bad_answer")?;
                let note = answer.answers.get(NOTE).and_then(|v| v.first()).map(|x| x.trim().to_string()).unwrap_or_default();
                let body = match (p.keys[c].as_str(), grants.get(c).cloned().flatten()) {
                    ("decline", _) => json!({ "behavior": "deny", "message": note }),
                    ("cancel", _) => {
                        self.stop_asked = true;
                        self.stop_sent = true;
                        json!({ "behavior": "deny", "message": note, "interrupt": true })
                    }
                    (_, Some(updates)) => json!({ "behavior": "allow", "updatedInput": input, "updatedPermissions": updates }),
                    _ => json!({ "behavior": "allow", "updatedInput": input }),
                };
                (body, Some(p.keys[c].clone()))
            }
            Want::Questions { input, list } => {
                let mut map = Map::new();
                for (id, text, multi) in list {
                    let got: Vec<String> = answer.answers.get(id).cloned().unwrap_or_default().into_iter().map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
                    let value = match multi {
                        Some(labels) => {
                            let mut picked: Vec<String> = Vec::new();
                            for x in got {
                                if !labels.contains(&x) {
                                    return Err("bad_answer");
                                }
                                if !picked.contains(&x) {
                                    picked.push(x);
                                }
                            }
                            picked.join(", ")
                        }
                        None => got.into_iter().next().unwrap_or_default(),
                    };
                    if value.is_empty() {
                        return Err("bad_answer");
                    }
                    map.insert(text.clone(), json!(value));
                }
                let mut updated = input.clone();
                if let Value::Object(o) = &mut updated {
                    o.insert("answers".into(), Value::Object(map));
                }
                (json!({ "behavior": "allow", "updatedInput": updated }), None)
            }
        };
        let mut step = Step::default();
        step.send(reply(&p.rid, body));
        self.pending[i].answered = true;
        step.push(Event::Settled { id: p.ask, key, label: None, gone: false });
        Ok(step)
    }

    fn interrupt(&mut self) -> Step {
        let mut step = Step::default();
        if self.phase.over() || self.stop_asked {
            return step;
        }
        self.stop_asked = true;
        if self.input_closed {
            return step;
        }
        if self.inited {
            self.send_interrupt(&mut step);
        } else {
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
            } else if self.input_closed {
                self.finish(Phase::Done, &mut step);
            } else {
                self.settle_all(&mut step);
            }
        }
        step
    }

    fn start_limit(&self) -> u64 {
        START_SECS
    }

    fn phase(&self) -> Phase {
        self.phase
    }

    #[cfg(feature = "testing")]
    fn session(&self) -> Option<&str> {
        self.parser.session()
    }

    #[cfg(feature = "testing")]
    fn waiting(&self) -> usize {
        self.pending.iter().filter(|p| !p.answered).count()
    }
}

fn has_digit(t: &str) -> bool {
    t.split_whitespace().map(|w| w.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '.')).any(|w| w.starts_with(|c: char| c.is_ascii_digit()) && w.chars().all(|c| c.is_ascii_digit() || c == '.'))
}

fn clean_name(t: &str) -> Option<String> {
    let t: String = t.trim().chars().take(60).collect();
    (!t.is_empty() && !t.chars().any(char::is_control)).then_some(t)
}

pub fn parse_models(v: &Value) -> Vec<ModelChoice> {
    let mut out: Vec<ModelChoice> = Vec::new();
    for m in v.get("models").and_then(Value::as_array).cloned().unwrap_or_default() {
        let Some(id) = s(&m, "value").filter(|id| id != "default" && valid_model(Agent::Claude, id)) else { continue };
        if out.iter().any(|o| o.id == id) {
            continue;
        }
        let shown = s(&m, "displayName").and_then(|n| clean_name(&n));
        let head = s(&m, "description").and_then(|d| d.split('·').next().and_then(clean_name)).filter(|h| has_digit(h));
        let resolved = s(&m, "resolvedModel").and_then(|r| clean_name(&r));
        let name = match (shown, head, resolved) {
            (Some(n), _, _) if has_digit(&n) => n,
            (_, Some(h), _) => h,
            (Some(n), None, Some(r)) => clean_name(&format!("{n} ({r})")).unwrap_or(n),
            (Some(n), None, None) => n,
            (None, None, Some(r)) => r,
            (None, None, None) => id.clone(),
        };
        let efforts = m
            .get("supportedEffortLevels")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).filter(|e| e.len() <= 20 && e.bytes().all(|b| b.is_ascii_alphanumeric())).map(String::from).collect())
            .unwrap_or_default();
        out.push(ModelChoice { id, name, default: false, efforts });
        if out.len() >= MODELS_MAX {
            break;
        }
    }
    out
}
