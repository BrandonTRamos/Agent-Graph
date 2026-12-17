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
        let snapshot = run.snapshot.as_ref().context("Choose a Workflow Run")?;
        let definitions = snapshot.definition["steps"].as_array().unwrap();
        let def = &definitions[run.current];
        // Follow every possible edge, including recovery, not just the chosen
        // destination. An adjusted result may only feed unprotected data.
        let mut pending = vec![def];
        let mut seen = std::collections::HashSet::new();
        while let Some(node) = pending.pop() {
            if !seen.insert(node["id"].as_str().unwrap()) {
                continue;
            }
            let target = std::ptr::eq(node, def);
            ensure!(
                node.get("approval").is_none()
                    && node["profile"] != "fullAccess"
                    && (node.get("result").is_some()
                        || (target
                            && (node.get("command").is_some() || node.get("agent").is_some()))),
                "Intervention would affect a protected or external Step"
            );
            for dest in node["next"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|edge| &edge["to"])
                .chain(
                    node["recovery"]
                        .as_object()
                        .into_iter()
                        .flatten()
                        .filter_map(|(_, rule)| rule.get("fallback")),
                )
            {
                pending.push(
                    definitions
                        .iter()
                        .find(|d| d["id"] == *dest)
                        .context("Missing destination")?,
                );
            }
        }
        crate::execution::reject_credentials(&json!([reason, instructions, outputs]))?;
        if workflow::executable(def) {
            ensure!(
                instructions.is_none(),
                "Use live session actions to send instructions"
            );
        }
        let mut event = run.event("overridden", now());
        let step = &mut run.steps[run.current];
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
