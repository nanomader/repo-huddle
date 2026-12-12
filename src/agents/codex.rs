use super::*;

pub(super) fn models(text: &str) -> Vec<Value> {
    let v: Value = serde_json::from_str(text).unwrap_or_default();
    v["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["visibility"] == "list")
        .map(|m| {
            let levels: Vec<_> = m["supported_reasoning_levels"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|l| &l["effort"])
                .collect();
            json!({"id":m["slug"],"efforts":levels,"default":m["default_reasoning_level"]})
        })
        .collect()
}
pub(super) fn command(cmd: &mut Command, s: &Settings, session: Option<&str>) {
    cmd.args(["exec", "--json", "--skip-git-repo-check", "-m", &s.model]);
    if !s.effort.is_empty() {
        cmd.arg("-c")
            .arg(format!("model_reasoning_effort={:?}", s.effort));
    }
    if s.allow_changes {
        cmd.arg("--dangerously-bypass-approvals-and-sandbox");
    } else {
        cmd.args([
            "-s",
            "read-only",
            "-c",
            "approval_policy=\"never\"",
            "--ignore-user-config",
            "-c",
            "cli_auth_credentials_store=\"auto\"",
            "--ignore-rules",
        ]);
    }
    if let Some(id) = session {
        cmd.args(["resume", id]);
    }
}
impl Parser {
    pub(super) fn codex(&mut self, v: &Value) {
        let item = &v["item"];
        let id = &item["id"];
        match string(&v["type"]) {
            "thread.started" => self.session(&v["thread_id"]),
            "turn.completed" => {
                self.complete = true;
                self.usage = v["usage"].clone();
            }
            "turn.failed" => self.error = Some(output(&v["error"]["message"])),
            "error" => self.emit("note", json!({"text":v["message"]})),
            event @ ("item.started" | "item.completed") => {
                let done = event == "item.completed";
                match string(&item["type"]) {
                    "agent_message" if done && item["phase"] == "commentary" => {
                        self.emit("note", json!({"text":item["text"]}))
                    }
                    "agent_message" if done => self.delta(false, &item["text"]),
                    "reasoning" if done => self.delta(true, &item["text"]),
                    "error" if done && !string(&item["message"]).contains("deprecated") => {
                        self.emit("note", json!({"text":item["message"]}))
                    }
                    name @ ("command_execution" | "file_change" | "web_search"
                    | "mcp_tool_call" | "todo_list") => {
                        let (title, input, out) = match name {
                            "command_execution" => (
                                "",
                                json!({"command":item["command"]}),
                                &item["aggregated_output"],
                            ),
                            "web_search" => (
                                string(&item["query"]),
                                item["query"].clone(),
                                &item["results"],
                            ),
                            "mcp_tool_call" => (
                                string(&item["tool"]),
                                item["arguments"].clone(),
                                &item["result"],
                            ),
                            "file_change" => {
                                ("File changes", item["changes"].clone(), &item["status"])
                            }
                            _ => ("Plan", item["items"].clone(), &item["items"]),
                        };
                        self.start(id, name, title, &input);
                        if done {
                            self.finish(
                                id,
                                item["status"] != "failed"
                                    && item["exit_code"].as_i64().unwrap_or(0) == 0,
                                out,
                                None,
                            );
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}
