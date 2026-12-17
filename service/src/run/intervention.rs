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
            unreachable!()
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
        // Even changing an upstream output can route around a later gate.
        // Only allow plain, unprotected data graphs. New Step kinds default to denied.
        ensure!(
            definitions.iter().all(|s| s.get("result").is_some()
                && s.as_object().unwrap().keys().all(|k| matches!(
                    k.as_str(),
                    "id" | "name"
                        | "metadata"
                        | "position"
                        | "prompt"
                        | "promptFile"
                        | "waitSeconds"
                        | "outputs"
                        | "result"
                        | "next"
                ))),
            "Overrides require a data Workflow without protected or external Steps"
        );
        let def = &definitions[run.current];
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
            .context("Select an active wait Attempt")?;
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
        let tx = self.0.transaction()?;
        Self::save(&tx, &run, vec![event])?;
        tx.commit()?;
        Ok(json!({"run":run}))
    }
}
