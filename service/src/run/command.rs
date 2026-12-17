use super::{Run, Status};
use crate::{Service, Store, execution, now};
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::sync::Arc;

impl Run {
    fn command_step(&self) -> Option<&Value> {
        let step = &self.snapshot.as_ref()?.definition["steps"][self.current];
        step.get("command").map(|_| step)
    }
    pub(crate) fn command_pending(&self) -> bool {
        self.command_step().is_some()
            && self.steps[self.current].attempts.last().is_some_and(|a| {
                a.status == Status::Running && a.error.is_none() && a.outputs.is_none()
            })
    }
}

impl Store {
    pub(crate) fn has_command(&self, id: i64) -> Result<bool> {
        Ok(self.0.query_row(
            "SELECT EXISTS(SELECT 1 FROM commands WHERE id=?)",
            [id],
            |r| r.get(0),
        )?)
    }
    pub fn recover_commands(&mut self) -> Result<()> {
        let ids = self
            .0
            .prepare("SELECT id FROM commands WHERE claimed=1")?
            .query_map([], |r| r.get(0))?
            .collect::<Result<Vec<i64>, _>>()?;
        for id in ids {
            self.finish_command(
                id,
                Err(anyhow::anyhow!(
                    "Command interrupted. Inspect the retained Workspace before retrying."
                )),
            )?;
        }
        Ok(())
    }

    fn finish_command(&mut self, id: i64, result: Result<Value>) -> Result<()> {
        let mut run = self.load_run(id)?;
        let tx = self.0.transaction()?;
        tx.execute("DELETE FROM commands WHERE id=?", [id])?;
        if run.command_pending() {
            let at = now();
            let mut event = run.event("commandFinished", at);
            let step = run.command_step().unwrap();
            let error = result
                .as_ref()
                .ok()
                .and_then(|out| command_failure(step, out));
            let a = run.steps[run.current].attempts.last_mut().unwrap();
            match result {
                Ok(out) => {
                    for field in ["exitCode", "timedOut", "durationMs"] {
                        event[field] = out[field].clone();
                    }
                    a.error = error;
                    a.outputs = Some(out);
                }
                Err(e) => a.error = Some(e.to_string()),
            }
            let mut events = vec![event];
            run.advance_graph(at, &mut events);
            Self::save(&tx, &run, events)?;
        }
        tx.commit()?;
        Ok(())
    }
}

impl Service {
    // Only dispatch after the transaction recording the Attempt has committed.
    pub fn dispatch_commands(self: &Arc<Self>) -> Result<()> {
        let ids = {
            let store = self.store.lock().unwrap();
            // Leave capacity for control requests, especially cancellation.
            let mut q = store.0.prepare(
                "UPDATE commands SET claimed=1 WHERE id IN (
                    SELECT id FROM commands WHERE claimed=0 ORDER BY id
                    LIMIT (SELECT max(0,8-count(*)) FROM commands WHERE claimed=1)
                ) RETURNING id",
            )?;
            q.query_map([], |r| r.get(0))?
                .collect::<Result<Vec<i64>, _>>()?
        };
        for id in ids {
            let service = self.clone();
            tokio::task::spawn_blocking(move || {
                let result = service.execute(id);
                if service
                    .store
                    .lock()
                    .unwrap()
                    .finish_command(id, result)
                    .is_err()
                {
                    eprintln!("Unable to record Command Step outcome. Check service storage.");
                }
                service.commands_finished.notify_all();
                service.changes.send_replace(());
                service.reschedule.notify_one();
            });
        }
        Ok(())
    }

    fn execute(&self, id: i64) -> Result<Value> {
        let run = self.store.lock().unwrap().load_run(id)?;
        let ws = run.workspace.as_ref().context(
            "Register the repository and start a Project Workflow to use a Command Step",
        )?;
        let step = run.command_step().context("Command unavailable")?;
        execution::resources(&step["profile"])?;
        ws.verify()?;
        execution::run(
            ws,
            &step["profile"],
            &step["command"],
            run.authorization.as_ref(),
            |chunk| {
                let store = self.store.lock().unwrap();
                let active: bool = store.0.query_row(
                    "SELECT json_extract(state,'$.status') IN ('running','paused') FROM runs WHERE id=?",
                    [id], |r|r.get(0)
                )?;
                anyhow::ensure!(active, "Command cancelled");
                if let Some((channel, data)) = chunk {
                    let mut event = run.event("commandOutput", now());
                    event[channel] = json!(data);
                    store
                        .0
                        .execute("INSERT INTO events(event) VALUES (?)", [event.to_string()])?;
                    self.changes.send_replace(());
                }
                Ok(())
            },
        )
    }
}

// A nonzero status is recoverable only through an explicit exitCode edge.
// A default success edge must never swallow a failed build.
fn command_failure(step: &Value, out: &Value) -> Option<String> {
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
    let Some(code) = out["exitCode"].as_i64() else {
        return Some("Command terminated by signal".into());
    };
    if code == 0 {
        return None;
    }
    let path = format!("steps.{}.outputs.exitCode", step["id"].as_str().unwrap());
    if step["next"].as_array().is_some_and(|edges| {
        edges
            .iter()
            .take_while(|e| e["when"]["ref"] == path && e["when"].get("equals").is_some())
            .any(|e| e["when"]["equals"] == code)
    }) {
        return None;
    }
    Some(format!(
        "Command exited with status {code}. Inspect stderr and retry after repair."
    ))
}
