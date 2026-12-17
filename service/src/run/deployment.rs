// Only the coordinator holds the credential. A frozen module can produce data
// for one approved operation but cannot choose the endpoint or issue requests.
use super::{
    Attempt, Run, Snapshot,
    external::{Action, External, Failure, Kind},
};
use crate::{Store, now};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    os::{
        fd::AsRawFd,
        unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::UnixStream,
};

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) enum State {
    Pending,
    Absent,
    Unknown,
    Succeeded,
    Failed,
}

pub(super) enum Completion {
    Output(Value),
    DeploymentFailed,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Deployment {
    pub operation: Value,
    payload: Value,
    pub status: State,
}

pub(super) const UNKNOWN: &str = "Deployment outcome unknown. Resume to check status only. Cancelling will not undo the operation.";

impl Run {
    pub(super) fn unresolved_deployment(&mut self) -> Option<&mut Attempt> {
        self.active_attempt_mut().filter(|a| {
            a.deployment
                .as_ref()
                .is_some_and(|d| matches!(d.status, State::Unknown | State::Pending))
        })
    }
    pub(super) fn active_attempt_mut(&mut self) -> Option<&mut Attempt> {
        let mut step = &mut self.steps[self.current];
        while let Some(child) = step.iterations.last_mut() {
            step = &mut child.steps[child.current];
        }
        step.attempts.last_mut()
    }
}
impl Store {
    pub(super) fn record_deployment(
        &mut self,
        id: i64,
        payload: Value,
        target: Value,
        revision: Value,
    ) -> Result<Deployment> {
        let mut run = self.load_run(id)?;
        ensure!(
            run.status == super::Status::Running && run.command_pending(),
            "Deployment stopped before dispatch. Retry after reviewing the Run."
        );
        let tx = self.0.transaction()?;
        let key: String = tx.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?;
        let mut event = run.command_event("deploymentRequested", now());
        let operation = json!({"key":key,"target":target,"revision":revision});
        event["operation"] = operation.clone();
        let attempt = run.active_attempt_mut().unwrap();
        ensure!(
            attempt.deployment.is_none(),
            "Deployment already dispatched"
        );
        // The worker already owns the sole dispatch. Every later claim
        // (including a crash before the first send) can only query status.
        attempt.external = Some(External {
            kind: Kind::Write,
            action: Action::Verify,
            failure: None,
        });
        attempt.deployment = Some(Deployment {
            operation,
            payload,
            status: State::Pending,
        });
        Self::save(&tx, &run, vec![event])?;
        tx.commit()?;
        Ok(run.active_attempt_mut().unwrap().deployment.take().unwrap())
    }
}

pub(super) struct Broker {
    socket: fs::File,
    credential: String,
    timeout: Duration,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Grant {
    source: agent_graph_api::Source,
    step_id: String,
    credential: String,
}

impl Broker {
    pub(super) fn open(
        target: &str,
        snapshot: &Snapshot,
        step: &Value,
        inputs: &Value,
    ) -> Result<Self> {
        ensure!(
            inputs["revision"].as_str().is_some_and(|s| !s.is_empty()
                && s.len() <= 128
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))),
            "Supply a valid deployment revision"
        );
        let dir = agent_graph_api::state_dir()?.join("deployments");
        let path = dir.join(format!("{target}.json"));
        let grant = (|| -> Option<Grant> {
            if !fs::symlink_metadata(&dir).ok()?.is_dir() {
                return None;
            }
            let file = fs::File::options()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(&path)
                .ok()?;
            let meta = file.metadata().ok()?;
            if !meta.is_file()
                || meta.mode() & 0o077 != 0
                || meta.uid() != unsafe { libc::geteuid() }
            {
                return None;
            }
            serde_json::from_reader(std::io::BufReader::new(file)).ok()
        })()
        .filter(|g| {
            json!(g.source) == json!(snapshot.source)
                && g.step_id == step["id"]
                && !g.credential.trim().is_empty()
        })
        .context(
            "Deployment denied. Configure a private Host grant for this Workflow, Step and target.",
        )?;
        // Pin the local adapter before running code. A replaced path must never
        // redirect an already authorized credential to another listener.
        let socket = fs::File::options()
            .read(true)
            .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
            .open(dir.join(format!("{target}.sock")))
            .context("Deployment adapter unavailable. Check the Host target socket.")?;
        let meta = socket.metadata()?;
        ensure!(
            meta.file_type().is_socket() && meta.uid() == unsafe { libc::geteuid() },
            "Expected an owner-controlled deployment socket"
        );
        Ok(Self {
            socket,
            credential: grant.credential,
            timeout: Duration::from_secs(
                step["typescript"]["timeoutSeconds"]
                    .as_u64()
                    .unwrap_or(300)
                    .min(30),
            ),
        })
    }
    async fn request(&self, d: &Deployment, write: bool) -> Option<State> {
        let mut socket = UnixStream::connect(format!("/proc/self/fd/{}", self.socket.as_raw_fd()))
            .await
            .ok()?;
        if socket.peer_cred().ok()?.uid() != unsafe { libc::geteuid() } {
            return None;
        }
        let mut req = json!({"action":if write{"deploy"}else{"status"},"operation":d.operation,"credential":self.credential});
        if write {
            req["payload"] = d.payload.clone();
        }
        socket.write_all(format!("{req}\n").as_bytes()).await.ok()?;
        let mut line = String::new();
        BufReader::new(socket.take(8192))
            .read_line(&mut line)
            .await
            .ok()?;
        let response: Value = serde_json::from_str(&line).ok()?;
        if !line.ends_with('\n') || response["operation"] != d.operation {
            return None;
        }
        match response["status"].as_str()? {
            "succeeded" => Some(State::Succeeded),
            "failed" => Some(State::Failed),
            "absent" if !write => Some(State::Absent),
            _ => None,
        }
    }
    pub(super) fn send(
        &self,
        d: &Deployment,
        write: bool,
        service: &crate::Service,
        id: i64,
    ) -> Result<Completion> {
        let check = |write| {
            tokio::runtime::Handle::current().block_on(async {
                tokio::time::timeout(self.timeout, self.request(d, write))
                    .await
                    .ok()
                    .flatten()
            })
        };
        let mut outcome = if write { check(true) } else { None };
        if outcome.is_none() {
            {
                let store = service.store.lock().unwrap();
                let run = store.load_run(id)?;
                ensure!(run.command_pending(), "Cancelled");
                let mut event = run.command_event("deploymentChecking", now());
                event["operation"] = d.operation.clone();
                store
                    .0
                    .execute("INSERT INTO events(event) VALUES (?)", [event.to_string()])?;
                service.changes.send_replace(());
            }
            outcome = check(false);
        }
        match outcome {
            Some(State::Succeeded) => Ok(Completion::Output(d.payload.clone())),
            Some(State::Failed) => Ok(Completion::DeploymentFailed),
            Some(State::Absent) => Err(Failure::Absent.into()),
            _ => Err(Failure::Unknown.into()),
        }
    }
}
