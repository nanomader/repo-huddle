# Ask AI agents about your code, together.

![A cheerful retro computer points to a code diagram. Ribbons connect the diagram to three smiling speech bubbles.](assets/banner.jpg)

repo-huddle is a web page for your team. One person asks an AI coding agent a question about your repositories. Everyone with the link sees the answer while it is written, with links to the exact files and lines. There is no login. You run it on your own server.

![A chat in repo-huddle: an answer with an ASCII diagram on the left, and the cited file with highlighted lines on the right.](assets/screenshot.png)

## What it is for

Use it in a meeting when the team wants to understand the code instead of guessing:

- "Where is the workflow for refunds? Draw it."
- "Is this architecture right for 5 times today's workload?"
- "Which decisions shape this service, and where does the code break them?"

Nobody has to search in their own editor. The team writes one prompt and reads one answer.

## What you get

- **One shared page.** Everyone sees every chat. Output appears live in every open tab. Many chats can run at the same time.
- **Four agents.** Codex CLI, Claude Code, Grok Build, and OpenCode. You pick the agent, the model, and the reasoning effort for each chat. The default is Codex with `gpt-6.3-astra` and `xhigh` effort.
- **Links to the code.** A reference like `src/orders.rs:120` opens the file inside the page, with the lines highlighted. For GitHub and GitLab repositories it is also a link to that file at the exact commit.
- **Starter questions.** Nine questions that fit any repository: map the architecture, trace one workflow, check 5x load, find the key decisions, and more. One click fills the text box.
- **Answers made for understanding.** Each chat tells the agent to explain bottom-up, in simple English, with real file names and line numbers, and to draw the main point as an ASCII diagram. You can read and change this text in [prompts/answer-style.md](prompts/answer-style.md).
- **Your decision about changes.** Each chat has an "Allow changes" switch. On: the agent may change files and run any command in the workspace. Off: the agent may only read.
- **Meeting notes.** Export a chat as one Markdown file.
- **Fast.** One Rust binary with the page inside. The page loads nothing from other hosts.

## Install

Install Git and sign in to at least one agent CLI on the server (`codex`, `claude`, `grok` or `opencode`).

### Homebrew

```sh
brew install nanomader/tap/repo-huddle
repo-huddle
```

Open <http://127.0.0.1:7878>. To try the page without an agent account, start `repo-huddle --mock-agent` and select Mock.

### Build from source

Install [rustup](https://rustup.rs). It installs the Rust version pinned by this repository (1.94.0).

```sh
git clone https://github.com/nanomader/repo-huddle.git
cd repo-huddle
cargo build --release --locked
./target/release/repo-huddle
```

The binary includes the page and prompts, so you can copy `target/release/repo-huddle` to any folder.

## Use it

1. **Add a workspace.** A workspace is a folder on the server with one or more Git repositories. Give the path of a folder, or paste Git URLs and the server clones them.
2. **Ask.** Type a question, or click a starter question. Pick the agent, the model, and the effort. Press Enter.
3. **Read together.** Send the link of the chat to your team. Everyone sees the steps of the agent and the answer as they arrive. Click a file reference to open the file next to the answer.
4. **Continue.** Ask a follow-up question in the same chat. The agent keeps its context.

Type your name in the top bar if you want it shown next to your prompts.

## Share it with your team

By default the server listens only on your own machine. To let others open it:

```sh
repo-huddle --bind 0.0.0.0:7878
```

Your team then opens `http://<server address>:7878`. If they use a DNS name, add it to `allowed_hosts` in the config file.

> [!WARNING]
> There is no login. Everyone who can reach the port can run agents as the server's user. Run repo-huddle only on a network you trust. Read [Safety](#safety) first.

## Agents

| Agent | Command | Models | How text arrives | "Allow changes" off |
| --- | --- | --- | --- | --- |
| Codex CLI | `codex` | from `codex debug models` | each message when it is complete | read-only sandbox |
| Claude Code | `claude` | `fable`, `opus`, `sonnet`, `haiku` | word by word | only the read and search tools |
| Grok Build | `grok` | from `grok models` | word by word | only the read and search tools |
| OpenCode | `opencode` | from `opencode models` | each message when it is complete | only the read and search tools |

You can also type any model id that the agent accepts. An agent that is not installed is shown as disabled.

The steps of the agent (commands, files read) appear as they happen for all four agents.

## Configuration

repo-huddle reads `repo-huddle.toml` from the current folder when it exists. Start from [repo-huddle.example.toml](repo-huddle.example.toml). Flags win over the file.

Run one server per data folder. On startup the server marks unfinished turns as interrupted. A second server must use a separate `--data-dir`.

```
repo-huddle [--bind 127.0.0.1:7878] [--data-dir ~/.repo-huddle] [--config repo-huddle.toml]
```

| Key | Default | Meaning |
| --- | --- | --- |
| `bind` | `127.0.0.1:7878` | Address and port |
| `data_dir` | `~/.repo-huddle` | Database and cloned repositories |
| `allowed_hosts` | `[]` | Extra host names that may be used to open the page |
| `allow_add_workspaces` | `true` | `false`: only workspaces from the config file exist |
| `max_concurrent_runs` | `4` | More runs wait in a queue |
| `default_agent`, `default_model`, `default_effort` | `codex`, `gpt-6.3-astra`, `xhigh` | Values for a new chat |
| `default_allow_changes` | `true` | The "Allow changes" switch for a new chat |
| `agent_memory` | `false` | `true`: agents may use their own memory across sessions |
| `answer_style_file`, `starters_file` | built in | Your own answer rules and starter questions |
| `[agents.NAME]` | | `path`, `enabled`, `models`, `extra_args` for `codex`, `claude`, `grok`, `opencode` |
| `[[workspace]]` | | `name`, `path`: workspaces that always exist |
| `[[forge]]` | | `host`, `kind` (`github` or `gitlab`) for a self-hosted Git site |

## Safety

- **No login.** Everyone who can open the page can start agents, stop them, and delete chats.
- **Agents act as the server's user.** They use that user's files, Git credentials, and agent sign-ins. Use a separate user account for the server.
- **"Allow changes" is on by default.** With it on, the agent runs without permission prompts and can change files and run any command. With it off, the agent gets a read-only setup. That setup was tested with each agent, but it is not a full sandbox.
- **Agent memory is off by default.** Agents do not read or write the memory that the server's user has from other sessions. Set `agent_memory = true` to allow it.
- **Your code leaves the server.** A hosted agent sends the code it reads to its provider.
- **Protection against hostile web pages.** The server accepts a request only when its `Host` is `localhost`, an IP address, the machine's host name, or a name from `allowed_hosts`, and when its `Origin` matches. Agent output is sanitized before it is shown.
- **Keep secrets out of shared chats.** The server rejects common credentials in questions and titles. It filters URL credentials, some token parameters and authorization headers in agent output. Other secrets can still appear in answers, logs and exports.

## How it works

```
 Browser tabs (your team)
      |                ^
      | HTTP           | one WebSocket per tab:
      | (ask, stop)    | every stored event, live
      v                |
+--------------------------------------------+
| repo-huddle (one Rust binary)              |
|                                            |
|  1. builds the prompt:                     |
|     answer style + workspace + question    |
|  2. starts the agent CLI in the workspace  |
|  3. reads its JSON output line by line     |
|  4. stores each event, then sends it       |
+--------------------------------------------+
      |                |                |
      v                v                v
+-----------+   +-------------+   +--------------------+
| SQLite    |   | Agent CLI   |   | Workspace folder   |
| chats,    |   | codex,      |   | Git checkouts:     |
| turns,    |   | claude,     |   | branch, commit,    |
| events    |   | grok,       |   | origin URL for     |
|           |   | opencode    |   | GitHub/GitLab links|
+-----------+   +-------------+   +--------------------+
```

The server stores an event before it sends it. A tab that connects late, or reconnects, asks for the events after the last one it has. So every tab shows the same thing.

## Limits

- Tested on macOS (Apple Silicon) with Chrome. Linux is expected to work but is not tested. Windows is not supported.
- Codex CLI and OpenCode print each message when it is complete, not word by word.
- GitLab links are covered by tests. They were not tried against a real GitLab server.
- The server records each repository's commit just before the agent starts, including when a question waits in the queue. GitHub and GitLab links use that commit. They omit local edits and may fail if nobody has pushed the commit. The file panel shows the current file on the server.
- Two chats that change files in the same workspace at the same time can conflict.

## Development

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo run -- --mock-agent --web-dir ./web --data-dir ./data
```

`--mock-agent` adds an agent that needs no CLI and no network. `--web-dir` serves the page from disk, so a change in `web/` needs only a reload. Rules for contributors and for AI agents are in [AGENTS.md](AGENTS.md).

### Optional check for Stop requests

The browser sends the turn ID it displayed when someone clicked Stop. With Lean 4.28.0 on your path, run `cargo test --test server stop_model -- --ignored`. This checks [the model](verification/Stops.lean) and compares six decisions with the Rust server over HTTP.

The model proves that an ID retired from a chat stays retired and that an accepted cancellation holds until the turn ends. It assumes that the server handles requests for a chat in order and SQLite assigns increasing turn IDs. It does not prove that the operating system terminates an agent or that the Rust implementation matches the model for every input.

[License](LICENSE) · [Browser library notices](THIRD_PARTY.md)
