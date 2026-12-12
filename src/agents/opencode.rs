use super::*;
pub(super) fn command(cmd: &mut Command, s: &Settings, session: Option<&str>, agent_memory: bool) {
    let model = if s.effort.is_empty() {
        s.model.clone()
    } else {
        format!("{}#{}", s.model, s.effort)
    };
    cmd.args(["run", "--standalone", "--format", "json", "-m", &model]);
    let mut config = json!({});
    if !agent_memory {
        config["experimental"] = json!({"home_memory":false});
    }
    if s.allow_changes {
        cmd.arg("--auto");
    } else {
        // The built in plan agent allows shell commands and writes to its plan folder.
        let rules = ["*", "read", "glob", "grep"].map(|action| {
            let effect = if action == "*" { "deny" } else { "allow" };
            json!({"action":action,"resource":"*","effect":effect})
        });
        config["agents"] = json!({"huddle":{
            "description":"Read the workspace and answer questions.",
            "mode":"primary",
            "permissions":rules,
        }});
        cmd.args(["--agent", "huddle"]);
    }
    if !agent_memory || !s.allow_changes {
        cmd.env("OPENCODE_CONFIG_CONTENT", config.to_string());
    }
    if let Some(id) = session {
        cmd.args(["--session", id]);
    }
}
impl Parser {
    pub(super) fn opencode(&mut self, v: &Value) {
        self.session(&v["sessionID"]);
        let p = &v["part"];
        let state = &p["state"];
        match string(&v["type"]) {
            "text" | "reasoning" => self.delta(v["type"] == "reasoning", &p["text"]),
            "tool_use" => {
                self.start(
                    &p["id"],
                    string(&p["tool"]),
                    string(&state["title"]),
                    &state["input"],
                );
                let time = &state["time"];
                let duration = time["end"]
                    .as_u64()
                    .zip(time["start"].as_u64())
                    .map(|(e, s)| e.saturating_sub(s));
                self.finish(
                    &p["id"],
                    state["status"] == "completed",
                    state.get("output").unwrap_or(&state["error"]),
                    duration,
                );
            }
            "step_finish" => {
                self.complete = p["reason"] != "tool-calls";
                let tokens = &p["tokens"];
                for field in ["input", "output", "reasoning"] {
                    if let Some(mut count) = tokens[field].as_u64() {
                        if field == "input" {
                            count += tokens["cache"]["read"].as_u64().unwrap_or_default()
                                + tokens["cache"]["write"].as_u64().unwrap_or_default();
                        }
                        let key = format!("{field}_tokens");
                        let previous = self.usage[&key].as_u64().unwrap_or_default();
                        self.usage[key] = json!(previous + count);
                    }
                }
            }
            "error" => {
                self.error = Some(output(
                    v["error"]["data"].get("message").unwrap_or(&v["error"]),
                ))
            }
            _ => {}
        }
    }
}
