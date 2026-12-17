use super::{Run, Snapshot, Status, Step, graph};
use crate::approval::{Authorization, Policy};
use anyhow::Result;
use serde_json::{Value, json};

impl Run {
    // The single public decision lives on the root. Apply it only to the
    // invocation that requested it, against that invocation's frozen content.
    pub(crate) fn decision_scope(&mut self, depth: usize) -> (&mut Authorization, &Snapshot) {
        let mut snapshot = self.snapshot.as_ref().unwrap();
        let mut auth = self.authorization.as_mut().unwrap();
        let mut step = &mut self.steps[self.current];
        for _ in 0..depth {
            snapshot = &snapshot.children[step.call_key()];
            let child = step.iterations.last_mut().unwrap();
            auth = child.authorization.as_mut().unwrap();
            step = &mut child.steps[child.current];
        }
        (auth, snapshot)
    }
}

impl Step {
    fn iteration_context(&self, index: usize, context: &Value, looping: bool) -> (Value, Value) {
        let history: Vec<_> = self.iterations[..index - 1]
            .iter()
            .enumerate()
            .map(|(i, run)| {
                let mut row = json!({"index":i+1,"steps":{},"outputs":run.outputs});
                for s in &run.steps {
                    if let Some(outputs) = s.attempts.last().and_then(|a| a.outputs.as_ref()) {
                        row["steps"][&s.id] = json!({"outputs":outputs});
                    }
                }
                row
            })
            .collect();
        let iteration =
            json!({"index":index,"previous":history.last().map(|r|&r["steps"]),"history":history});
        // Inside the body, previous refers to individual Steps. At the
        // call boundary only the declared return value is in scope.
        let mut view = context.clone();
        if looping {
            view["loop"] = json!({"index":index,"history":history,"previous":{}});
            if let Some(previous) = history.last() {
                view["loop"]["previous"][&self.id] = json!({"outputs":previous["outputs"]});
            }
        }
        (iteration, view)
    }
}

pub(super) struct Call<'a> {
    pub pause: &'a mut Option<Value>,
    pub db: &'a rusqlite::Connection,
    pub at: i64,
    pub events: &'a mut Vec<Value>,
    pub status: &'a mut Status,
    pub auth: &'a mut Authorization,
    pub id: i64,
    pub project: Option<i64>,
}

impl Call<'_> {
    // Reuse the graph scheduler within one Run. Child events carry the
    // entire path while the outer Step remains the desktop selection.
    fn advance_child(
        &mut self,
        step: &mut Step,
        snapshot: &Snapshot,
        index: usize,
        iteration: Value,
    ) {
        let child = step.iterations.last_mut().unwrap();
        // Store one snapshot per call site, shared by all its Iterations.
        let frozen = child.snapshot.get_or_insert_with(|| snapshot.clone());
        frozen.inputs = child.inputs.clone().unwrap();
        child.authorization.as_mut().unwrap().sequence = self.auth.sequence;
        let start = self.events.len();
        child.status = if *self.status == Status::Paused {
            Status::Paused
        } else {
            Status::Running
        };
        child.request_approval(self.at, self.events);
        if child.authorization.as_ref().unwrap().pending.is_none() {
            child.advance_graph(self.db, Some(iteration), self.at, self.events);
        }
        child.snapshot = None;
        for event in &mut self.events[start..] {
            let mut path = vec![
                json!({"iteration":index,"file":snapshot.source.file,"stepId":event["stepId"],"attempt":event["attempt"]}),
            ];
            if let Some(inner) = event["callPath"].as_array() {
                path.extend(inner.iter().cloned());
            }
            event["callPath"] = json!(path);
            event["stepId"] = json!(step.id);
            event["attempt"] = json!(step.attempts.len());
            event["project"] = json!(self.project);
            if event["kind"] == "succeeded" {
                event["kind"] = json!("callSucceeded");
            }
        }
        let auth = child.authorization.as_mut().unwrap();
        self.auth.sequence = auth.sequence;
        if let Some(mut pending) = auth.pending.take() {
            if pending.source.is_none() {
                auth.identify(&mut pending, snapshot, child.inputs.as_ref().unwrap());
                pending.call.as_mut().unwrap()["iteration"] = json!(index);
            }
            pending.depth += 1;
            pending.step_id = step.id.clone();
            self.auth.pending = Some(pending);
        }
    }

    pub fn advance(
        &mut self,
        step: &mut Step,
        snapshot: &Snapshot,
        def: &Value,
        context: &Value,
    ) -> Result<Option<(Value, bool)>> {
        let config = &def["loop"];
        let limit = step
            .limit
            .unwrap_or_else(|| config["maxIterations"].as_f64().unwrap_or(5.) as usize);
        let on_limit = config["onLimit"].as_str().unwrap_or("pause");
        loop {
            if step.iterations.len() >= limit
                && step
                    .iterations
                    .last()
                    .is_some_and(|c| c.status == Status::Succeeded)
            {
                if on_limit == "fail" {
                    anyhow::bail!("Loop {} exhausted its limit of {limit} Iterations", step.id)
                }
                self.auth.sequence += 1;
                *self.pause = Some(
                    json!({"id":format!("{}-loop-{}",self.id,self.auth.sequence),"stepId":step.id,"limit":limit,"until":def["loop"]["until"]}),
                );
                *self.status = Status::Paused;
                return Ok(None);
            }
            let fresh = step
                .iterations
                .last()
                .is_none_or(|c| c.status == Status::Succeeded);
            let index = step.iterations.len() + usize::from(fresh);
            let (iteration, mut view) =
                step.iteration_context(index, context, def.get("loop").is_some());
            if fresh {
                if *self.status == Status::Paused {
                    return Ok(None);
                }
                let inputs = crate::workflow::map_result(
                    &def["subworkflow"]["inputs"],
                    &snapshot.definition["inputs"],
                    "inputs",
                    &|text, _| Ok(graph::resolve(&view, text)),
                )?;
                snapshot.validate_inputs(&inputs)?;
                let policy = Policy::load(self.db, &snapshot.key())?;
                let auth = Authorization::new(snapshot, policy);
                let mut run = Run::new_graph(
                    self.id,
                    step.host.clone(),
                    self.at,
                    snapshot.clone(),
                    None,
                    auth,
                );
                run.inputs = Some(inputs);
                step.iterations.push(run);
            }
            self.advance_child(step, snapshot, index, iteration);
            let child = step.iterations.last_mut().unwrap();
            match child.status {
                Status::Succeeded => {}
                Status::Failed => anyhow::bail!("Subworkflow {} failed", snapshot.source.file),
                Status::Paused => {
                    *self.pause = child.loop_pause.take();
                    *self.status = Status::Paused;
                    return Ok(None);
                }
                _ => return Ok(None),
            }
            let outputs = child.outputs.clone().unwrap_or_default();
            let Some(config) = def.get("loop") else {
                return Ok(Some((outputs, false)));
            };
            crate::workflow::instance(&def["outputs"], &outputs)?;
            view["steps"][&step.id] = json!({"outputs":outputs});
            let rule = &config["until"];
            let actual = graph::lookup(&view, rule["ref"].as_str().unwrap());
            let value = actual.or_else(|| rule.get("fallback"));
            let done = if rule.get("exists").is_some() {
                value.is_some()
            } else {
                value == rule.get("equals")
            };
            let outcome = if done {
                "exit"
            } else if index >= limit {
                on_limit
            } else {
                "repeat"
            };
            let reason = match outcome {
                "exit" => "Stopping condition met",
                "repeat" => "Stopping condition unmet",
                "fallback" => "Loop limit reached. Taking fallback",
                "fail" => "Loop limit reached. Failing Run",
                _ => "Loop limit reached. Extend or cancel",
            };
            self.events.push(json!({
                "at":self.at, "kind":"loopEvaluated", "runId":self.id,
                "project":self.project, "stepId":step.id, "attempt":step.attempts.len(),
                "iteration":index, "limit":limit, "remaining":limit.saturating_sub(index), "rule":rule, "value":value,
                "outcome":outcome, "reason":reason,
            }));
            if done || outcome == "fallback" {
                return Ok(Some((outputs, !done)));
            }
        }
    }
}

impl Run {
    pub(super) fn extend(
        &mut self,
        db: &rusqlite::Connection,
        at: i64,
        actor: &str,
        decision: &str,
        additional: u32,
        reason: &str,
    ) -> Result<Vec<Value>, &'static str> {
        if self.status != Status::Paused
            || self
                .authorization
                .as_ref()
                .is_none_or(|auth| auth.pending.is_some())
        {
            return Err("Only a Loop limit pause can be extended");
        }
        let pause = self
            .loop_pause
            .take()
            .filter(|p| p["id"] == decision)
            .ok_or("Stale Loop decision")?;
        if additional == 0 || reason.trim().is_empty() {
            return Err("Supply a positive extension and reason");
        }
        let mut step = &mut self.steps[self.current];
        while step
            .iterations
            .last()
            .is_some_and(|c| c.status != Status::Succeeded)
        {
            let child = step.iterations.last_mut().unwrap();
            step = &mut child.steps[child.current];
        }
        let limit = step.iterations.len() + additional as usize;
        step.limit = Some(limit);
        self.status = Status::Running;
        let mut event = self.event("loopExtended", at);
        event["actor"] = json!(actor);
        event["decision"] = json!(decision);
        event["reason"] = json!(reason);
        event["loop"] = pause;
        event["limit"] = json!(limit);
        let mut events = vec![event];
        self.advance(db, at, &mut events);
        Ok(events)
    }
}
