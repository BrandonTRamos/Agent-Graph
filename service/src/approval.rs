use crate::{
    Operation, Run, Store, now,
    run::Status,
    workflow::{Snapshot, revision},
};
use agent_graph_api::Trust;
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Default, Serialize, Deserialize)]
pub struct Policy {
    pub trust: Trust,
    pub generation: u64,
    approved: Option<Value>,
    full_access: Option<String>,
}

impl Policy {
    pub fn load(db: &Connection, key: &str) -> Result<Self> {
        let data: Option<String> = db
            .query_row("SELECT policy FROM authority WHERE source=?", [key], |r| {
                r.get(0)
            })
            .optional()?;
        Ok(data
            .map(|s| serde_json::from_str(&s))
            .transpose()?
            .unwrap_or_default())
    }
    pub fn reset(generation: u64) -> Self {
        Self {
            generation,
            ..Self::default()
        }
    }
    pub fn save(&self, db: &Connection, key: &str) -> Result<()> {
        db.execute(
            "INSERT OR REPLACE INTO authority VALUES (?,?)",
            (key, serde_json::to_string(self)?),
        )?;
        Ok(())
    }
}

impl Snapshot {
    pub fn key(&self) -> String {
        serde_json::to_string(&self.source).unwrap()
    }

    // Exclude only known presentation fields at their defined positions.
    // A result or a JSON Schema property named "layout" still affects execution.
    // The definition holds inline Loop bodies, so it is the whole execution.
    fn execution(&self) -> Value {
        json!({"definition":logic(self.definition.clone()),"files":self.files})
    }
}

pub fn logic(mut def: Value) -> Value {
    if !def.is_object() {
        return def;
    }
    for field in ["$schema", "name", "description", "layout", "metadata"] {
        def.as_object_mut().unwrap().remove(field);
    }
    strip_steps(&mut def);
    def
}

fn strip_steps(def: &mut Value) {
    for step in def
        .get_mut("steps")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        if !step.is_object() {
            continue;
        }
        for field in ["name", "position", "metadata"] {
            step.as_object_mut().unwrap().remove(field);
        }
        if let Some(body) = step.get_mut("loop") {
            strip_steps(body);
        }
        if let Some(parallel) = step.get_mut("parallel") {
            strip_steps(parallel);
            for path in parallel
                .get_mut("branches")
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                strip_steps(path);
            }
        }
        for edge in step
            .get_mut("next")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            if let Some(object) = edge.as_object_mut() {
                object.remove("metadata");
            }
        }
    }
}

fn diff(path: &str, before: Option<&Value>, after: Option<&Value>, changes: &mut Vec<Value>) {
    if before == after {
        return;
    }
    match (before, after) {
        (Some(Value::Object(old)), Some(Value::Object(new))) => {
            for name in old
                .keys()
                .chain(new.keys().filter(|k| !old.contains_key(*k)))
            {
                let escaped = name.replace('~', "~0").replace('/', "~1");
                diff(
                    &format!("{path}/{escaped}"),
                    old.get(name),
                    new.get(name),
                    changes,
                );
            }
        }
        (Some(Value::Array(old)), Some(Value::Array(new))) => {
            for i in 0..old.len().max(new.len()) {
                diff(&format!("{path}/{i}"), old.get(i), new.get(i), changes);
            }
        }
        _ => {
            let mut entry = json!({"path":path});
            if let Some(value) = before {
                entry["before"] = value.clone();
            }
            if let Some(value) = after {
                entry["after"] = value.clone();
            }
            changes.push(entry);
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Authorization {
    revision: String,
    pub generation: u64,
    trust: Trust,
    changes: Option<Vec<Value>>,
    pub(crate) sequence: u64,
    gate_passed: bool,
    full_access: bool,
    pub pending: Option<Decision>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[derive(PartialEq, Clone, Copy)]
enum DecisionKind {
    Start,
    Gate,
    FullAccess,
}
#[derive(Serialize, Deserialize)]
pub struct Decision {
    id: String,
    kind: DecisionKind,
    #[serde(rename = "stepId")]
    pub(crate) step_id: String,
    #[serde(default)]
    pub(crate) depth: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) source: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) call: Option<Value>,
    detail: String,
    changes: Vec<Value>,
}

impl Authorization {
    // Name the pass whose Step asks for the decision.
    pub(crate) fn identify(&self, pending: &mut Decision, snapshot: &Snapshot) {
        pending.source = Some(json!(snapshot.source));
        pending.call =
            Some(json!({"stepId":pending.step_id,"trust":self.trust,"revision":self.revision}));
    }
    pub(crate) fn allows_full_access(&self) -> bool {
        self.full_access && self.pending.is_none()
    }
    pub fn withdraw(&mut self) {
        self.gate_passed = false;
        if let Some(decision) = self.pending.take()
            && decision.kind == DecisionKind::Start
        {
            self.changes = Some(decision.changes);
        }
    }
    // A Loop pass runs under the file's approval: no start review of its own,
    // but a fresh gate and Full access decision each time a Step is reached.
    pub(crate) fn pass(&self, policy: &Policy) -> Self {
        Self {
            revision: self.revision.clone(),
            generation: self.generation,
            trust: self.trust,
            changes: None,
            sequence: self.sequence,
            gate_passed: false,
            full_access: policy.full_access.as_ref() == Some(&self.revision),
            pending: None,
        }
    }
    pub fn new(snapshot: &Snapshot, policy: Policy, actor: &crate::authority::Actor) -> Self {
        let execution = snapshot.execution();
        // An agent start leaves the approved revision and Step permissions intact.
        let changes = if matches!(actor, crate::authority::Actor::Agent(_))
            || policy.trust == Trust::Trusted
        {
            None
        } else {
            let mut changes = vec![];
            diff("", policy.approved.as_ref(), Some(&execution), &mut changes);
            (policy.trust == Trust::EveryRun || !changes.is_empty()).then_some(changes)
        };
        let revision = revision(execution.to_string().as_bytes());
        Self {
            generation: policy.generation,
            trust: policy.trust,
            full_access: policy.full_access.as_ref() == Some(&revision),
            revision,
            changes,
            sequence: 0,
            pending: None,
            gate_passed: false,
        }
    }
}

impl Authorization {
    fn request(&mut self, run: i64, kind: DecisionKind, detail: &str, changes: Vec<Value>) {
        self.sequence += 1;
        let id = format!("{}-{}-{}", run, self.sequence, self.revision);
        self.pending = Some(Decision {
            id,
            step_id: String::new(),
            depth: 0,
            source: None,
            call: None,
            kind,
            detail: detail.into(),
            changes,
        });
    }

    pub fn blocks_step(&mut self, run: i64, def: &Value, deployment_gate: Option<&str>) -> bool {
        if let Some(detail) = deployment_gate.or_else(|| def["approval"].as_str())
            && !self.gate_passed
        {
            self.request(run, DecisionKind::Gate, detail, vec![]);
            return true;
        }
        if def["profile"] == "fullAccess" && !self.full_access {
            self.request(
                run,
                DecisionKind::FullAccess,
                "Allow unrestricted Host access for this Run",
                vec![],
            );
            return true;
        }
        self.gate_passed = false;
        false
    }
}

impl Run {
    pub fn request_approval(&mut self, at: i64, events: &mut Vec<Value>) {
        let Some(auth) = &mut self.authorization else {
            return;
        };
        let Some(changes) = auth.changes.take() else {
            return;
        };
        auth.request(
            self.id,
            DecisionKind::Start,
            "Start this execution revision",
            changes,
        );
        self.approval_event(at, events);
    }

    pub fn approval_event(&mut self, at: i64, events: &mut Vec<Value>) {
        let mut event = self.event("approvalRequested", at);
        let pending = self
            .authorization
            .as_mut()
            .unwrap()
            .pending
            .as_mut()
            .unwrap();
        pending.step_id = event["stepId"].as_str().unwrap().into();
        self.status = Status::Paused;
        event["decision"] = json!(pending.id);
        event["scope"] = json!(pending.kind);
        events.push(event);
    }
}

impl Store {
    pub fn decide(&mut self, op: Operation) -> Result<Value> {
        let Operation::Decide {
            id,
            decision,
            approve,
            reason,
            remember,
        } = op
        else {
            anyhow::bail!("Operation unavailable in this context")
        };
        ensure!(!reason.trim().is_empty(), "Explain the decision");
        let mut run = self.load_run(id)?;
        let tx = self.transaction()?;
        let auth = run.authorization.as_mut().context("No decision pending")?;
        let pending = auth
            .pending
            .take()
            .filter(|p| p.id == decision)
            .context("Stale decision. Refresh the Run.")?;
        ensure!(
            !remember || (approve && pending.kind == DecisionKind::FullAccess),
            "Only Full access authorization can be remembered"
        );
        let at = now();
        let (auth, snapshot) = run
            .decision_scope(pending.depth)
            .context("Stale decision. Refresh the Run.")?;
        if approve {
            if pending.kind == DecisionKind::FullAccess {
                auth.full_access = true;
            }
            if pending.kind == DecisionKind::Gate {
                auth.gate_passed = true;
            } else {
                let key = snapshot.key();
                let mut policy = Policy::load(&tx, &key)?;
                if policy.generation == auth.generation {
                    if remember {
                        policy.full_access = Some(auth.revision.clone());
                    }
                    if pending.kind == DecisionKind::Start {
                        policy.approved = Some(snapshot.execution());
                    }
                    policy.save(&tx, &key)?;
                }
            }
            run.status = Status::Running;
        } else {
            auth.gate_passed = false;
            if pending.kind == DecisionKind::Start {
                auth.changes = Some(pending.changes);
            }
            run.status = Status::Failed;
            run.finished_at = Some(at);
        }
        let mut event = run.event(if approve { "approved" } else { "rejected" }, at);
        event["decision"] = json!(decision);
        event["scope"] = json!(pending.kind);
        event["actor"] = json!("local user");
        event["reason"] = json!(reason);
        event["remember"] = json!(remember);
        let mut events = vec![event];
        run.advance(&tx, at, &mut events);
        Self::save(&tx, &run, events)?;
        tx.commit()?;
        Ok(json!({"run":run}))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn step_names_inside_parallel_paths_are_presentation() {
        let def = |name: &str| {
            let step = json!({"id":"a","name":name,"result":{},"outputs":{}});
            json!({"steps":[
                {"id":"each","parallel":{"concurrency":1,"collection":"{{ inputs.items }}","steps":[step]}},
                {"id":"paths","parallel":{"concurrency":1,"branches":[{"id":"p","steps":[step]}]}}
            ]})
        };
        assert_eq!(super::logic(def("One")), super::logic(def("Two")));
    }
}

#[cfg(test)]
mod scope_tests {
    use super::*;

    fn snapshot() -> Snapshot {
        Snapshot {
            source: agent_graph_api::Source {
                project: None,
                file: "build.workflow.json".into(),
            },
            definition: json!({"steps":[{"id":"build","profile":"fullAccess","approval":"Ready?"}]}),
            inputs: json!({}),
            files: Default::default(),
            children: Default::default(),
            revision: String::new(),
        }
    }

    #[test]
    fn withdrawing_start_restores_the_same_changes_but_never_reuses_the_decision() {
        let snapshot = snapshot();
        let mut run = Run::start(7, "host".into(), 0, 1);
        run.authorization = Some(Authorization::new(
            &snapshot,
            Policy::reset(4),
            &crate::authority::Actor::Human,
        ));
        let mut events = vec![];
        run.request_approval(1, &mut events);
        let auth = run.authorization.as_mut().unwrap();
        let pending = auth.pending.as_ref().unwrap();
        let id = pending.id.clone();
        let changes = pending.changes.clone();
        assert!(!changes.is_empty());
        auth.withdraw();
        assert!(auth.pending.is_none());
        // A second cancellation cannot erase the changes awaiting review.
        auth.withdraw();
        assert_eq!(auth.changes.as_ref(), Some(&changes));
        run.request_approval(2, &mut events);
        let replacement = run
            .authorization
            .as_ref()
            .unwrap()
            .pending
            .as_ref()
            .unwrap();
        assert_ne!(replacement.id, id);
        assert_eq!(replacement.changes, changes);
    }

    #[test]
    fn a_new_pass_requires_fresh_permissions_and_identifies_the_reviewed_call() {
        let snapshot = snapshot();
        let mut parent =
            Authorization::new(&snapshot, Policy::reset(4), &crate::authority::Actor::Human);
        parent.full_access = true;
        parent.gate_passed = true;
        parent.sequence = 3;
        let step = &snapshot.definition["steps"][0];
        let mut pass = parent.pass(&Policy::reset(4));
        assert!(!pass.allows_full_access());
        assert_eq!(pass.generation, 4);
        assert!(pass.changes.is_none());
        assert!(pass.blocks_step(7, step, None));
        assert_eq!(pass.sequence, 4);
        let mut gate = pass.pending.take().unwrap();
        assert!(gate.kind == DecisionKind::Gate);
        gate.step_id = "build".into();
        pass.identify(&mut gate, &snapshot);
        assert_eq!(gate.source, Some(json!(snapshot.source)));
        assert_eq!(
            gate.call,
            Some(json!({"stepId":"build","trust":"onChange","revision":parent.revision}))
        );
        pass.gate_passed = true;
        assert!(pass.blocks_step(7, step, None));
        assert!(pass.pending.take().unwrap().kind == DecisionKind::FullAccess);
        pass.full_access = true;
        assert!(!pass.blocks_step(7, step, None));
        assert!(pass.blocks_step(7, step, None));
        assert!(pass.pending.as_ref().unwrap().kind == DecisionKind::Gate);
        pass.withdraw();
        assert!(pass.pending.is_none());
        assert!(pass.changes.is_none());
        assert!(pass.blocks_step(7, step, None));
    }

    #[test]
    fn remembered_access_is_revision_bound_and_suspended_during_a_gate() {
        let mut snapshot = snapshot();
        let policy = || Policy {
            full_access: Some(revision(snapshot.execution().to_string().as_bytes())),
            ..Default::default()
        };
        let remembered = policy();
        let mut auth = Authorization::new(&snapshot, policy(), &crate::authority::Actor::Human);
        assert!(auth.allows_full_access());
        assert!(auth.blocks_step(1, &snapshot.definition["steps"][0], None));
        assert!(!auth.allows_full_access());
        assert!(auth.pending.as_ref().unwrap().kind == DecisionKind::Gate);
        snapshot
            .files
            .insert("instructions.md".into(), "changed".into());
        let auth = Authorization::new(&snapshot, remembered, &crate::authority::Actor::Human);
        assert!(!auth.allows_full_access());
    }

    #[test]
    fn approval_diff_escapes_paths_and_preserves_null_additions_and_deletions() {
        let mut changes = vec![];
        diff(
            "",
            Some(&json!({"a~/b":[null,2]})),
            Some(&json!({"a~/b":[3],"new":null})),
            &mut changes,
        );
        assert_eq!(
            json!(changes),
            json!([
                {"path":"/a~0~1b/0","before":null,"after":3},
                {"path":"/a~0~1b/1","before":2},
                {"path":"/new","after":null}
            ])
        );
    }
}
