# repo-huddle · Ask AI about your code together

![A cheerful retro computer points to a code diagram. Ribbons connect the diagram to three smiling speech bubbles.](assets/banner.jpg)

Everyone in the shared chat sees the agent’s answer as it arrives. Click a file name to read the code beside the answer.

## Install with Homebrew

You need Git and one coding agent. On the computer that runs repo-huddle, install and sign in to **Codex CLI**, **Claude Code**, **Grok Build** or **OpenCode**.

```sh
brew install nanomader/tap/repo-huddle
repo-huddle
```

Open <http://127.0.0.1:7878>. By default, the page is only available on this computer.

To try a sample chat without an agent account, run `repo-huddle --mock-agent` instead and select **Mock**.

## Ask a question

1. Add a workspace. Enter the full path to a folder on the server or choose **Clone from Git** and paste the repository URLs.
2. Select an agent and a model. Turn off **Allow changes** if you only want an explanation.
3. Ask a question like “What happens when a customer requests a refund?” Press **Enter**.

A link like `src/orders.rs:120` opens line 120 of the current file on the server. GitHub and GitLab links show the commit recorded when the agent started. They exclude local edits and may fail for commits you haven’t pushed.

![A shared chat with the cited lines highlighted next to the answer](assets/screenshot.png)

The agent remembers earlier questions in the same chat. Choose **Export** to save the chat as Markdown.

## Safety

**There is no login.** Anyone who can open the page can read or delete any chat and run agents under the server account.

- **Allow changes** is on by default. Agents can edit files and run commands without asking. Turning it off restricts the agent but does not fully isolate it.
- Use a separate account for the server. Keep secrets out of chats and repositories. Hosted agents send code to their providers, and answers can expose secrets.

## Share it with your team

Only share the server on a trusted network. Restart it with the following command.

```sh
repo-huddle --bind 0.0.0.0:7878
```

Open the chat at the server’s address, for example `http://192.168.1.10:7878`. Choose **Copy link** and send it to your team. If you use a domain name, add it to `allowed_hosts`.

## Configuration

Save [the example configuration](repo-huddle.example.toml) as `repo-huddle.toml` in the folder where you start the server. Command line options override the file.

- Set `default_allow_changes = false` to turn off **Allow changes** by default.
- Set `allow_add_workspaces = false` to show only folders listed under `[[workspace]]`.
- Use `--data-dir` to change where the server stores chats and clones. The default is `~/.repo-huddle`. Each server needs its own folder.

Use `answer_style_file` and `starters_file` to replace the [answer instructions](prompts/answer-style.md) and [starter questions](prompts/starters.md).

## Build from source

Install Git and [rustup](https://rustup.rs).

```sh
git clone https://github.com/nanomader/repo-huddle.git
cd repo-huddle
cargo build --release --locked
./target/release/repo-huddle
```

Used on Apple silicon Macs. The automated tests also pass on Linux. Windows is unsupported.

## Development

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo run -- --mock-agent --web-dir ./web --data-dir ./data
```

With `--web-dir`, reload the page to see changes to `web/`.

The [Lean model](verification/Stops.lean) checks that a late **Stop** request cannot cancel the next question. With Lean 4.28.0 installed, run `cargo test --test server stop_model -- --ignored` to compare the model with the server in six cases.

[Contributor guide](AGENTS.md) · [License](LICENSE) · [Browser libraries](THIRD_PARTY.md)
