use crate::{
    agents::Settings,
    config::Config,
    repos::{self, Repo},
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, Params, params};
use serde_json::{Value, json};
use std::{
    fmt::Write,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}
pub fn id(db: &Connection) -> Result<String> {
    Ok(db.query_row("SELECT lower(hex(randomblob(8)))", [], |row| row.get(0))?)
}
pub fn init(c: &Config) -> Result<(Connection, std::fs::File)> {
    std::fs::create_dir_all(&c.data_dir)?;
    // Recovery assumes every previous worker has exited. Keep the lock for
    // the lifetime of the server, including graceful shutdown.
    let lock = std::fs::File::options()
        .create(true)
        .append(true)
        .open(Path::new(&c.data_dir).join("repo-huddle.lock"))?;
    lock.try_lock().context(
        "Cannot lock the data folder. Stop the other repo-huddle server or use a different --data-dir.",
    )?;
    let mut db = Connection::open(Path::new(&c.data_dir).join("repo-huddle.db"))?;
    db.execute_batch("PRAGMA journal_mode=WAL;
 PRAGMA foreign_keys=ON;
 PRAGMA synchronous=NORMAL;
 CREATE TABLE IF NOT EXISTS workspaces(
 id TEXT PRIMARY KEY,name TEXT NOT NULL,path TEXT NOT NULL UNIQUE,source TEXT NOT NULL,created_at INTEGER NOT NULL,repos TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS chats(
 id TEXT PRIMARY KEY,workspace_id TEXT NOT NULL REFERENCES workspaces ON DELETE CASCADE,title TEXT NOT NULL,
 agent TEXT NOT NULL, model TEXT NOT NULL, effort TEXT NOT NULL,allow_changes INTEGER NOT NULL,
 agent_session_id TEXT,created_at INTEGER NOT NULL,updated_at INTEGER NOT NULL);
 CREATE TABLE IF NOT EXISTS turns(
 id INTEGER PRIMARY KEY AUTOINCREMENT,chat_id TEXT NOT NULL REFERENCES chats ON DELETE CASCADE,author TEXT NOT NULL,prompt TEXT NOT NULL,
 agent TEXT NOT NULL,model TEXT NOT NULL,effort TEXT NOT NULL,allow_changes INTEGER NOT NULL,status TEXT NOT NULL,
 started_at INTEGER,finished_at INTEGER,usage TEXT,error TEXT,full_prompt TEXT NOT NULL,repos TEXT NOT NULL);
 CREATE INDEX IF NOT EXISTS by_chat ON turns(chat_id,id);
 CREATE UNIQUE INDEX IF NOT EXISTS active ON turns(chat_id) WHERE status IN ('queued','running');
 CREATE TABLE IF NOT EXISTS events(
 chat_id TEXT NOT NULL REFERENCES chats ON DELETE CASCADE,seq INTEGER NOT NULL,turn_id INTEGER NOT NULL REFERENCES turns ON DELETE CASCADE,
 kind TEXT NOT NULL,payload TEXT NOT NULL,created_at INTEGER NOT NULL,PRIMARY KEY(chat_id,seq));")?;
    let tx = db.transaction()?;
    for row in rows(
        &tx,
        "SELECT json_array(chat_id,id) FROM turns WHERE status IN ('queued','running')",
        [],
    )? {
        let chat = row[0].as_str().unwrap();
        let turn = row[1].as_i64().unwrap();
        finish(
            &tx,
            chat,
            turn,
            &json!({"status":"interrupted","duration_ms":null,"error":null,"usage":null}),
        )?;
    }
    tx.execute("CREATE TEMP TABLE configured(id TEXT PRIMARY KEY)", [])?;
    for w in &c.workspace {
        let path = repos::root(&crate::config::expand(&w.path))?;
        let r = json!(repos::scan(Path::new(&path), &c.forge)?);
        tx.execute("INSERT INTO workspaces VALUES(?,?,?,'config',?,?) ON CONFLICT(path) DO UPDATE SET name=excluded.name,source='config',repos=excluded.repos",params![id(&tx)?,w.name,path,now(),r])?;
        tx.execute(
            "INSERT INTO configured SELECT id FROM workspaces WHERE path=?",
            [path],
        )?;
    }
    // Keep history on disk when a configuration temporarily hides a folder.
    let view = if c.allow_add_workspaces {
        "CREATE TEMP VIEW visible AS SELECT * FROM workspaces WHERE id IN configured OR source!='config'"
    } else {
        "CREATE TEMP VIEW visible AS SELECT * FROM workspaces WHERE id IN configured"
    };
    tx.execute(view, [])?;
    tx.commit()?;
    Ok((db, lock))
}
pub fn rows(db: &Connection, sql: &str, params: impl Params) -> Result<Vec<Value>> {
    Ok(db
        .prepare(sql)?
        .query_map(params, |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}
pub fn workspace(db: &Connection, id: &str) -> Result<Value> {
    db.query_row("SELECT json_object('id',id,'name',name,'path',path,'source',source,'repos',json(repos)) FROM visible WHERE id=?",[id],|r|r.get(0)).optional()?.context("Workspace not found.")
}
pub fn workspaces(db: &Connection) -> Result<Vec<Value>> {
    rows(
        db,
        "SELECT json_object('id',id,'name',name,'path',path,'source',source,'repos',json(repos)) FROM visible ORDER BY name",
        [],
    )
}
pub fn repos(db: &Connection, w: &str, turn: Option<i64>) -> Result<(String, Vec<Repo>)> {
    let (path, raw): (String, String) = db
        .query_row("SELECT path,repos FROM visible WHERE id=?", [w], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()?
        .context("Workspace not found.")?;
    let raw = if let Some(t) = turn {
        db.query_row("SELECT t.repos FROM turns t JOIN chats c ON c.id=t.chat_id WHERE c.workspace_id=? AND t.id=?",params![w,t],|r|r.get(0))?
    } else {
        raw
    };
    Ok((path, serde_json::from_str(&raw)?))
}
pub fn chats(db: &Connection, chat: Option<&str>) -> Result<Vec<Value>> {
    rows(db,"SELECT json_object('id',c.id,'title',c.title,'workspace_id',workspace_id,'agent',c.agent,'model',c.model,'effort',c.effort,'allow_changes',json(iif(c.allow_changes,'true','false')),'updated_at',updated_at,'turn_id',t.id,'status',status,'started_at',started_at,
 'seq',coalesce((SELECT max(seq) FROM events WHERE chat_id=c.id),0))
 FROM chats c LEFT JOIN turns t ON t.id=(SELECT max(id) FROM turns WHERE chat_id=c.id)
 WHERE workspace_id IN (SELECT id FROM visible) AND (?1 IS NULL OR c.id=?1) ORDER BY updated_at DESC",[chat])
}
pub fn chat(db: &Connection, id: &str) -> Result<Value> {
    chats(db, Some(id))?.pop().context("Chat not found.")
}
pub fn active(c: &Value) -> bool {
    matches!(c["status"].as_str(), Some("running" | "queued"))
}
pub fn create(db: &Connection, w: &str, title: &str, s: &Settings) -> Result<String> {
    workspace(db, w)?;
    ensure!(!title.trim().is_empty(), "Enter a title.");
    let id = id(db)?;
    let time = now();
    db.execute(
        "INSERT INTO chats VALUES(?,?,?,?,?,?,?,NULL,?,?)",
        params![
            id,
            w,
            title.trim().chars().take(60).collect::<String>(),
            s.agent,
            s.model,
            s.effort,
            s.allow_changes,
            time,
            time
        ],
    )?;
    Ok(id)
}
pub fn event(db: &Connection, chat: &str, turn: i64, kind: &str, payload: &Value) -> Result<Value> {
    let time = now();
    let seq:i64=db.query_row("INSERT INTO events SELECT ?1,coalesce(max(seq),0)+1,?2,?3,?4,?5 FROM events WHERE chat_id=?1 RETURNING seq",params![chat,turn,kind,payload,time],|r|r.get(0))?;
    Ok(
        json!({"type":"event","chat_id":chat,"seq":seq,"turn_id":turn,"kind":kind,"payload":payload,"created_at":time}),
    )
}
pub fn replay(db: &Connection, chat: &str, after: i64) -> Result<Vec<Value>> {
    rows(
        db,
        "SELECT json_object('type','event','chat_id',chat_id,'seq',seq,'turn_id',turn_id,'kind',kind,'payload',json(payload),'created_at',created_at) FROM events WHERE chat_id=? AND seq>? ORDER BY seq LIMIT 200",
        params![chat, after],
    )
}
pub fn finish(db: &Connection, chat: &str, turn: i64, p: &Value) -> Result<Value> {
    db.execute(
        "UPDATE turns SET status=?,finished_at=?,usage=?,error=? WHERE id=?",
        params![
            p["status"].as_str(),
            now(),
            p["usage"],
            p["error"].as_str(),
            turn
        ],
    )?;
    db.execute(
        "UPDATE chats SET updated_at=? WHERE id=?",
        params![now(), chat],
    )?;
    event(db, chat, turn, "turn_finished", p)
}
pub fn export(db: &Connection, id: &str) -> Result<String> {
    let c = chat(db, id)?;
    let mut md = format!("# {}\n", c["title"].as_str().unwrap());
    for t in rows(
        db,
        "SELECT json_array(id,author,prompt,agent,model,effort,status,json(repos)) FROM turns WHERE chat_id=? ORDER BY id",
        [id],
    )? {
        let field = |i: usize| t[i].as_str().unwrap_or_default();
        writeln!(
            md,
            "\n## {}\n\n{}\n\n### {} / {} {} ({})\n",
            field(1),
            field(2),
            field(3),
            field(4),
            field(5),
            field(6)
        )?;
        for r in t[7].as_array().unwrap() {
            writeln!(
                md,
                "* `{}` at `{}`{}",
                r["path"].as_str().unwrap(),
                r["head"].as_str().unwrap(),
                if r["dirty"] == true {
                    " (modified)"
                } else {
                    ""
                }
            )?;
        }
        md.push('\n');
        let mut last = None;
        for block in rows(
            db,
            "SELECT payload FROM events WHERE chat_id=? AND turn_id=? AND kind='text_delta' ORDER BY seq",
            params![id, t[0]],
        )? {
            if last.is_some() && last != block["block"].as_u64() {
                md.push_str("\n\n");
            }
            last = block["block"].as_u64();
            md.push_str(block["text"].as_str().unwrap_or_default());
        }
        md.push('\n');
    }
    Ok(md)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Folder;

    #[test]
    fn restart_recovers_queue_and_limits_visible_workspaces() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp
            .path()
            .canonicalize()
            .unwrap()
            .to_string_lossy()
            .to_string();
        let mut cfg = Config::default();
        cfg.data_dir = path.clone();
        cfg.workspace.push(Folder {
            name: "Team".into(),
            path,
        });
        let (db, lock) = init(&cfg).unwrap();
        let visible = workspaces(&db).unwrap();
        let w = visible[0]["id"].as_str().unwrap();
        for status in ["queued", "running"] {
            let id = create(
                &db,
                w,
                "Review",
                &Settings {
                    agent: "mock".into(),
                    model: "mock".into(),
                    effort: String::new(),
                    allow_changes: false,
                },
            )
            .unwrap();
            db.execute("INSERT INTO turns(chat_id,author,prompt,agent,model,effort,allow_changes,status,full_prompt,repos)
                VALUES(?,'Someone','Question','mock','mock','',0,?,'Question','[]')", params![id,status]).unwrap();
            event(&db, &id, db.last_insert_rowid(), "turn_started", &json!({})).unwrap();
        }
        db.execute(
            "INSERT INTO workspaces VALUES('other','Other','other','local',0,'[]')",
            [],
        )
        .unwrap();
        assert!(init(&cfg).is_err());
        assert!(chats(&db, None).unwrap().iter().all(active));
        // A git process that another test is starting can briefly hold a copy of the lock.
        // Closing our file would leave that copy locked. Unlocking releases it too.
        lock.unlock().unwrap();
        drop((db, lock));
        cfg.allow_add_workspaces = false;
        let (db, _lock) = init(&cfg).unwrap();
        assert_eq!(workspaces(&db).unwrap(), visible);
        assert!(workspace(&db, "other").is_err());
        let chats = chats(&db, None).unwrap();
        assert_eq!(chats.len(), 2);
        for c in chats {
            assert_eq!(c["status"], "interrupted");
            let replay = replay(&db, c["id"].as_str().unwrap(), 1).unwrap();
            assert_eq!(replay.len(), 1);
            assert_eq!(replay[0]["payload"]["status"], "interrupted");
        }
    }
}
