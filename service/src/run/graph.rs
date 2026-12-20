use super::{Attempt, Run, Snapshot, Status, Step};
use serde_json::{Value, json};

impl Run {
    pub fn workflow(
        db: &rusqlite::Connection,
        id: i64,
        host: String,
        at: i64,
        snapshot: Snapshot,
        mut workspace: Option<crate::workspace::Workspace>,
        authorization: crate::approval::Authorization,
    ) -> (Self, Vec<Value>) {
        if let Some(ws) = &mut workspace {
            ws.sandbox_git = snapshot.has_executable_where(|step| step["profile"] != "readOnly");
        }
        let mut run = Self::new_graph(id, host, at, snapshot, workspace, authorization);
        let mut events = vec![run.event("started", at)];
        run.advance(db, at, &mut events);
        (run, events)
    }
    pub(super) fn new_graph(
        id: i64,
        host: String,
        at: i64,
        snapshot: Snapshot,
        workspace: Option<crate::workspace::Workspace>,
        authorization: crate::approval::Authorization,
    ) -> Self {
        let steps = snapshot.definition["steps"]
            .as_array()
            .unwrap()
            .iter()
            .map(|def| Step::new(def["id"].as_str().unwrap(), &host))
            .collect();
        Self {
            loop_pause: None,
            retry_at: None,
            outputs: None,
            repeat: false,
            id,
            workspace,
            coordinator: host,
            started_at: at,
            finished_at: None,
            status: Status::Running,
            sample: Default::default(),
            remaining_effects: None,
            steps,
            current: 0,
            snapshot: Some(snapshot),
            authorization: Some(authorization),
        }
    }

    // A Loop pass receives its starting scope from the caller: everything before it.
    pub(super) fn advance_graph(
        &mut self,
        db: &rusqlite::Connection,
        scope: Option<Value>,
        at: i64,
        events: &mut Vec<Value>,
    ) {
        let root = scope.is_none();
        self.advance_steps(db, scope, at, events);
        // Only the root knows both the frozen revision and complete Loop path.
        // Persist exactly what dispatch will send, before saving the Attempt.
        if root
            && self.status == Status::Running
            && let Some((_, def, _)) = self.pending_work()
        {
            let command = &def["command"];
            let correlate = command["resolveEnvironment"] == true
                && command["environment"]["AG_TEST_CONTEXT"] == "service-v1";
            if crate::execution::offline::reserved(command) {
                self.bind_offline_resources();
            }
            if correlate {
                self.bind_test_context();
            }
        }
    }

    fn bind_offline_resources(&mut self) {
        let mut policy = crate::execution::offline::resources(
            self.workspace.as_ref().map(|ws| ws.source.as_path()),
        );
        let attempt = self.active_attempt_mut().unwrap();
        if let Some(env) = attempt
            .resources
            .as_ref()
            .and_then(|r| r.get("environment"))
        {
            policy["environment"] = env.clone();
        }
        attempt.resources = Some(policy);
    }

    fn bind_test_context(&mut self) {
        let event = self.work_event("commandOutput", 0);
        let active = event["callPath"]
            .as_array()
            .and_then(|p| p.last())
            .unwrap_or(&event);
        let context = json!({
            "workflow":self.snapshot.as_ref().unwrap().revision,
            "run":self.id, "iteration":active["iteration"].as_u64().unwrap_or(1),
            "step":active["stepId"], "attempt":active["attempt"]
        });
        if let Some(resources) = self.active_attempt_mut().and_then(|a| a.resources.as_mut()) {
            resources["environment"]["AG_TEST_CONTEXT"] = json!(context.to_string());
        }
    }

    fn advance_steps(
        &mut self,
        db: &rusqlite::Connection,
        scope: Option<Value>,
        at: i64,
        events: &mut Vec<Value>,
    ) {
        if self
            .retry_at
            .is_some_and(|t| t > at || self.status == Status::Paused)
        {
            return;
        }
        self.retry_at = None;
        let snapshot = self.snapshot.as_ref().unwrap();

        let mut context = scope.unwrap_or_else(
            || json!({"inputs":snapshot.inputs,"steps":{},"loop":{"index":1,"history":[]}}),
        );
        let own = self.step_outputs(&snapshot.definition["steps"]);
        context["steps"]
            .as_object_mut()
            .unwrap()
            .extend(own.as_object().unwrap().clone());
        loop {
            if self.repeat {
                break;
            }
            let snapshot = self.snapshot.as_ref().unwrap();
            let def = &snapshot.definition["steps"][self.current];
            let kind = crate::workflow::StepKind::of(def);
            let step = &mut self.steps[self.current];
            if !step
                .attempts
                .last()
                .is_some_and(|a| a.status == Status::Running)
            {
                if self.status == Status::Paused {
                    return;
                }
                let script_inputs = def.get("typescript").map(|config| {
                    crate::workflow::resolve_references(
                        &config["inputs"],
                        &config["inputSchema"],
                        "inputs",
                        &|text, _| Ok(resolve(&context, text)),
                    )
                    .expect("validated TypeScript references")
                });
                let github_inputs = def.get("github").map(|config| {
                    crate::workflow::resolve_references(
                        config,
                        &Value::Null,
                        "github",
                        &|text, _| Ok(resolve(&context, text)),
                    )
                    .expect("validated GitHub references")
                });
                let gate = def["typescript"]["target"]
                    .as_str()
                    .map(|target| {
                        format!(
                            "Deploy revision {} to {}. {}",
                            script_inputs.as_ref().unwrap()["revision"],
                            target,
                            def["approval"]
                                .as_str()
                                .unwrap_or("Review the frozen script and target before approving.")
                        )
                    })
                    .or_else(|| {
                        crate::github::gate(github_inputs.as_ref()?, def["approval"].as_str()?)
                    });
                if self
                    .authorization
                    .as_mut()
                    .is_some_and(|auth| auth.blocks_step(self.id, def, gate.as_deref()))
                {
                    self.approval_event(at, events);
                    return;
                }
                let due_at = at + def["waitSeconds"].as_f64().unwrap_or_default() as i64 * 1000;
                let mut prompt = crate::workflow::prompt(def, &snapshot.files)
                    .map(|text| render_prompt(text, &context).expect("validated prompt"));
                if let Some(previous) = step.attempts.last()
                    && previous
                        .recovery
                        .as_ref()
                        .is_some_and(|r| r["category"] == "invalidOutput")
                    && let Some(text) = &mut prompt
                {
                    text.push_str(&format!(
                        "\nCorrect the previous result to satisfy the output schema. {}",
                        previous.error.as_deref().unwrap_or_default()
                    ));
                }
                step.attempts.push(Attempt {
                    due_at,
                    prompt,
                    profile: def.get("profile").cloned(),
                    external: super::external::External::plan(def),
                    resources: if let Some(config) = def.get("typescript") {
                        Some(json!({
                            "runtime":"Node 22.24.0", "inputs":script_inputs,
                            "brokerTarget":config.get("target"), "scriptFile":def["scriptFile"],
                            "workspace":"none", "network":false, "credentials":[], "subprocesses":false,
                            "timeoutSeconds":config["timeoutSeconds"].as_u64().unwrap_or(300)
                        }))
                    } else if let Some(config) = def.get("review") {
                        // Set the literal areas aside, resolve the other fields, then
                        // render each area once. Inserted text is never read again.
                        let mut config = config.clone();
                        let areas: Vec<_> = config["reviewers"].as_array_mut().into_iter().flatten()
                            .map(|row| row.get_mut("area").map(Value::take)).collect();
                        let mut args=crate::workflow::resolve_references(&config,&super::review::CONTRACT["inputs"],"review",&|text,_| Ok(resolve(&context,text))).expect("validated review references");
                        for (row, area) in args["reviewers"].as_array_mut().into_iter().flatten().zip(areas) {
                            if let Some(Value::String(text)) = area {
                                row["area"] = json!(render_prompt(&text, &context).expect("validated area"));
                            }
                        }
                        Some(json!({"review":args}))
                    } else if github_inputs.is_some() {
                        github_inputs
                    } else {
                        def.get("command").or(def.get("agent")).and_then(|_| {
                            let mut resources = crate::execution::ensure_enforceable(&def["profile"]).ok()?;
                            if def["command"]["resolveEnvironment"] == true {
                                resources["environment"] = crate::workflow::resolve_references(
                                    &def["command"]["environment"], &Value::Null, "environment",
                                    &|text, _| Ok(resolve(&context, text)),
                                ).expect("validated environment references");
                            }
                            Some(resources)
                        })
                    },
                    ..Attempt::new(step.attempts.len()+1,at)
                });
                if kind.executable()
                    || step.attempts.last().unwrap().external.is_some()
                    || due_at > at
                {
                    events.push(self.event("stepStarted", at));
                    return;
                }
            }
            let mut fallback = None;
            let outputs = if kind == crate::workflow::StepKind::Loop {
                let child = snapshot.children.get(&step.id).unwrap();
                let mut call = super::calls::Call {
                    db,
                    at,
                    events,
                    pause: &mut self.loop_pause,
                    status: &mut self.status,
                    auth: self.authorization.as_mut().unwrap(),
                    id: self.id,
                    project: self.workspace.as_ref().map(|ws| ws.project),
                };
                match call.advance(step, child, def, &context) {
                    Ok(Some((value, take_fallback))) => {
                        if take_fallback {
                            fallback = def["loop"]["fallback"].as_str();
                        }
                        Ok(value)
                    }
                    Ok(None) => return,
                    Err(error) => Err(error),
                }
            } else if kind.executable() || step.attempts.last().unwrap().external.is_some() {
                let attempt = step.attempts.last().unwrap();
                if let Some(error) = &attempt.error {
                    Err(anyhow::anyhow!("{error}"))
                } else if let Some(out) = &attempt.outputs {
                    Ok(out.clone())
                } else {
                    return;
                }
            } else if kind == crate::workflow::StepKind::Parallel {
                let event = json!({"runId":self.id,"stepId":step.id,"attempt":step.attempts.len(),"at":at,"project":self.workspace.as_ref().map(|ws|ws.project)});
                match super::parallel::advance(
                    step,
                    &mut super::calls::Call {
                        db,
                        at,
                        events,
                        pause: &mut self.loop_pause,
                        status: &mut self.status,
                        auth: self.authorization.as_mut().unwrap(),
                        id: self.id,
                        project: self.workspace.as_ref().map(|ws| ws.project),
                    },
                    def,
                    &mut context,
                    event,
                ) {
                    Ok(Some(outputs)) => Ok(outputs),
                    Ok(None) => return,
                    Err(error) => Err(error),
                }
            } else {
                match step
                    .attempts
                    .last()
                    .and_then(|a| a.intervention.as_ref())
                    .and_then(|i| i.outputs.clone())
                {
                    Some(outputs) => Ok(outputs),
                    None => result(def, &context),
                }
            };
            let attempt = step.attempts.last_mut().unwrap();
            attempt.finished_at = Some(at);
            let body = crate::workflow::body(def);
            let outputs = match outputs.and_then(|v| {
                if body.is_none() {
                    crate::workflow::instance(&def["outputs"], &v)?;
                }
                Ok(v)
            }) {
                Ok(v) => v,
                Err(error) => {
                    let reason = if kind.executable() {
                        format!("Step {}.{}: {error:#}", step.id, kind.field())
                    } else if kind == crate::workflow::StepKind::Parallel {
                        format!("Step {}.parallel: {error:#}", step.id)
                    } else if kind == crate::workflow::StepKind::Loop {
                        format!("{error:#}")
                    } else {
                        format!("Step {}.outputs{error}", step.id)
                    };
                    let category = if kind == crate::workflow::StepKind::Command
                        && attempt
                            .outputs
                            .as_ref()
                            .is_some_and(|v| v["timedOut"] == true)
                    {
                        "timeout"
                    } else if (def.get("result").is_some()
                        || attempt.external.as_ref().is_some_and(|op| {
                            matches!(
                                op.kind,
                                super::external::Kind::Session | super::external::Kind::Read
                            )
                        }))
                        && attempt.error.is_none()
                    {
                        "invalidOutput"
                    } else {
                        "execution"
                    };
                    if self.fail_step(category, reason, at, events) {
                        continue;
                    }
                    return;
                }
            };
            let effective = attempt
                .intervention
                .as_ref()
                .and_then(|i| i.outputs.as_ref())
                .unwrap_or(&outputs);
            if let Some(body) = body {
                let pass = step.iterations.last().unwrap().step_outputs(body);
                for (id, outputs) in pass.as_object().unwrap() {
                    context["steps"][id] = outputs.clone();
                }
            } else {
                context["steps"][&step.id] = json!({"outputs":effective});
            }
            let repair = kind == crate::workflow::StepKind::Command && outputs["exitCode"] != 0;
            let repair_reason =
                repair.then(|| format!("Command exited with status {}", outputs["exitCode"]));
            if repair && attempt.intervention.is_some() {
                self.fail_step(
                    "testFailure",
                    "A failed command cannot be overridden".into(),
                    at,
                    events,
                );
                return;
            }
            if repair {
                fallback = def["recovery"]["testFailure"]["fallback"].as_str();
                if fallback.is_none() && !super::dispatch::routes_exit(def, &outputs["exitCode"]) {
                    let reason = format!(
                        "Command exited with status {}. Inspect stderr and retry after repair.",
                        outputs["exitCode"]
                    );
                    self.fail_step("testFailure", reason, at, events);
                    return;
                }
                attempt.recovery = Some(
                    json!({"category":"testFailure","fallback":fallback,"nextAction":"Follow repair route"}),
                );
                attempt.error = Some(format!(
                    "Command exited with status {}. Following its recovery route.",
                    outputs["exitCode"]
                ));
            }
            attempt.outputs = Some(outputs);
            attempt.status = if repair {
                Status::Failed
            } else {
                Status::Succeeded
            };
            if repair {
                let mut event = self.event("stepFailed", at);
                let failed = self.steps[self.current].attempts.last().unwrap();
                event["error"] = json!(failed.error);
                event["recovery"] = json!(failed.recovery);
                events.push(event);
            } else {
                events.push(self.event("stepSucceeded", at));
            }
            let mut conditions = Vec::new();
            let mut destination = fallback;
            for edge in def["next"].as_array().into_iter().flatten() {
                if fallback.is_some() {
                    break;
                }
                if let Some(rule) = edge.get("when") {
                    let (actual, value, matched) = condition(&context, rule);
                    let mut evidence = json!({"rule":rule,"value":value,"matched":matched});
                    if rule.get("fallback").is_some() {
                        evidence["usedFallback"] = json!(actual.is_none());
                    }
                    conditions.push(evidence);
                    if !matched {
                        continue;
                    }
                }
                destination = edge["to"].as_str();
                break;
            }
            if def.get("next").is_some() || fallback.is_some() {
                let mut route = self.event("routed", at);
                if let Some(reason) = repair_reason {
                    route["reason"] = json!(reason);
                }
                route["conditions"] = json!(conditions);
                let choice = self.steps[self.current]
                    .attempts
                    .last()
                    .and_then(|a| a.intervention.as_ref())
                    .and_then(|i| i.branch.as_deref());
                if let Some(to) = choice {
                    route["originalTo"] = json!(destination);
                    destination = Some(to);
                }
                route["to"] = json!(destination);
                events.push(route);
            }
            let Some(to) = destination else { break };
            match self.steps.iter().position(|s| s.id == to) {
                Some(index) => self.current = index,
                // Only a Loop pass routes outside its own Steps: to its Loop.
                None => self.repeat = true,
            }
        }
        let definition = &self.snapshot.as_ref().unwrap().definition;
        if definition.get("outputs").is_some() {
            let result = result(definition, &context).and_then(|v| {
                crate::workflow::instance(&definition["outputs"], &v)?;
                Ok(v)
            });
            match result {
                Ok(v) => self.outputs = Some(v),
                Err(error) => {
                    self.status = Status::Failed;
                    self.finished_at = Some(at);
                    let mut event = self.event("failed", at);
                    event["error"] = json!(format!("Workflow outputs: {error:#}"));
                    events.push(event);
                    return;
                }
            }
        }
        self.status = Status::Succeeded;
        self.finished_at = Some(at);
        events.push(self.event("succeeded", at));
    }
}
pub(super) fn lookup<'a>(context: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(context, |v, key| v.get(key))
}

pub(super) fn result(def: &Value, context: &Value) -> anyhow::Result<Value> {
    crate::workflow::resolve_references(&def["result"], &def["outputs"], "result", &|text, _| {
        Ok(resolve(context, text))
    })
}

pub(super) fn resolve(context: &Value, text: &str) -> Value {
    let reference = crate::workflow::Reference::parse(text).expect("validated reference");
    lookup(context, reference.path)
        .cloned()
        .or(reference.fallback)
        .unwrap_or_default()
}

impl Run {
    // Outputs by Step ID. A finished inline Loop contributes the Steps of its
    // final pass in place of its own entry.
    pub(super) fn step_outputs(&self, defs: &Value) -> Value {
        let mut values = json!({});
        for (step, def) in self.steps.iter().zip(defs.as_array().unwrap()) {
            let Some(outputs) = step.attempts.last().and_then(Attempt::effective_outputs) else {
                continue;
            };
            match (crate::workflow::body(def), step.iterations.last()) {
                (Some(body), Some(pass)) => {
                    let pass = pass.step_outputs(body);
                    values
                        .as_object_mut()
                        .unwrap()
                        .extend(pass.as_object().unwrap().clone());
                }
                _ => values[&step.id] = json!({"outputs":outputs}),
            }
        }
        values
    }
}
pub(super) fn render_prompt(text: &str, context: &Value) -> anyhow::Result<String> {
    crate::workflow::interpolate(text, |key| {
        let value = resolve(context, key);
        Ok(value
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| value.to_string()))
    })
}
pub(super) fn condition<'a>(
    context: &'a Value,
    rule: &'a Value,
) -> (Option<&'a Value>, Option<&'a Value>, bool) {
    let actual = lookup(context, rule["ref"].as_str().expect("validated condition"));
    let value = actual.or_else(|| rule.get("fallback"));
    let matched = if rule.get("exists").is_some() {
        value.is_some()
    } else {
        value == rule.get("equals")
    };
    (actual, value, matched)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn condition_records_missing_actual_separately_from_fallback() {
        let rule = json!({"ref":"inputs.enabled","fallback":true,"equals":true});
        let missing = json!({"inputs":{}});
        assert_eq!(condition(&missing, &rule), (None, Some(&json!(true)), true));
        let disabled = json!({"inputs":{"enabled":false}});
        let actual = &disabled["inputs"]["enabled"];
        assert_eq!(
            condition(&disabled, &rule),
            (Some(actual), Some(actual), false)
        );
    }

    #[test]
    fn existence_checks_presence_even_for_false_and_zero() {
        let rule = json!({"ref":"inputs.value","exists":true});
        assert!(!condition(&json!({"inputs":{}}), &rule).2);
        for value in [json!(false), json!(0), json!("")] {
            assert!(condition(&json!({"inputs":{"value":value}}), &rule).2);
        }
    }

    #[test]
    fn prompt_renders_json_once_without_expanding_references_in_input_text() {
        let context = json!({"inputs":{"label":"{{inputs.other}}","other":"hidden","ids":[2,3]}});
        let text = r#"{{inputs.label}}:{{inputs.ids}}/{{inputs.missing ?? "n/a"}}"#;
        assert_eq!(
            render_prompt(text, &context).unwrap(),
            "{{inputs.other}}:[2,3]/n/a"
        );
    }
}
