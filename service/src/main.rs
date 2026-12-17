mod projects;
mod run;
mod store;
mod workflow;
mod workspace;

use agent_graph_api::{Operation, state_dir};
use anyhow::{Context, Result};
use futures_util::{SinkExt, StreamExt};
use run::Run;
use serde_json::json;
use std::{
    fs,
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use store::Store;
use tokio::{
    net::{UnixListener, UnixStream},
    sync::{Notify, watch},
};
use tokio_tungstenite::{accept_async, tungstenite::Message};

fn now() -> i64 {
    #[cfg(debug_assertions)]
    if let Ok(value) = std::env::var("AGENT_GRAPH_TEST_NOW_MS")
        && let Ok(at) = value.parse()
    {
        return at;
    }
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

struct Service {
    store: Mutex<Store>,
    reschedule: Notify,
    changes: watch::Sender<()>,
}

impl Service {
    async fn schedule(&self) -> Result<()> {
        loop {
            let (due, changed) = self.store.lock().unwrap().tick()?;
            if changed {
                self.changes.send_replace(());
            }
            // Recheck wall time periodically across suspend and clock changes.
            let delay = due.map_or(30_000, |d| (d - now()).clamp(0, 30_000));
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_millis(delay as u64)) => {},
                _ = self.reschedule.notified() => {},
            }
        }
    }
}

async fn serve(stream: UnixStream, service: Arc<Service>) -> Result<()> {
    let mut ws = accept_async(stream).await?;
    let request = ws.next().await.context("missing request")??;
    let op = match serde_json::from_str(request.to_text()?) {
        Ok(op) => op,
        Err(_) => {
            ws.send(Message::text(json!({"error":"Invalid operation. Supply a valid op, integer seconds, Run id or event cursor."}).to_string())).await?;
            ws.close(None).await?;
            return Ok(());
        }
    };
    if let Operation::Watch { mut after } = op {
        // Subscribe before reading. Notifications are hints; SQLite owns the cursor.
        let mut changes = service.changes.subscribe();
        let mut first = true;
        loop {
            let snapshot = service.store.lock().unwrap().snapshot(after)?;
            let Some(cursor) = snapshot["cursor"].as_i64() else {
                ws.send(Message::text(snapshot.to_string())).await?;
                break;
            };
            if first || cursor > after {
                ws.send(Message::text(snapshot.to_string())).await?;
                first = false;
                after = cursor;
            }
            tokio::select! {
                _ = changes.changed() => {},
                frame = ws.next() => match frame {
                    Some(Ok(Message::Ping(_))) => ws.flush().await?,
                    Some(Ok(Message::Pong(_))) => {},
                    _ => break,
                },
            }
        }
    } else {
        let reply = match op {
            Operation::Start { seconds } => service.store.lock().unwrap().start(seconds, None)?,
            Operation::Pause { id }
            | Operation::Cancel { id }
            | Operation::Retry { id }
            | Operation::Resume { id } => service.store.lock().unwrap().intervene(id, op)?,
            Operation::Watch { .. } => unreachable!(),
            Operation::WorkflowSchema => workflow::schema(),
            Operation::LoadWorkflow { .. }
            | Operation::ValidateWorkflow { .. }
            | Operation::SaveWorkflow { .. }
            | Operation::StartWorkflow { .. } => {
                let owner = service.clone();
                tokio::task::spawn_blocking(move || owner.workflow_action(op))
                    .await?
                    .unwrap_or_else(|e| json!({"error":format!("{e:#}")}))
            }
            _ => {
                let owner = service.clone();
                tokio::task::spawn_blocking(move || owner.project_action(op))
                    .await?
                    .unwrap_or_else(|error| json!({"error":error.to_string()}))
            }
        };
        if reply.get("run").is_some() {
            service.reschedule.notify_one();
            service.changes.send_replace(());
        }
        ws.send(Message::text(reply.to_string())).await?;
    }
    ws.close(None).await?;
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let dir = state_dir()?;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)?;
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
    let lock = fs::File::create(dir.join("service.lock"))?;
    lock.try_lock()
        .context("Another service owns this state directory")?;
    let socket = dir.join("control.sock");
    if socket.exists() {
        fs::remove_file(&socket)?;
    }
    let mut store = Store::open(&dir.join("state.sqlite"))?;
    store.tick()?;
    let service = Arc::new(Service {
        store: Mutex::new(store),
        reschedule: Notify::new(),
        changes: watch::channel(()).0,
    });
    let cleanup = service.clone();
    tokio::spawn(async move {
        loop {
            let owner = cleanup.clone();
            let _ = tokio::task::spawn_blocking(move || owner.sweep_workspaces()).await;
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    });
    let listener = UnixListener::bind(&socket)?;
    println!("Ready {}", socket.display());
    let scheduler = service.schedule();
    tokio::pin!(scheduler);
    loop {
        tokio::select! {
            result = &mut scheduler => return result,
            connection = listener.accept() => {
                let (stream, _) = connection?;
                tokio::spawn(serve(stream, service.clone()));
            }
        }
    }
}
