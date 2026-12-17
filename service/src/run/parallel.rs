mod writers;
use super::{Attempt, Status, Step, graph};
use crate::workflow::parallel::{Dependency, dependencies, path};
use crate::workspace::Workspace;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Batch {
    #[serde(default)]
    pub(super) dispatch: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    integration: Option<writers::Integration>,
    failure_policy: FailurePolicy,
    concurrency: usize,
    branches: Vec<Branch>,
}
#[derive(Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
enum FailurePolicy {
    ContinueIndependent,
    PauseAll,
    FailFast,
}
#[derive(Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
enum BranchState {
    Blocked,
    Ready,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Branch {
    #[serde(skip_serializing_if = "Option::is_none")]
    workspace: Option<Workspace>,
    waiting_for: Vec<Dependency>,
    milestones: Vec<String>,
    id: String,
    status: BranchState,
    current: usize,
    steps: Vec<Step>,
}

impl Branch {
    fn due(&self) -> Option<i64> {
        let attempt = self.steps[self.current].attempts.last()?;
        (attempt.status == Status::Running).then_some(attempt.due_at)
    }
    fn event(&self, base: &Value, kind: &str) -> Value {
        let mut event = base.clone();
        event["kind"] = json!(kind);
        event["branchId"] = json!(self.id);
        event["branchStepId"] = json!(self.steps[self.current].id);
        event["branchAttempt"] = json!(self.steps[self.current].attempts.len());
        event
    }
}

pub(super) fn advance(
    step: &mut Step,
    call: &mut super::calls::Call,
    definition: &Value,
    context: &mut Value,
    event: Value,
) -> Result<Option<Value>> {
    let at = call.at;
    let config = &definition["parallel"];
    let collection = config["collection"]
        .as_str()
        .map(|text| graph::resolve(context, text));
    let items = collection
        .as_ref()
        .unwrap_or(&config["branches"])
        .as_array()
        .context("Expected collection array")?;
    if step.parallel.is_none() {
        step.parallel = Some(Batch::new(
            config,
            &step.host,
            items,
            dependencies(config, items)?,
        ));
    }
    let batch = step.parallel.as_mut().unwrap();
    // Only branch progress is durable. Rebuild the queues on each wake so a
    // restart and an ordinary timer tick make exactly the same decisions.
    let mut agents = 0;
    let mut ready = BTreeSet::new();
    let mut timers = BTreeSet::new();
    let mut waiting = HashMap::<String, Vec<usize>>::new();
    for (index, branch) in batch.branches.iter().enumerate() {
        if branch.status == BranchState::Ready {
            ready.insert(index);
        }
        if let Some(due) = branch.due() {
            timers.insert((due, index));
        }
        for dep in &branch.waiting_for {
            waiting
                .entry(dep.branch_id.clone())
                .or_default()
                .push(index);
        }
    }
    let row_schema = definition["outputs"]["properties"]["results"].get("items");
    loop {
        // Finish expired waits before admitting more work. Preserve declaration
        // order for ties and for the join, irrespective of completion order.
        if let Some(&(due, index)) = timers.first()
            && due <= at
        {
            timers.pop_first();
            let branch = &mut batch.branches[index];
            let def = &path(config, &items[index])["steps"][branch.current];
            if collection.is_some() {
                context["item"] = items[index].clone();
            }
            if let Err(error) = branch.finish(def, context, row_schema, at) {
                let mut failure = branch.event(&event, "branchFailed");
                failure["error"] = json!(error.to_string());
                call.events.push(failure);
                if batch.failure_policy == FailurePolicy::PauseAll
                    && *call.status == Status::Running
                {
                    *call.status = Status::Paused;
                    call.events.push(branch.event(&event, "paused"));
                }
                if batch.failure_policy == FailurePolicy::FailFast {
                    let id = branch.id.clone();
                    batch.cancel(at, &event, call.events);
                    bail!("Branch {id} failed. Batch stopped.")
                }
                continue;
            }
            call.events
                .push(branch.event(&event, "branchStepSucceeded"));
            if let Some(name) = def["milestone"].as_str() {
                branch.milestones.push(name.into());
                let mut reached = branch.event(&event, "milestoneReached");
                reached["milestone"] = json!(name);
                call.events.push(reached);
            }
            if branch.current + 1 == branch.steps.len() {
                branch.status = BranchState::Succeeded;
                call.events.push(branch.event(&event, "branchSucceeded"));
            } else {
                branch.current += 1;
                branch.status = BranchState::Ready;
                ready.insert(index);
            }
            if let Some(name) = def["milestone"].as_str() {
                let id = branch.id.clone();
                for &dependent in waiting.get(&id).into_iter().flatten() {
                    let other = &mut batch.branches[dependent];
                    if other.status == BranchState::Blocked {
                        other
                            .waiting_for
                            .retain(|d| d.branch_id != id || d.milestone != name);
                        if other.waiting_for.is_empty() {
                            other.status = BranchState::Ready;
                            ready.insert(dependent);
                        }
                    }
                }
            }
            continue;
        }
        if *call.status == Status::Paused {
            return Ok(None);
        }
        if timers.len() + agents >= batch.concurrency {
            break;
        }
        let Some(index) = ready.pop_first() else {
            break;
        };
        let branch = &mut batch.branches[index];
        let def = &path(config, &items[index])["steps"][branch.current];
        if collection.is_some() {
            context["item"] = items[index].clone();
        }
        let due = branch.start(def, context, at)?;
        if def.get("agent").is_some() {
            agents += 1;
            batch.dispatch = true;
        } else {
            timers.insert((due, index));
        }
        call.events.push(branch.event(&event, "branchStepStarted"));
    }
    if batch.dispatch || !timers.is_empty() {
        return Ok(None);
    }
    let output = batch.join()?;
    if config.get("integration").is_some() && !batch.branches.is_empty() {
        let integration = batch.integration.get_or_insert_default();
        if integration.status != writers::IntegrationStatus::Integrated {
            integration.status = writers::IntegrationStatus::Queued;
            batch.dispatch = true;
            return Ok(None);
        }
    }
    Ok(Some(output))
}

impl Batch {
    fn new(config: &Value, host: &str, items: &[Value], plan: Vec<Vec<Dependency>>) -> Self {
        Self {
            dispatch: false,
            integration: None,
            failure_policy: serde_json::from_value(config["failurePolicy"].clone())
                .unwrap_or(FailurePolicy::ContinueIndependent),
            concurrency: config["concurrency"].as_f64().unwrap() as usize,
            branches: items
                .iter()
                .zip(plan)
                .map(|(branch, waiting_for)| Branch {
                    workspace: None,
                    milestones: vec![],
                    id: branch["id"].as_str().unwrap().into(),
                    status: if waiting_for.is_empty() {
                        BranchState::Ready
                    } else {
                        BranchState::Blocked
                    },
                    waiting_for,
                    current: 0,
                    steps: path(config, branch)["steps"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|step| Step::new(step["id"].as_str().unwrap(), host))
                        .collect(),
                })
                .collect(),
        }
    }
    pub(super) fn cancel(&mut self, at: i64, event: &Value, events: &mut Vec<Value>) {
        self.dispatch = false;
        for branch in &mut self.branches {
            if branch.status == BranchState::Running {
                let attempt = branch.steps[branch.current].attempts.last_mut().unwrap();
                attempt.finished_at = Some(at);
                attempt.status = Status::Cancelled;
                branch.status = BranchState::Cancelled;
                events.push(branch.event(event, "branchCancelled"));
            }
        }
    }
    pub(super) fn recover(&mut self, retry: bool) {
        if !retry && self.failure_policy != FailurePolicy::PauseAll {
            return;
        }
        for branch in &mut self.branches {
            if matches!(branch.status, BranchState::Failed | BranchState::Cancelled) {
                let attempt = branch.steps[branch.current].attempts.last_mut().unwrap();
                // A sibling can be cancelled between the durable provider
                // result and the scheduler's milestone/row validation.
                if branch.status == BranchState::Cancelled && attempt.outputs.is_some() {
                    branch.status = BranchState::Running;
                    attempt.status = Status::Running;
                    attempt.finished_at = None;
                } else {
                    branch.status = BranchState::Ready;
                }
            }
        }
    }
    pub(super) fn due(&self) -> Option<i64> {
        self.branches.iter().filter_map(Branch::due).min()
    }
    fn join(&self) -> Result<Value> {
        if let Some(failed) = self
            .branches
            .iter()
            .find(|b| b.status == BranchState::Failed)
        {
            bail!("Branch {} failed", failed.id)
        }
        ensure!(
            self.branches
                .iter()
                .all(|b| b.status == BranchState::Succeeded),
            "Unresolved branch dependencies"
        );
        let results: Vec<_> = self
            .branches
            .iter()
            .map(|branch| {
                let last = branch.steps[branch.current].attempts.last().unwrap();
                json!({"id":branch.id,"outputs":last.outputs})
            })
            .collect();
        Ok(json!({"results":results}))
    }
}

impl Branch {
    fn scope(&self, context: &mut Value, number: usize) {
        context["path"] = json!({});
        for prior in &self.steps[..self.current] {
            context["path"][&prior.id] = json!({"outputs":prior.attempts.last().unwrap().outputs});
        }
        context["branch"] = json!({"attempt":number,"id":self.id});
    }
    fn start(&mut self, def: &Value, context: &mut Value, at: i64) -> Result<i64> {
        // A Run stored before Workflows stopped calling other Workflows.
        ensure!(
            def.get("subworkflow").is_none(),
            "Path Step {} calls another Workflow, which Agent Graph no longer runs. Start a new Run.",
            def["id"]
        );
        let prompt = if let Some(text) = def["prompt"].as_str() {
            self.scope(context, self.steps[self.current].attempts.len() + 1);
            Some(graph::render_prompt(text, context)?)
        } else {
            None
        };
        let attempts = &mut self.steps[self.current].attempts;
        attempts.push(Attempt {
            due_at: at + def["waitSeconds"].as_f64().unwrap_or_default() as i64 * 1000,
            prompt,
            profile: def.get("profile").cloned(),
            resources: def
                .get("profile")
                .and_then(|p| crate::execution::ensure_enforceable(p).ok()),
            ..Attempt::new(attempts.len() + 1, at)
        });

        self.status = BranchState::Running;
        Ok(attempts.last().unwrap().due_at)
    }

    fn finish(
        &mut self,
        def: &Value,
        context: &mut Value,
        row_schema: Option<&Value>,
        at: i64,
    ) -> Result<()> {
        self.scope(context, self.steps[self.current].attempts.len());
        let last = self.current + 1 == self.steps.len();
        let attempt = self.steps[self.current].attempts.last_mut().unwrap();
        attempt.finished_at = Some(at);
        let result = if let Some(error) = &attempt.error {
            Err(anyhow::anyhow!("{error}"))
        } else if def.get("agent").is_some() {
            attempt.outputs.take().context("Missing branch result")
        } else {
            graph::result(def, context)
        }
        .and_then(|outputs| {
            crate::workflow::instance(&def["outputs"], &outputs)?;
            if last && let Some(schema) = row_schema {
                crate::workflow::instance(schema, &json!({"id":self.id,"outputs":outputs}))?;
            }
            Ok(outputs)
        });
        match result {
            Ok(outputs) => {
                attempt.status = Status::Succeeded;
                attempt.outputs = Some(outputs);
                Ok(())
            }
            Err(error) => {
                attempt.error = Some(error.to_string());
                attempt.status = Status::Failed;
                self.status = BranchState::Failed;
                Err(error)
            }
        }
    }
}
