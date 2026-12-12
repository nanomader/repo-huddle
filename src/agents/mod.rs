mod claude;
mod codex;
mod grok;
mod opencode;

use crate::config::{Config, expand};
use anyhow::{Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::process::Command;

#[derive(Clone, Deserialize)]
pub struct Settings {
    pub agent: String,
    pub model: String,
    #[serde(default)]
    pub effort: String,
    pub allow_changes: bool,
}
impl Settings {
    pub fn validate(&self, c: &Config) -> Result<()> {
        ensure!(
            installed(c, &self.agent),
            "This agent is disabled or not installed on the server."
        );
        ensure!(
            !self.model.is_empty()
                && !self.model.starts_with('-')
                && self.model.len() < 300
                && !self
                    .model
                    .contains(|ch: char| ch.is_control() || ch.is_whitespace()),
            "Enter a valid model id."
        );
        ensure!(
            self.effort.len() < 32
                && self
                    .effort
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_'),
            "Choose a valid effort."
        );
        Ok(())
    }
}
const AGENTS: [(&str, &str); 5] = [
    ("codex", "Codex"),
    ("claude", "Claude Code"),
    ("grok", "Grok Build"),
    ("opencode", "OpenCode"),
    ("mock", "Mock"),
];
fn executable(c: &Config, id: &str) -> Option<PathBuf> {
    let path = expand(
        c.agents
            .get(id)
            .and_then(|a| a.path.as_deref())
            .unwrap_or(id),
    );
    let usable = |p: &Path| {
        p.is_file()
            && p.metadata()
                .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
    };
    let file = if path.contains('/') {
        PathBuf::from(path)
    } else {
        std::env::split_paths(&std::env::var_os("PATH")?)
            .map(|p| p.join(&path))
            .find(|p| usable(p))?
    };
    usable(&file)
        .then(|| std::path::absolute(file).ok())
        .flatten()
}
fn enabled(c: &Config, id: &str) -> bool {
    if id == "mock" {
        return c.mock;
    }
    AGENTS.iter().any(|a| a.0 == id) && c.agents.get(id).and_then(|a| a.enabled) != Some(false)
}
fn installed(c: &Config, id: &str) -> bool {
    enabled(c, id) && (id == "mock" || executable(c, id).is_some())
}

fn efforts(id: &str) -> Vec<&'static str> {
    match id {
        "grok" => vec!["none", "minimal", "low", "medium", "high", "xhigh", "max"],
        "codex" | "claude" => vec!["low", "medium", "high", "xhigh", "max"],
        _ => vec![],
    }
}
fn model(id: &str) -> Value {
    json!({"id":id})
}
pub fn catalog(c: &Config) -> Vec<Value> {
    let mut items = Vec::new();
    for (id, name) in AGENTS {
        if !enabled(c, id) {
            continue;
        }
        let models = if let Some(list) = c.agents.get(id).and_then(|a| a.models.as_ref()) {
            list.iter().map(|m| model(m)).collect()
        } else {
            match id {
                "claude" => ["fable", "opus", "sonnet", "haiku"].map(model).to_vec(),
                "mock" => vec![model("mock")],
                "codex" => vec![model("gpt-6.3-astra")],
                _ => vec![],
            }
        };
        items.push(json!({
            "id": id, "name": name, "installed": installed(c, id),
            "models": models, "efforts": efforts(id),
        }));
    }
    items
}

pub async fn discover(c: &Config, item: &mut Value) {
    let id = item["id"].as_str().unwrap();
    if item["installed"] != true || c.agents.get(id).is_some_and(|a| a.models.is_some()) {
        return;
    }
    let args: &[&str] = match id {
        "codex" => &["debug", "models"],
        "grok" => &["models"],
        "opencode" => &["models", "--standalone"],
        _ => return,
    };
    let Some(path) = executable(c, id) else {
        return;
    };
    let result = tokio::time::timeout(
        Duration::from_secs(20),
        Command::new(path).args(args).kill_on_drop(true).output(),
    )
    .await;
    if let Ok(Ok(out)) = result
        && out.status.success()
    {
        let text = String::from_utf8_lossy(&out.stdout);
        let models: Vec<_> = match id {
            "codex" => codex::models(&text),
            "grok" => text
                .lines()
                .filter_map(|s| s.trim().strip_prefix(['-', '*'])?.split_whitespace().next())
                .filter(|s| *s != "default")
                .map(model)
                .collect(),
            _ => text
                .lines()
                .map(str::trim)
                .filter(|s| s.contains('/') && !s.contains(char::is_whitespace))
                .map(model)
                .collect(),
        };
        if !models.is_empty() {
            item["models"] = json!(models);
            return;
        }
    }
    item["error"] = json!("Could not list models. Refresh or enter a model id.");
}
pub fn command(c: &Config, s: &Settings, session: Option<&str>, prompt: &str) -> Result<Command> {
    let mut cmd = Command::new(
        executable(c, &s.agent)
            .ok_or_else(|| anyhow::anyhow!("The agent is not installed on the server."))?,
    );
    if let Some(id) = session {
        ensure!(
            !id.starts_with('-') && !id.is_empty(),
            "Invalid session id."
        );
    }
    match s.agent.as_str() {
        "codex" => codex::command(&mut cmd, s, session),
        "claude" => claude::command(&mut cmd, s, session),
        "grok" => grok::command(&mut cmd, s, session),
        "opencode" => opencode::command(&mut cmd, s, session, c.agent_memory),
        _ => bail!("Unknown agent."),
    }
    if let Some(a) = c.agents.get(&s.agent) {
        cmd.args(&a.extra_args);
    }
    match s.agent.as_str() {
        "codex" => {
            if !c.agent_memory {
                cmd.args([
                    "--disable",
                    "memories",
                    "-c",
                    "memories.use_memories=false",
                    "-c",
                    "memories.generate_memories=false",
                ]);
            }
            cmd.arg("-");
        }
        "grok" => {
            if !c.agent_memory {
                cmd.arg("--no-memory");
            }
            cmd.arg(format!("--single={prompt}"));
        }
        "claude" if !c.agent_memory => {
            cmd.env("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1");
        }
        "opencode" => {
            cmd.args(["--", prompt]);
        }
        _ => {}
    }
    Ok(cmd)
}

pub type Event = (&'static str, Value);
#[derive(Default)]
pub struct Parser {
    pub session: Option<String>,
    pub usage: Value,
    pub error: Option<String>,
    pub complete: bool,
    pub events: Vec<Event>,
    block: u32,
    last: &'static str,
    tools: HashSet<String>,
    streamed: HashSet<String>,
    inputs: HashMap<u64, (String, String, String)>,
}
pub fn string(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
// Claude and Grok report uncached input separately. Codex already includes
// cached tokens in input_tokens, so it must not use this conversion.
fn with_cache(usage: &Value) -> Value {
    let mut totals = usage.clone();
    if let Some(input) = usage["input_tokens"].as_u64() {
        totals["input_tokens"] = json!(
            input
                + usage["cache_read_input_tokens"]
                    .as_u64()
                    .unwrap_or_default()
                + usage["cache_creation_input_tokens"]
                    .as_u64()
                    .unwrap_or_default()
        );
    }
    totals
}

fn output(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        _ => v.to_string(),
    }
}
impl Parser {
    pub fn parse(&mut self, agent: &str, v: &Value) -> Vec<Event> {
        match agent {
            "codex" => self.codex(v),
            "claude" => self.claude(v),
            "grok" => self.grok(v),
            "opencode" => self.opencode(v),
            _ => {}
        }
        std::mem::take(&mut self.events)
    }
    fn session(&mut self, v: &Value) {
        if let Some(id) = v.as_str() {
            self.session = Some(id.into());
        }
    }
    fn emit(&mut self, kind: &'static str, payload: Value) {
        self.last = kind;
        self.events.push((kind, payload));
    }
    fn delta(&mut self, thinking: bool, text: &Value) {
        if string(text).is_empty() {
            return;
        }
        let kind = if thinking {
            "thinking_delta"
        } else {
            "text_delta"
        };
        if self.last != kind {
            self.block += 1;
        }
        self.emit(kind, json!({"block":self.block,"text":text}));
    }
    fn start(&mut self, id: &Value, name: &str, title: &str, input: &Value) {
        if !self.tools.insert(string(id).to_string()) {
            return;
        }
        let lower = name.to_lowercase();
        let kind = if input["command"].is_string()
            || matches!(
                lower.as_str(),
                "shell" | "bash" | "execute" | "command_execution"
            ) {
            "command"
        } else if lower.contains("read") || lower == "list_dir" {
            "read"
        } else if lower.contains("web") {
            "web"
        } else if ["edit", "write", "patch", "file_change"]
            .iter()
            .any(|s| lower.contains(s))
        {
            "edit"
        } else if ["search", "grep", "glob"].iter().any(|s| lower.contains(s)) {
            "search"
        } else {
            "other"
        };
        let title =
            input["command"]
                .as_str()
                .unwrap_or(if title.is_empty() { name } else { title });
        self.emit(
            "tool_started",
            json!({"tool_id":id,"kind":kind,"title":title,"input":input}),
        );
    }
    fn finish(&mut self, id: &Value, ok: bool, v: &Value, duration: Option<u64>) {
        let mut text = output(v);
        if text.len() > 20480 {
            text.truncate(text.floor_char_boundary(20480));
            text.push_str("\n[Output cut at 20 KB]");
        }
        self.emit("tool_finished",json!({"tool_id":id,"status":if ok{"ok"}else{"error"},"output":text,"duration_ms":duration}));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn memory_controls_apply_to_new_and_resumed_chats() {
        let mut c = Config::default();
        assert!(!c.agent_memory);
        for agent in ["codex", "claude", "grok", "opencode"] {
            // Inspect the command without needing an installed or signed in CLI.
            c.agents.entry(agent.into()).or_default().path = Some(
                std::env::current_exe()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned(),
            );
            for memory in [false, true] {
                c.agent_memory = memory;
                for allow_changes in [false, true] {
                    let settings = Settings {
                        agent: agent.into(),
                        model: "sample".into(),
                        effort: String::new(),
                        allow_changes,
                    };
                    for session in [None, Some("example")] {
                        let cmd = command(&c, &settings, session, "hello").unwrap();
                        let args: Vec<_> = cmd
                            .as_std()
                            .get_args()
                            .map(|s| s.to_str().unwrap())
                            .collect();
                        let env = |name: &str| {
                            cmd.as_std()
                                .get_envs()
                                .find(|(k, _)| *k == name)
                                .and_then(|(_, v)| v)
                                .and_then(|s| s.to_str())
                        };
                        match agent {
                            "codex" => {
                                assert_eq!(
                                    args.windows(2).any(|p| p == ["--disable", "memories"]),
                                    !memory
                                );
                                for setting in [
                                    "memories.use_memories=false",
                                    "memories.generate_memories=false",
                                ] {
                                    assert_eq!(
                                        args.windows(2).any(|p| p == ["-c", setting]),
                                        !memory
                                    );
                                }
                            }
                            "grok" => assert_eq!(args.contains(&"--no-memory"), !memory),
                            "claude" => assert_eq!(
                                env("CLAUDE_CODE_DISABLE_AUTO_MEMORY"),
                                (!memory).then_some("1")
                            ),
                            "opencode" => {
                                let cfg: Value = serde_json::from_str(
                                    env("OPENCODE_CONFIG_CONTENT").unwrap_or("{}"),
                                )
                                .unwrap();
                                assert_eq!(
                                    cfg["experimental"]["home_memory"].as_bool(),
                                    (!memory).then_some(false)
                                );
                                assert_eq!(
                                    cfg["agents"]["huddle"]["permissions"].is_array(),
                                    !allow_changes
                                );
                            }
                            _ => unreachable!(),
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn fixtures() {
        for (agent, lines) in [
            ("codex", include_str!("../../tests/fixtures/codex.jsonl")),
            ("claude", include_str!("../../tests/fixtures/claude.jsonl")),
            ("grok", include_str!("../../tests/fixtures/grok.jsonl")),
            (
                "opencode",
                include_str!("../../tests/fixtures/opencode.jsonl"),
            ),
        ] {
            let mut p = Parser::default();
            let events: Vec<_> = lines
                .lines()
                .flat_map(|l| p.parse(agent, &serde_json::from_str(l).unwrap()))
                .collect();
            assert!(
                p.complete && p.error.is_none() && p.usage.is_object(),
                "{agent}"
            );
            assert_eq!(p.usage["input_tokens"], 156_000, "{agent}");
            assert_eq!(p.usage["output_tokens"], 3_700, "{agent}");
            let of = |kind| events.iter().filter(move |e| e.0 == kind);
            assert_eq!(of("tool_started").count(), 1, "{agent}");
            assert_eq!(of("tool_finished").next().unwrap().1["output"], "hi");
            assert_eq!(
                of("text_delta")
                    .map(|e| string(&e.1["text"]))
                    .collect::<String>(),
                "Hello",
                "{agent}"
            );
        }
    }
}
