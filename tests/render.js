// Serve the repository root over local HTTP and open tests/render.html.
import { append, reset } from "../web/render.js"

const result = document.querySelector("output")
function check(ok, label) {
  if (!ok) {
    result.textContent = "Failed " + label
    throw Error(label)
  }
}
function emit(kind, payload) {
  append({ kind, payload, turn_id: 1, created_at: 1 }, { codex: "Codex" })
}
reset({ workspace_id: "example" })
window.fetch = async (_, options) => {
  const { candidates } = JSON.parse(options.body)
  return Response.json(candidates.map((path) => ({ found: path === "docs/file.md", path })))
}
emit("turn_started", { agent: "codex", author: "Someone", prompt: "Test", allow_changes: false })
check(document.querySelector(".response").textContent.includes("Read only"), "recorded permission")
const cases = [
  ["command", { command: '/bin/zsh -lc "cd repo && ls"' }, "cd repo && ls", '$ /bin/zsh -lc "cd repo && ls"'],
  ["command", { command: 'bash -lc \'rg "two words"\'' }, 'rg "two words"', '$ bash -lc \'rg "two words"\''],
  ["command", { command: "sh -c 'pwd'" }, "pwd", "$ sh -c 'pwd'"],
  ["command", { command: "git status" }, "git status", "$ git status"],
  ["read", { file_path: "file.rs" }, "Read file.rs", "file.rs"],
  ["search", { pattern: "find", path: "src" }, "Search find in src", "find in src"],
  ["edit", [{ path: "src/a" }, { path: "src/b" }], "Edit src/a, src/b", "src/a, src/b"],
]
for (const [kind, input, title, first] of cases) {
  emit("tool_started", { kind, input, title: kind, tool_id: title })
  check(document.querySelector(".latest").textContent === title, title)
  emit("tool_finished", { tool_id: title, status: "ok", output: "result" })
  const step = document.querySelector(".step:last-child")
  check(step.querySelector(".command").textContent === title, title)
  check(step.querySelector("pre").textContent === first + "\n\nresult", first)
}
emit("note", { text: "**Reading** `src` [docs](https://example.org) <script>unsafe()</script>" })
check(document.querySelector(".note strong")?.textContent === "Reading", "bold note")
check(document.querySelector(".note code")?.textContent === "src", "inline code")
check(document.querySelector(".note a")?.rel === "noopener noreferrer", "safe link")
check(!document.querySelector(".note script"), "sanitized note")
const languages = ["", "text", "txt", "plain", "plaintext", "ascii", "diagram", "unknown-language"]
const fences = languages.map((lang) => "```" + lang + "\n+---+\n```").join("\n\n")
const table = "| File |\n| --- |\n| `docs/file.md` |"
emit("text_delta", { block: 1, text: fences + "\n\n```rust\nfn main() {}\n```\n\n" + table })
emit("turn_finished", { status: "done", duration_ms: 20, usage: { input_tokens: 156000, output_tokens: 3700 } })
check(document.querySelector("footer").textContent.includes("156k in, 3.7k out"), "short counts")
const deadline = performance.now() + 2000
while (!document.querySelector(".reference") && performance.now() < deadline) {
  await new Promise(requestAnimationFrame)
}
const ref = document.querySelector(".table-scroll table .reference")
check(ref && getComputedStyle(ref).whiteSpace === "nowrap", "file reference in a scrolling table")
check(document.querySelectorAll("pre.diagram").length === languages.length, "diagram aliases")
check(document.querySelector("pre:not(.diagram) .hljs-keyword"), "syntax highlighting")
result.textContent = "Passed"
