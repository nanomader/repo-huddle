use crate::*;
use anyhow::{Context, ensure};
use axum::{
    extract::{Path as Param, Query},
    http::header::{CONTENT_SECURITY_POLICY, CONTENT_TYPE},
};
use rusqlite::params;
use serde::Deserialize;
use std::path::Path;
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Command,
};

#[derive(Deserialize)]
pub struct Add {
    name: String,
    path: Option<String>,
    urls: Option<Vec<String>>,
    #[serde(default)]
    request: String,
}
fn publish(app: &App, db: &Connection, id: &str) -> Result<Json<Value>> {
    let w = db::workspace(db, id)?;
    app.send(json!({"type":"workspace","workspace":w}));
    Ok(Json(w))
}
async fn git(app: &App, dir: &Path, args: &[&str], request: &str, label: &str) -> Result<()> {
    use std::process::Stdio;
    let mut cmd = Command::new("git");
    cmd.args(args)
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .process_group(0);
    let mut child = cmd
        .spawn()
        .context("Cannot start Git. Check the server installation.")?;
    let mut group = run::Group::new(&child);
    let mut lines = BufReader::new(child.stderr.take().unwrap()).split(b'\r');
    let mut reason = "Check the URL, network and Git access on this server.";
    let mut shutdown = app.shutdown.subscribe();
    loop {
        let segment = tokio::select! {
            _ = shutdown.wait_for(|done| *done) => anyhow::bail!("Server shutting down."),
            line = lines.next_segment() => line?,
        };
        let Some(bytes) = segment else {
            break;
        };
        let text = String::from_utf8_lossy(&bytes);
        if text.contains("fast-forward") {
            reason = "The branches have diverged. Update the checkout on the server.";
        } else if text.contains("local changes") {
            reason = "Save or revert local changes on the server first.";
        } else if text.contains("Authentication") || text.contains("Permission denied") {
            reason = "Check the Git credentials on this server.";
        } else if text.contains("already exists") {
            reason = "Use repositories with different folder names.";
        }
        // Never forward arbitrary Git output. It may echo a credential.
        if let Some(percent) = text
            .split_once('%')
            .and_then(|(s, _)| s.split_whitespace().last())
            .and_then(|s| s.parse::<u8>().ok())
        {
            app.send(
                json!({"type":"progress","request":request,"text":format!("{label}  {percent}%")}),
            );
        }
    }
    let status = child.wait().await?;
    group.disarm();
    ensure!(status.success(), "{label} failed. {reason}");
    Ok(())
}
pub async fn add(State(app): State<Shared>, Json(input): Json<Add>) -> Api {
    if !app.config.allow_add_workspaces {
        return Err(bad("Only configured workspaces are allowed."));
    }
    let name = input.name.trim();
    security::check_input(name)?;
    if name.is_empty() || name.len() > 160 {
        return Err(bad("Enter a short workspace name."));
    }
    let id = db::id(&app.db())?;
    let (path, source) = if let Some(p) = input.path {
        (repos::root(&p)?, "local")
    } else {
        let urls = input.urls.unwrap_or_default();
        if urls.is_empty() {
            return Err(bad("Enter at least one Git URL."));
        }
        let mut remotes = vec![];
        for url in &urls {
            let r = repos::remote(url).ok_or_else(|| bad("Use an HTTPS or SSH Git URL."))?;
            if r.clone_url != *url || url.starts_with("http://") {
                return Err(bad(
                    "Use HTTPS without credentials, or SSH with the git user. Remove query parameters.",
                ));
            }
            remotes.push(r);
        }
        let dir = Path::new(&app.config.data_dir).join("workspaces").join(&id);
        tokio::fs::create_dir_all(dir.parent().unwrap()).await?;
        tokio::fs::create_dir(&dir).await?;
        for (i, r) in remotes.iter().enumerate() {
            let repo = r.project.rsplit('/').next().unwrap();
            let label = format!("Cloning {} of {}. {repo}", i + 1, remotes.len());
            app.send(json!({"type":"progress","request":input.request,"text":label}));
            if let Err(e) = git(
                &app,
                &dir,
                &["clone", "--progress", "--", &r.clone_url, repo],
                &input.request,
                &label,
            )
            .await
            {
                // This new folder has never been published as a workspace.
                let _ = tokio::fs::remove_dir_all(&dir).await;
                return Err(e.into());
            }
        }
        (
            repos::root(dir.to_str().context("Use a UTF8 data folder.")?)?,
            "cloned",
        )
    };
    let list = scan(app.clone(), path.clone()).await?;
    let db = app.db();
    if db
        .execute(
            "INSERT INTO workspaces VALUES(?,?,?,?,?,?)",
            params![id, name, path, source, db::now(), json!(list)],
        )
        .is_err()
    {
        return Err(bad(
            "Cannot save this workspace. Check if the folder is already listed.",
        ));
    }
    Ok(publish(&app, &db, &id)?)
}
pub async fn scan(app: Shared, path: String) -> Result<Vec<repos::Repo>> {
    tokio::task::spawn_blocking(move || repos::scan(Path::new(&path), &app.config.forge)).await?
}
pub async fn rescan(app: &Shared, id: &str) -> Api {
    let (path, _) = db::repos(&app.db(), id, None)?;
    let list = scan(app.clone(), path).await?;
    let db = app.db();
    Ok(record(app, &db, id, &list)?)
}
pub fn record(app: &App, db: &Connection, id: &str, list: &[repos::Repo]) -> Result<Json<Value>> {
    if db.execute(
        "UPDATE workspaces SET repos=?1 WHERE id=?2 AND repos<>?1",
        params![json!(list), id],
    )? > 0
    {
        return publish(app, db, id);
    }
    Ok(Json(db::workspace(db, id)?))
}
pub async fn refresh(State(app): State<Shared>, Param(id): Param<String>) -> Api {
    rescan(&app, &id).await
}
pub async fn pull(State(app): State<Shared>, Param(id): Param<String>) -> Api {
    let w = db::workspace(&app.db(), &id)?;
    if w["source"] != "cloned" {
        return Err(bad("Only cloned workspaces can pull updates."));
    }
    let root = Path::new(agents::string(&w["path"]));
    let list = scan(app.clone(), root.to_string_lossy().into()).await?;
    for r in list {
        let path = root.join(&r.path);
        if let Err(e) = git(
            &app,
            &path,
            &["pull", "--ff-only"],
            &id,
            &format!("Pulling {}", r.path),
        )
        .await
        {
            let _ = rescan(&app, &id).await;
            return Err(e.into());
        }
    }
    rescan(&app, &id).await
}
pub async fn remove(State(app): State<Shared>, Param(id): Param<String>) -> Api {
    let db = app.db();
    if db::workspace(&db, &id)?["source"] == "config" {
        return Err(bad("Remove this workspace in the server configuration."));
    }
    if db::chats(&db, None)?
        .iter()
        .any(|c| c["workspace_id"] == id && db::active(c))
    {
        return Err(bad("Stop active turns first."));
    }
    db.execute("DELETE FROM workspaces WHERE id=?", [&id])?;
    app.send(json!({"type":"workspace_deleted","id":id}));
    Ok(Json(json!({})))
}
#[derive(Deserialize)]
pub struct Resolve {
    candidates: Vec<String>,
    turn_id: Option<i64>,
}
pub async fn resolve(
    State(app): State<Shared>,
    Param(id): Param<String>,
    Json(r): Json<Resolve>,
) -> Api {
    let (path, repos) = db::repos(&app.db(), &id, r.turn_id)?;
    let results = tokio::task::spawn_blocking(move || {
        r.candidates
            .iter()
            .map(|s| app.index.resolve(Path::new(&path), &repos, s))
            .collect::<Vec<_>>()
    })
    .await?;
    Ok(Json(json!(results)))
}
#[derive(Deserialize)]
pub struct File {
    path: String,
}
async fn content(app: Shared, id: String, f: File, image: bool) -> Result<Response, Error> {
    let (path, _) = db::repos(&app.db(), &id, None)?;
    let (_, mime, bytes) =
        tokio::task::spawn_blocking(move || files::read(Path::new(&path), &f.path, image))
            .await??;
    Ok((
        [
            (CONTENT_TYPE, mime),
            (CONTENT_SECURITY_POLICY, "sandbox; default-src 'none'"),
        ],
        bytes,
    )
        .into_response())
}
pub async fn file(
    State(app): State<Shared>,
    Param(id): Param<String>,
    Query(f): Query<File>,
) -> Result<Response, Error> {
    content(app, id, f, false).await
}
pub async fn raw(
    State(app): State<Shared>,
    Param(id): Param<String>,
    Query(f): Query<File>,
) -> Result<Response, Error> {
    content(app, id, f, true).await
}
