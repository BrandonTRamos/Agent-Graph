mod webhooks;
pub(crate) use webhooks::listen;
mod poll;
mod rules;
use crate::{Service, Store, approval::Policy, now, workflow::Snapshot};
use anyhow::{Context, Result, ensure};
pub(crate) use rules::{map, workflow_finished};
use serde_json::{Value, json};

pub fn validate(def: &Value) -> Result<()> {
    rules::validate(def)?;
    for field in def["overlap"]["groupBy"].as_array().into_iter().flatten() {
        ensure!(
            def["inputs"]["properties"]
                .get(field.as_str().unwrap())
                .is_some(),
            "Unknown overlap input {field}"
        );
    }
    Ok(())
}

fn group(def: &Value, inputs: &Value) -> Vec<Option<Value>> {
    def["overlap"]["groupBy"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| inputs.get(f.as_str().unwrap()).cloned())
        .collect()
}

impl Store {
    pub(crate) fn check_retry_group(&self, id: i64) -> Result<()> {
        if let Some(snapshot) = self.load_run(id)?.snapshot
            && matches!(
                snapshot.definition["overlap"]["policy"].as_str(),
                Some("queue" | "skip" | "replace")
            )
        {
            ensure!(
                self.matching(&snapshot)?.iter().all(|other| *other == id),
                "A matching Run is active. Wait before retrying."
            );
        }
        Ok(())
    }

    fn matching(&self, snapshot: &Snapshot) -> Result<Vec<i64>> {
        let mut q = self.db().prepare(
            "SELECT id,state FROM runs WHERE json_extract(state,'$.status') IN ('running','paused')
             OR id IN (SELECT id FROM commands)",
        )?;
        let mut ids = vec![];
        let key = group(&snapshot.definition, &snapshot.inputs);
        for row in q.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
            let (id, data) = row?;
            let run: Value = serde_json::from_str(&data)?;
            if run["snapshot"]["source"] == json!(snapshot.source)
                && group(&snapshot.definition, &run["snapshot"]["inputs"]) == key
            {
                ids.push(id);
            }
        }
        Ok(ids)
    }
}

use crate::{
    Operation,
    authority::{Actor, Grant},
    workflow,
};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Serialize, Deserialize)]
struct Request {
    #[serde(default)]
    workspace: workflow::WorkspaceChoice,
    info: Value,
    inputs: Value,
    actor: String,
    digest: Option<String>,
    revision: Option<String>,
    subscription: Option<i64>,
}

fn pending(db: &Connection, id: i64) -> Result<Request> {
    let data: String = db.query_row("SELECT data FROM requests WHERE id=?", [id], |r| r.get(0))?;
    Ok(serde_json::from_str(&data)?)
}

fn enqueue(db: &Connection, request: &Request) -> Result<i64> {
    db.execute(
        "INSERT INTO requests(data) VALUES (?)",
        [serde_json::to_string(request)?],
    )?;
    let id = db.last_insert_rowid();
    let reason = match request.info["sourceKind"].as_str() {
        Some("schedule") => "Recurring interval due",
        Some("github") => "New GitHub event matched the filter",
        Some("workflow") => "Workflow outcome matched the filter",
        Some("webhook") => "Authenticated delivery matched the filter",
        Some("agent") => "Agent requested a Run",
        _ => "Desktop user requested a Run",
    };
    record(db, id, "requested", reason, None)?;
    Ok(id)
}

fn record(db: &Connection, id: i64, status: &str, reason: &str, run: Option<i64>) -> Result<Value> {
    let mut info = pending(db, id)?.info;
    info["id"] = json!(id);
    info["status"] = json!(status);
    info["reason"] = json!(reason);
    info["runId"] = json!(run);
    let event = json!({"at":now(),"kind":"trigger","request":info});
    Store::append_event(db, &event)?;
    Ok(json!({"request":info}))
}

pub(crate) fn finish(
    db: &Connection,
    id: i64,
    status: &str,
    reason: &str,
    run: Option<i64>,
) -> Result<Value> {
    let reply = record(db, id, status, reason, run)?;
    db.execute("DELETE FROM requests WHERE id=?", [id])?;
    Ok(reply)
}

impl Service {
    pub fn admit(
        &self,
        snapshot: Snapshot,
        actor: &Actor,
        grant: Option<&Grant>,
        trigger: Option<String>,
        workspace: workflow::WorkspaceChoice,
    ) -> Result<Value> {
        let _guard = self.admission.lock().unwrap();
        if snapshot.definition.get("overlap").is_none()
            && snapshot.definition.get("triggers").is_none()
        {
            return self.launch(snapshot, actor, None, workspace);
        }
        crate::execution::reject_credentials(&snapshot.inputs)?;
        let id = {
            let mut store = self.store.lock().unwrap();
            let tx = store.transaction()?;
            let id = enqueue(
                &tx,
                &Request {
                    info: json!({"trigger":trigger,"source":snapshot.source,"generation":Policy::load(&tx,&snapshot.key())?.generation,"sourceKind":if matches!(actor,Actor::Agent(_)){"agent"}else{"manual"}}),
                    subscription: None,
                    workspace,
                    actor: actor.label().into(),
                    inputs: snapshot.inputs.clone(),
                    revision: Some(snapshot.revision.clone()),
                    digest: grant.map(|g| g.digest.clone()),
                },
            )?;
            tx.commit()?;
            id
        };
        self.dispatch_request(id, Some(snapshot))
    }

    fn dispatch_request(&self, id: i64, snapshot: Option<Snapshot>) -> Result<Value> {
        let result = self.try_request(id, snapshot);
        if let Err(error) = result {
            let mut store = self.store.lock().unwrap();
            let tx = store.transaction()?;
            let reply = finish(&tx, id, "failed", &error.to_string(), None)?;
            tx.commit()?;
            Ok(reply)
        } else {
            result
        }
    }

    fn try_request(&self, id: i64, snapshot: Option<Snapshot>) -> Result<Value> {
        let request = pending(self.store.lock().unwrap().db(), id)?;
        let source: agent_graph_api::Source =
            serde_json::from_value(request.info["source"].clone())?;
        let key = serde_json::to_string(&source)?;
        {
            let store = self.store.lock().unwrap();
            ensure!(
                request.info["generation"] == Policy::load(store.db(), &key)?.generation,
                "Workflow reimported"
            );
            if let Some(digest) = &request.digest {
                store.grant(digest)?.authorize(
                    &key,
                    &Operation::StartWorkflow {
                        trigger: None,
                        mode: Default::default(),
                        branch: None,
                        retention_days: None,
                        source: source.clone(),
                        inputs: request.inputs.clone(),
                        revision: None,
                    },
                )?;
            }
        }
        let snapshot = match snapshot {
            Some(s) => s,
            None => workflow::capture(source, request.inputs, request.revision).map_err(|_| {
                anyhow::anyhow!("Check Workflow revision, required inputs and mapped types")
            })?,
        };
        if let Some(sub) = request.subscription {
            rules::check(self.store.lock().unwrap().db(), sub, &snapshot)?;
        }
        // Reconstruct the original caller even when draining a queued request
        // after restart. Automatic subscriptions also have grants.
        let actor = match request.info["sourceKind"].as_str() {
            Some("agent") => Actor::Agent(request.actor.clone()),
            Some("manual") => Actor::Human,
            _ => Actor::Trigger(request.actor.clone()),
        };
        // A terminal cancellation removes a Run from the active group, but
        // cannot confirm a mutation. Keep this dependency across restarts.
        let waiting = request.info["verifyRuns"].as_array();
        let policy = &snapshot.definition["overlap"]["policy"];
        ensure!(
            waiting.is_none() || policy == "replace",
            "Replacement policy changed while verifying work"
        );
        if policy != "parallel" && !policy.is_null() {
            let mut store = self.store.lock().unwrap();
            for prior in waiting.into_iter().flatten() {
                let mut run =
                    store.load_run(prior.as_i64().context("Invalid replacement dependency")?)?;
                ensure!(
                    run.status != crate::run::Status::Cancelled || !run.uncertain_effect(),
                    "Original Run cancelled with an unresolved operation. Inspect the external system before starting again."
                );
            }
            let active = store.matching(&snapshot)?;
            let previous = {
                let mut stmt = store
                    .db()
                    .prepare("SELECT id FROM requests WHERE id<? ORDER BY id")?;
                let mut previous = vec![];
                for row in stmt.query_map([id], |r| r.get::<_, i64>(0))? {
                    let prior = row?;
                    let p = pending(store.db(), prior)?;
                    if p.info["source"] == request.info["source"]
                        && group(&snapshot.definition, &p.inputs)
                            == group(&snapshot.definition, &snapshot.inputs)
                    {
                        previous.push(prior)
                    }
                }
                previous
            };
            if policy == "replace" && (!active.is_empty() || !previous.is_empty()) {
                let mut unresolved = false;
                for &run_id in &active {
                    let mut run = store.load_run(run_id)?;
                    if matches!(actor, Actor::Agent(_)) {
                        ensure!(
                            run.authorization
                                .as_ref()
                                .is_some_and(|auth| request.info["generation"] == auth.generation),
                            "Cannot replace a Run from a previous import"
                        );
                    }
                    if let Some(digest) = &request.digest {
                        ensure!(
                            store.grant(digest)?.permits(&run),
                            "Replacement needs Operate for the active Run"
                        );
                    }
                    unresolved |= run.uncertain_effect();
                }
                if unresolved {
                    let tx = store.transaction()?;
                    if request.info["verifyRuns"] != json!(active) {
                        tx.execute("UPDATE requests SET data=json_set(data,'$.info.verifyRuns',json(?)) WHERE id=?",(serde_json::to_string(&active)?,id))?;
                    }
                    for prior in previous {
                        finish(
                            &tx,
                            prior,
                            "skipped",
                            "Superseded by a newer replacement",
                            None,
                        )?;
                    }
                    let reply = if tx
                        .execute("UPDATE requests SET queued=1 WHERE id=? AND queued=0", [id])?
                        == 1
                    {
                        record(
                            &tx,
                            id,
                            "queued",
                            "Verify the external operation before replacing this Run",
                            None,
                        )?
                    } else {
                        Value::Null
                    };
                    tx.commit()?;
                    return Ok(reply);
                }
                for &run_id in &active {
                    if matches!(
                        store.load_run(run_id)?.status,
                        crate::run::Status::Running | crate::run::Status::Paused
                    ) {
                        let reply = store.intervene(
                            run_id,
                            Operation::Cancel { id: run_id },
                            &crate::authority::Actor::Trigger(request.actor.clone()),
                        )?;
                        ensure!(
                            reply.get("run").is_some(),
                            "Cannot safely cancel active Run"
                        );
                    }
                }
                let tx = store.transaction()?;
                for &prior in &previous {
                    finish(
                        &tx,
                        prior,
                        "skipped",
                        "Superseded by a newer replacement",
                        None,
                    )?;
                }
                tx.commit()?;
                // Cancellation commits before the worker stops. Keep the request
                // queued until its command claim is gone, including after restart.
                if store.matching(&snapshot)?.is_empty() {
                    drop(store);
                    return self.launch(snapshot, &actor, Some(id), request.workspace);
                }
            }
            if !active.is_empty() || !previous.is_empty() {
                let tx = store.transaction()?;
                let reason = active.first().map_or_else(
                    || "Earlier request pending".into(),
                    |id| format!("Matching Run {id} is active or stopping"),
                );
                let reply = if policy == "skip" {
                    finish(&tx, id, "skipped", &reason, None)?
                } else if tx
                    .execute("UPDATE requests SET queued=1 WHERE id=? AND queued=0", [id])?
                    == 1
                {
                    record(&tx, id, "queued", &reason, None)?
                } else {
                    Value::Null
                };
                tx.commit()?;
                return Ok(reply);
            }
        }
        self.launch(snapshot, &actor, Some(id), request.workspace)
    }

    fn drain_requests(self: &Arc<Self>) -> Result<()> {
        let _read = self.permissions.read().unwrap();
        let _guard = self.admission.lock().unwrap();
        self.schedules()?;
        self.poll_repositories()?;
        let ids = {
            let store = self.store.lock().unwrap();
            let mut q = store.db().prepare("SELECT id FROM requests ORDER BY id")?;
            q.query_map([], |r| r.get::<_, i64>(0))?
                .collect::<Result<Vec<_>, _>>()?
        };
        for id in ids {
            if !self.dispatch_request(id, None)?.is_null() {
                self.changes.send_replace(());
                self.reschedule.notify_one();
            }
        }
        Ok(())
    }

    pub async fn triggers(self: Arc<Self>) {
        let mut changes = self.changes.subscribe();
        loop {
            let service = self.clone();
            if !matches!(
                tokio::task::spawn_blocking(move || service.drain_requests()).await,
                Ok(Ok(()))
            ) {
                eprintln!("Unable to process Triggers. Check service storage.")
            }
            let due: Option<i64> = self
                .store
                .lock()
                .unwrap()
                .db()
                .query_row("SELECT min(due) FROM subscriptions", [], |r| r.get(0))
                .unwrap_or(None);
            let delay = due.map_or(30000, |d| (d - now()).clamp(10, 30000)) as u64;
            tokio::select! {
                _=changes.changed()=>{},
                _=tokio::time::sleep(std::time::Duration::from_millis(delay))=>{}
            }
        }
    }
}
