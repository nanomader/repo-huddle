use super::*;
pub(super) fn command(cmd: &mut Command, s: &Settings, session: Option<&str>) {
    cmd.args([
        "-p",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        "--model",
        &s.model,
    ]);
    if !s.effort.is_empty() {
        cmd.args(["--effort", &s.effort]);
    }
    if s.allow_changes {
        cmd.arg("--dangerously-skip-permissions");
    } else {
        cmd.args([
            "--restricted",
            "--strict-mcp-config",
            "--permission-prompts",
            "none",
            "--disallowedTools",
            "Edit,Write,NotebookEdit,Bash",
            "--tools",
            "Read,Glob,Grep",
        ]);
    }
    if let Some(id) = session {
        cmd.args(["--resume", id]);
    }
}
impl Parser {
    pub(super) fn claude(&mut self, v: &Value) {
        if !v["parent_tool_use_id"].is_null() {
            return;
        }
        match string(&v["type"]) {
            "system" if v["subtype"] == "init" => self.session(&v["session_id"]),
            "stream_event" => {
                let e = &v["event"];
                let i = e["index"].as_u64().unwrap_or_default();
                let b = &e["content_block"];
                let d = &e["delta"];
                match string(&e["type"]) {
                    "message_start" => self.streamed.clear(),
                    "content_block_start" if b["type"] == "tool_use" => {
                        self.inputs.insert(
                            i,
                            (
                                string(&b["id"]).into(),
                                string(&b["name"]).into(),
                                String::new(),
                            ),
                        );
                    }
                    "content_block_delta" => match string(&d["type"]) {
                        "text_delta" | "thinking_delta" => {
                            let thinking = d["type"] == "thinking_delta";
                            let field = if thinking { "thinking" } else { "text" };
                            self.streamed.insert(field.into());
                            self.delta(thinking, &d[field]);
                        }
                        "input_json_delta" => {
                            if let Some((_, _, s)) = self.inputs.get_mut(&i) {
                                s.push_str(string(&d["partial_json"]));
                            }
                        }
                        _ => {}
                    },
                    "content_block_stop" => {
                        if let Some((id, name, s)) = self.inputs.remove(&i) {
                            self.start(
                                &json!(id),
                                &name,
                                "",
                                &serde_json::from_str(&s).unwrap_or_default(),
                            );
                        }
                    }
                    _ => {}
                }
            }
            "assistant" | "user" => {
                for b in v["message"]["content"].as_array().into_iter().flatten() {
                    match string(&b["type"]) {
                        "tool_use" => self.start(&b["id"], string(&b["name"]), "", &b["input"]),
                        "tool_result" => self.finish(
                            &b["tool_use_id"],
                            b["is_error"] != true,
                            &b["content"],
                            None,
                        ),
                        field @ ("text" | "thinking") if !self.streamed.contains(field) => {
                            self.delta(field == "thinking", &b[field])
                        }
                        _ => {}
                    }
                }
            }
            "result" => {
                self.complete = true;
                let usage = with_cache(&v["usage"]);
                self.usage = json!({
                    "input_tokens":usage["input_tokens"], "output_tokens":usage["output_tokens"],
                    "cost_usd":v["total_cost_usd"], "duration_ms":v["duration_ms"]
                });
                if v["is_error"] == true {
                    self.error = Some(output(if v["result"].is_null() {
                        &v["errors"]
                    } else {
                        &v["result"]
                    }));
                }
            }
            _ => {}
        }
    }
}
