use crate::{
    agents::{Settings, string},
    run::Job,
    *,
};
use axum::{
    extract::Path,
    http::header::{CONTENT_DISPOSITION, CONTENT_TYPE},
};
use rusqlite::params;
use serde::Deserialize;

#[derive(Deserialize)]
pub struct Create {
    workspace_id: String,
    title: String,
    #[serde(flatten)]
    settings: Settings,
}
pub async fn create(State(app): State<Shared>, Json(c): Json<Create>) -> Api {
    c.settings.validate(&app.config)?;
    let db = app.db();
    let id = db::create(&db, &c.workspace_id, &c.title, &c.settings)?;
    Ok(Json(app.chat(&db, &id)?))
}
#[derive(Deserialize)]
pub struct Rename {
    title: String,
}
pub async fn rename(
    State(app): State<Shared>,
    Path(id): Path<String>,
    Json(r): Json<Rename>,
) -> Api {
    let db = app.db();
    db::chat(&db, &id)?;
    if r.title.trim().is_empty() {
        return Err(bad("Enter a title."));
    }
    db.execute(
        "UPDATE chats SET title=? WHERE id=?",
        params![r.title.trim().chars().take(120).collect::<String>(), id],
    )?;
    Ok(Json(app.chat(&db, &id)?))
}
pub async fn remove(State(app): State<Shared>, Path(id): Path<String>) -> Api {
    let db = app.db();
    if db::active(&db::chat(&db, &id)?) {
        return Err(bad("Stop this turn first."));
    }
    db.execute("DELETE FROM chats WHERE id=?", [&id])?;
    app.send(json!({"type":"chat_deleted","id":id}));
    Ok(Json(json!({})))
}
pub async fn prompt(State(app): State<Shared>, Path((id, turn)): Path<(String, i64)>) -> Api {
    let db = app.db();
    db::chat(&db, &id)?;
    let prompt: String = db.query_row(
        "SELECT full_prompt FROM turns WHERE chat_id=? AND id=?",
        params![id, turn],
        |r| r.get(0),
    )?;
    Ok(Json(json!({"prompt":prompt})))
}
pub async fn export(State(app): State<Shared>, Path(id): Path<String>) -> Result<Response, Error> {
    let md = db::export(&app.db(), &id)?;
    Ok((
        [
            (CONTENT_TYPE, "text/markdown; charset=utf-8"),
            (CONTENT_DISPOSITION, "attachment; filename=repo-huddle.md"),
        ],
        md,
    )
        .into_response())
}
#[derive(Deserialize)]
pub struct Stop {
    turn_id: i64,
}
pub async fn stop(
    State(app): State<Shared>,
    Path(id): Path<String>,
    Json(input): Json<Stop>,
) -> Api {
    // Admission and completion take the same lock. A delayed request must
    // never stop the next question in this chat.
    let db = app.db();
    let chat = db::chat(&db, &id)?;
    if !db::active(&chat) || chat["turn_id"] != input.turn_id {
        return Err(bad("That turn has already ended or is no longer current."));
    }
    let stops = app.stops.lock().unwrap();
    let stop = stops
        .get(&id)
        .ok_or_else(|| bad("This chat has no active turn."))?;
    stop.send_replace(true);
    Ok(Json(json!({})))
}

#[derive(Deserialize)]
pub struct Ask {
    prompt: String,
    #[serde(default)]
    author: String,
    model: Option<String>,
    effort: Option<String>,
    allow_changes: Option<bool>,
}
pub async fn ask(State(app): State<Shared>, Path(id): Path<String>, Json(input): Json<Ask>) -> Api {
    if input.prompt.trim().is_empty() || input.prompt.len() > 102400 || input.prompt.contains('\0')
    {
        return Err(bad("Enter a question of up to 100 KB."));
    }
    let author = input.author.trim();
    let author = if author.is_empty() { "Someone" } else { author };
    if author.len() > 200 {
        return Err(bad("Use a shorter display name."));
    }
    let mut db = app.db();
    let tx = db.transaction()?;
    let c = db::chat(&tx, &id)?;
    if db::active(&c) {
        return Err(bad("Wait for the current turn to finish."));
    }
    let mut s: Settings = serde_json::from_value(c.clone())?;
    let old = s.allow_changes;
    if let Some(v) = input.model {
        s.model = v;
    }
    if let Some(v) = input.effort {
        s.effort = v;
    }
    if let Some(v) = input.allow_changes {
        s.allow_changes = v;
    }
    s.validate(&app.config)?;
    let workspace = string(&c["workspace_id"]).to_string();
    let (root, repos) = db::repos(&tx, &workspace, None)?;
    let session: Option<String> = tx.query_row(
        "SELECT agent_session_id FROM chats WHERE id=?",
        [&id],
        |r| r.get(0),
    )?;
    let permission = if s.allow_changes {
        "Changes: this chat allows changes when the team asks for them."
    } else {
        "Changes: this chat allows reading only. Do not change files."
    };
    let mut full = String::new();
    if session.is_none() {
        full = format!(
            "{}\n\n## Workspace\n\nRoot: {root}\nRepositories (path from the root | site | branch | commit):\n",
            app.config.style.trim_end()
        );
        for r in &repos {
            full.push_str(&format!(
                "- {} | {} | {} | {}\n",
                r.path,
                r.site.as_deref().unwrap_or("local"),
                r.branch,
                r.short
            ));
        }
        if repos.is_empty() {
            full.push_str("- No Git repositories found.\n");
        }
        full.push_str(permission);
        full.push_str("\n\n## Question from the team\n\n");
    } else if old != s.allow_changes {
        full.push_str(permission);
        full.push('\n');
    }
    full.push_str(&input.prompt);
    tx.execute(
        "UPDATE chats SET model=?,effort=?,allow_changes=?,updated_at=? WHERE id=?",
        params![s.model, s.effort, s.allow_changes, db::now(), id],
    )?;
    tx.execute(
        "INSERT INTO turns(chat_id,author,prompt,agent,model,effort,allow_changes,status,full_prompt,repos)
         VALUES(?,?,?,?,?,?,?,'queued',?,?)",
        params![id,author,input.prompt,s.agent,s.model,s.effort,s.allow_changes,full,json!(repos)]
    )?;
    let turn = tx.last_insert_rowid();
    let event = db::event(
        &tx,
        &id,
        turn,
        "turn_started",
        &json!({"turn_id":turn,"prompt":input.prompt,"author":author,"agent":s.agent,"model":s.model,"effort":s.effort,"allow_changes":s.allow_changes}),
    )?;
    let (stop, rx) = watch::channel(false);
    let mut stops = app.stops.lock().unwrap();
    if *app.shutdown.borrow() {
        return Err(bad("Server shutting down."));
    }
    tx.commit()?;
    stops.insert(id.clone(), stop);
    drop(stops);
    app.send(event);
    let chat = app.chat(&db, &id)?;
    let job = Job {
        app: app.clone(),
        chat: id,
        turn,
        workspace,
        root,
        settings: s,
        session,
        full,
    };
    tokio::spawn(job.run(rx));
    Ok(Json(chat))
}
