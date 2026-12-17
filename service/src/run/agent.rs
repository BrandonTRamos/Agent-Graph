use super::Run;
use crate::{Service, Store, execution, now, provider};
use anyhow::{Context, Result, ensure};
use rusqlite::OptionalExtension;
use serde_json::{Value, json};

pub(super) struct Host<'a> {
    pub(super) scope: Option<(Value, &'a crate::workspace::Workspace)>,
    pub(super) service: &'a Service,
    pub(super) run: &'a Run,
    pub(super) profile: &'a Value,
}
impl provider::Host for Host<'_> {
    fn check(&self) -> Result<()> {
        let (active,interrupted):(bool,bool)=self.service.store.lock().unwrap().0.query_row(
            "SELECT json_extract(state,'$.status') IN ('running','paused'),
             EXISTS(SELECT 1 FROM session_input WHERE id=?1 AND json_extract(input,'$.action')='interrupt')
             FROM runs WHERE id=?1",
            [self.run.id],|r|Ok((r.get(0)?,r.get(1)?)),
        )?;
        ensure!(active, "Session cancelled");
        ensure!(
            !interrupted,
            "Session interrupted. Inspect Workspace before retrying."
        );
        Ok(())
    }
    fn input(&self) -> Result<Option<Value>> {
        if self.scope.is_some() {
            return Ok(None);
        }
        let input: Option<String> = self
            .service
            .store
            .lock()
            .unwrap()
            .0
            .query_row(
                "DELETE FROM session_input WHERE id=? RETURNING input",
                [self.run.id],
                |r| r.get(0),
            )
            .optional()?;
        let input: Option<Value> = input.map(|v| serde_json::from_str(&v)).transpose()?;
        ensure!(
            !input.as_ref().is_some_and(|v| v["action"] == "interrupt"),
            "Session interrupted. Inspect Workspace before retrying."
        );
        Ok(input)
    }
    fn event(&self, kind: &str, data: Value) -> Result<()> {
        execution::public_data(&data)?;
        let mut store = self.service.store.lock().unwrap();
        let mut event = self.run.command_event(kind, now());
        event["data"] = data;
        if let Some((scope, _)) = &self.scope {
            ensure!(
                kind != "sessionWaiting",
                "Parallel session needs operator input. Inspect the Workspace before retrying."
            );
            event
                .as_object_mut()
                .unwrap()
                .extend(scope.as_object().unwrap().clone());
            if let Some(data) = event["data"].as_object_mut() {
                data.remove("actions");
            }
        }
        if self.scope.is_none()
            && matches!(kind, "sessionStarted" | "sessionWaiting" | "sessionBusy")
        {
            let mut run = store.load_run(self.run.id)?;
            ensure!(
                matches!(run.status, super::Status::Running | super::Status::Paused),
                "Session cancelled"
            );
            let tx = store.0.transaction()?;
            run.active_attempt_mut()
                .context("Missing active Attempt")?
                .session = Some(event["data"].clone());
            Store::save(&tx, &run, vec![event])?;
            tx.commit()?;
        } else {
            store
                .0
                .execute("INSERT INTO events(event) VALUES (?)", [event.to_string()])?;
        }
        self.service.changes.send_replace(());
        Ok(())
    }
    fn shell(&self, command: &str) -> Result<Value> {
        ensure!(
            command.len() <= 64000 && !command.contains('\0'),
            "Invalid tool request"
        );
        self.event("agentTool", json!({"command":command}))?;
        let ws = self
            .scope
            .as_ref()
            .map(|(_, ws)| *ws)
            .or(self.run.workspace.as_ref())
            .context("Missing Workspace")?;
        let result = execution::run(
            ws,
            self.profile,
            &json!({"argv":["sh","-ec",command],"timeoutSeconds":120}),
            None,
            |chunk| {
                self.check()?;
                if let Some((channel, text)) = chunk {
                    self.event("agentTerminal", json!({channel:text}))?;
                }
                Ok(())
            },
        )?;
        self.event(
            "agentToolResult",
            json!({"exitCode":result["exitCode"],"timedOut":result["timedOut"]}),
        )?;
        if self.profile == "developer" {
            let status = execution::inspect_git(ws, &["status", "--short"])?;
            let head = execution::inspect_git(ws, &["rev-parse", "HEAD"])?;
            self.event("agentChanges", json!({"head":head,"status":status}))?;
        }
        Ok(result)
    }
}

impl Service {
    pub(super) fn agent(&self, run: &Run, invocation: &Run, step: &Value) -> Result<Value> {
        let attempt = invocation.steps[invocation.current]
            .attempts
            .last()
            .unwrap();
        let resume = step["agent"]["resume"]
            .as_str()
            .map(|id| {
                invocation
                    .steps
                    .iter()
                    .find(|s| s.id == id)
                    .and_then(|s| s.attempts.last()?.session.as_ref())
                    .context("Earlier session unavailable")
            })
            .transpose()?;
        let host = Host {
            scope: None,
            service: self,
            run,
            profile: &step["profile"],
        };
        provider::execute(
            &host,
            step,
            attempt.prompt.as_deref().context("Missing Prompt")?,
            resume,
        )
    }
}

impl Store {
    pub fn session_action(&mut self, op: crate::Operation, actor: &str) -> Result<Value> {
        let crate::Operation::SessionAction {
            id,
            turn,
            action,
            text,
        } = op
        else {
            unreachable!()
        };
        let mut run = self.load_run(id)?;
        ensure!(
            matches!(run.status, super::Status::Running | super::Status::Paused)
                && self.has_command(id)?,
            "No active Agent Session"
        );
        let session = run
            .active_attempt_mut()
            .context("Missing active Attempt")?
            .session
            .as_mut()
            .context("No active Agent Session")?;
        ensure!(
            session["turn"] == turn
                && session["actions"]
                    .as_array()
                    .is_some_and(|a| a.contains(&json!(action))),
            "Unsupported or stale session action. Refresh activity."
        );
        if matches!(action.as_str(), "reply" | "redirect") {
            ensure!(
                text.as_ref()
                    .is_some_and(|s| !s.trim().is_empty() && s.len() <= 16384),
                "Supply up to 16 KiB of instructions"
            );
        } else {
            ensure!(text.is_none(), "Unexpected text")
        }
        let input = json!({"turn":turn,"action":action,"text":text});
        execution::public_data(&input)?;
        session["actions"] = json!([]);
        let mut event = run.command_event("sessionAction", now());
        event["actor"] = json!(actor);
        event["data"] = input.clone();
        let tx = self.0.transaction()?;
        tx.execute(
            "INSERT INTO session_input VALUES (?,?)",
            (id, input.to_string()),
        )
        .context("Session already has a pending action")?;
        Self::save(&tx, &run, vec![event])?;
        tx.commit()?;
        Ok(json!({"run":run}))
    }
}
