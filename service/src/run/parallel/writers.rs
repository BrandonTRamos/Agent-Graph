use super::{Batch, Branch, BranchState};
use crate::{
    Service, Store, execution, now, provider,
    run::{
        Run, Status,
        agent::ToolContext,
        external::{External, Failure, Kind},
    },
    workspace::Workspace,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[derive(PartialEq)]
pub(super) enum IntegrationStatus {
    #[default]
    Queued,
    Merging,
    Resolving,
    Validating,
    Publishing,
    Paused,
    Integrated,
}
#[derive(Default, Serialize, Deserialize)]
pub(super) struct Integration {
    pub status: IntegrationStatus,
    attempts: u64,
    workspace: Option<Workspace>,
    validation: Option<Value>,
    head: Option<String>,
    error: Option<String>,
}

impl Run {
    pub(super) fn batch_mut(&mut self) -> Result<&mut Batch> {
        let mut step = &mut self.steps[self.current];
        while let Some(child) = step.iterations.last_mut() {
            step = &mut child.steps[child.current];
        }
        step.parallel.as_mut().context("Missing Parallel Branches")
    }

    pub(in crate::run) fn complete_batch(
        &mut self,
        error: Option<anyhow::Error>,
        events: &mut Vec<Value>,
    ) -> Result<()> {
        let batch = self.batch_mut()?;
        batch.dispatch = false;
        for f in batch.workers.drain(..) {
            let a = batch.branches[f.index].leaf();
            if a.outputs.is_none() && a.error.is_none() {
                let failure = if a
                    .external
                    .as_ref()
                    .is_some_and(|e| e.kind == Kind::LocalSession)
                {
                    Failure::Unsupported
                } else {
                    Failure::Interrupted
                };
                a.error = Some(failure.to_string());
                a.external
                    .get_or_insert_with(|| External::new(Kind::Command))
                    .failure = Some(failure);
            }
        }
        if let Some(error) = error {
            if let Some(join) = &mut batch.integration {
                join.status = IntegrationStatus::Paused;
                join.error = Some(error.to_string());
                self.status = Status::Paused;
                let mut event = self.work_event("integrationPaused", now());
                event["reason"] = json!(error.to_string());
                events.push(event);
            } else {
                for branch in batch.branches.iter_mut().filter(|b| b.agent_pending()) {
                    let attempt = branch.steps[branch.current].attempts.last_mut().unwrap();
                    attempt.error = Some(error.to_string());
                    if matches!(error.downcast_ref::<Failure>(), Some(Failure::Interrupted)) {
                        let mut session = External::new(Kind::LocalSession);
                        session.failure = Some(Failure::Interrupted);
                        attempt.external = Some(session);
                    }
                }
            }
        }
        Ok(())
    }
}

impl Batch {
    // A batch can finish independent siblings before reporting the interruption.
    pub(in crate::run) fn failure(&self) -> Option<Failure> {
        self.branches
            .iter()
            .filter(|b| b.status == BranchState::Failed)
            .find_map(|b| {
                b.steps[b.current]
                    .attempts
                    .last()?
                    .external
                    .as_ref()?
                    .failure
            })
    }
}

impl Branch {
    fn agent_pending(&self) -> bool {
        self.status == BranchState::Running
            && self.steps[self.current]
                .attempts
                .last()
                .is_some_and(|a| a.prompt.is_some() && a.outputs.is_none() && a.error.is_none())
    }
}

impl Service {
    // A Run has one durable command claim. Checkpoint each private checkout
    // before dispatch and record each result independently under that claim.
    fn checkpoint(
        &self,
        id: i64,
        kind: &str,
        update: impl FnOnce(&mut Batch, &mut Value),
    ) -> Result<()> {
        let mut store = self.store.lock().unwrap();
        let mut run = store.load_run(id)?;
        ensure!(
            matches!(run.status, Status::Running | Status::Paused),
            "Batch cancelled"
        );
        if matches!(
            kind,
            "resolutionStarted" | "validationStarted" | "integrationPublishing"
        ) {
            ensure!(
                run.status == Status::Running,
                "Integration paused. Resume to recheck the combined changes."
            );
        }
        let mut event = run.work_event(kind, now());
        update(run.batch_mut()?, &mut event);
        let tx = store.transaction()?;
        Store::save(&tx, &run, vec![event])?;
        tx.commit()?;
        self.changes.send_replace(());
        Ok(())
    }

    pub(in crate::run) fn execute_batch(
        &self,
        run: &Run,
        invocation: &Run,
        config: &Value,
    ) -> Result<()> {
        let parent = run
            .workspace
            .as_ref()
            .context("Parallel agents need a registered Project")?;
        let batch = invocation.steps[invocation.current]
            .parallel
            .as_ref()
            .unwrap();
        if !batch.workers.is_empty() {
            return self.execute_calls(run.id, &batch.workers);
        }
        let base = parent.clean_head()?;
        // A stop can land after the fast-forward but before the integrated
        // event. Only acknowledge the exact commit whose validation passed.
        if let Some(join) = &batch.integration
            && join.head.as_ref() == Some(&base)
            && join.validation.as_ref().is_some_and(|v| v["exitCode"] == 0)
            && join.workspace.as_ref().is_some_and(|ws| ws.base != base)
        {
            return self.record_integration(run.id, &base);
        }
        ensure!(
            batch
                .branches
                .iter()
                .filter_map(|b| b.workspace.as_ref())
                .all(|w| w.base == base),
            "Run branch changed during parallel execution"
        );
        if let Some(join) = &batch.integration {
            return self.integrate(run, batch, join, parent, &base, &config["integration"]);
        }
        let mut history = None;
        let mut jobs = Vec::new();
        for (index, branch) in batch
            .branches
            .iter()
            .enumerate()
            .filter(|(_, b)| b.agent_pending())
        {
            let path = crate::workflow::parallel::path(config, &config["branches"][index]);
            let step = &path["steps"][branch.current];
            let workspace = if let Some(ws) = &branch.workspace {
                ws.clone()
            } else if path["steps"]
                .as_array()
                .unwrap()
                .iter()
                .any(|s| s["profile"] == "developer")
            {
                if history.is_none() {
                    history = Some(execution::history(parent, &base)?);
                }
                let (ws, guard) = parent.fork(&base, history.as_ref().unwrap())?;
                self.checkpoint(run.id, "branchWorkspace", |b, event| {
                    b.branches[index].workspace = Some(ws.clone());
                    event["branchId"] = json!(branch.id);
                    event["workspace"] = json!(ws);
                })?;
                let _ = guard.keep();
                ws
            } else {
                parent.clone()
            };
            jobs.push((index, branch, step, workspace));
        }
        // Bound host thread use even with a large user-supplied concurrency.
        for group in jobs.chunks(8) {
            std::thread::scope(|scope| -> Result<()> {
                let mut handles = vec![];
                for &(index, branch, step, ref ws) in group {
                    handles.push(std::thread::Builder::new().spawn_scoped(scope, move || {
                        self.run_branch(run, index, branch, step, ws)
                    })?);
                }
                for handle in handles {
                    handle
                        .join()
                        .map_err(|_| anyhow::anyhow!("Branch worker stopped"))??;
                }
                Ok(())
            })?;
        }
        Ok(())
    }

    fn run_branch(
        &self,
        run: &Run,
        index: usize,
        branch: &Branch,
        step: &Value,
        ws: &Workspace,
    ) -> Result<()> {
        let attempt = branch.steps[branch.current].attempts.last().unwrap();
        let labels =
            json!({"branchId":branch.id,"branchStepId":step["id"],"branchAttempt":attempt.number});
        let host = ToolContext {
            service: self,
            run,
            profile: &step["profile"],
            scope: Some(labels.clone()),
            workspace: ws,
            reviewer: None,
        };
        let result = ws
            .verify()
            .and_then(|_| provider::execute(&host, step, attempt.prompt.as_deref().unwrap(), None));
        self.checkpoint(
            run.id,
            if result.is_ok() {
                "agentResult"
            } else {
                "sessionFinished"
            },
            |b, event| {
                event
                    .as_object_mut()
                    .unwrap()
                    .extend(labels.as_object().unwrap().clone());
                let a = b.branches[index].steps[branch.current]
                    .attempts
                    .last_mut()
                    .unwrap();
                match result {
                    Ok(value) => {
                        event["result"] = value.clone();
                        a.outputs = Some(value);
                    }
                    Err(error) => a.error = Some(error.to_string()),
                }
            },
        )
    }

    fn integrate(
        &self,
        run: &Run,
        batch: &Batch,
        join: &Integration,
        parent: &Workspace,
        base: &str,
        config: &Value,
    ) -> Result<()> {
        let candidate = if let Some(ws) = &join.workspace {
            ws.clone()
        } else {
            let (ws, guard) = parent.fork(base, &execution::history(parent, base)?)?;
            self.checkpoint(run.id, "integrationStarted", |b, event| {
                let join = b.integration.as_mut().unwrap();
                join.workspace = Some(ws.clone());
                join.status = IntegrationStatus::Merging;
                event["workspace"] = json!(ws);
            })?;
            let _ = guard.keep();
            ws
        };
        let manual = json!("manual");
        let resolver = config
            .get("resolver")
            .or_else(|| {
                crate::workflow::parallel::agents(run.pending_work()?.1)
                    .find(|s| s["profile"] == "developer")
                    .map(|s| &s["agent"])
            })
            .unwrap_or(&manual);
        let limit = if resolver == "manual" {
            0
        } else {
            config["maxAttempts"].as_f64().unwrap_or(2.) as u64
        };
        let mut attempts = join.attempts;
        let mut heads = Vec::new();
        for writer in batch.branches.iter().filter_map(|b| b.workspace.as_ref()) {
            let head = writer.clean_head()?;
            let pack = execution::candidate_pack(writer, &head, base, base)?;
            execution::import_pack(&candidate, &pack)?;
            if let Err(error) = candidate.update_git(&["merge", "--no-edit", &head]) {
                if execution::inspect_git(&candidate, &["rev-parse", "--verify", "MERGE_HEAD"])
                    .as_deref()
                    .ok()
                    != Some(head.as_str())
                {
                    return Err(error);
                }
                let prompt = "Resolve the integration conflict in this Workspace. Preserve both branches' changes. Stage the resolution and commit the merge. Report the result as answer.";
                while candidate.git_busy()? {
                    ensure!(
                        attempts < limit,
                        "Conflict unresolved. Resolve and commit the merge in the integration Workspace, then resume."
                    );
                    attempts += 1;
                    self.resolve(run, &candidate, resolver, attempts, prompt)?;
                }
            }
            heads.push(head);
        }
        let head = loop {
            let head = candidate.clean_head()?;
            for writer_head in &heads {
                execution::inspect_git(
                    &candidate,
                    &["merge-base", "--is-ancestor", writer_head, &head],
                )
                .context("Resolution must include all writer commits")?;
            }
            let (test, _guard) = candidate.fork(&head, &execution::history(&candidate, &head)?)?;
            self.checkpoint(run.id, "validationStarted", |b, event| {
                let join = b.integration.as_mut().unwrap();
                join.error = None;
                join.validation = None;
                join.status = IntegrationStatus::Validating;
                join.head = Some(head.clone());
                event["head"] = json!(head);
            })?;
            let outcome = execution::run(
                &test,
                &json!("developer"),
                &config["validation"],
                None,
                |chunk| self.check_work(run.id, chunk, run),
            )?;
            self.checkpoint(run.id, "validationFinished", |b, event| {
                b.integration.as_mut().unwrap().validation = Some(outcome.clone());
                event["result"] = outcome.clone();
            })?;
            if outcome["exitCode"] == 0 {
                break head;
            }
            ensure!(
                attempts < limit,
                "Validation failed. Repair and commit in the integration Workspace, then resume."
            );
            attempts += 1;
            let prompt = format!(
                "Repair the combined changes and commit the fix. Validation failed in a disposable copy. Run the same check and report the result as answer. Command: {}. Result: {}",
                config["validation"], outcome
            );
            self.resolve(run, &candidate, resolver, attempts, &prompt)?;
        };
        let pack = execution::candidate_pack(&candidate, &head, base, base)?;
        ensure!(
            parent.clean_head()? == base,
            "Run branch changed before integration"
        );
        self.check_work(run.id, None, run)?;
        execution::import_pack(parent, &pack)?;
        self.checkpoint(run.id, "integrationPublishing", |b, event| {
            b.integration.as_mut().unwrap().status = IntegrationStatus::Publishing;
            event["head"] = json!(head);
        })?;
        parent.update_git(&["merge", "--ff-only", &head])?;
        ensure!(
            parent.clean_head()? == head,
            "Unexpected Run branch after integration"
        );
        self.record_integration(run.id, &head)
    }

    fn record_integration(&self, id: i64, head: &str) -> Result<()> {
        self.checkpoint(id, "integrated", |b, event| {
            let join = b.integration.as_mut().unwrap();
            join.status = IntegrationStatus::Integrated;
            join.error = None;
            event["head"] = json!(head);
        })
    }

    fn resolve(
        &self,
        run: &Run,
        ws: &Workspace,
        resolver: &Value,
        attempt: u64,
        prompt: &str,
    ) -> Result<()> {
        let step = json!({"agent":resolver,"profile":"developer","outputs":{"type":"object","properties":{"answer":{"type":"string"}},"required":["answer"]}});
        self.checkpoint(run.id, "resolutionStarted", |b, event| {
            let join = b.integration.as_mut().unwrap();
            join.attempts = attempt;
            join.status = IntegrationStatus::Resolving;
            event["resolutionAttempt"] = json!(attempt);
            event["prompt"] = json!(prompt);
        })?;
        let host = ToolContext {
            service: self,
            run,
            profile: &step["profile"],
            scope: Some(json!({"resolutionAttempt":attempt})),
            workspace: ws,
            reviewer: None,
        };
        let output = provider::execute(&host, &step, prompt, None)?;
        self.checkpoint(run.id, "resolutionFinished", |_, event| {
            event["resolutionAttempt"] = json!(attempt);
            event["result"] = output;
        })
    }
}

impl Run {
    pub(crate) fn parallel_workspaces(&mut self) -> Vec<&mut Workspace> {
        let mut workspaces = Vec::new();
        for step in &mut self.steps {
            if let Some(batch) = &mut step.parallel {
                workspaces.extend(
                    batch
                        .branches
                        .iter_mut()
                        .filter_map(|b| b.workspace.as_mut()),
                );
                workspaces.extend(
                    batch
                        .integration
                        .iter_mut()
                        .filter_map(|i| i.workspace.as_mut()),
                );
            }
            for child in &mut step.iterations {
                workspaces.extend(child.parallel_workspaces());
            }
        }
        workspaces.retain(|w| !w.cleaned);
        workspaces
    }
}

impl Service {
    // Resolve the active path before executing a nested Step. Only the
    // worker's local view changes. The durable parent retains its own checkout.
    pub(in crate::run) fn dispatch_workspace(&self, run: &Run) -> Result<Option<Workspace>> {
        let mut workspace = run.workspace.clone();
        let mut node = run;
        let Some(mut snapshot) = run.snapshot.as_ref() else {
            return Ok(workspace);
        };
        let mut depth = 0;
        while let Some(child) = node.steps[node.current].iterations.last() {
            let step = &node.steps[node.current];
            if let Some(batch) = &step.parallel
                && let Some(focus) = &batch.focus
            {
                let branch = &batch.branches[focus.index];
                let config = &snapshot.definition["steps"][node.current]["parallel"];
                let path =
                    crate::workflow::parallel::path(config, &config["branches"][focus.index]);
                let writes = path["steps"].as_array().unwrap().iter().any(|s| {
                    s["profile"] == "developer"
                        || (s.get("subworkflow").is_some()
                            && snapshot.children
                                [&crate::workflow::parallel::key(&step.id, path, s)]
                                .has_executable_where(|v| {
                                    v["profile"] == "developer"
                                        || v["profile"]["workspace"] == "write"
                                }))
                });
                if let Some(ws) = &branch.workspace {
                    workspace = Some(ws.clone());
                } else if writes {
                    let parent = workspace
                        .as_ref()
                        .context("Parallel writers require a Project")?;
                    let base = parent.clean_head()?;
                    let (ws, guard) = parent.fork(&base, &execution::history(parent, &base)?)?;
                    let mut store = self.store.lock().unwrap();
                    let mut latest = store.load_run(run.id)?;
                    ensure!(
                        matches!(latest.status, Status::Running | Status::Paused),
                        "Run cancelled"
                    );
                    let mut active = &mut latest;
                    for _ in 0..depth {
                        active = active.steps[active.current]
                            .iterations
                            .last_mut()
                            .context("Missing invocation")?;
                    }
                    let b = active.steps[active.current]
                        .parallel
                        .as_mut()
                        .context("Missing Parallel Branch")?;
                    b.branches[focus.index].workspace = Some(ws.clone());
                    let mut event = run.work_event("branchWorkspace", now());
                    event["workspace"] = json!(ws);
                    let tx = store.transaction()?;
                    Store::save(&tx, &latest, vec![event])?;
                    tx.commit()?;
                    let _ = guard.keep();
                    self.changes.send_replace(());
                    workspace = Some(ws);
                }
            }
            snapshot = &snapshot.children[step.call_key()];
            node = child;
            depth += 1;
        }
        Ok(workspace)
    }
}
