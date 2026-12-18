use super::{
    Run, Status,
    deployment::{self, Completion, State},
    external::{Action, External, Failure, Kind},
};
use crate::{Service, Store, execution, github::GithubAction, now, workflow::StepKind};
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::sync::Arc;

impl Run {
    // Include every call and Iteration. Identity is stable across a worker
    // restart and distinct for a fresh Attempt even with a frozen clock.
    pub(crate) fn operation_key(&self) -> String {
        let scope = json!([
            self.coordinator,
            self.started_at,
            self.work_event("operation", 0)
        ]);
        crate::digest(scope.to_string().as_bytes())
    }

    // Only the root stores the frozen tree. Traverse it alongside the active
    // invocations so a command always uses its own definition and approval.
    pub(super) fn pending_work(&self) -> Option<(&Run, &Value, &super::Snapshot)> {
        let mut run = self;
        let mut snapshot = self.snapshot.as_ref()?;
        loop {
            let step = &run.steps[run.current];
            let attempt = step.attempts.last()?;
            if attempt.status != Status::Running
                || attempt.error.is_some()
                || attempt.outputs.is_some()
            {
                return None;
            }
            if let Some(child) = step.iterations.last() {
                snapshot = snapshot.children.get(&step.id)?;
                run = child;
            } else {
                let def = &snapshot.definition["steps"][run.current];
                return (attempt.external.is_some()
                    || crate::workflow::executable(def)
                    || step.parallel.as_ref().is_some_and(|b| b.dispatch))
                .then_some((run, def, snapshot));
            }
        }
    }

    pub(super) fn current_attempt(&self) -> &super::Attempt {
        self.steps[self.current]
            .attempts
            .last()
            .expect("Dispatched Step has an Attempt")
    }

    fn operation(&self) -> &External {
        // Commands persisted before recovery support did not record a kind.
        const LEGACY: External = External::new(Kind::Command);
        self.current_attempt().external.as_ref().unwrap_or(&LEGACY)
    }

    fn recover_operation(&mut self) -> Value {
        let mut event = self.work_event("operationRecovered", now());
        event["key"] = json!(self.operation_key());
        let op = self
            .active_attempt_mut()
            .unwrap()
            .external
            .as_mut()
            .unwrap();
        match op.kind {
            Kind::Write => {
                op.action = Action::Verify;
                event["kind"] = json!("verifyingWrite");
            }
            Kind::Session => {
                op.action = Action::Reattach;
                event["kind"] = json!("reattachingSession");
            }
            Kind::Read | Kind::Journal => {}
            Kind::Command | Kind::LocalSession => {
                unreachable!("Interrupted commands require inspection")
            }
        }
        event
    }

    pub(crate) fn work_pending(&self) -> bool {
        self.pending_work().is_some()
    }

    pub(super) fn work_event(&self, kind: &str, at: i64) -> Value {
        let mut event = self.event(kind, at);
        let mut step = &self.steps[self.current];
        let mut snapshot = self.snapshot.as_ref().unwrap();
        let mut path = Vec::new();
        while let Some(child) = step.iterations.last()
            && let Some(body) = snapshot.children.get(&step.id)
        {
            snapshot = body;
            let inner = &child.steps[child.current];
            path.push(
                json!({"iteration":step.iterations.len(),"file":snapshot.source.file,
                "stepId":inner.id,"attempt":inner.attempts.len()}),
            );
            step = inner;
        }
        if !path.is_empty() {
            event["callPath"] = json!(path);
        }
        event
    }
}

impl Store {
    pub(crate) fn has_work(&self, id: i64) -> Result<bool> {
        Ok(self.db().query_row(
            "SELECT EXISTS(SELECT 1 FROM commands WHERE id=?)",
            [id],
            |r| r.get(0),
        )?)
    }
    pub fn recover_work(&mut self) -> Result<()> {
        let ids = self
            .db()
            .prepare("SELECT id FROM commands WHERE claimed=1")?
            .query_map([], |r| r.get(0))?
            .collect::<Result<Vec<i64>, _>>()?;
        for id in ids {
            let mut run = self.load_run(id)?;
            if run
                .pending_work()
                .is_some_and(|(_, def, _)| def.get("github").is_some())
                || run.work_pending()
                    && run
                        .active_attempt_mut()
                        .is_some_and(|a| a.deployment.is_some())
            {
                // Deployment records and GitHub write intents allow safe reconciliation.
                self.db()
                    .execute("UPDATE commands SET claimed=0 WHERE id=?", [id])?;
                continue;
            }
            if let Some((invocation, _, _)) = run.pending_work()
                && !matches!(
                    invocation.operation().kind,
                    Kind::Command | Kind::LocalSession
                )
            {
                let event = run.recover_operation();
                let tx = self.transaction()?;
                tx.execute("UPDATE commands SET claimed=0 WHERE id=?", [id])?;
                Self::save(&tx, &run, vec![event])?;
                tx.commit()?;
                continue;
            }
            if run
                .pending_work()
                .is_some_and(|(_, s, _)| s.get("agent").is_some())
            {
                let error = Err(Failure::Unsupported).context(
                    "Session interrupted. This Host cannot safely reattach the terminated provider session. Inspect the retained Workspace.",
                );
                self.finish_work(id, error)?;
            } else {
                self.finish_work(id, Err(Failure::Interrupted.into()))?;
            }
        }
        Ok(())
    }

    fn finish_work(&mut self, id: i64, result: Result<Completion>) -> Result<()> {
        let mut run = self.load_run(id)?;
        let tx = self.transaction()?;
        tx.execute("DELETE FROM commands WHERE id=?", [id])?;
        tx.execute("DELETE FROM session_input WHERE id=?", [id])?;
        if let Some((invocation, step, _)) = run.pending_work() {
            let kind = StepKind::of(step);
            if kind == StepKind::Parallel {
                let mut events = Vec::new();
                run.complete_batch(result.err(), &mut events)?;
                run.advance_graph(&tx, None, now(), &mut events);
                Self::save(&tx, &run, events)?;
                tx.commit()?;
                return Ok(());
            }
            let op = invocation.operation();
            let simulated = matches!(kind, StepKind::Data | StepKind::Wait);
            let Some(result) = op.outcome(result, &step["outputs"]) else {
                let event = run.recover_operation();
                Self::save(&tx, &run, vec![event])?;
                tx.commit()?;
                return Ok(());
            };
            let at = now();
            let mut event = run.work_event(
                match kind {
                    StepKind::Review => "reviewFinished",
                    StepKind::Agent => "sessionFinished",
                    StepKind::Github => "githubFinished",
                    StepKind::Script => "scriptFinished",
                    StepKind::Command => "commandFinished",
                    _ => match op.action {
                        Action::Verify if result.is_ok() => "writeConfirmed",
                        Action::Reattach if result.is_ok() => "sessionReattached",
                        _ => "operationFinished",
                    },
                },
                at,
            );
            if simulated {
                event["key"] = json!(run.operation_key());
            }
            let github = GithubAction::parse(&step["github"]).ok();
            let error = match &result {
                Ok(Completion::Output(out))
                    if matches!(github,Some(GithubAction::VerifyDeployment | GithubAction::VerifyRelease)) && out["status"] != "succeeded" =>
                {
                    Some(match out["status"].as_str() {
                        Some("failed") => "Deployment failed. Inspect the Actions run before retrying verification.",
                        Some("timedOut") => "Deployment verification timed out. Check the environment and retry verification.",
                        _ => "Deployment outcome unknown. Inspect the deployment and Actions revision before retrying verification.",
                    }.into())
                }
                Ok(Completion::Output(out))
                    if github==Some(GithubAction::Merge) && out["status"] != "merged" =>
                {
                    Some(
                        "Merge blocked. Inspect the reviewed revision, required checks and GitHub reviews."
                            .into(),
                    )
                }
                Ok(Completion::Output(out)) if kind==StepKind::Command => command_failure(out),
                _ => None,
            };
            let a = run.active_attempt_mut().unwrap();
            if let Some(session) = a.session.as_mut() {
                session["actions"] = json!([]);
            }
            if let Some(d) = &mut a.deployment {
                event["operation"] = d.operation.clone();
                match &result {
                    Ok(Completion::Output(_)) => {
                        d.status = State::Succeeded;
                        event["kind"] = json!("deploymentVerified");
                    }
                    Ok(Completion::DeploymentFailed) => {
                        d.status = State::Failed;
                        event["kind"] = json!("deploymentFailed");
                    }
                    Err(error)
                        if matches!(error.downcast_ref::<Failure>(), Some(Failure::Absent)) =>
                    {
                        d.status = State::Absent;
                        event["kind"] = json!("deploymentAbsent");
                    }
                    Err(_) => {
                        // Any interruption after recording intent could hide a successful write.
                        // Do not route, consume the payload or create another Attempt.
                        d.status = State::Unknown;
                        a.external = Some(External {
                            kind: Kind::Write,
                            action: Action::Verify,
                            failure: None,
                        });
                        a.status = Status::Paused;
                        a.recovery =
                            Some(json!({"category":"unknown","nextAction":deployment::UNKNOWN}));
                        event["recovery"] = json!(a.recovery);
                        a.output = Some(deployment::UNKNOWN.into());
                        event["kind"] = json!("deploymentUnknown");
                        event["reason"] = json!(deployment::UNKNOWN);
                        run.status = Status::Paused;
                        Self::save(&tx, &run, vec![event])?;
                        tx.commit()?;
                        return Ok(());
                    }
                }
            }
            record_result(a, kind, result, error, &mut event);
            let mut events = vec![event];
            run.advance_graph(&tx, None, at, &mut events);
            Self::save(&tx, &run, events)?;
        }
        tx.commit()?;
        Ok(())
    }
}

impl Service {
    // Only dispatch after the transaction recording the Attempt has committed.
    pub fn dispatch_work(self: &Arc<Self>) -> Result<()> {
        let ids = self.store.lock().unwrap().claim_work()?;
        for id in ids {
            let service = self.clone();
            tokio::task::spawn_blocking(move || {
                let result = service.execute(id);
                if service
                    .store
                    .lock()
                    .unwrap()
                    .finish_work(id, result)
                    .is_err()
                {
                    eprintln!("Unable to record Step outcome. Check service storage.");
                }
                service.workers_finished.notify_all();
                service.changes.send_replace(());
                service.reschedule.notify_one();
            });
        }
        Ok(())
    }

    fn execute(&self, id: i64) -> Result<Completion> {
        let run = self.store.lock().unwrap().load_run(id)?;
        let (_, step, _) = run.pending_work().context("Work unavailable")?;
        let writer = step["profile"] == "developer"
            && (step.get("agent").is_some() || step.get("command").is_some());
        let before = run
            .workspace
            .as_ref()
            .filter(|_| writer)
            .and_then(|ws| execution::inspect_git(ws, &["rev-parse", "--verify", "HEAD"]).ok());
        let declared = before
            .as_ref()
            .and_then(|_| run.workspace.as_ref()?.output_roots(&step["command"]));
        let started = now();
        let result = self.execute_step(id, &run);
        let ended = now();
        if let (Some(head), Some(ws)) = (before, &run.workspace) {
            let captured = declared.and_then(|(roots, changed)| {
                let Completion::Output(out) = result.as_ref().ok()? else {
                    return None;
                };
                if out["timedOut"] != false || !out["exitCode"].is_number() {
                    return None;
                }
                let digests = execution::output_fingerprints(
                    ws,
                    &roots,
                    false,
                    Some((&changed, started, ended)),
                )
                .ok()?;
                Some(roots.into_iter().zip(digests))
            });
            // Never copy file contents into history. Collect a bounded, filtered
            // Git summary in the read-only sandbox, even on command failure.
            let diff = execution::inspect_git(
                ws,
                &[
                    "diff",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--stat",
                    &head,
                    "--",
                ],
            )
            .ok();
            // Keep file-level evidence when it fits. Large dependency trees
            // can still yield a directory summary. Neither authorizes cleanup.
            let artifacts =
                execution::inspect_git(ws, &["status", "--porcelain", "--ignored", "-uall"])
                    .or_else(|_| {
                        execution::inspect_git(
                            ws,
                            &["status", "--porcelain", "--ignored", "-unormal"],
                        )
                    })
                    .ok();
            let mut store = self.store.lock().unwrap();
            let mut latest = store.load_run(id)?;
            if latest.work_pending() {
                if let Some(entries) = captured {
                    latest
                        .workspace
                        .as_mut()
                        .unwrap()
                        .output_manifest
                        .extend(entries);
                }
                let mut event = run.work_event("workspaceChanges", now());
                event["diff"] = json!(diff);
                event["artifacts"] = json!(artifacts);
                event["head"] = json!(head);
                let a = latest
                    .active_attempt_mut()
                    .context("Missing active Attempt")?;
                a.diff = diff;
                a.artifacts = artifacts;
                let tx = store.transaction()?;
                Store::save(&tx, &latest, vec![event])?;
                tx.commit()?;
            }
        }
        result
    }

    fn execute_step(&self, id: i64, run: &Run) -> Result<Completion> {
        let (invocation, step, snapshot) = run.pending_work().context("Work unavailable")?;
        let attempt = invocation.current_attempt();
        let op = invocation.operation();
        let kind = StepKind::of(step);
        match op.action {
            Action::Execute => anyhow::ensure!(
                attempt.deployment.is_none(),
                "Deployment already dispatched"
            ),
            Action::Verify if attempt.deployment.is_some() => {
                let record = attempt.deployment.as_ref().context("Missing deployment")?;
                let inputs = &attempt
                    .resources
                    .as_ref()
                    .context("Missing deployment inputs")?["inputs"];
                let target = step["typescript"]["target"]
                    .as_str()
                    .context("Missing deployment target")?;
                return deployment::Broker::open(target, snapshot, step, inputs)?
                    .send(record, false, self, id);
            }
            Action::Verify | Action::Reattach => {
                return op
                    .execute(run, attempt.prompt.as_deref())
                    .map(Completion::Output);
            }
        }
        if kind == StepKind::Parallel {
            let config = &step["parallel"];
            self.execute_batch(run, invocation, config)?;
            return Ok(Completion::Output(Value::Null));
        }
        if kind == StepKind::Script {
            let config = &step["typescript"];
            let inputs = &attempt.resources.as_ref().unwrap()["inputs"];
            crate::workflow::instance(&config["inputSchema"], inputs)
                .map_err(|_| anyhow::anyhow!("Invalid TypeScript inputs. Check input mappings."))?;
            execution::reject_credentials(inputs)?;
            let broker = config["target"]
                .as_str()
                .map(|target| deployment::Broker::open(target, snapshot, step, inputs))
                .transpose()?;
            let source =
                crate::workflow::script(step, &snapshot.files).context("Missing script")?;
            let result =
                execution::script(source, inputs, config, || self.check_work(id, None, run))?;
            execution::reject_credentials(&result)?;
            crate::workflow::instance(&step["outputs"], &result).map_err(|_| {
                anyhow::anyhow!("Invalid TypeScript result. Check the output schema.")
            })?;
            if let Some(broker) = broker {
                let record = self.store.lock().unwrap().record_deployment(
                    id,
                    result,
                    config["target"].clone(),
                    inputs["revision"].clone(),
                )?;
                self.changes.send_replace(());
                return broker.send(&record, true, self, id);
            }
            return Ok(Completion::Output(result));
        }
        if matches!(kind, StepKind::Data | StepKind::Wait) {
            return invocation
                .operation()
                .execute(run, attempt.prompt.as_deref())
                .map(Completion::Output);
        }
        let ws = run
            .workspace
            .as_ref()
            .context("Register the repository and start a Project Workflow to execute this Step")?;

        if kind == StepKind::Github {
            let args = attempt
                .resources
                .as_ref()
                .context("Missing GitHub operation")?;
            let mut event = run.work_event("github", 0);
            // Attempts share a remote identity. Loop Iterations do not.
            event.as_object_mut().unwrap().remove("attempt");
            for call in event["callPath"].as_array_mut().into_iter().flatten() {
                call.as_object_mut().unwrap().remove("attempt");
            }
            let identity = crate::digest(&serde_json::to_vec(&(event, &ws.path))?);
            return crate::github::execute(
                ws,
                args,
                &step["profile"],
                crate::github::Journal {
                    service: self,
                    id,
                    identity,
                    progress: run.work_event("githubProgress", 0),
                    started: attempt.started_at,
                },
            )
            .map(Completion::Output);
        }
        execution::ensure_enforceable(&step["profile"])?;
        ws.verify()?;
        if kind == StepKind::Review {
            return self.review(run, invocation, ws).map(Completion::Output);
        }
        if kind == StepKind::Agent {
            return self.agent(run, invocation, step).map(Completion::Output);
        }
        anyhow::ensure!(kind == StepKind::Command, "Unsupported worker Step");
        let mut command = step["command"].clone();
        if command["resolveEnvironment"] == true {
            let env = &attempt
                .resources
                .as_ref()
                .context("Missing Command resources")?["environment"];
            anyhow::ensure!(
                env.as_object()
                    .into_iter()
                    .flatten()
                    .all(|(_, v)| v.is_string()),
                "Missing string for Command environment"
            );
            execution::reject_credentials(env)?;
            command["environment"] = env.clone();
        }
        // Opt-in correlation for Command evidence. Use the same Attempt as
        // streamed output and the root Snapshot, even in an inline Loop.
        if command["environment"]["AG_TEST_CONTEXT"] == "service-v1" {
            let event = run.work_event("commandOutput", 0);
            let active = event["callPath"]
                .as_array()
                .and_then(|path| path.last())
                .unwrap_or(&event);
            let context = json!({
                "workflow":run.snapshot.as_ref().context("Missing Run Snapshot")?.revision,
                "run":id, "iteration":active["iteration"].as_u64().unwrap_or(1),
                "step":active["stepId"], "attempt":active["attempt"]
            });
            command["environment"]["AG_TEST_CONTEXT"] = json!(context.to_string());
        }
        execution::run(
            ws,
            &step["profile"],
            &command,
            invocation.authorization.as_ref(),
            |chunk| self.check_work(id, chunk, run),
        )
        .map(Completion::Output)
    }

    pub(super) fn check_work(&self, id: i64, chunk: Option<(&str, &str)>, run: &Run) -> Result<()> {
        let store = self.store.lock().unwrap();
        let active: bool = store.db().query_row(
            "SELECT json_extract(state,'$.status') IN ('running','paused') FROM runs WHERE id=?",
            [id],
            |r| r.get(0),
        )?;
        anyhow::ensure!(active, "Step cancelled");
        if let Some((channel, data)) = chunk {
            let mut event = run.work_event("commandOutput", now());
            event[channel] = json!(data);
            store.publish(&event)?;
            self.changes.send_replace(());
        }
        Ok(())
    }
}

// A nonzero exit can only take an explicit repair route or matching exitCode edge.
// A default success edge must never swallow a failed build.
pub(super) fn command_failure(out: &Value) -> Option<String> {
    if out["timedOut"] == true {
        return Some("Command timed out. Inspect the Workspace before retrying.".into());
    }
    if out["stderr"]
        .as_str()
        .is_some_and(|s| s.starts_with("bwrap:"))
        && out["exitCode"] != 0
    {
        return Some("Sandbox setup or command launch failed. Check bubblewrap, tools and working directory.".into());
    }
    out["exitCode"]
        .as_i64()
        .is_none()
        .then(|| "Command terminated by signal".into())
}

pub(super) fn routes_exit(step: &Value, code: &Value) -> bool {
    let path = format!("steps.{}.outputs.exitCode", step["id"].as_str().unwrap());
    step["next"].as_array().is_some_and(|edges| {
        edges
            .iter()
            .take_while(|e| e["when"]["ref"] == path && e["when"].get("equals").is_some())
            .any(|e| &e["when"]["equals"] == code)
    })
}

pub(super) fn record_result(
    a: &mut super::Attempt,
    kind: StepKind,
    result: Result<Completion>,
    error: Option<String>,
    event: &mut Value,
) {
    let simulated = matches!(kind, StepKind::Data | StepKind::Wait);
    match result {
        Ok(Completion::Output(out)) if kind == StepKind::Review => {
            event["result"] = out.clone();
            a.outputs = Some(out);
        }
        Ok(Completion::Output(out)) if kind == StepKind::Agent => {
            event["kind"] = json!("agentResult");
            event["result"] = out.clone();
            a.outputs = Some(out);
        }
        Ok(Completion::Output(out)) if kind == StepKind::Script || simulated => {
            a.outputs = Some(out)
        }
        Ok(Completion::DeploymentFailed) => {
            a.error =
                Some("Deployment failed. Inspect the target and revision before retrying.".into())
        }
        Ok(Completion::Output(out)) => {
            if kind == StepKind::Github {
                event["github"] = out.clone()
            } else {
                for field in ["exitCode", "timedOut", "durationMs"] {
                    event[field] = out[field].clone();
                }
            }
            a.error = error;
            a.outputs = Some(out);
        }
        Err(e) => {
            if let Some(failure) = e.downcast_ref::<Failure>() {
                a.external
                    .get_or_insert_with(|| {
                        External::new(if kind == StepKind::Agent {
                            Kind::LocalSession
                        } else {
                            Kind::Command
                        })
                    })
                    .failure = Some(*failure);
            }
            a.error = Some(e.to_string());
        }
    }
}
