use anyhow::{Context, Result, ensure};
use clap::Parser;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

/// A web page where a team asks AI coding agents about their code, together.
#[derive(Parser)]
#[command(version)]
struct Flags {
    /// Address and port to listen on [default: 127.0.0.1:7878]
    #[arg(long, value_name = "ADDRESS")]
    bind: Option<String>,
    /// Folder for the database and cloned repositories [default: ~/.repo-huddle]
    #[arg(long, value_name = "FOLDER")]
    data_dir: Option<String>,
    /// Config file [default: repo-huddle.toml in the current folder, when it exists]
    #[arg(long, value_name = "FILE")]
    config: Option<PathBuf>,
    /// Serve the page from this folder instead of the copy inside the binary
    #[arg(long, value_name = "FOLDER")]
    web_dir: Option<PathBuf>,
    /// Add a "Mock" agent that needs no CLI and no network
    #[arg(long)]
    mock_agent: bool,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct Agent {
    pub path: Option<String>,
    pub enabled: Option<bool>,
    pub models: Option<Vec<String>>,
    pub extra_args: Vec<String>,
}
#[derive(Deserialize)]
pub struct Folder {
    pub name: String,
    pub path: String,
}
#[derive(Deserialize)]
pub struct Forge {
    pub host: String,
    pub kind: String,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub bind: String,
    pub data_dir: String,
    pub allowed_hosts: Vec<String>,
    pub allow_add_workspaces: bool,
    pub max_concurrent_runs: usize,
    pub default_agent: String,
    pub default_model: String,
    pub default_effort: String,
    pub default_allow_changes: bool,
    pub agent_memory: bool,
    answer_style_file: Option<String>,
    starters_file: Option<String>,
    pub agents: HashMap<String, Agent>,
    pub workspace: Vec<Folder>,
    pub forge: Vec<Forge>,
    #[serde(skip)]
    pub mock: bool,
    #[serde(skip)]
    pub web_dir: Option<PathBuf>,
    #[serde(skip)]
    pub style: String,
    #[serde(skip)]
    pub starters: Vec<Value>,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            bind: "127.0.0.1:7878".into(),
            data_dir: "~/.repo-huddle".into(),
            allowed_hosts: vec![],
            allow_add_workspaces: true,
            max_concurrent_runs: 4,
            default_agent: "codex".into(),
            default_model: "gpt-6.3-astra".into(),
            default_effort: "xhigh".into(),
            default_allow_changes: true,
            agent_memory: false,
            answer_style_file: None,
            starters_file: None,
            agents: HashMap::new(),
            workspace: vec![],
            forge: vec![],
            mock: false,
            web_dir: None,
            style: String::new(),
            starters: vec![],
        }
    }
}
pub fn expand(s: &str) -> String {
    if let Some(t) = s.strip_prefix("~/")
        && let Ok(home) = std::env::var("HOME")
    {
        format!("{home}/{t}")
    } else {
        s.into()
    }
}
fn data_directory(path: &str) -> Result<String> {
    // Managed clones must have an absolute workspace root even when the
    // operator uses a relative data directory such as ./data.
    std::path::absolute(expand(path))?
        .to_str()
        .map(str::to_owned)
        .context("Use a UTF8 data folder.")
}

impl Config {
    pub fn load() -> Result<Self> {
        let f = Flags::parse();
        let mut c: Config = match f.config.or_else(|| {
            Path::new("repo-huddle.toml")
                .exists()
                .then(|| "repo-huddle.toml".into())
        }) {
            Some(path) => toml::from_str(
                &fs::read_to_string(&path)
                    .with_context(|| format!("Cannot read {}", path.display()))?,
            )
            .map_err(|e: toml::de::Error| {
                anyhow::anyhow!("Invalid configuration at {:?}: {}", e.span(), e.message())
            })?,
            None => Self::default(),
        };
        c.mock = f.mock_agent;
        c.web_dir = f.web_dir.map(fs::canonicalize).transpose()?;
        c.bind = f.bind.unwrap_or(c.bind);
        c.data_dir = data_directory(&f.data_dir.unwrap_or(c.data_dir))?;
        ensure!(
            c.max_concurrent_runs > 0,
            "Set max_concurrent_runs to at least 1"
        );
        ensure!(
            c.forge
                .iter()
                .all(|f| matches!(f.kind.as_str(), "github" | "gitlab")),
            "Use github or gitlab for forge.kind"
        );
        c.style = read(
            &c.answer_style_file,
            include_str!("../prompts/answer-style.md"),
        )?;
        c.starters = starters(&read(
            &c.starters_file,
            include_str!("../prompts/starters.md"),
        )?);
        let mut host = [0u8; 256];
        // gethostname writes at most the supplied buffer size.
        if unsafe { libc::gethostname(host.as_mut_ptr().cast(), host.len()) } == 0 {
            c.allowed_hosts.push(
                String::from_utf8_lossy(&host)
                    .trim_end_matches('\0')
                    .to_string(),
            );
        }
        Ok(c)
    }
    pub fn defaults(&self) -> Value {
        json!({"agent":self.default_agent,"model":self.default_model,"effort":self.default_effort,"allow_changes":self.default_allow_changes})
    }
}
fn read(path: &Option<String>, fallback: &str) -> Result<String> {
    Ok(match path {
        Some(p) => fs::read_to_string(expand(p))?,
        None => fallback.into(),
    })
}
fn starters(source: &str) -> Vec<Value> {
    let mut list = vec![];
    let mut lines = source.lines().peekable();
    while let Some(line) = lines.next() {
        if let Some(title) = line.strip_prefix("## ") {
            let description = lines
                .next_if(|l| l.starts_with("> "))
                .map(|l| l[2..].trim())
                .unwrap_or("");
            let mut body = vec![];
            while let Some(l) = lines.next_if(|l| !l.starts_with("## ")) {
                body.push(l);
            }
            list.push(json!({"title":title.trim(),"description":description,"prompt":body.join("\n").trim()}));
        }
    }
    list
}
#[test]
fn parses_questions() {
    let s = starters(include_str!("../prompts/starters.md"));
    assert_eq!(s.len(), 9);
    assert_eq!(s[0]["title"], "Map the architecture");
    assert!(s[1]["prompt"].as_str().unwrap().contains("[DESCRIBE"));
    assert_eq!(
        starters("## A\r\nHello\r\n## B\n> Hi\n\nBody")[1],
        json!({"title":"B","description":"Hi","prompt":"Body"})
    );
}

#[test]
fn managed_clones_have_absolute_roots() {
    let dir = data_directory("./data").unwrap();
    let clone = Path::new(&dir).join("workspaces").join("example");
    assert!(clone.is_absolute());
    assert!(clone.ends_with("data/workspaces/example"));
}
