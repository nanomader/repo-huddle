mod agents;
mod api;
mod config;
mod db;
mod files;
mod repos;
mod run;
mod security;
mod socket;
mod workspaces;

use anyhow::Result;
use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    middleware,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::{Semaphore, broadcast, watch};

struct App {
    config: config::Config,
    db: Mutex<Connection>,
    models: Mutex<(Vec<Value>, Option<Instant>)>,
    bus: broadcast::Sender<Arc<Value>>,
    online: AtomicUsize,
    index: files::Index,
    slots: Semaphore,
    stops: Mutex<HashMap<String, watch::Sender<bool>>>,
    shutdown: watch::Sender<bool>,
}
type Shared = Arc<App>;
struct Error(anyhow::Error);
impl<E: Into<anyhow::Error>> From<E> for Error {
    fn from(e: E) -> Self {
        Self(e.into())
    }
}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        (
            StatusCode::BAD_REQUEST,
            Json(json!({"error":self.0.to_string()})),
        )
            .into_response()
    }
}
type Api = Result<Json<Value>, Error>;
fn bad(msg: &str) -> Error {
    Error(anyhow::anyhow!("{msg}"))
}
impl App {
    fn db(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.db.lock().unwrap()
    }
    fn send(&self, v: Value) {
        let _ = self.bus.send(Arc::new(v));
    }
    fn chat(&self, db: &Connection, id: &str) -> Result<Value> {
        let c = db::chat(db, id)?;
        self.send(json!({"type":"chat","chat":c}));
        Ok(c)
    }
    fn count(&self) {
        self.send(json!({"type":"online","count":self.online.load(Ordering::SeqCst)}));
    }
    fn load_models(self: &Arc<Self>, force: bool) {
        let mut models = self.models.lock().unwrap();
        if models
            .1
            .is_some_and(|t| t.elapsed() < Duration::from_secs(if force { 1 } else { 600 }))
        {
            return;
        }
        models.1 = Some(Instant::now());
        let mut list = agents::catalog(&self.config);
        let app = self.clone();
        tokio::spawn(async move {
            let mut tasks = tokio::task::JoinSet::new();
            for (i, item) in list.iter().cloned().enumerate() {
                let app = app.clone();
                tasks.spawn(async move {
                    let mut item = item;
                    agents::discover(&app.config, &mut item).await;
                    (i, item)
                });
            }
            while let Some(Ok((i, item))) = tasks.join_next().await {
                list[i] = item;
            }
            app.models.lock().unwrap().0 = list.clone();
            app.send(json!({"type":"agents","agents":list}));
        });
    }
}
async fn bootstrap(State(app): State<Shared>) -> Api {
    app.load_models(false);
    let db = app.db();
    Ok(Json(json!({
        "defaults": app.config.defaults(),
        "allow_add_workspaces": app.config.allow_add_workspaces,
        "agents": app.models.lock().unwrap().0,
        "workspaces": db::workspaces(&db)?,
        "chats": db::chats(&db,None)?,
        "starters": app.config.starters
    })))
}
async fn refresh_models(State(app): State<Shared>) -> Api {
    app.load_models(true);
    Ok(Json(json!({})))
}

#[tokio::main]
async fn main() -> Result<()> {
    let config = config::Config::load()?;
    let listener = tokio::net::TcpListener::bind(&config.bind).await?;
    let addr = listener.local_addr()?;
    if !addr.ip().is_loopback() {
        eprintln!("Warning! Everyone who can reach this port can run agents as this user.");
    }
    let (db, _lock) = db::init(&config)?;
    let app = Arc::new(App {
        models: Mutex::new((agents::catalog(&config), None)),
        db: Mutex::new(db),
        bus: broadcast::channel(2048).0,
        online: AtomicUsize::new(0),
        index: files::Index::default(),
        slots: Semaphore::new(config.max_concurrent_runs),
        stops: Mutex::default(),
        shutdown: watch::channel(false).0,
        config,
    });
    let router = Router::new()
        .route("/api/bootstrap", get(bootstrap))
        .route("/api/agents/refresh", post(refresh_models))
        .route("/api/workspaces", post(workspaces::add))
        .route(
            "/api/workspaces/{id}",
            axum::routing::delete(workspaces::remove),
        )
        .route("/api/workspaces/{id}/refresh", post(workspaces::refresh))
        .route("/api/workspaces/{id}/pull", post(workspaces::pull))
        .route("/api/workspaces/{id}/resolve", post(workspaces::resolve))
        .route("/api/workspaces/{id}/file", get(workspaces::file))
        .route("/api/workspaces/{id}/raw", get(workspaces::raw))
        .route("/api/chats", post(api::create))
        .route(
            "/api/chats/{id}",
            axum::routing::patch(api::rename).delete(api::remove),
        )
        .route("/api/chats/{id}/turns", post(api::ask))
        .route("/api/chats/{id}/stop", post(api::stop))
        .route("/api/chats/{id}/export", get(api::export))
        .route("/api/chats/{id}/prompt/{turn}", get(api::prompt))
        .route("/ws", get(socket::connect))
        .fallback(get(security::asset))
        .layer(middleware::from_fn_with_state(app.clone(), security::guard))
        .with_state(app.clone());
    println!("Listening on http://{addr}");
    let shutdown = app.clone();
    axum::serve(listener, router)
        .with_graceful_shutdown(async move {
            use tokio::signal::unix::{SignalKind, signal};
            let mut term = signal(SignalKind::terminate()).unwrap();
            tokio::select! {_=tokio::signal::ctrl_c()=>{},_=term.recv()=>{}}
            shutdown.shutdown.send_replace(true);
            for stop in shutdown.stops.lock().unwrap().values() {
                stop.send_replace(true);
            }
        })
        .await?;
    while !app.stops.lock().unwrap().is_empty() {
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    Ok(())
}
