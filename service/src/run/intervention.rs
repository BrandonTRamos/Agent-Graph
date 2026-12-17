use super::Status;
use crate::{Operation, Store, now, workflow};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Default, Deserialize, Serialize)]
pub(super) struct Intervention {
    pub outputs: Option<Value>,
    pub branch: Option<String>,
}

impl Store {
    pub fn override_step(&mut self, id: i64, op: Operation, actor: &str) -> Result<Value> {
        let Operation::OverrideStep {
            step_id,
            call_path,
            attempt,
            reason,
            instructions,
            outputs,
            branch,
            ..
        } = op
        else {
            anyhow::bail!("Operation unavailable in this context")
        };
        let mut run = self.load_run(id)?;
        ensure!(run.status == Status::Paused, "Pause this Run first");
        ensure!(
            run.authorization
                .as_ref()
                .is_some_and(|a| a.pending.is_none()),
            "Human approval required"
        );
        ensure!(run.snapshot.is_some(), "Choose a Workflow Run");
        let mut event = run.work_event("overridden", now());
        ensure!(
            event.get("callPath") == call_path.as_ref() && event.get("branchId").is_none(),
            "Refresh the Run and select the active call path"
        );
        // A Loop body is part of its file. Data it changes reaches every
        // Step of that file, not only the Steps of the body.
        let mut snapshot = run.snapshot.as_ref().unwrap();
        let file = snapshot;
        let mut step = &mut run.steps[run.current];
        while !step.iterations.is_empty() {
            // A Run stored before Workflows stopped calling other Workflows.
            let inline = snapshot.definition["steps"]
                .as_array()
                .unwrap()
                .iter()
                .any(|s| s["id"] == step.id && workflow::body(s).is_some());
            ensure!(
                inline,
                "This Run calls another Workflow, which Agent Graph no longer runs"
            );
            snapshot = &snapshot.children[&step.id];
            let child = step.iterations.last_mut().unwrap();
            step = &mut child.steps[child.current];
        }
        let def = snapshot.definition["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["id"] == step.id)
            .context("Missing Step")?;
        ensure!(
            local_change(snapshot, def, call_path.is_some(), file),
            "Intervention would affect a protected or external Step"
        );
        crate::execution::reject_credentials(&json!([reason, instructions, outputs]))?;
        if workflow::executable(def) {
            ensure!(
                instructions.is_none(),
                "Use live session actions to send instructions"
            );
        }

        ensure!(
            step.id == step_id && step.attempts.len() == attempt,
            "Refresh the Run and select the current Step and Attempt"
        );
        let current = step
            .attempts
            .last_mut()
            .filter(|a| a.status == Status::Running)
            .context("Select an active Attempt")?;
        ensure!(!reason.trim().is_empty(), "Explain the Intervention");
        ensure!(
            instructions.is_some() || outputs.is_some() || branch.is_some(),
            "Supply instructions, outputs or branch"
        );
        if let Some(value) = &outputs {
            workflow::instance(&def["outputs"], value).context("Invalid Step outputs")?;
        }
        if let Some(to) = &branch {
            ensure!(
                def["next"].as_array().is_some_and(|edges| edges
                    .iter()
                    .any(|edge| edge["to"] == *to && edge["when"].get("exists").is_none())),
                "Choose an outgoing Step without an existence guard"
            );
        }
        event["actor"] = json!(actor);
        event["reason"] = json!(reason);
        event["instructions"] = json!(instructions);
        event["outputs"] = json!(outputs);
        event["branch"] = json!(branch);
        if let Some(text) = instructions {
            ensure!(!text.trim().is_empty(), "Supply nonempty instructions");
            let prompt = current.prompt.get_or_insert_with(String::new);
            if !prompt.is_empty() {
                prompt.push('\n');
            }
            prompt.push_str(&text);
        }
        let adjustment = current.intervention.get_or_insert_default();
        if outputs.is_some() {
            adjustment.outputs = outputs;
        }
        if branch.is_some() {
            adjustment.branch = branch;
        }
        let tx = self.transaction()?;
        Self::save(&tx, &run, vec![event])?;
        tx.commit()?;
        Ok(json!({"run":run}))
    }
}

// Explore *all* normal and recovery routes before the first protected
// operation. Every path must terminate locally or reach the very same
// operation. Neither skipped nor replaced data may flow across that cut.
fn local_change(
    snapshot: &super::Snapshot,
    target: &Value,
    nested: bool,
    file: &super::Snapshot,
) -> bool {
    let def = &snapshot.definition;
    let steps = def["steps"].as_array().unwrap();
    let mut pending = vec![target];
    let mut local = std::collections::HashSet::new();
    let mut exits = std::collections::HashSet::new();
    while let Some(node) = pending.pop() {
        let id = node["id"].as_str().unwrap();
        let first = std::ptr::eq(node, target);
        if node.get("approval").is_some()
            || node["profile"] == "fullAccess"
            || !(node.get("result").is_some()
                || first && (node.get("command").is_some() || node.get("agent").is_some()))
        {
            if first {
                return false;
            }
            exits.insert(Some(id));
            continue;
        }
        if !local.insert(id) {
            continue;
        }
        let edges = node["next"].as_array().map_or(&[][..], Vec::as_slice);
        if !edges.iter().any(|e| e.get("when").is_none()) {
            exits.insert(None);
        }
        for dest in edges.iter().map(|edge| &edge["to"]).chain(
            node["recovery"]
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(_, rule)| rule.get("fallback")),
        ) {
            let Some(next) = steps.iter().find(|s| s["id"] == *dest) else {
                return false;
            };
            pending.push(next);
        }
    }
    if exits.len() != 1 {
        return false;
    }
    if !nested && exits.contains(&None) {
        return true;
    }
    // References use literal Step identifiers. Check frozen prompt files
    // too, and fail closed on whole-history references in Loop bodies.
    let reads = |text: &str| {
        text.contains("loop.history")
            || local.iter().any(|id| {
                text.contains(&format!("steps.{id}."))
                    || text.contains(&format!("loop.previous.{id}."))
            })
    };
    // Judge each Step by its own fields. A Loop's body Steps are judged separately.
    let own = |step: &Value| {
        let mut step = step.clone();
        if let Some(config) = step.get_mut("loop").and_then(Value::as_object_mut) {
            config.remove("steps");
        }
        step.to_string()
    };
    !reads(&file.definition["result"].to_string())
        && steps.iter().all(|s| {
            let body = own(s);
            !body.contains("loop.history") && !body.contains("loop.previous.")
        })
        && workflow::all_steps(&file.definition["steps"])
            .into_iter()
            .all(|s| local.contains(s["id"].as_str().unwrap()) || !reads(&own(s)))
        && !file.files.values().any(|text| reads(text))
}
