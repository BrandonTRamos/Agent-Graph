mod alerts;
mod approval;
mod authority;
mod execution;
#[cfg(test)]
mod fuzz;
mod github;
mod projects;
mod provider;
mod run;
mod store;
mod triggers;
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
use tokio_tungstenite::{
    accept_hdr_async,
    tungstenite::{Message, handshake::server::Request},
};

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
    viewers: alerts::Viewers,
    admission: Mutex<()>,
    workspace_locks: Mutex<std::collections::HashMap<i64, std::sync::Weak<Mutex<()>>>>,
    reclaim: Mutex<()>,
    permissions: std::sync::RwLock<()>,
    desktop: authority::Desktop,
    store: Mutex<Store>,
    reschedule: Notify,
    workers_finished: std::sync::Condvar,
    changes: watch::Sender<()>,
}

impl Service {
    async fn schedule(self: &Arc<Self>) -> Result<()> {
        loop {
            let (due, changed) = self.store.lock().unwrap().tick()?;
            self.dispatch_work()?;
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
    anyhow::ensure!(
        stream.peer_cred()?.uid() == unsafe { libc::geteuid() },
        "Local account required"
    );
    let desktop = service.desktop.matches(&stream);
    let mut token = None;
    let mut ws = accept_hdr_async(stream, |request: &Request, response| {
        token = request.headers().get("authorization").map(|value| {
            let secret = value
                .to_str()
                .ok()
                .and_then(|v| v.strip_prefix("Bearer "))
                .unwrap_or_default();
            crate::digest(secret.as_bytes())
        });
        Ok(response)
    })
    .await?;
    let request = ws.next().await.context("missing request")??;
    let local_agent = !desktop && token.is_none();
    let op = match serde_json::from_str(request.to_text()?) {
        Ok(op) => op,
        Err(_) => {
            ws.send(Message::text(json!({"error":"Invalid operation. Supply a valid op, integer seconds, Run id or event cursor."}).to_string())).await?;
            ws.close(None).await?;
            return Ok(());
        }
    };
    if let Operation::Watch { mut after } = op
        && !local_agent
    {
        let _viewer = (desktop && token.is_none()).then(|| service.viewers.watch());
        // Subscribe before reading. Notifications are hints; SQLite owns the cursor.
        let mut changes = service.changes.subscribe();
        let mut first = true;
        loop {
            let snapshot = service
                .store
                .lock()
                .unwrap()
                .watch(after, token.as_deref())
                .unwrap_or_else(|e| json!({"error":e.to_string()}));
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
        let owner = service.clone();
        let reply = tokio::task::spawn_blocking(move || {
            if local_agent {
                owner.local_agent_action(op)
            } else {
                owner.action(op, token)
            }
        })
        .await?
        .unwrap_or_else(|e| json!({"error":format!("{e:#}")}));
        if reply.get("request").is_some()
            || reply.get("run").is_some()
            || reply.get("grants").is_some()
        {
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
    let args: Vec<_> = std::env::args().skip(1).collect();
    let register = match args.as_slice() {
        [] => None,
        [flag] if flag == "--providers" => {
            println!("{}", provider::list());
            return Ok(());
        }
        [flag, path, repo, sha] if flag == "--check-release" => {
            println!(
                "{}",
                github::check_release(std::path::Path::new(path), repo, sha)?
            );
            return Ok(());
        }
        [flag, path, file] if flag == "--check-workflow" => {
            let source = agent_graph_api::Source {
                project: Some(path.into()),
                file: file.clone(),
            };
            println!("{}", workflow::load(&source)?["revision"]);
            return Ok(());
        }
        [flag, path] if flag == "--register-project" => Some(path.into()),
        _ => anyhow::bail!(
            "Expected --providers, --check-release PROJECT REPO SHA, --check-workflow PROJECT FILE or --register-project PROJECT"
        ),
    };
    let dir = state_dir()?;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)?;
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
    let lock = fs::File::create(dir.join("service.lock"))?;
    lock.try_lock()
        .context("Another service owns this state directory")?;
    execution::teardown::recover(&dir)?;
    let socket = dir.join("control.sock");
    if socket.exists() {
        fs::remove_file(&socket)?;
    }
    let mut store = Store::open(&dir.join("state.sqlite"))?;
    workspace::recover_cleanup(&store);
    store.retire_callers()?;
    store.recover_work()?;
    store.tick()?;
    let service = Arc::new(Service {
        viewers: Default::default(),
        desktop: authority::Desktop::installed(),
        admission: Default::default(),
        workspace_locks: Default::default(),
        reclaim: Default::default(),
        permissions: Default::default(),
        store: Mutex::new(store),
        reschedule: Notify::new(),
        workers_finished: Default::default(),
        changes: watch::channel(()).0,
    });
    if let Some(path) = register {
        println!(
            "{}",
            service.project_action(Operation::RegisterProject { path })?
        );
        return Ok(());
    }
    tokio::spawn(service.clone().notifications());
    tokio::spawn(service.clone().triggers());
    let cleanup = service.clone();
    tokio::spawn(async move {
        let mut sweep = workspace::Sweep::default();
        loop {
            let owner = cleanup.clone();
            sweep = tokio::task::spawn_blocking(move || {
                if owner.sweep_workspaces(&mut sweep).is_err() {
                    eprintln!("Workspace sweep failed. Check service storage.");
                }
                sweep
            })
            .await
            .unwrap_or_default();
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    });
    if triggers::listen(service.clone()).await.is_err() {
        eprintln!("Webhook receiver disabled. Check private webhooks.json and loopback port.");
    }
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

pub(crate) fn random_uuid() -> Result<String> {
    Ok(fs::read_to_string("/proc/sys/kernel/random/uuid")?
        .trim()
        .to_owned())
}

pub(crate) fn digest(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(data)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub(crate) fn valid_reset(at: i64, now: i64) -> bool {
    at > now && at <= 8_640_000_000_000_000
}
