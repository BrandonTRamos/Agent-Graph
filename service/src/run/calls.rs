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
    // The loop variables inside the body of pass `index`.
    fn iteration(&self, index: usize, defs: &Value) -> Value {
        let history: Vec<_> = self.iterations[..index - 1]
            .iter()
            .enumerate()
            .map(|(i, run)| {
                let mut row = json!({"index":i+1,"steps":{},"outputs":run.outputs});
                row["steps"] = run.step_outputs(defs);
                row
            })
            .collect();
        json!({"index":index,"previous":history.last().map(|r|&r["steps"]),"history":history})
    }

    // What a Subworkflow call's input mapping and until see. Inside the body,
    // previous refers to individual Steps. At the call boundary only the
    // declared return value is in scope.
    fn boundary(&self, context: &Value, iteration: &Value, looping: bool) -> Value {
        let mut view = context.clone();
        if looping {
            let history = &iteration["history"];
            view["loop"] = json!({"index":iteration["index"],"history":history,"previous":{}});
            if let Some(previous) = history.as_array().unwrap().last() {
                view["loop"]["previous"][&self.id] = json!({"outputs":previous["outputs"]});
            }
        }
        view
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
    fn advance_child(&mut self, step: &mut Step, snapshot: &Snapshot, index: usize, scope: Value) {
        let child = step.iterations.last_mut().unwrap();
        // Store one snapshot per call site, shared by all its Iterations.
        let frozen = child.snapshot.get_or_insert_with(|| snapshot.clone());
        if let Some(inputs) = &child.inputs {
            frozen.inputs = inputs.clone();
        }
        child.authorization.as_mut().unwrap().sequence = self.auth.sequence;
        let start = self.events.len();
        child.status = if *self.status == Status::Paused {
            Status::Paused
        } else {
            Status::Running
        };
        child.request_approval(self.at, self.events);
        if child.authorization.as_ref().unwrap().pending.is_none() {
            child.advance_graph(self.db, Some(scope), self.at, self.events);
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
                auth.identify(
                    &mut pending,
                    snapshot,
                    child.inputs.as_ref().unwrap_or(&Value::Null),
                );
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
        // An inline body runs as an anonymous child under the file's approval.
        // A pass ends by routing back to the Loop, which asks for another.
        let inline = crate::workflow::body(def).is_some();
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
            let iteration = step.iteration(index, &snapshot.definition["steps"]);
            // An inline pass shares the caller's scope and has no boundary.
            let mut view = if inline {
                Value::Null
            } else {
                step.boundary(context, &iteration, def.get("loop").is_some())
            };
            if fresh && inline {
                if *self.status == Status::Paused {
                    return Ok(None);
                }
                let policy = Policy::load(self.db, &snapshot.key())?;
                let pass = Run::new_graph(
                    self.id,
                    step.host.clone(),
                    self.at,
                    snapshot.clone(),
                    None,
                    self.auth.pass(&policy),
                );
                step.iterations.push(pass);
            } else if fresh {
                if *self.status == Status::Paused {
                    return Ok(None);
                }
                let inputs = crate::workflow::resolve_references(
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
            let scope = if inline {
                json!({"inputs":context["inputs"],"steps":context["steps"],"loop":iteration})
            } else {
                json!({"inputs":step.iterations.last().unwrap().inputs,"steps":{},"loop":iteration})
            };
            self.advance_child(step, snapshot, index, scope);
            let child = step.iterations.last_mut().unwrap();
            match child.status {
                Status::Succeeded => {}
                Status::Failed if inline => anyhow::bail!("Loop {} pass {index} failed", step.id),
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
            let mut event = json!({
                "at":self.at, "kind":"loopEvaluated", "runId":self.id,
                "project":self.project, "stepId":step.id, "attempt":step.attempts.len(),
                "iteration":index, "limit":limit, "remaining":limit.saturating_sub(index),
            });
            let done = if inline {
                !child.repeat
            } else {
                crate::workflow::instance(&def["outputs"], &outputs)?;
                view["steps"][&step.id] = json!({"outputs":outputs});
                let rule = &config["until"];
                let (_, value, done) = graph::condition(&view, rule);
                event["rule"] = rule.clone();
                event["value"] = json!(value);
                done
            };
            let outcome = if done {
                "exit"
            } else if index >= limit {
                on_limit
            } else {
                "repeat"
            };
            let reason = match outcome {
                "exit" if inline => "Pass ended without routing back",
                "repeat" if inline => "Pass routed back for another",
                "exit" => "Stopping condition met",
                "repeat" => "Stopping condition unmet",
                "fallback" => "Loop limit reached. Taking fallback",
                "fail" => "Loop limit reached. Failing Run",
                _ => "Loop limit reached. Extend or cancel",
            };
            event["outcome"] = json!(outcome);
            event["reason"] = json!(reason);
            self.events.push(event);
            if done || outcome == "fallback" {
                // Later Steps read an inline body's final pass directly.
                let outputs = if inline { json!({}) } else { outputs };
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
