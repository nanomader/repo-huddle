use super::*;
pub(super) fn command(cmd: &mut Command, s: &Settings, session: Option<&str>) {
    cmd.args(["--output-format", "streaming-json", "-m", &s.model]);
    if !s.effort.is_empty() {
        cmd.args(["--reasoning-effort", &s.effort]);
    }
    if s.allow_changes {
        cmd.arg("--always-approve");
    } else {
        cmd.args([
            "--permission-mode",
            "dontAsk",
            "--tools",
            "read_file,grep,list_dir,glob",
            "--no-subagents",
            "--disable-web-search",
        ]);
    }
    if let Some(id) = session {
        cmd.args(["-r", id]);
    }
}
impl Parser {
    pub(super) fn grok(&mut self, v: &Value) {
        let id = &v["toolCallId"];
        match string(&v["type"]) {
            "text" | "thought" => self.delta(v["type"] == "thought", &v["data"]),
            "tool_call" => self.start(
                id,
                string(&v["toolName"]),
                string(&v["title"]),
                &v["rawInput"],
            ),
            "tool_call_update"
                if matches!(
                    string(&v["status"]),
                    "completed" | "failed" | "cancelled" | "error"
                ) =>
            {
                let raw = &v["rawOutput"];
                let out = raw
                    .get("output_for_prompt")
                    .or_else(|| v["content"][0]["content"].get("text"))
                    .unwrap_or(raw);
                self.finish(
                    id,
                    v["status"] == "completed" && raw["exit_code"].as_i64().unwrap_or(0) == 0,
                    out,
                    None,
                );
            }
            "usage" => self.usage = with_cache(&v["usage"]),
            "end" => {
                self.complete = true;
                self.session(&v["sessionId"]);
                if !v["usage"].is_null() {
                    self.usage = with_cache(&v["usage"]);
                }
                if v["stopReason"] != "end_turn" {
                    self.error = Some(format!("Grok stopped. {}", string(&v["stopReason"])));
                }
            }
            "error" => self.error = Some(output(v.get("message").unwrap_or(&v["data"]))),
            _ => {}
        }
    }
}
