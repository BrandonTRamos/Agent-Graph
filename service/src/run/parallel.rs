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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    focus: Option<Focus>,
    failure_policy: String,
    concurrency: usize,
    branches: Vec<Branch>,
}
#[derive(Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
enum State {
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
    status: State,
    current: usize,
    steps: Vec<Step>,
}

#[derive(Serialize, Deserialize)]
struct Focus {
    index: usize,
    key: String,
}

impl Step {
    pub(super) fn call_key(&self) -> &str {
        self.parallel
            .as_ref()
            .and_then(|b| b.focus.as_ref())
            .map_or(&self.id, |f| &f.key)
    }
    pub(super) fn branch_scope(&self) -> Option<(&str, &str)> {
        let batch = self.parallel.as_ref()?;
        let b = &batch.branches[batch.focus.as_ref()?.index];
        Some((&b.id, &b.steps[b.current].id))
    }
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
    snapshot: &super::Snapshot,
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
    // A single durable worker/decision slot is shared by all invocations.
    // Park sleeping calls on their own path, and restore the focused call
    // before admitting another branch or consuming a human decision.
    let focus = batch.focus.take();
    if let Some(f) = &focus {
        let b = &mut batch.branches[f.index];
        b.steps[b.current].iterations = std::mem::take(&mut step.iterations);
    }
    // Only branch progress is durable. Rebuild the queues on each wake so a
    // restart and an ordinary timer tick make exactly the same decisions.
    let mut agents = 0;
    let mut ready = BTreeSet::new();
    let mut timers = BTreeSet::new();
    let mut waiting = HashMap::<String, Vec<usize>>::new();
    for (index, branch) in batch.branches.iter().enumerate() {
        if branch.status == State::Ready {
            ready.insert(index);
        }
        if let Some(due) = branch.due() {
            timers.insert((
                if focus.as_ref().is_some_and(|f| f.index == index) {
                    i64::MIN
                } else {
                    due
                },
                index,
            ));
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
            if def.get("subworkflow").is_some() {
                let index_in_path = branch.current;
                let number = branch.steps[index_in_path].attempts.len();
                branch.scope(context, number);
                let inner = &mut branch.steps[index_in_path];
                let key =
                    crate::workflow::parallel::key(&step.id, path(config, &items[index]), def);
                let child = &snapshot.children[&key];
                let start = call.events.len();
                let outcome = call.advance(inner, child, def, context);
                for e in &mut call.events[start..] {
                    e["branchId"] = json!(branch.id);
                    e["branchStepId"] = json!(inner.id);
                    e["branchAttempt"] = json!(number);
                    e["stepId"] = json!(step.id);
                    e["attempt"] = event["attempt"].clone();
                }
                let a = inner.attempts.last_mut().unwrap();
                match outcome {
                    Ok(Some((outputs, _))) => a.outputs = Some(outputs),
                    Err(err) => a.error = Some(err.to_string()),
                    Ok(None) => {
                        let invocation = inner.iterations.last_mut().unwrap();
                        invocation.snapshot = Some(child.clone());
                        let due = invocation.due();
                        invocation.snapshot = None;
                        if *call.status == Status::Running
                            && let Some(deadline) = due
                            && deadline > at
                        {
                            a.due_at = deadline;
                            timers.insert((deadline, index));
                            continue;
                        }
                        if let Some(decision) = &mut call.auth.pending {
                            decision.step_id = step.id.clone();
                        }
                        step.iterations = std::mem::take(&mut inner.iterations);
                        batch.focus = Some(Focus { index, key });
                        return Ok(None);
                    }
                }
            }
            if let Err(error) = branch.finish(def, context, row_schema, at) {
                let mut failure = branch.event(&event, "branchFailed");
                failure["error"] = json!(error.to_string());
                call.events.push(failure);
                if batch.failure_policy == "pauseAll" && *call.status == Status::Running {
                    *call.status = Status::Paused;
                    call.events.push(branch.event(&event, "paused"));
                }
                if batch.failure_policy == "failFast" {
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
                branch.status = State::Succeeded;
                call.events.push(branch.event(&event, "branchSucceeded"));
            } else {
                branch.current += 1;
                branch.status = State::Ready;
                ready.insert(index);
            }
            if let Some(name) = def["milestone"].as_str() {
                let id = branch.id.clone();
                for &dependent in waiting.get(&id).into_iter().flatten() {
                    let other = &mut batch.branches[dependent];
                    if other.status == State::Blocked {
                        other
                            .waiting_for
                            .retain(|d| d.branch_id != id || d.milestone != name);
                        if other.waiting_for.is_empty() {
                            other.status = State::Ready;
                            ready.insert(dependent);
                        }
                    }
                }
            }
            continue;
        }
        if *call.status == Status::Paused || timers.len() + agents >= batch.concurrency {
            return Ok(None);
        }
        let Some(index) = ready.pop_first() else {
            break;
        };
        let branch = &mut batch.branches[index];
        let def = &path(config, &items[index])["steps"][branch.current];
        if collection.is_some() {
            context["item"] = items[index].clone();
        }
        if agents > 0 && def.get("subworkflow").is_some() {
            return Ok(None);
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
        if integration.status != "integrated" {
            integration.status = "queued".into();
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
            focus: None,
            integration: None,
            failure_policy: config["failurePolicy"]
                .as_str()
                .unwrap_or("continueIndependent")
                .into(),
            concurrency: config["concurrency"].as_f64().unwrap() as usize,
            branches: items
                .iter()
                .zip(plan)
                .map(|(branch, waiting_for)| Branch {
                    workspace: None,
                    milestones: vec![],
                    id: branch["id"].as_str().unwrap().into(),
                    status: if waiting_for.is_empty() {
                        State::Ready
                    } else {
                        State::Blocked
                    },
                    waiting_for,
                    current: 0,
                    steps: path(config, branch)["steps"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|step| Step {
                            id: step["id"].as_str().unwrap().into(),
                            host: host.into(),
                            attempts: vec![],
                            iterations: vec![],
                            limit: None,
                            parallel: None,
                        })
                        .collect(),
                })
                .collect(),
        }
    }
    pub(super) fn cancel(&mut self, at: i64, event: &Value, events: &mut Vec<Value>) {
        self.dispatch = false;
        for branch in &mut self.branches {
            if branch.status == State::Running {
                let attempt = branch.steps[branch.current].attempts.last_mut().unwrap();
                attempt.finished_at = Some(at);
                attempt.status = Status::Cancelled;
                branch.status = State::Cancelled;
                events.push(branch.event(event, "branchCancelled"));
            }
        }
    }
    pub(super) fn recover(&mut self, retry: bool) {
        if !retry && self.failure_policy != "pauseAll" {
            return;
        }
        for branch in &mut self.branches {
            if matches!(branch.status, State::Failed | State::Cancelled) {
                let attempt = branch.steps[branch.current].attempts.last_mut().unwrap();
                // A sibling can be cancelled between the durable provider
                // result and the scheduler's milestone/row validation.
                if branch.status == State::Cancelled && attempt.outputs.is_some() {
                    branch.status = State::Running;
                    attempt.status = Status::Running;
                    attempt.finished_at = None;
                } else {
                    branch.status = State::Ready;
                }
            }
        }
    }
    pub(super) fn due(&self) -> Option<i64> {
        self.branches.iter().filter_map(Branch::due).min()
    }
    fn join(&self) -> Result<Value> {
        if let Some(failed) = self.branches.iter().find(|b| b.status == State::Failed) {
            bail!("Branch {} failed", failed.id)
        }
        ensure!(
            self.branches.iter().all(|b| b.status == State::Succeeded),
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
        let prompt = if let Some(text) = def["prompt"].as_str() {
            self.scope(context, self.steps[self.current].attempts.len() + 1);
            Some(crate::workflow::interpolate(text, |key| {
                let value = graph::resolve(context, key);
                Ok(value
                    .as_str()
                    .map(String::from)
                    .unwrap_or_else(|| value.to_string()))
            })?)
        } else {
            None
        };
        let attempts = &mut self.steps[self.current].attempts;
        attempts.push(Attempt {
            number: attempts.len() + 1,
            started_at: at,
            due_at: at + def["waitSeconds"].as_f64().unwrap_or_default() as i64 * 1000,
            finished_at: None,
            status: Status::Running,
            output: None,
            outputs: None,
            intervention: None,
            session: None,
            error: None,
            recovery: None,
            external: None,
            prompt,
            profile: def.get("profile").cloned(),
            resources: def
                .get("profile")
                .and_then(|p| crate::execution::resources(p).ok()),
            deployment: None,
        });

        self.status = State::Running;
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
        } else if def.get("agent").is_some() || def.get("subworkflow").is_some() {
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
                self.status = State::Failed;
                Err(error)
            }
        }
    }
}
