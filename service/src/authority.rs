use std::{
    fs::{self, File},
    os::unix::fs::MetadataExt,
};
use tokio::net::UnixStream;

/// Pin the installed desktop at startup. Neither the process name, caller UID
/// alone nor any field in a WebSocket request confers desktop authority.
pub struct Desktop(Option<File>);
impl Desktop {
    pub fn installed() -> Self {
        Self(std::env::current_exe().ok().and_then(|exe| {
            let path = exe.with_file_name("agent-graph");
            if path.is_symlink() {
                return None;
            }
            File::open(path).ok()
        }))
    }

    pub fn matches(&self, stream: &UnixStream) -> bool {
        let Some(expected) = self.0.as_ref().and_then(|file| file.metadata().ok()) else {
            return false;
        };
        let Some(pid) = stream.peer_cred().ok().and_then(|peer| peer.pid()) else {
            return false;
        };
        fs::metadata(format!("/proc/{pid}/exe"))
            .is_ok_and(|actual| (actual.dev(), actual.ino()) == (expected.dev(), expected.ino()))
    }
}

use crate::{Operation, Service, Store, approval::Policy, digest};
use agent_graph_api::Level;
use anyhow::{Context, Result, bail, ensure};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;

#[derive(Serialize, Deserialize)]
pub struct Grant {
    #[serde(skip)]
    pub(crate) digest: String,
    label: String,
    author: bool,
    level: Level,
    #[serde(skip)]
    source: String,
    #[serde(skip)]
    generation: u64,
}

pub enum Actor {
    Human,
    Agent(String),
    Trigger(String),
}
impl Actor {
    pub fn label(&self) -> &str {
        match self {
            Self::Human => "local user",
            Self::Agent(s) | Self::Trigger(s) => s,
        }
    }
}
impl Grant {
    fn require_override(&self, store: &Store, id: i64) -> Result<()> {
        ensure!(
            self.level >= Level::Override && store.load_run(id).is_ok_and(|run| self.permits(&run)),
            "Override grant required for this Run"
        );
        Ok(())
    }
    pub(crate) fn can_operate(&self) -> bool {
        self.level >= Level::Operate
    }
    pub(crate) fn permits(&self, run: &crate::Run) -> bool {
        run.snapshot
            .as_ref()
            .is_some_and(|s| s.key() == self.source)
            && run
                .authorization
                .as_ref()
                .is_some_and(|a| a.generation == self.generation)
    }
}

impl Store {
    pub fn access(&mut self, key: &str, op: Operation) -> Result<Value> {
        let tx = self.transaction()?;
        let mut policy = Policy::load(&tx, key)?;
        let mut token = None;
        match op {
            Operation::SetTrust { trust, .. } => policy.trust = trust,
            Operation::Reimport { .. } => {
                tx.execute("DELETE FROM grants WHERE source=?", [key])?;
                tx.execute("DELETE FROM subscriptions WHERE source=?", [key])?;
                policy = Policy::reset(policy.generation + 1);
            }
            Operation::Grant {
                label,
                level,
                author,
                ..
            } => {
                ensure!(
                    (1..=64).contains(&label.len())
                        && label
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)),
                    "Use a short agent name with letters, digits, dash, underscore or dot"
                );
                ensure!(
                    author || level != Level::None,
                    "Choose authoring or Run access"
                );
                use std::io::Read;
                let mut bytes = [0u8; 32];
                File::open("/dev/urandom")?.read_exact(&mut bytes)?;
                let secret = digest(&bytes);
                let grant = json!({"label":label,"level":level,"author":author});
                tx.execute(
                    "INSERT OR REPLACE INTO grants VALUES (?,?,?,?)",
                    (key, label, digest(secret.as_bytes()), grant.to_string()),
                )?;
                token = Some(secret);
            }
            Operation::Revoke { label, .. } => {
                tx.execute(
                    "DELETE FROM grants WHERE source=? AND label=?",
                    (key, label),
                )?;
            }
            Operation::Access { .. } => {}
            _ => anyhow::bail!("Operation unavailable in this context"),
        }
        policy.save(&tx, key)?;
        let mut grants = vec![];
        {
            let mut query =
                tx.prepare("SELECT grant_json FROM grants WHERE source=? ORDER BY label")?;
            for row in query.query_map([key], |row| row.get::<_, String>(0))? {
                grants.push(serde_json::from_str::<Grant>(&row?)?);
            }
        }
        let automation: Option<String> = tx
            .query_row(
                "SELECT grants.label FROM subscriptions
             JOIN grants ON json_extract(subscriptions.data,'$.digest')=grants.digest
             WHERE subscriptions.source=? LIMIT 1",
                [key],
                |r| r.get(0),
            )
            .optional()?;
        tx.commit()?;
        Ok(json!({"trust":policy.trust,"grants":grants,"token":token,"automation":automation}))
    }

    pub(crate) fn grant(&self, hash: &str) -> Result<Grant> {
        let (source, data): (String, String) = self
            .db()
            .query_row(
                "SELECT source,grant_json FROM grants WHERE digest=?",
                [hash],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .context("Invalid or revoked agent credential")?;
        let mut grant: Grant = serde_json::from_str(&data)?;
        grant.generation = Policy::load(self.db(), &source)?.generation;
        grant.source = source;
        grant.digest = hash.into();
        Ok(grant)
    }

    pub fn watch(&self, after: i64, token: Option<&str>) -> Result<Value> {
        let Some(token) = token else {
            return self.snapshot(after);
        };
        let grant = self.grant(token)?;
        ensure!(grant.level >= Level::Observe, "Observe grant required");
        let mut frame = self.snapshot(after)?;
        if let Some(runs) = frame["runs"].as_array_mut() {
            let source: Value = serde_json::from_str(&grant.source)?;
            let mut ids = HashSet::new();
            runs.retain(|run| {
                run["snapshot"]["source"] == source
                    && run["authorization"]["generation"] == grant.generation
                    && ids.insert(run["id"].as_i64().unwrap())
            });
            frame["events"].as_array_mut().unwrap().retain(|event| {
                event["runId"].as_i64().is_some_and(|id| ids.contains(&id))
                    || (event["request"]["source"] == source
                        && event["request"]["generation"] == grant.generation)
            });
        }
        Ok(frame)
    }
}

impl Service {
    // Tokenless peers never enter the desktop dispatch path, including Watch.
    pub fn local_agent_action(&self, op: Operation) -> Result<Value> {
        match op {
            Operation::Capabilities => Ok(json!({"localStart":true,"author":false,"level":"none"})),
            Operation::WorkflowSchema => Ok(crate::workflow::schema()),
            Operation::Providers => Ok(crate::provider::list()),
            Operation::StartWorkflow { .. } => {
                let _guard = self.permissions.read().unwrap();
                self.workflow_action(op, None, &Actor::Agent("local agent".into()))
            }
            _ => bail!("Desktop or Workflow grant required"),
        }
    }

    pub fn action(&self, op: Operation, token: Option<String>) -> Result<Value> {
        // A revocation waits for already authorized operations, including file saves.
        // Trigger admission takes the same read lock as interactive starts.
        if matches!(
            op,
            Operation::SetTriggers { .. }
                | Operation::SetTrust { .. }
                | Operation::Reimport { .. }
                | Operation::Access { .. }
                | Operation::Grant { .. }
                | Operation::Revoke { .. }
        ) {
            ensure!(token.is_none(), "Only a person can change access");
            let _guard = self.permissions.write().unwrap();
            return self.workflow_action(op, None, &Actor::Human);
        }
        // Serialize checkout access before taking permissions, admission or
        // store locks. A retry must wait out a parked rename, then check the
        // current grant and Run state. All workspace requests use this order.
        let workspace = match &op {
            Operation::Retry { id }
            | Operation::InspectWorkspace { id }
            | Operation::RecoverWorkspace { id }
            | Operation::CleanWorkspace { id } => Some(self.workspace_lock(*id)),
            _ => None,
        };
        let workspace_guard = workspace.as_ref().map(|lock| lock.lock().unwrap());
        // Creating a file can replace a deleted import. Keep the new file and
        // the retirement of its predecessor's grants invisible to other actions.
        let editing = matches!(
            op,
            Operation::SaveWorkflow { .. } | Operation::Prompt { .. }
        );
        let _write = editing.then(|| self.permissions.write().unwrap());
        let _read = (!editing).then(|| self.permissions.read().unwrap());
        let grant = token
            .map(|hash| self.store.lock().unwrap().grant(&hash))
            .transpose()?;
        let actor = grant
            .as_ref()
            .map_or(Actor::Human, |g| Actor::Agent(format!("agent:{}", g.label)));
        match op {
            Operation::Capabilities => {
                let grant = grant.context("Supply a Workflow grant")?;
                let source: Value = serde_json::from_str(&grant.source)?;
                Ok(json!({
                    "source":source, "author":grant.author, "level":grant.level,
                    "loops":crate::workflow::schema()["$defs"]["loop"].is_object()
                }))
            }
            Operation::WorkflowSchema => Ok(crate::workflow::schema()),
            Operation::Providers => Ok(crate::provider::list()),
            Operation::Prompt { .. }
            | Operation::LoadWorkflow { .. }
            | Operation::ValidateWorkflow { .. }
            | Operation::SaveWorkflow { .. }
            | Operation::StartWorkflow { .. } => self.workflow_action(op, grant.as_ref(), &actor),
            Operation::ExtendLoop { id, .. } => {
                let mut store = self.store.lock().unwrap();
                if let Some(g) = grant {
                    g.require_override(&store, id)?;
                }
                store.intervene(id, op, &actor)
            }
            Operation::Pause { id }
            | Operation::Resume { id }
            | Operation::Retry { id }
            | Operation::Cancel { id } => {
                let _admission =
                    matches!(op, Operation::Retry { .. }).then(|| self.admission.lock().unwrap());
                let mut store = self.store.lock().unwrap();
                if let Some(g) = grant {
                    ensure!(
                        g.level >= Level::Operate
                            && store.load_run(id).is_ok_and(|run| g.permits(&run)),
                        "Operate grant required for this Run"
                    );
                }
                let cancel = matches!(op, Operation::Cancel { .. });
                if matches!(op, Operation::Retry { .. }) {
                    ensure!(
                        !store.has_work(id)?,
                        "Worker still stopping. Wait for cancellation before retrying."
                    );
                    store.check_retry_group(id)?;
                }
                let reply = store.intervene(id, op, &actor)?;
                if cancel && reply.get("run").is_some() {
                    self.reschedule.notify_one();
                    while store.has_work(id)? {
                        store = self.workers_finished.wait(store).unwrap();
                    }
                }
                Ok(reply)
            }
            Operation::SessionAction { id, .. } => {
                let mut store = self.store.lock().unwrap();
                if let Some(g) = grant {
                    g.require_override(&store, id)?;
                }
                store.session_action(op, actor.label())
            }
            Operation::OverrideStep { id, .. } => {
                let mut store = self.store.lock().unwrap();
                if let Some(g) = grant {
                    g.require_override(&store, id)?;
                }
                store.override_step(id, op, actor.label())
            }
            Operation::Projects if grant.is_some() => {
                let g = grant.context("Missing grant")?;
                ensure!(g.level >= Level::Observe, "Observe grant required");
                let source: agent_graph_api::Source = serde_json::from_str(&g.source)?;
                if let Some(project) = source.project {
                    self.projects(Some(&project))
                } else {
                    Ok(json!({"projects":[]}))
                }
            }
            Operation::InspectWorkspace { id } if grant.is_some() => {
                let g = grant.context("Missing grant")?;
                ensure!(
                    g.level >= Level::Observe
                        && self
                            .store
                            .lock()
                            .unwrap()
                            .load_run(id)
                            .is_ok_and(|r| g.permits(&r)),
                    "Observe grant required for this Run"
                );
                self.apply_workspace_action(id, op, false, workspace_guard.as_ref().unwrap())
            }
            _ if grant.is_some() => bail!("This operation requires a person using the desktop"),
            Operation::InspectWorkspace { id }
            | Operation::RecoverWorkspace { id }
            | Operation::CleanWorkspace { id } => {
                self.apply_workspace_action(id, op, false, workspace_guard.as_ref().unwrap())
            }
            Operation::ListWorkflows => self.list_workflows(),
            Operation::SetNotifications {
                id,
                native,
                group,
                muted,
                from,
                until,
            } => {
                ensure!(
                    muted.iter().all(|s| crate::alerts::known_category(s)),
                    "Invalid notification category"
                );
                ensure!(from.iter().chain(until.iter()).all(|v|v.len()==5 && v.bytes().all(|b|b.is_ascii_digit()||b==b':')),"Invalid quiet hours");
                self.store.lock().unwrap().notification_rule(id,json!({ "native":native,"group":group,"muted":muted,"from":from,"until":until }))
            }
            Operation::Decide { .. } => self.store.lock().unwrap().decide(op),
            Operation::Start { seconds } => self.store.lock().unwrap().start(seconds, None),
            _ => self.project_action(op),
        }
    }
}

impl Grant {
    pub fn authorize(&self, key: &str, op: &Operation) -> Result<()> {
        ensure!(self.source == key, "No grant for this Workflow");
        match op {
            Operation::StartWorkflow { .. } => {
                ensure!(self.level >= Level::Operate, "Operate grant required")
            }
            Operation::Prompt { .. }
            | Operation::LoadWorkflow { .. }
            | Operation::ValidateWorkflow { .. }
            | Operation::SaveWorkflow { .. } => {
                ensure!(self.author, "Authoring grant required")
            }
            _ => bail!("Desktop required"),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_graph_api::Source;

    fn source() -> Source {
        Source {
            project: None,
            file: "build.workflow.json".into(),
        }
    }

    fn issue(store: &mut Store, label: &str, author: bool, level: Level) -> Result<Grant> {
        let key = serde_json::to_string(&source())?;
        let reply = store.access(
            &key,
            Operation::Grant {
                source: source(),
                label: label.into(),
                author,
                level,
            },
        )?;
        let token = reply["token"].as_str().unwrap();
        assert!(!reply["grants"].to_string().contains(token));
        store.grant(&digest(token.as_bytes()))
    }

    #[test]
    fn authoring_and_run_levels_are_independent_and_source_scoped() {
        let mut store = Store::open(":memory:".as_ref()).unwrap();
        let start =
            serde_json::from_value(json!({"op":"startWorkflow","source":source(),"inputs":{}}))
                .unwrap();
        let load = Operation::LoadWorkflow { source: source() };
        for author in [false, true] {
            for level in [Level::None, Level::Observe, Level::Operate, Level::Override] {
                let observe = level >= Level::Observe;
                let operate = level >= Level::Operate;
                let result = issue(&mut store, "builder", author, level);
                if !author && !observe {
                    assert!(result.is_err());
                    continue;
                }
                let grant = result.unwrap();
                assert_eq!(store.watch(0, Some(&grant.digest)).is_ok(), observe);
                assert_eq!(grant.can_operate(), operate);
                assert_eq!(grant.authorize(&grant.source, &start).is_ok(), operate);
                assert_eq!(grant.authorize(&grant.source, &load).is_ok(), author);
                for op in [&start, &load] {
                    assert!(grant.authorize("other", op).is_err());
                }
                assert!(
                    grant
                        .authorize(&grant.source, &Operation::Projects)
                        .is_err()
                );
            }
        }
    }

    #[test]
    fn replacement_revocation_and_reimport_invalidate_old_credentials() {
        let mut store = Store::open(":memory:".as_ref()).unwrap();
        let first = issue(&mut store, "ci.1", false, Level::Override).unwrap();
        let key = &first.source;
        for bad in ["", "two words", "é", &"x".repeat(65)] {
            assert!(issue(&mut store, bad, true, Level::Observe).is_err());
            assert!(store.grant(&first.digest).is_ok());
        }
        let second = issue(&mut store, "ci.1", false, Level::Observe).unwrap();
        assert!(store.grant(&first.digest).is_err());
        assert!(!second.can_operate());
        let sibling = issue(&mut store, &"x".repeat(64), false, Level::Operate).unwrap();
        store
            .access(
                key,
                Operation::Revoke {
                    source: source(),
                    label: "ci.1".into(),
                },
            )
            .unwrap();
        assert!(store.grant(&second.digest).is_err());
        assert!(store.grant(&sibling.digest).is_ok());
        store
            .access(key, Operation::Reimport { source: source() })
            .unwrap();
        assert!(store.grant(&sibling.digest).is_err());
        let fresh = issue(&mut store, "ci.1", false, Level::Override).unwrap();
        assert_eq!(fresh.generation, first.generation + 1);
    }

    #[test]
    fn override_and_watch_require_both_source_and_generation() {
        let mut store = Store::open(":memory:".as_ref()).unwrap();
        let grant = issue(&mut store, "owner", false, Level::Override).unwrap();
        let operator = issue(&mut store, "runner", false, Level::Operate).unwrap();
        for (id, file, generation) in [
            (1, "build.workflow.json", 0),
            (2, "other.workflow.json", 0),
            (3, "build.workflow.json", 1),
        ] {
            let mut src = source();
            src.file = file.into();
            let snap = crate::workflow::Snapshot {
                source: src,
                definition: json!({"steps":[]}),
                inputs: json!({}),
                files: Default::default(),
                children: Default::default(),
                revision: "test".into(),
            };
            let mut run = crate::Run::start(id, "host".into(), 100, 1);
            run.authorization = Some(crate::approval::Authorization::new(
                &snap,
                Policy::reset(generation),
                &Actor::Human,
            ));
            run.snapshot = Some(snap);
            let tx = store.transaction().unwrap();
            tx.execute(
                "INSERT INTO runs(id,state) VALUES (?,?)",
                (id, json!(run).to_string()),
            )
            .unwrap();
            Store::append_event(&tx, &json!({"runId":id})).unwrap();
            Store::append_event(&tx,&json!({"request":{"source":run.snapshot.as_ref().unwrap().source,"generation":generation}})).unwrap();
            tx.commit().unwrap();
            assert_eq!(grant.require_override(&store, id).is_ok(), id == 1);
            assert!(operator.require_override(&store, id).is_err());
        }
        let frame = store.watch(0, Some(&grant.digest)).unwrap();
        assert_eq!(frame["runs"].as_array().unwrap().len(), 1);
        assert_eq!(frame["runs"][0]["id"], 1);
        assert_eq!(
            frame["events"]
                .as_array()
                .unwrap()
                .iter()
                .map(|e| e["seq"].as_i64().unwrap())
                .collect::<Vec<_>>(),
            [1, 2]
        );
        assert_eq!(frame["cursor"], 6);
        assert_eq!(
            store.watch(6, Some(&grant.digest)).unwrap()["events"],
            json!([])
        );
    }
}
