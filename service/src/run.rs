mod agent;
mod calls;
mod deployment;
mod dispatch;
pub(crate) mod external;
mod graph;
mod intervention;
mod parallel;
mod recovery;
pub(crate) mod review;
use crate::workflow::Snapshot;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub id: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    loop_pause: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    retry_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) outputs: Option<Value>,
    // A Loop pass that ended by routing back to its Loop, asking for another.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    repeat: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<crate::workspace::Workspace>,
    coordinator: String,
    pub(crate) started_at: i64,
    pub finished_at: Option<i64>,
    pub status: Status,
    #[serde(rename = "seconds")]
    sample: WaitSample,
    pub remaining_effects: Option<Vec<Effect>>,
    steps: Vec<Step>,
    #[serde(default)]
    current: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<Snapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub authorization: Option<crate::approval::Authorization>,
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Running,
    Paused,
    Cancelled,
    Failed,
    Succeeded,
}

#[derive(Serialize, Deserialize)]
struct Step {
    id: String,
    host: String,
    attempts: Vec<Attempt>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    iterations: Vec<Run>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    limit: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    parallel: Option<parallel::Batch>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Attempt {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    diff: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    artifacts: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    session: Option<Value>,
    number: usize,
    started_at: i64,
    due_at: i64,
    finished_at: Option<i64>,
    status: Status,
    output: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    outputs: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    intervention: Option<intervention::Intervention>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    prompt: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    profile: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    resources: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    recovery: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    external: Option<external::External>,
    #[serde(skip_serializing_if = "Option::is_none")]
    deployment: Option<deployment::Deployment>,
}

// Preserve the original wire representation and decode older persisted
// messages at the boundary. Cleanup operates on paths, never UI copy.
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(from = "String", into = "String")]
pub enum Effect {
    Retained(std::path::PathBuf),
    Notice(String),
}
impl From<String> for Effect {
    fn from(value: String) -> Self {
        if let Some(path) = value.strip_prefix("Workspace retained at ") {
            Self::Retained(path.into())
        } else {
            Self::Notice(value)
        }
    }
}
impl From<Effect> for String {
    fn from(effect: Effect) -> Self {
        match effect {
            Effect::Retained(path) => format!("Workspace retained at {}", path.display()),
            Effect::Notice(text) => text,
        }
    }
}

// Preserve the wait sample's serialized seconds for existing clients.
// Zero identifies a file-backed execution, including nested invocations.
#[derive(Serialize, Deserialize, Default)]
#[serde(transparent)]
struct WaitSample(u32);
impl WaitSample {
    fn active(&self) -> bool {
        self.0 != 0
    }
    fn attempt(&self, number: usize, at: i64) -> Attempt {
        Attempt {
            due_at: at + i64::from(self.0) * 1000,
            ..Attempt::new(number, at)
        }
    }
}
impl Step {
    fn new(id: &str, host: &str) -> Self {
        Self {
            id: id.into(),
            host: host.into(),
            attempts: vec![],
            iterations: vec![],
            limit: None,
            parallel: None,
        }
    }
}
impl Attempt {
    fn new(number: usize, at: i64) -> Self {
        Self {
            number,
            started_at: at,
            due_at: at,
            status: Status::Running,
            finished_at: None,
            session: None,
            outputs: None,
            output: None,
            intervention: None,
            prompt: None,
            profile: None,
            resources: None,
            error: None,
            recovery: None,
            external: None,
            deployment: None,
            diff: None,
            artifacts: None,
        }
    }
    fn effective_outputs(&self) -> Option<&Value> {
        self.outputs.as_ref().map(|v| {
            self.intervention
                .as_ref()
                .and_then(|i| i.outputs.as_ref())
                .unwrap_or(v)
        })
    }
    fn unresolved_external(&self) -> bool {
        self.deployment.is_none()
            && self.external.as_ref().is_some_and(|op| {
                matches!(
                    op.kind,
                    external::Kind::Session | external::Kind::Write | external::Kind::Journal
                )
            })
            && matches!(
                self.status,
                Status::Running | Status::Paused | Status::Cancelled
            )
    }
}

impl Run {
    pub(crate) fn adjusted(&self) -> bool {
        self.steps.iter().any(|s| {
            s.attempts.iter().any(|a| a.intervention.is_some())
                || s.iterations.iter().any(Self::adjusted)
        })
    }
    // Only the broker records a Journal Attempt. User data or a review
    // verdict with the same JSON shape cannot authorize removal.
    pub(crate) fn verified_merge(&self, head: &str, target: &str) -> bool {
        self.steps.iter().any(|step| {
            step.iterations
                .iter()
                .any(|child| child.verified_merge(head, target))
                || step.attempts.iter().any(|a| {
                    let (Some(args), Some(result)) = (&a.resources, &a.outputs) else {
                        return false;
                    };
                    a.status == Status::Succeeded
                        && a.intervention.is_none()
                        && a.external
                            .as_ref()
                            .is_some_and(|op| op.kind == external::Kind::Journal)
                        && args["action"] == "merge"
                        && args["head"] == head
                        && args["reviewedHead"] == head
                        && args["target"] == target
                        && result["head"] == head
                        && result["target"] == target
                        && result["repository"] == args["repository"]
                        && result["status"] == "merged"
                        && result["mergeRevision"].is_string()
                })
        })
    }

    pub(crate) fn uncertain_effect(&mut self) -> bool {
        self.unresolved_deployment().is_some()
            || self
                .active_attempt_mut()
                .is_some_and(|a| a.unresolved_external())
    }

    pub fn start(id: i64, host: String, at: i64, seconds: u32) -> Self {
        Self {
            id,
            loop_pause: None,
            retry_at: None,
            outputs: None,
            repeat: false,
            workspace: None,
            remaining_effects: None,
            coordinator: host.clone(),
            started_at: at,
            finished_at: None,
            sample: WaitSample(seconds),
            status: Status::Running,
            current: 0,
            snapshot: None,
            authorization: None,
            steps: vec![
                Step {
                    attempts: vec![WaitSample(seconds).attempt(1, at)],
                    ..Step::new("wait", &host)
                },
                Step::new("report", &host),
            ],
        }
    }

    pub fn due(&self) -> Option<i64> {
        if !matches!(self.status, Status::Running | Status::Paused) || self.work_pending() {
            return None;
        }
        if self.status == Status::Paused && self.waiting_for_retry() {
            return None;
        }
        if let Some(at) = self.retry_at {
            return Some(at);
        }
        let step = &self.steps[self.current];
        if let Some(child) = step.iterations.last() {
            return child.due();
        }
        let attempt = step.attempts.last()?;
        if let Some(batch) = &step.parallel {
            return batch.due();
        }
        (attempt.status == Status::Running).then_some(attempt.due_at)
    }

    pub fn event(&self, kind: &str, at: i64) -> Value {
        let mut event = json!({"kind":kind,"at":at,"runId":self.id,"stepId":self.steps[self.current].id,"attempt":self.steps[self.current].attempts.len().max(1)});
        if !self.sample.active()
            && matches!(
                kind,
                "retried" | "approvalRequested" | "approved" | "rejected"
            )
        {
            event["attempt"] = json!(self.steps[self.current].attempts.len() + 1);
        }
        if let Some(ws) = &self.workspace {
            event["project"] = json!(ws.project);
        }
        event
    }

    pub fn complete_wait(&mut self, db: &rusqlite::Connection, at: i64) -> Vec<Value> {
        if !self.sample.active() {
            let mut events = vec![];
            self.advance_graph(db, None, at, &mut events);
            return events;
        }
        let attempt = self.steps[self.current].attempts.last_mut().unwrap();
        attempt.status = Status::Succeeded;
        attempt.finished_at = Some(at);
        attempt.output = Some(format!("Waited {} s", self.sample.0));
        let mut events = vec![self.event("stepSucceeded", at)];
        self.advance(db, at, &mut events);
        events
    }

    pub(crate) fn advance(&mut self, db: &rusqlite::Connection, at: i64, events: &mut Vec<Value>) {
        // A nested batch may have both outstanding timers and spare capacity.
        // Resuming it must re-evaluate admission immediately.
        let mut active = &self.steps[self.current];
        while let Some(child) = active.iterations.last() {
            active = &child.steps[child.current];
        }
        if self.status != Status::Running
            || self.work_pending()
            || (active.parallel.is_none() && self.due().is_some())
        {
            return;
        }
        if !self.sample.active() {
            self.request_approval(at, events);
            if self.status == Status::Paused {
                return;
            }
            return self.advance_graph(db, None, at, events);
        }
        self.status = Status::Succeeded;
        self.finished_at = Some(at);
        self.steps[1].attempts.push(Attempt {
            finished_at: Some(at),
            status: Status::Succeeded,
            output: Some("Wait complete".into()),
            ..Attempt::new(1, at)
        });
        events.push(
            json!({"kind":"succeeded","at":at,"runId":self.id,"stepId":"report","attempt":1}),
        );
    }

    pub fn intervene(
        &mut self,
        db: &rusqlite::Connection,
        op: super::Operation,
        at: i64,
        actor: &crate::authority::Actor,
    ) -> Result<Vec<Value>, &'static str> {
        use super::Operation;
        if let Some(refusal) = self.refusal() {
            return Err(refusal);
        }
        if let Operation::ExtendLoop {
            decision,
            additional,
            reason,
            ..
        } = op
        {
            return self.extend(db, at, actor.label(), &decision, additional, &reason);
        }
        let mut invocation = &*self;
        while let Some(child) = invocation.steps[invocation.current]
            .iterations
            .last()
            .filter(|c| c.status != Status::Succeeded)
        {
            invocation = child;
        }
        let last = invocation.steps[invocation.current].attempts.last();
        if matches!(op, Operation::Retry { .. })
            && invocation.status == Status::Failed
            && last.is_some_and(|attempt| attempt.status == Status::Succeeded)
        {
            return Err(
                "The final Step completed. Correct the Workflow output mapping and start a new Run.",
            );
        }
        if matches!(op, Operation::Retry { .. })
            && last
                .and_then(|a| a.recovery.as_ref())
                .and_then(|r| r["resetAt"].as_i64())
                .is_some_and(|reset| at < reset)
        {
            return Err("Wait for the provider rate limit to reset before retrying");
        }
        let category = last
            .and_then(|a| a.recovery.as_ref())
            .and_then(|r| r["category"].as_str());
        let blocked = matches!(
            category,
            Some("authentication" | "unknown" | "sessionUnavailable")
        );
        let terminated = category == Some("sessionUnavailable")
            && last.is_some_and(|a| {
                a.external
                    .as_ref()
                    .is_some_and(|op| op.kind == external::Kind::LocalSession)
            });
        if terminated && matches!(op, Operation::Resume { .. }) {
            return Err(
                "Cannot reattach a terminated session. Inspect the Workspace and retry in a fresh session.",
            );
        }
        let uncertain = last.is_some_and(Attempt::unresolved_external);
        if uncertain && matches!(op, Operation::Retry { .. }) {
            return Err("Cannot repeat an unresolved external operation");
        }
        if blocked
            && matches!(op, Operation::Resume { .. } | Operation::Retry { .. })
            && !matches!(actor, crate::authority::Actor::Human)
        {
            return Err("Human intervention required");
        }
        let reason = category.map(str::to_owned);
        let kind = match op {
            Operation::Pause { .. } if self.status == Status::Running => {
                self.status = Status::Paused;
                "paused"
            }
            Operation::Resume { .. } if self.status == Status::Paused => {
                if self
                    .authorization
                    .as_ref()
                    .is_some_and(|auth| auth.pending.is_some())
                {
                    return Err("Human approval required");
                }
                if self.loop_pause.is_some() {
                    return Err("Extend the Loop or cancel this Run");
                }
                if matches!(category, Some("unknown" | "sessionUnavailable")) {
                    let a = self.active_attempt_mut().unwrap();
                    a.status = Status::Running;
                    a.error = None;
                    a.recovery = None;
                    if let Some(op) = a.external.as_mut() {
                        op.failure = None;
                    }
                }
                if let Some(a) = self.unresolved_deployment() {
                    a.status = Status::Running;
                    a.output = None;
                }
                self.status = Status::Running;
                "resumed"
            }
            Operation::Cancel { .. } if matches!(self.status, Status::Running | Status::Paused) => {
                self.status = Status::Cancelled;
                self.loop_pause = None;
                if let Some(pending) = self
                    .authorization
                    .as_mut()
                    .and_then(|auth| auth.pending.take())
                    && let Some((auth, _)) = self.decision_scope(pending.depth)
                {
                    auth.pending = Some(pending);
                    auth.withdraw();
                }
                self.finished_at = Some(at);
                let retained: Vec<_> = self
                    .parallel_workspaces()
                    .into_iter()
                    .map(|w| Effect::Retained(w.path.clone()))
                    .collect();
                self.remaining_effects = Some(
                    self.workspace
                        .iter()
                        .map(|ws| Effect::Retained(ws.path.clone()))
                        .chain(retained)
                        .collect(),
                );
                if uncertain {
                    self.remaining_effects
                        .as_mut()
                        .unwrap()
                        .push(Effect::Notice(
                            "External effect may remain. Inspect the remote system.".into(),
                        ));
                }
                if let Some(a) = self.unresolved_deployment() {
                    let d = a.deployment.as_mut().unwrap();
                    d.status = deployment::State::Unknown;
                    let effect = format!(
                        "Verify deployment {}. Cancellation cannot undo the request.",
                        d.operation
                    );
                    self.remaining_effects
                        .as_mut()
                        .unwrap()
                        .push(Effect::Notice(effect));
                }
                "cancelled"
            }
            Operation::Retry { .. }
                if matches!(self.status, Status::Failed | Status::Cancelled)
                    || (terminated && self.status == Status::Paused) =>
            {
                if self
                    .active_attempt_mut()
                    .and_then(|a| a.deployment.as_ref())
                    .is_some_and(|d| d.status == deployment::State::Succeeded)
                {
                    return Err(
                        "Deployment already verified. Inspect the Workflow output mapping before starting a new Run.",
                    );
                }
                if self.unresolved_deployment().is_some() {
                    return Err(
                        "Verify the outstanding deployment on the target. Retry cannot safely repeat this request.",
                    );
                }
                self.status = Status::Running;
                if terminated && let Some(attempt) = self.active_attempt_mut() {
                    attempt.status = Status::Failed;
                    attempt.finished_at = Some(at);
                }
                self.remaining_effects = None;
                self.finished_at = None;
                let attempts = &mut self.steps[self.current].attempts;
                if self.sample.active() && attempts.last().unwrap().status == Status::Cancelled {
                    attempts.push(self.sample.attempt(attempts.len() + 1, at));
                }
                "retried"
            }
            _ => return Err("Action unavailable for this Run status"),
        };
        if matches!(kind, "retried" | "resumed") {
            let mut step = &mut self.steps[self.current];
            loop {
                if let Some(batch) = &mut step.parallel {
                    batch.recover(kind == "retried");
                }
                let Some(child) = step
                    .iterations
                    .last_mut()
                    .filter(|c| c.status != Status::Succeeded)
                else {
                    break;
                };
                child.finished_at = None;
                child.status = Status::Running;
                step = &mut child.steps[child.current];
            }
        }
        let mut event = self.event(kind, at);
        event["actor"] = json!(actor.label());
        if blocked {
            event["reason"] = json!(reason);
        }
        if let Some(effects) = &self.remaining_effects {
            event["remainingEffects"] = json!(effects);
        }
        let mut events = vec![];
        if kind == "cancelled" {
            self.stop(Status::Cancelled, at, &event, &mut events);
        }
        events.push(event);
        self.advance(db, at, &mut events);
        Ok(events)
    }

    // End the active Attempts, passes and Parallel paths with `status`.
    fn stop(&mut self, status: Status, at: i64, event: &Value, events: &mut Vec<Value>) {
        let mut step = &mut self.steps[self.current];
        loop {
            if let Some(attempt) = step
                .attempts
                .last_mut()
                .filter(|a| matches!(a.status, Status::Running | Status::Paused))
            {
                if let Some(session) = attempt.session.as_mut() {
                    session["actions"] = json!([]);
                }
                attempt.status = status;
                attempt.finished_at = Some(at);
            }
            if let Some(batch) = &mut step.parallel {
                batch.cancel(at, event, events);
            }
            let Some(child) = step
                .iterations
                .last_mut()
                .filter(|c| c.status != Status::Succeeded)
            else {
                break;
            };
            child.status = status;
            child.finished_at = Some(at);
            step = &mut child.steps[child.current];
        }
    }

    // The Step that calls another Workflow, in a Run stored before ADR 0025.
    fn caller(&self) -> Option<&str> {
        crate::workflow::caller(&self.snapshot.as_ref()?.definition["steps"])
    }

    // Why no action is taken on such a Run.
    pub(crate) fn refusal(&self) -> Option<&'static str> {
        self.caller().map(|_| {
            "This Run calls another Workflow, which Agent Graph no longer runs. Inspect it or start a new Run."
        })
    }

    // Such a Run cannot continue. Fail it once, before any queued work, timer
    // or decision acts on it, and keep its Steps and events for inspection.
    pub(crate) fn retire(&mut self, at: i64) -> Option<Vec<Value>> {
        let error = format!("Step {} {CALLS}", self.caller()?);
        if !matches!(self.status, Status::Running | Status::Paused) {
            return None;
        }
        self.status = Status::Failed;
        self.finished_at = Some(at);
        self.loop_pause = None;
        self.retry_at = None;
        if let Some(auth) = self.authorization.as_mut() {
            auth.withdraw();
        }
        let mut event = self.event("failed", at);
        event["error"] = json!(error);
        let mut events = vec![];
        self.stop(Status::Failed, at, &event, &mut events);
        if let Some(attempt) = self.steps[self.current].attempts.last_mut() {
            attempt.error = Some(error);
        }
        events.push(event);
        Some(events)
    }
}

const CALLS: &str = "calls another Workflow, which Agent Graph no longer runs. Inspect this Run or start a new one.";

const SCRATCH_BUILD: &str = "78af1e7a17efff174b8aebeadf77fc2c38a493a1f09481484cbf5d0e373d7d25";
const LEGACY_OFFLINE_BUILD: &str =
    "572044c33564f4026e270f2af8c60cd932010362fe7b577e5c8baa38907985dd";

impl Run {
    // Match a frozen shell program and Host execution records. Only the
    // old program wrote npm cache files in the Workspace. Both can attest
    // Vite output, but only for a successful build of the inspected head.
    pub(crate) fn build_evidence(&self, head: &str) -> Value {
        fn collect(run: &Run, snapshot: &Snapshot, head: &str, evidence: &mut Value) {
            for (index, step) in run.steps.iter().enumerate() {
                if let Some(body) = snapshot.children.get(&step.id) {
                    for child in &step.iterations {
                        collect(child, body, head, evidence);
                    }
                }
                let command = &snapshot.definition["steps"][index]["command"];
                let argv = &command["argv"];
                if argv[0] != "sh"
                    || argv[1] != "-ec"
                    || argv.as_array().is_none_or(|args| args.len() != 3)
                    || command.get("cwd").is_some()
                {
                    continue;
                }
                let Some(script) = argv[2].as_str() else {
                    continue;
                };
                let digest = crate::digest(script.as_bytes());
                if digest != LEGACY_OFFLINE_BUILD && digest != SCRATCH_BUILD {
                    continue;
                }
                for a in &step.attempts {
                    let (Some(end), Some(out), Some(resources)) =
                        (a.finished_at, &a.outputs, &a.resources)
                    else {
                        continue;
                    };
                    if a.intervention.is_some()
                        || a.profile.as_ref().is_none_or(|p| p != "developer")
                        || a.external
                            .as_ref()
                            .is_none_or(|op| op.kind != external::Kind::Command)
                    {
                        continue;
                    }
                    let window = json!([a.started_at, end]);
                    if digest == LEGACY_OFFLINE_BUILD {
                        evidence["windows"]
                            .as_array_mut()
                            .unwrap()
                            .push(window.clone());
                    }
                    if a.status == Status::Succeeded
                        && out["exitCode"] == 0
                        && resources["environment"]["AG_HEAD"] == head
                    {
                        evidence["build"] = window;
                        evidence["report"] = out["stdout"].clone();
                    }
                }
            }
        }
        let mut evidence = json!({"windows":[]});
        if let Some(snapshot) = &self.snapshot {
            collect(self, snapshot, head, &mut evidence);
        }
        evidence
    }
}

#[cfg(test)]
mod cleanup_tests {
    use super::*;

    #[test]
    fn shipped_build_in_a_loop_attests_only_the_successful_command_and_head() {
        let shipped: Value = serde_json::from_str(include_str!(
            "../../.agent-graph/workflows/implement-feature.workflow.json"
        ))
        .unwrap();
        let command = shipped["steps"][3]["loop"]["steps"][2]["command"].clone();
        assert_eq!(
            crate::digest(command["argv"][2].as_str().unwrap().as_bytes()),
            SCRATCH_BUILD
        );
        let legacy = include_str!("../tests/fixtures/legacy-offline-build.sh");
        assert_eq!(crate::digest(legacy.as_bytes()), LEGACY_OFFLINE_BUILD);
        let mut run = Run::start(1, "host".into(), 0, 1);
        let mut body = Snapshot {
            source: agent_graph_api::Source {
                project: None,
                file: "test.workflow.json".into(),
            },
            definition: json!({"steps":[{"command":command}]}),
            revision: String::new(),
            inputs: json!({}),
            files: Default::default(),
            children: Default::default(),
        };
        let mut root = body.clone();
        root.definition = json!({"steps":[{"id":"wait"}]});
        for i in 1..=2 {
            let mut pass = Run::start(1, "host".into(), i, 1);
            let attempt = &mut pass.steps[0].attempts[0];
            attempt.status = if i == 1 {
                Status::Failed
            } else {
                Status::Succeeded
            };
            attempt.finished_at = Some(i + 10);
            attempt.external = Some(external::External::new(external::Kind::Command));
            attempt.profile = Some(json!("developer"));
            attempt.resources = Some(json!({"environment":{"AG_HEAD":"candidate"}}));
            attempt.outputs = Some(json!({"exitCode":2-i,"stdout":"report"}));
            run.steps[0].iterations.push(pass);
        }
        root.children.insert("wait".into(), body.clone());
        run.snapshot = Some(root);
        let proof = run.build_evidence("candidate");
        assert_eq!(proof["windows"], json!([]));
        assert_eq!(proof["build"], json!([2, 12]));
        body.definition["steps"][0]["command"]["argv"][2] = json!(legacy);
        run.snapshot
            .as_mut()
            .unwrap()
            .children
            .insert("wait".into(), body.clone());
        let proof = run.build_evidence("candidate");
        assert_eq!(proof["windows"], json!([[1, 11], [2, 12]]));
        assert_eq!(proof["build"], json!([2, 12]));
        assert_eq!(proof["report"], "report");
        assert!(run.build_evidence("different")["build"].is_null());
        body.definition["steps"][0]["command"]["cwd"] = json!("other");
        let original = run
            .snapshot
            .as_mut()
            .unwrap()
            .children
            .insert("wait".into(), body)
            .unwrap();
        assert_eq!(run.build_evidence("candidate")["windows"], json!([]));
        run.snapshot
            .as_mut()
            .unwrap()
            .children
            .insert("wait".into(), original);
        run.steps[0].iterations[1].steps[0].attempts[0].profile = Some(json!("readOnly"));
        assert!(run.build_evidence("candidate")["build"].is_null());
        let attempt = &mut run.steps[0].iterations[1].steps[0].attempts[0];
        attempt.profile = Some(json!("developer"));
        attempt.external = Some(external::External::new(external::Kind::LocalSession));
        assert!(run.build_evidence("candidate")["build"].is_null());
        let attempt = &mut run.steps[0].iterations[1].steps[0].attempts[0];
        attempt.external = Some(external::External::new(external::Kind::Command));
        attempt.intervention = Some(Default::default());
        assert!(run.build_evidence("candidate")["build"].is_null());
    }
}
