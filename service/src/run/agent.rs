use super::Run;
use crate::{Service, Store, execution, now, provider};
use anyhow::{Context, Result, ensure};
use rusqlite::OptionalExtension;
use serde_json::{Value, json};

pub(super) struct ToolContext<'a> {
    pub reviewer: Option<usize>,
    pub workspace: &'a crate::workspace::Workspace,
    pub service: &'a Service,
    pub run: &'a Run,
    pub profile: &'a Value,
    pub scope: Option<Value>,
}
impl provider::Host for ToolContext<'_> {
    fn register_history(&self, key: &str, meta: std::fs::Metadata) -> Result<()> {
        use std::os::unix::fs::MetadataExt;
        self.service.store.lock().unwrap().db().execute(
            "INSERT INTO session_dirs(history,run,device,inode) VALUES (?,?,?,?)",
            (key, self.run.id, meta.dev() as i64, meta.ino() as i64),
        )?;
        Ok(())
    }
    fn check(&self) -> Result<()> {
        let (active,interrupted):(bool,bool)=self.service.store.lock().unwrap().db().query_row(
            "SELECT json_extract(state,'$.status') IN ('running','paused'),
             EXISTS(SELECT 1 FROM session_input WHERE id=?1 AND reviewer=?2 AND json_extract(input,'$.action')='interrupt')
             FROM runs WHERE id=?1",
            (self.run.id,slot(self.reviewer)),|r|Ok((r.get(0)?,r.get(1)?)),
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
            .db()
            .query_row(
                "DELETE FROM session_input WHERE id=?1 AND reviewer=?2 RETURNING input",
                (self.run.id, slot(self.reviewer)),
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
        execution::reject_credentials(&data)?;
        let mut store = self.service.store.lock().unwrap();
        let mut event = self.run.work_event(kind, now());
        event["data"] = data;
        if let Some(index) = self.reviewer {
            event["reviewerIndex"] = json!(index);
        }
        if let Some(scope) = &self.scope {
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
            let tx = store.transaction()?;
            let attempt = run.active_attempt_mut().context("Missing active Attempt")?;
            if let Some(index) = self.reviewer {
                attempt.resources.as_mut().unwrap()["round"]["reviewers"][index]["session"] =
                    event["data"].clone();
            } else {
                attempt.session = Some(event["data"].clone());
            }
            Store::save(&tx, &run, vec![event])?;
            tx.commit()?;
        } else {
            store.publish(&event)?;
        }
        self.service.changes.send_replace(());
        Ok(())
    }
    fn shell(&self, command: &str, timeout: u64) -> Result<Value> {
        ensure!(
            command.len() <= 64000 && !command.contains('\0'),
            "Invalid tool request"
        );
        self.event("agentTool", json!({"command":command}))?;
        let ws = self.workspace;
        let result = execution::run(
            ws,
            self.profile,
            &json!({"argv":["sh","-ec",command],"timeoutSeconds":timeout}),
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
        let attempt = invocation.current_attempt();
        let attempts = &invocation.steps[invocation.current].attempts;
        let fresh = attempts
            .iter()
            .rev()
            .nth(1)
            .and_then(|a| a.recovery.as_ref())
            .is_some_and(|r| r["category"] == "sessionUnavailable");
        let resume = match step["agent"]["resume"].as_str().filter(|_| !fresh) {
            // Only the immediate caller owns this Loop. Never search a parent
            // Loop, a skipped pass, another Step, or a failed Attempt for history.
            Some("loop.previous") => {
                let mut current = run;
                let mut previous = None;
                while let Some((child, earlier)) =
                    current.steps[current.current].iterations.split_last()
                {
                    previous = earlier.last();
                    current = child;
                }
                previous.and_then(|pass| {
                    let attempt = pass.steps[invocation.current].attempts.last()?;
                    (attempt.status == super::Status::Succeeded).then_some(())?;
                    attempt.session.as_ref()
                })
            }
            Some(id) => Some(
                invocation
                    .steps
                    .iter()
                    .find(|s| s.id == id)
                    .and_then(|s| s.attempts.last()?.session.as_ref())
                    .context("Earlier session unavailable")?,
            ),
            None => None,
        };
        let host = ToolContext {
            reviewer: None,
            workspace: run.workspace.as_ref().unwrap(),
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
            anyhow::bail!("Operation unavailable in this context")
        };
        let mut run = self.load_run(id)?;
        ensure!(
            matches!(run.status, super::Status::Running | super::Status::Paused)
                && self.has_work(id)?,
            "No active Agent Session"
        );
        let attempt = run.active_attempt_mut().context("Missing active Attempt")?;
        let (reviewer, session) =
            if let Some(rows) = attempt.resources.as_mut().and_then(|r| r.get_mut("round")) {
                let mut matches = rows["reviewers"]
                    .as_array_mut()
                    .unwrap()
                    .iter_mut()
                    .enumerate()
                    .filter(|(_, r)| r["session"]["turn"] == turn);
                let (index, row) = matches.next().context("Unknown reviewer turn")?;
                ensure!(matches.next().is_none(), "Ambiguous turn");
                (Some(index), &mut row["session"])
            } else {
                (
                    None,
                    attempt
                        .session
                        .as_mut()
                        .context("No active Agent Session")?,
                )
            };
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
        execution::reject_credentials(&input)?;
        session["actions"] = json!([]);
        let mut event = run.work_event("sessionAction", now());
        event["actor"] = json!(actor);
        if let Some(index) = reviewer {
            event["reviewerIndex"] = json!(index);
        }
        event["data"] = input.clone();
        let tx = self.transaction()?;
        tx.execute(
            "INSERT INTO session_input VALUES (?,?,?)",
            (id, slot(reviewer), input.to_string()),
        )
        .context("Session already has a pending action")?;
        Self::save(&tx, &run, vec![event])?;
        tx.commit()?;
        Ok(json!({"run":run}))
    }
}
fn slot(index: Option<usize>) -> i64 {
    index.map_or(-1, |i| i as i64)
}
