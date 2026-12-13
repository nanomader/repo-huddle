use crate::{
    agents::{Event, Parser, Settings, string},
    *,
};
use anyhow::{Context, ensure};
use rusqlite::params;
use std::{path::Path, process::Stdio};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::Child,
    time::{interval, sleep},
};

pub struct Group(Option<i32>);
impl Group {
    pub fn new(child: &Child) -> Self {
        Self(child.id().map(|id| id as i32))
    }
    pub fn disarm(&mut self) {
        self.0 = None;
    }
    fn signal(&self, signal: i32) {
        if let Some(pid) = self.0 {
            // The child was started with process_group(0), so -pid targets its group.
            unsafe {
                libc::kill(-pid, signal);
            }
        }
    }
}
impl Drop for Group {
    fn drop(&mut self) {
        self.signal(libc::SIGKILL);
    }
}

pub struct Job {
    pub app: Shared,
    pub chat: String,
    pub turn: i64,
    pub workspace: String,
    pub root: String,
    pub settings: Settings,
    pub session: Option<String>,
    pub question: String,
}
type Stop = watch::Receiver<bool>;
async fn cancelled(stop: &mut Stop) {
    let _ = stop.wait_for(|b| *b).await;
}

fn ready_delta(pending: &mut Option<Event>) -> Option<Event> {
    let (kind, payload) = pending.as_mut()?;
    let Value::String(s) = &mut payload["text"] else {
        return None;
    };
    let end = security::stream_end(s);
    if end == 0 {
        return None;
    }
    if end == s.len() {
        return pending.take();
    }
    let text = s.drain(..end).collect::<String>();
    Some((*kind, json!({"block":payload["block"],"text":text})))
}

impl Job {
    fn emit(&self, (kind, mut payload): Event) -> Result<()> {
        security::scrub(&mut payload);
        let db = self.app.db();
        self.app
            .send(db::event(&db, &self.chat, self.turn, kind, &payload)?);
        Ok(())
    }
    pub async fn run(self, mut stop: Stop) {
        let permit = tokio::select! {
            biased;
            _ = cancelled(&mut stop) => None,
            p = self.app.slots.acquire() => p.ok(),
        };
        let mut usage = Value::Null;
        let mut stderr = String::new();
        let start = Instant::now();
        let result = if permit.is_some() {
            self.execute(&mut stop, &mut usage, &mut stderr).await
        } else {
            Ok(())
        };
        let duration = start.elapsed().as_millis();
        let dispatched = permit.is_some();
        drop(permit);
        if dispatched && let Err(e) = workspaces::rescan(&self.app, &self.workspace).await {
            let _ = self.emit((
                "note",
                json!({"text":format!("Could not refresh the workspace. {}",e.0)}),
            ));
        }
        let status = if result.is_err() { "failed" } else { "done" };
        let error = result.err().map(|e| e.to_string());
        let mut payload = json!({
            "status":status, "usage":usage, "duration_ms":duration, "error":error,
            "stderr":if status=="failed"{&stderr}else{""}
        });
        security::scrub(&mut payload);
        if self.complete(payload, &stop).is_err() {
            eprintln!("Could not save the turn. Check the data folder and free disk space.");
        }
    }
    fn complete(&self, mut p: Value, stop: &Stop) -> Result<()> {
        let mut db = self.app.db();
        self.app.stops.lock().unwrap().remove(&self.chat);
        if *stop.borrow() {
            p["status"] = json!("stopped");
            p["error"] = Value::Null;
            p["stderr"] = json!("");
        }
        let tx = db.transaction()?;
        let event = db::finish(&tx, &self.chat, self.turn, &p)?;
        tx.commit()?;
        self.app.send(event);
        self.app.chat(&db, &self.chat)?;
        Ok(())
    }
    fn prompt(&self, repos: &[repos::Repo]) -> String {
        let mut full = String::new();
        if self.session.is_none() {
            full.push_str(self.app.config.style.trim_end());
            full.push_str("\n\n");
        }
        full.push_str(&format!(
            "## Workspace\n\nRoot: {}\nRepositories (path from the root | site | branch | commit):\n",
            self.root
        ));
        for r in repos {
            full.push_str(&format!(
                "- {} | {} | {} | {}{}\n",
                r.path,
                r.site.as_deref().unwrap_or("local"),
                r.branch,
                if r.head.is_empty() {
                    "No commit"
                } else {
                    &r.head
                },
                if r.dirty { " (modified)" } else { "" },
            ));
        }
        if repos.is_empty() {
            full.push_str("- No Git repositories found.\n");
        }
        full.push_str(if self.settings.allow_changes {
            "Changes: this chat allows changes when the team asks for them."
        } else {
            "Changes: this chat allows reading only. Do not change files."
        });
        full.push_str("\n\n## Question from the team\n\n");
        full.push_str(&self.question);
        full
    }
    async fn execute(&self, stop: &mut Stop, usage: &mut Value, stderr: &mut String) -> Result<()> {
        // The checkout can change while this turn waits for a slot.
        let repos = workspaces::scan(self.app.clone(), self.root.clone()).await?;
        let full = self.prompt(&repos);
        {
            let db = self.app.db();
            if *stop.borrow() {
                return Ok(());
            }
            db.execute(
                "UPDATE turns SET status='running',started_at=?,full_prompt=?,repos=? WHERE id=?",
                params![db::now(), full, json!(repos), self.turn],
            )?;
            let _ = workspaces::record(&self.app, &db, &self.workspace, &repos)?;
            self.app.chat(&db, &self.chat)?;
        }
        ensure!(
            Path::new(&self.root).canonicalize()? == Path::new(&self.root),
            "The workspace moved. Refresh it first."
        );
        if self.settings.agent == "mock" {
            return tokio::select! {
                _ = cancelled(stop) => Ok(()),
                res = self.mock() => res,
            };
        }
        let mut cmd = agents::command(
            &self.app.config,
            &self.settings,
            self.session.as_deref(),
            &full,
        )?;
        let stdin = matches!(self.settings.agent.as_str(), "codex" | "claude");
        let mut child = cmd
            .current_dir(&self.root)
            .stdin(if stdin { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .kill_on_drop(true)
            .spawn()
            .context("Cannot start the agent. Check its path and permissions.")?;
        let mut group = Group::new(&child);
        if let Some(mut pipe) = child.stdin.take() {
            tokio::spawn(async move {
                let _ = pipe.write_all(full.as_bytes()).await;
            });
        }
        let mut err = child.stderr.take().unwrap();
        let tail = tokio::spawn(async move {
            let mut buf = [0; 4096];
            let mut bytes = Vec::new();
            while let Ok(n) = err.read(&mut buf).await {
                if n == 0 {
                    break;
                }
                bytes.extend_from_slice(&buf[..n]);
                if bytes.len() > 8192 {
                    bytes.drain(..bytes.len() - 8192);
                }
            }
            String::from_utf8_lossy(&bytes).into_owned()
        });
        let mut parser = Parser::default();
        let mut pending = None;
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let mut tick = interval(Duration::from_millis(40));
        let mut eof = false;
        let mut session = self.session.clone();
        let status = loop {
            tokio::select! {
                _ = cancelled(stop) => {
                    group.signal(libc::SIGTERM);
                    sleep(Duration::from_secs(3)).await;
                    group.signal(libc::SIGKILL);
                    break child.wait().await?;
                }
                _ = tick.tick() => {
                    if let Some(e) = ready_delta(&mut pending) { self.emit(e)?; }
                }
                line = lines.next_line(), if !eof => {
                    let Some(line) = line? else { eof = true; continue; };
                    let Ok(v) = serde_json::from_str::<Value>(&line) else { continue; };
                    for event in parser.parse(&self.settings.agent, &v) {
                        self.batch(&mut pending, event)?;
                    }
                    if let Some(id) = parser.session.take() && session.as_ref() != Some(&id) {
                        self.app.db().execute(
                            "UPDATE chats SET agent_session_id=? WHERE id=?",
                            params![id,self.chat],
                        )?;
                        session = Some(id);
                    }
                }
                result = child.wait(), if eof => break result?,
            }
        };
        group.signal(libc::SIGKILL);
        group.disarm();
        if let Some(e) = pending {
            self.emit(e)?;
        }
        *usage = parser.usage;
        *stderr = tail.await?;
        if *stop.borrow() {
            return Ok(());
        }
        if let Some(reason) = parser.error {
            anyhow::bail!(
                "Agent error. {}",
                reason.lines().next().unwrap_or("See the output below.")
            );
        }
        if !status.success() {
            let reason = stderr
                .lines()
                .rev()
                .find(|line| !line.trim().is_empty())
                .unwrap_or("Check the agent installation and sign in.");
            anyhow::bail!(
                "Agent failed ({status}). {}",
                &reason[..reason.floor_char_boundary(300)]
            );
        }
        ensure!(
            parser.complete,
            "The agent did not report a completed turn. Check its version and sign in."
        );
        ensure!(
            session.is_some(),
            "The agent did not return a session id. Check the CLI version."
        );
        Ok(())
    }
    fn batch(&self, pending: &mut Option<Event>, event: Event) -> Result<()> {
        let delta = event.0.ends_with("_delta");
        if delta
            && let Some((kind, prev)) = pending
            && *kind == event.0
            && prev["block"] == event.1["block"]
            && let Value::String(s) = &mut prev["text"]
        {
            s.push_str(string(&event.1["text"]));
            return Ok(());
        }
        if let Some(e) = pending.take() {
            self.emit(e)?;
        }
        if delta {
            *pending = Some(event);
            Ok(())
        } else {
            self.emit(event)
        }
    }
    async fn mock(&self) -> Result<()> {
        self.app.db().execute(
            "UPDATE chats SET agent_session_id='mock' WHERE id=?",
            [&self.chat],
        )?;
        self.emit((
            "thinking_delta",
            json!({"block":0,"text":"I will look for an example in this folder."}),
        ))?;
        sleep(Duration::from_millis(420)).await;
        let root = self.root.clone();
        let files = tokio::task::spawn_blocking(move || examples(Path::new(&root))).await?;
        let name = files.first().map_or("No text file found.", String::as_str);
        for (i, (kind, title, out)) in [
            ("search", "Find a text file", name),
            ("read", "Check that the file opens as text", name),
        ]
        .iter()
        .enumerate()
        {
            self.emit((
                "tool_started",
                json!({"tool_id":i,"kind":kind,"title":title,"input":name}),
            ))?;
            sleep(Duration::from_millis(350)).await;
            self.emit((
                "tool_finished",
                json!({"tool_id":i,"status":"ok","output":out}),
            ))?;
        }
        let links = files
            .iter()
            .map(|f| format!("`{f}:1`"))
            .collect::<Vec<_>>()
            .join(" and ");
        let mut text =
            "This is a sample answer. Everyone in this chat can follow the same steps.\n\n"
                .to_string();
        if !links.is_empty() {
            text.push_str(&format!("Open {links} to see the code.\n\n"));
        }
        text.push_str("```\n+---------+  question   +--------+  answer   +------+\n| Browser | ----------> | Server | --------> | Tabs |\n+---------+             +--------+           +------+\n```\n\n```rust\nfn main() {\n    println!(\"Hello, team!\");\n}\n```\n\n| Part | Job |\n| --- | --- |\n| Server | Saves each event |\n| Browser | Shows new text |\n\n");
        for chunk in text.chars().collect::<Vec<_>>().chunks(18) {
            self.emit((
                "text_delta",
                json!({"block":1,"text":chunk.iter().collect::<String>()}),
            ))?;
            sleep(Duration::from_millis(85)).await;
        }
        let svg = "<svg xmlns='http://www.w3.org/2000/svg' width='520' height='106'><rect width='520' height='106' rx='12' fill='#1D2740'/><path d='M64 53H456' stroke='#F7B32B' stroke-width='3'/><g fill='#F2711C'><circle cx='64' cy='53' r='19'/><circle cx='260' cy='53' r='19'/><circle cx='456' cy='53' r='19'/></g></svg>";
        self.emit(("text_delta",json!({"block":1,"text":format!("![Three connected steps](data:image/svg+xml,{})",repos::encode(svg))})))
    }
}
fn examples(root: &Path) -> Vec<String> {
    let mut files = vec![];
    let mut pending = vec![root.to_owned()];
    while let Some(dir) = pending.pop() {
        if let Ok(entries) = dir.read_dir() {
            for e in entries.flatten() {
                let path = e.path();
                if repos::skip(&e.file_name().to_string_lossy()) {
                    continue;
                }
                if e.file_type().is_ok_and(|t| t.is_dir()) {
                    pending.push(path);
                } else if let Ok(p) = path.strip_prefix(root)
                    && let Some(s) = p.to_str()
                    && !s.contains(['`', '\n'])
                    && files::read(root, s, false).is_ok()
                {
                    files.push(s.into());
                    if files.len() == 2 {
                        return files;
                    }
                }
            }
        }
    }
    files
}
