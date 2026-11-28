use crate::frame::RawFrame;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AgentInfo {
    pub id: String,
    pub name: String,
    pub provider: String,
    pub installed: bool,
    pub path: Option<String>,
    pub version: Option<String>,
    pub install: String,
    pub needs: String,
    pub can_install: bool,
    #[serde(default)]
    pub checked: bool,
    #[serde(default)]
    pub chat: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AgentsReport {
    pub agents: Vec<AgentInfo>,
    pub tmux: bool,
    pub preferred: Option<String>,
    #[serde(default)]
    pub chat_preferred: Option<String>,
}

const KNOWN: [(&str, &str, &str, &str, &str); 4] = [
    ("claude", "Claude Code", "Anthropic", "curl", "curl -fsSL https://claude.ai/install.sh | bash"),
    ("codex", "Codex CLI", "OpenAI", "curl", "curl -fsSL https://chatgpt.com/codex/install.sh | sh"),
    ("opencode", "OpenCode CLI", "your configured provider", "curl", "curl -fsSL https://opencode.ai/install | bash"),
    ("agy", "Antigravity CLI", "Google", "curl", "curl -fsSL https://antigravity.google/cli/install.sh | bash"),
];

fn version_of(raw: &str) -> Option<String> {
    raw.split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .find(|tok| tok.contains('.') && tok.chars().next().is_some_and(|c| c.is_ascii_digit()))
        .map(|tok| tok.trim_matches('.').to_string())
        .filter(|v| !v.is_empty())
}

pub fn parse_agents(frame: &RawFrame) -> AgentsReport {
    let mut report = AgentsReport::default();
    let text = frame.sections.get("agents").map(String::as_str).unwrap_or("");
    let has = |tool: &str| frame.sections.get("agents.mux").is_some_and(|t| t.lines().any(|l| l.trim().strip_suffix("=1") == Some(tool)));
    for (id, name, provider, needs, install) in KNOWN {
        let line = text.lines().rfind(|l| l.split('|').next() == Some(id));
        let mut parts = line.unwrap_or("").splitn(3, '|');
        let _ = parts.next();
        let path = parts.next().map(str::trim).filter(|p| !p.is_empty());
        let version = parts.next().and_then(version_of);
        report.agents.push(AgentInfo {
            id: id.to_string(),
            name: name.to_string(),
            provider: provider.to_string(),
            installed: path.is_some(),
            path: path.map(String::from),
            version,
            install: install.to_string(),
            needs: needs.to_string(),
            can_install: has(needs),
            checked: line.is_some(),
            chat: crate::agentchat::supported(id),
        });
    }
    report.tmux = has("tmux");
    report.preferred = report.agents.iter().find(|a| a.installed).map(|a| a.id.clone());
    report.chat_preferred = report.agents.iter().find(|a| a.installed && a.chat).map(|a| a.id.clone());
    report
}
