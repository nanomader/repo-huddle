use crate::*;
use axum::extract::{
    WebSocketUpgrade,
    ws::{Message, WebSocket},
};
use serde::Deserialize;

#[derive(Default, Deserialize)]
struct Subscribe {
    chat_id: String,
    #[serde(default)]
    seq: i64,
}

pub async fn connect(State(app): State<Shared>, ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(move |mut socket| async move {
        app.online.fetch_add(1, Ordering::SeqCst);
        let mut shutdown = app.shutdown.subscribe();
        tokio::select! {
            _ = serve(&app, &mut socket) => {}
            _ = shutdown.wait_for(|done| *done) => {}
        }
        app.online.fetch_sub(1, Ordering::SeqCst);
        app.count();
    })
}

async fn send(socket: &mut WebSocket, v: &Value) -> Result<()> {
    socket.send(Message::Text(v.to_string().into())).await?;
    Ok(())
}

impl Subscribe {
    async fn replay(&mut self, app: &App, socket: &mut WebSocket) -> Result<()> {
        if self.chat_id.is_empty() {
            return Ok(());
        }
        let chat = db::chat(&app.db(), &self.chat_id)?;
        let end = chat["seq"].as_i64().unwrap();
        while self.seq < end {
            let rows = db::replay(&app.db(), &self.chat_id, self.seq)?;
            if rows.is_empty() {
                break;
            }
            for row in rows {
                send(socket, &row).await?;
                self.seq = row["seq"].as_i64().unwrap();
            }
        }
        send(
            socket,
            &json!({"type":"caught_up","chat_id":self.chat_id,"seq":self.seq}),
        )
        .await
    }
}

async fn serve(app: &App, socket: &mut WebSocket) -> Result<()> {
    // Register before reading the replay. Ignore live events already seen
    // in that snapshot. A lagged receiver reconnects and resumes from SQLite.
    let mut rx = app.bus.subscribe();
    app.count();
    let mut sub = Subscribe::default();
    loop {
        tokio::select! {
            msg = socket.recv() => {
                match msg.transpose()? {
                    Some(Message::Text(text)) => {
                        sub = serde_json::from_str(&text)?;
                        sub.replay(app, socket).await?;
                    }
                    None | Some(Message::Close(_)) => break,
                    _ => {}
                }
            }
            event = rx.recv() => {
                let v = event?;
                if v["type"] == "event" {
                    let seq = v["seq"].as_i64().unwrap();
                    if v["chat_id"] != sub.chat_id || seq <= sub.seq {
                        continue;
                    }
                    sub.seq = seq;
                }
                send(socket, &v).await?;
            }
        }
    }
    Ok(())
}
