use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    process::{Child, Command, Stdio},
    time::Duration,
};
use tungstenite::{Message, WebSocket, stream::MaybeTlsStream};

struct Server {
    child: Child,
    addr: String,
    folder: tempfile::TempDir,
}
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
type Socket = WebSocket<MaybeTlsStream<TcpStream>>;
impl Server {
    fn start() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let repo = folder.path().join("repo");
        fs::create_dir(&repo).unwrap();
        let status = Command::new("git")
            .current_dir(&repo)
            .args(["init", "--quiet"])
            .status()
            .unwrap();
        assert!(status.success());
        fs::write(repo.join("hello.rs"), "fn main() {}\n").unwrap();
        fs::write(repo.join("diagram.svg"), "<svg></svg>").unwrap();
        fs::write(
            folder.path().join("repo-huddle.toml"),
            r#"
 max_concurrent_runs=1
 [agents.codex]
 enabled=false
 [agents.grok]
 enabled=false
 [agents.claude]
 enabled=false
 [agents.opencode]
 enabled=false
 "#,
        )
        .unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_repo-huddle"))
            .current_dir(folder.path())
            .args([
                "--bind",
                "127.0.0.1:0",
                "--data-dir",
                "data",
                "--mock-agent",
            ])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let addr = line
            .trim()
            .strip_prefix("Listening on http://")
            .unwrap()
            .to_string();
        Self {
            child,
            addr,
            folder,
        }
    }
    fn request(&self, method: &str, url: &str, headers: &str, body: &str) -> String {
        let mut tcp = TcpStream::connect(&self.addr).unwrap();
        tcp.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
        write!(tcp,"{method} {url} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nContent-Length: {}\r\n{headers}\r\n{body}",self.addr,body.len()).unwrap();
        let mut res = String::new();
        tcp.read_to_string(&mut res).unwrap();
        res
    }
    fn post(&self, url: &str, body: Value) -> Value {
        let res = self.request(
            "POST",
            url,
            "Content-Type: application/json\r\n",
            &body.to_string(),
        );
        assert!(res.starts_with("HTTP/1.1 200"), "{res}");
        serde_json::from_str(res.split_once("\r\n\r\n").unwrap().1).unwrap()
    }
    fn workspace(&self) -> Value {
        self.post(
            "/api/workspaces",
            json!({"name":"Example","path":self.folder.path().join("repo")}),
        )
    }
    fn create(&self, workspace: &Value) -> Value {
        self.post("/api/chats",json!({"workspace_id":workspace["id"],"title":"Test","agent":"mock","model":"mock","allow_changes":false}))
    }
    fn subscribe(&self, id: &Value, seq: i64) -> Socket {
        let (mut ws, _) = tungstenite::connect(format!("ws://{}/ws", self.addr)).unwrap();
        if let MaybeTlsStream::Plain(tcp) = ws.get_mut() {
            tcp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        }
        ws.send(Message::text(json!({"chat_id":id,"seq":seq}).to_string()))
            .unwrap();
        ws
    }
}
fn next(ws: &mut Socket) -> Value {
    loop {
        let msg = ws.read().unwrap();
        let value: Value = serde_json::from_str(msg.to_text().unwrap()).unwrap();
        if value["type"] == "event" {
            return value;
        }
    }
}
#[test]
#[ignore = "requires Lean 4 on PATH"]
fn stop_model() {
    let model = Command::new("lean")
        .args(["-DwarningAsError=true", "--run", "verification/Stops.lean"])
        .output()
        .unwrap();
    assert!(
        model.status.success(),
        "{}",
        String::from_utf8_lossy(&model.stdout)
    );
    let s = Server::start();
    let w = s.workspace();
    let chat = s.create(&w);
    let base = format!("/api/chats/{}", chat["id"].as_str().unwrap());
    let mut ws = s.subscribe(&chat["id"], 0);
    let stop = |id: i64| {
        let response = s.request(
            "POST",
            &format!("{base}/stop"),
            "Content-Type: application/json\r\n",
            &json!({"turn_id":id}).to_string(),
        );
        assert!(
            response.starts_with("HTTP/1.1 200") || response.starts_with("HTTP/1.1 400"),
            "{response}"
        );
        response.starts_with("HTTP/1.1 200")
    };
    let mut stopped = || loop {
        let event = next(&mut ws);
        if event["kind"] == "turn_finished" {
            assert_eq!(event["payload"]["status"], "stopped");
            break;
        }
    };
    let ask = |id: &str| {
        s.post(&format!("{id}/turns"), json!({"prompt":"Test"}))["turn_id"]
            .as_i64()
            .unwrap()
    };
    let first = ask(&base);
    let other = ask(&format!(
        "/api/chats/{}",
        s.create(&w)["id"].as_str().unwrap()
    ));
    let mut actual = vec![stop(other), stop(first)];
    stopped();
    actual.push(stop(first));
    let second = ask(&base);
    assert_eq!([first, other, second], [1, 2, 3]);
    actual.extend([stop(first), stop(other), stop(second)]);
    stopped();
    let expected = String::from_utf8(model.stdout).unwrap();
    assert_eq!(
        actual,
        expected
            .lines()
            .map(|line| line.parse::<bool>().unwrap())
            .collect::<Vec<_>>()
    );
}

#[test]
fn queued_question_uses_the_checkout_at_dispatch() {
    let s = Server::start();
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .current_dir(s.folder.path().join("repo"))
            .args([
                "-c",
                "user.name=Tester",
                "-c",
                "user.email=test@example.org",
                "-c",
                "commit.gpgSign=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    git(&[
        "remote",
        "add",
        "origin",
        "https://github.com/example/demo.git",
    ]);
    git(&["add", "."]);
    git(&["commit", "-m", "First"]);
    let w = s.workspace();
    let busy = s.create(&w);
    let waiting = s.create(&w);
    let first = format!("/api/chats/{}", busy["id"].as_str().unwrap());
    let second = format!("/api/chats/{}", waiting["id"].as_str().unwrap());
    let mut ws = s.subscribe(&busy["id"], 0);
    let turn = s.post(&format!("{first}/turns"), json!({"prompt":"First"}));
    assert_eq!(next(&mut ws)["kind"], "turn_started");
    assert_eq!(next(&mut ws)["kind"], "thinking_delta");
    let mut ws = s.subscribe(&waiting["id"], 0);
    let queued = s.post(&format!("{second}/turns"), json!({"prompt":"Next"}));
    git(&["commit", "--allow-empty", "-m", "During queue"]);
    let head = git(&["rev-parse", "HEAD"]);
    s.post(&format!("{first}/stop"), json!({"turn_id":turn["turn_id"]}));
    assert_eq!(next(&mut ws)["kind"], "turn_started");
    assert_eq!(next(&mut ws)["kind"], "thinking_delta");
    git(&["commit", "--allow-empty", "-m", "After start"]);
    let id = queued["turn_id"].as_i64().unwrap();
    let full = s.request("GET", &format!("{second}/prompt/{id}"), "", "");
    let md = s.request("GET", &format!("{second}/export"), "", "");
    assert!(full.contains(&head) && md.contains(&head));
    let resolved = s.post(
        &format!("/api/workspaces/{}/resolve", w["id"].as_str().unwrap()),
        json!({"turn_id":id,"candidates":["hello.rs:1"]}),
    );
    assert_eq!(
        resolved[0]["url"],
        format!("https://github.com/example/demo/blob/{head}/hello.rs#L1")
    );
}

#[test]
fn shared_stream() {
    let s = Server::start();
    let w = s.workspace();
    assert_eq!(w["repos"][0]["path"], ".");
    let workspace = w["id"].as_str().unwrap();
    let raw = s.request(
        "GET",
        &format!("/api/workspaces/{workspace}/raw?path=diagram.svg"),
        "",
        "",
    );
    assert!(raw.contains("content-security-policy: sandbox") && raw.contains("image/svg+xml"));
    let first = s.create(&w);
    let id = first["id"].as_str().unwrap();
    let mut a = s.subscribe(&first["id"], 0);
    let turns = format!("/api/chats/{id}/turns");
    let t = s.post(&turns, json!({"prompt":"What does this code do?"}));
    assert_eq!(t["status"], "queued");
    let second = s.create(&w);
    let other = format!("/api/chats/{}", second["id"].as_str().unwrap());
    let q = s.post(&format!("{other}/turns"), json!({"prompt":"Second"}));
    assert_eq!(q["status"], "queued");
    s.post(&format!("{other}/stop"), json!({"turn_id":q["turn_id"]}));
    let first_event = next(&mut a);
    assert_eq!(first_event["seq"], 1);
    assert_eq!(first_event["kind"], "turn_started");
    assert_eq!(first_event["payload"]["author"], "Someone");
    let thinking = next(&mut a);
    assert_eq!(thinking["kind"], "thinking_delta");
    // The second connection must replay the thinking event, then see the same live events.
    let mut b = s.subscribe(&first["id"], 1);
    assert_eq!(next(&mut b), thinking);
    let mut seq = 2;
    let mut answer = String::new();
    loop {
        let event = next(&mut a);
        seq += 1;
        assert_eq!(event["chat_id"], id);
        assert_eq!(event["seq"], seq);
        assert_eq!(event, next(&mut b));
        if event["kind"] == "text_delta" {
            answer.push_str(event["payload"]["text"].as_str().unwrap());
        }
        if event["kind"] == "turn_finished" {
            assert_eq!(event["payload"]["status"], "done");
            break;
        }
    }
    assert!(answer.contains("hello.rs:1"));
    let md = s.request("GET", &format!("/api/chats/{id}/export"), "", "");
    assert!(md.contains("What does this code do?") && md.contains(&answer));
    let full = s.request(
        "GET",
        &format!("/api/chats/{id}/prompt/{}", t["turn_id"]),
        "",
        "",
    );
    let body: Value = serde_json::from_str(full.split_once("\r\n\r\n").unwrap().1).unwrap();
    let prompt = body["prompt"].as_str().unwrap();
    assert!(prompt.starts_with(include_str!("../prompts/answer-style.md").trim_end()));
    let repo = &w["repos"][0];
    let expected = format!(
        "## Workspace\n\nRoot: {}\nRepositories (path from the root | site | branch | commit):\n- . | local | {} | {}\nChanges: this chat allows reading only. Do not change files.\n\n## Question from the team\n\nWhat does this code do?",
        w["path"].as_str().unwrap(),
        repo["branch"].as_str().unwrap(),
        "No commit (modified)"
    );
    assert!(prompt.ends_with(&expected));
    let second = s.post(&turns, json!({"prompt":"Next","allow_changes":true}));
    assert_eq!(next(&mut a)["kind"], "turn_started");
    assert_eq!(next(&mut a)["kind"], "thinking_delta");
    let full = s.request(
        "GET",
        &format!("/api/chats/{id}/prompt/{}", second["turn_id"]),
        "",
        "",
    );
    let body: Value = serde_json::from_str(full.split_once("\r\n\r\n").unwrap().1).unwrap();
    let prompt = body["prompt"].as_str().unwrap();
    assert!(prompt.starts_with("## Workspace"));
    assert!(prompt.ends_with("Changes: this chat allows changes when the team asks for them.\n\n## Question from the team\n\nNext"));
    let stop = format!("/api/chats/{id}/stop");
    for stale in [
        json!({}),
        json!({"turn_id":t["turn_id"]}),
        json!({"turn_id":q["turn_id"]}),
    ] {
        assert!(
            s.request(
                "POST",
                &stop,
                "Content-Type: application/json\r\n",
                &stale.to_string()
            )
            .starts_with("HTTP/1.1 4")
        );
    }
    s.post(&stop, json!({"turn_id":second["turn_id"]}));
    loop {
        let e = next(&mut a);
        if e["kind"] == "turn_finished" {
            assert_eq!(e["payload"]["status"], "stopped");
            break;
        }
    }
}
#[test]
fn rejected_credentials_never_reach_chat_history() {
    let s = Server::start();
    let chat = s.create(&s.workspace());
    let path = format!("/api/chats/{}", chat["id"].as_str().unwrap());
    for (method, url, body) in [
        (
            "PATCH",
            path.clone(),
            json!({"title":"https://user:example@example.org/team/repo"}),
        ),
        (
            "POST",
            format!("{path}/turns"),
            json!({"prompt":"Header Authorization: Bearer example"}),
        ),
    ] {
        let response = s.request(
            method,
            &url,
            "Content-Type: application/json\r\n",
            &body.to_string(),
        );
        assert!(response.starts_with("HTTP/1.1 400") && response.contains("Remove credentials"));
        assert!(!response.contains("example"));
    }
    let md = s.request("GET", &format!("{path}/export"), "", "");
    assert!(md.ends_with("# Test\n"));
}

#[test]
fn browser_boundary() {
    let s = Server::start();
    for (method, path) in [
        ("GET", "/ws"),
        ("POST", "/api/chats"),
        ("DELETE", "/api/chats/x"),
    ] {
        let res = s.request(method, path, "Origin: https://elsewhere.invalid\r\n", "");
        assert!(res.starts_with("HTTP/1.1 403"));
    }
    assert!(
        s.request(
            "POST",
            "/api/agents/refresh",
            "Content-Type: text/plain\r\n",
            "{}"
        )
        .starts_with("HTTP/1.1 415")
    );
    let page = s.request("GET", "/c/example", "", "");
    for header in [
        "x-content-type-options: nosniff",
        "referrer-policy: no-referrer",
        "script-src 'self'",
        "cache-control: no-cache",
        "<title>repo-huddle</title>",
    ] {
        assert!(page.contains(header), "{header}");
    }
    assert!(page.contains("href=\"/favicon.svg\""));
    let icon = s.request("GET", "/favicon.svg", "", "");
    assert!(icon.contains("image/svg+xml") && icon.contains("<svg"));
    let tag = page.lines().find_map(|s| s.strip_prefix("etag: ")).unwrap();
    assert!(
        s.request("GET", "/", &format!("If-None-Match: {tag}\r\n"), "")
            .starts_with("HTTP/1.1 304")
    );
}
