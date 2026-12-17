use super::{Attempt, Status, Step, graph};
use crate::workflow::parallel::{Dependency, dependencies, path};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Serialize, Deserialize)]
pub(super) struct Batch {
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
    waiting_for: Vec<Dependency>,
    milestones: Vec<String>,
    id: String,
    status: State,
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
    status: &mut Status,
    config: &Value,
    context: &mut Value,
    at: i64,
    event: Value,
    events: &mut Vec<Value>,
) -> Result<Option<Value>> {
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
    step.parallel
        .as_mut()
        .unwrap()
        .advance(status, config, items, context, at, event, events)
}
impl Batch {
    fn new(config: &Value, host: &str, items: &[Value], plan: Vec<Vec<Dependency>>) -> Self {
        Self {
            concurrency: config["concurrency"].as_f64().unwrap() as usize,
            branches: items
                .iter()
                .zip(plan)
                .map(|(branch, waiting_for)| Branch {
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
                            parallel: None,
                        })
                        .collect(),
                })
                .collect(),
        }
    }
    pub(super) fn cancel(&mut self, at: i64, event: &Value, events: &mut Vec<Value>) {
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
    pub(super) fn recover(&mut self) {
        for branch in &mut self.branches {
            if matches!(branch.status, State::Failed | State::Cancelled) {
                branch.status = State::Ready;
            }
        }
    }
    pub(super) fn due(&self) -> Option<i64> {
        self.branches.iter().filter_map(Branch::due).min()
    }
    fn advance(
        &mut self,
        status: &mut Status,
        config: &Value,
        items: &[Value],
        context: &mut Value,
        at: i64,
        event: Value,
        events: &mut Vec<Value>,
    ) -> Result<Option<Value>> {
        loop {
            // Drain expired timers in deadline order before admitting more work.
            if let Some((index, branch)) = self
                .branches
                .iter_mut()
                .enumerate()
                .filter(|(_, b)| b.due().is_some_and(|t| t <= at))
                .min_by_key(|(_, b)| b.due())
            {
                let def = &path(config, &items[index])["steps"][branch.current];
                context["item"] = items[index].clone();
                context["path"] = json!({});
                for prior in &branch.steps[..branch.current] {
                    context["path"][&prior.id] =
                        json!({"outputs":prior.attempts.last().unwrap().outputs});
                }
                let attempt = branch.steps[branch.current].attempts.last_mut().unwrap();
                attempt.finished_at = Some(at);
                let attempt_number = attempt.number;
                context["branch"] = json!({"attempt":attempt.number,"id":branch.id});
                let outputs = graph::result(def, context)?;
                if let Err(error) = crate::workflow::instance(&def["outputs"], &outputs) {
                    attempt.error = Some(error.to_string());
                    attempt.status = Status::Failed;
                    branch.status = State::Failed;
                    let mut failure = branch.event(&event, "branchFailed");
                    failure["error"] = json!(error.to_string());
                    events.push(failure);
                    if config["failurePolicy"] == "pauseAll" && *status == Status::Running {
                        *status = Status::Paused;
                        events.push(branch.event(&event, "paused"));
                    }
                    if config["failurePolicy"] == "failFast" {
                        let id = branch.id.clone();
                        self.cancel(at, &event, events);
                        bail!("Branch {id} failed. Batch stopped.")
                    }
                    continue;
                }
                attempt.status = Status::Succeeded;
                attempt.outputs = Some(outputs);
                events.push(branch.event(&event, "branchStepSucceeded"));
                if branch.current + 1 == branch.steps.len() {
                    branch.status = State::Succeeded;
                    events.push(branch.event(&event, "branchSucceeded"));
                } else {
                    branch.current += 1;
                    branch.status = State::Ready;
                }
                if let Some(name) = def["milestone"].as_str() {
                    branch.milestones.push(name.into());
                    let mut reached = branch.event(&event, "milestoneReached");
                    reached["branchStepId"] = def["id"].clone();
                    reached["branchAttempt"] = json!(attempt_number);
                    reached["milestone"] = json!(name);
                    events.push(reached);
                    let id = branch.id.clone();
                    for other in &mut self.branches {
                        if other.status == State::Blocked {
                            other
                                .waiting_for
                                .retain(|d| d.branch_id != id || d.milestone != name);
                            if other.waiting_for.is_empty() {
                                other.status = State::Ready;
                            }
                        }
                    }
                }
                continue;
            }
            if *status == Status::Paused {
                return Ok(None);
            }
            if self
                .branches
                .iter()
                .filter(|b| b.status == State::Running)
                .count()
                >= self.concurrency
            {
                return Ok(None);
            }
            let Some((index, branch)) = self
                .branches
                .iter_mut()
                .enumerate()
                .find(|(_, b)| b.status == State::Ready)
            else {
                break;
            };
            let def = &path(config, &items[index])["steps"][branch.current];
            let attempts = &mut branch.steps[branch.current].attempts;
            attempts.push(Attempt {
                number: attempts.len() + 1,
                started_at: at,
                due_at: at + def["waitSeconds"].as_f64().unwrap_or_default() as i64 * 1000,
                finished_at: None,
                status: Status::Running,
                output: None,
                outputs: None,
                error: None,
                prompt: None,
            });
            branch.status = State::Running;
            events.push(branch.event(&event, "branchStepStarted"));
        }
        if self.due().is_some() {
            return Ok(None);
        }
        if let Some(failed) = self.branches.iter().find(|b| b.status == State::Failed) {
            bail!("Branch {} failed", failed.id)
        }
        ensure!(
            self.branches.iter().all(|b| b.status == State::Succeeded),
            "Unresolved branch dependencies"
        );
        let results:Vec<_>=self.branches.iter().map(|branch|json!({"id":branch.id,"outputs":branch.steps[branch.current].attempts.last().unwrap().outputs})).collect();
        Ok(Some(json!({"results":results})))
    }
}
