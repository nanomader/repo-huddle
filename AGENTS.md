# AGENTS.md

Rules for AI agents (and people) who work on this repository.

## What this project is

repo-huddle is a web page where a team asks AI coding agents about their code, together.
One person types a prompt. Everyone with the link sees the answer while it is written.
There is no login. A team runs it on an internal server.

The goal is **understanding**. People use it in meetings to find out how their code really
works: where a workflow lives, why a decision was made, what breaks when the load grows.
It is not a typical "do this task for me" agent. A team may let the agent change files,
because that is their choice, but the product is built for finding out and explaining.

## What we care about

These rules apply in two places: to the answers that agents give inside the product
(the server sends `prompts/answer-style.md` with every chat), and to you, when you explain
your own work on this repository.

1. **Details.** Name the real file, function, line, command, and commit. The product must
   keep details visible too: exact paths, the exact commit an answer is about, the exact
   commands an agent ran. Never hide or round off a detail to make something look simpler.
2. **Bottom-up explanations.** Start from concrete things the reader can open. Build the big
   picture from them, step by step.
3. **ASCII diagrams for the crux.** When there is a flow or a structure, draw its most
   important part in plain ASCII inside a code block.
4. **Simple English.** The readers are engineers, and many are not native speakers. Short
   sentences, common words, no idioms, no filler, no marketing words. This applies to answers,
   UI text, error messages, documentation, and commit messages.
5. **Facts, not guesses.** Say what you checked and what you assume. The UI must never show
   something the server did not record.
6. **Speed.** The page must open fast, and answers must appear as they are written. Do not add
   a dependency, a build step, or a network request that slows this down.

## How the code is organized

- `src/` is the Rust server: HTTP and WebSocket API, storage, and one adapter per agent CLI.
- `web/` is the page. Plain HTML, CSS, and ES modules. There is no JavaScript build step.
  Libraries live in `web/vendor/` and are listed in `THIRD_PARTY.md`.
- `prompts/` holds the text the product sends to agents (`answer-style.md`) and the starter
  questions (`starters.md`). They are product copy. Change them with care.
- `tests/` holds integration tests (`server.rs`), small, cleaned samples of agent CLI output
  (`fixtures/`), and rendering tests for the page (`render.html`: serve the repository root
  over local HTTP and open it in a browser).

## README

Start `README.md` with one `#` heading that combines `repo-huddle` and a short description
of what it does. Put `assets/banner.jpg` directly below the heading, then explain how to
use the project. When shortening the text, keep the banner, screenshots and other visuals
unless the user asks to remove them.

## Rules for changes

- Run `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, and `cargo test` before you
  say a change is done. Say which of them you ran.
- Make the smallest change that solves the task. No speculative features.
- The page makes no request to any other host. Do not add fonts, scripts, or images from a CDN.
- Agent output and repository content are untrusted. Never weaken HTML sanitizing, the file
  path checks, or the Host and Origin checks.
- Never print or store credentials. Remove user names, tokens, and local paths from test
  samples.
- An agent CLI can change its output format. When you touch an adapter, check it against the
  real CLI, and update the sample in `tests/fixtures/`.
- Do not commit or push unless you are asked to. Do not add AI attribution to commits.
