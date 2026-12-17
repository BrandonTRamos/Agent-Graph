use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};

pub fn instance(schema: &Value, data: &Value) -> Result<()> {
    let validator = jsonschema::validator_for(schema)?;
    if let Err(error) = validator.validate(data) {
        bail!("{}: {error}", error.instance_path());
    }
    Ok(())
}

fn record(schema: &Value) -> Result<()> {
    jsonschema::validator_for(schema)?;
    for key in schema["required"].as_array().into_iter().flatten() {
        ensure!(
            schema["properties"].get(key.as_str().unwrap()).is_some(),
            "Undeclared required field {key}"
        );
    }
    Ok(())
}

fn compatible(from: &Value, to: &Value) -> bool {
    from == to || (from == "integer" && to == "number")
}

#[derive(Clone, Default)]
struct Availability<'a> {
    possible: HashMap<String, &'a Value>,
    certain: HashSet<String>,
    sessions: HashSet<String>,
}

impl<'a> Availability<'a> {
    fn declare(&mut self, prefix: &str, schema: &'a Value) {
        for (key, field) in schema["properties"].as_object().unwrap() {
            self.possible.insert(format!("{prefix}.{key}"), field);
        }
        for key in schema["required"].as_array().into_iter().flatten() {
            self.certain
                .insert(format!("{prefix}.{}", key.as_str().unwrap()));
        }
    }

    fn merge(&mut self, other: Self) {
        self.possible.extend(other.possible);
        self.sessions.retain(|key| other.sessions.contains(key));
        self.certain.retain(|key| other.certain.contains(key));
    }

    fn check(&self, text: &str, target: Option<&Value>) -> Result<()> {
        let reference = super::Reference::parse(text)?;
        let path = reference.path;
        let schema = self
            .possible
            .get(path)
            .with_context(|| format!("Unknown or unavailable reference {path}"))?;
        if let Some(target) = target {
            ensure!(
                compatible(&schema["type"], &target["type"]),
                "Incompatible reference {path}"
            );
        }
        if let Some(value) = reference.fallback {
            instance(schema, &value).context("Incompatible fallback")?;
            if let Some(target) = target {
                instance(target, &value).context("Incompatible fallback")?;
            }
        } else {
            ensure!(
                self.certain.contains(path),
                "{path} may be missing. Add an exists guard or a fallback."
            );
        }
        Ok(())
    }
}

fn mapping(fields: &Availability, value: &Value, schema: &Value, label: &str) -> Result<()> {
    for name in schema["required"].as_array().into_iter().flatten() {
        ensure!(
            value.get(name.as_str().unwrap()).is_some(),
            "{label}: missing {name}"
        );
    }
    for (name, item) in value.as_object().unwrap() {
        let target = &schema["properties"][name];
        ensure!(!target.is_null(), "{label}: undeclared field {name}");
        if !item.to_string().contains("{{") {
            instance(target, item).with_context(|| format!("{label}.{name}"))?;
        }
    }
    super::resolve_references(value, schema, label, &|text, target| {
        fields.check(text, Some(target))?;
        Ok(Value::Null)
    })?;
    Ok(())
}

fn recovery_edges(step: &Value) -> impl Iterator<Item = (&str, &str)> {
    step["recovery"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(category, rule)| Some((category.as_str(), rule["fallback"].as_str()?)))
}

pub fn graph(
    definition: &Value,
    files: &super::Files,
    children: &std::collections::BTreeMap<String, super::Snapshot>,
) -> Result<()> {
    // A caller's literals and assets enter the same snapshot and approval diff
    // as a command in its descendants. Reject credentials before saving either.
    if children
        .values()
        .any(|child| child.has_executable_where(|_| true))
    {
        crate::execution::reject_credentials(definition)?;
        crate::execution::reject_credentials(&serde_json::json!(files))?;
    }
    record(&definition["inputs"]).context("inputs")?;
    let steps = definition["steps"].as_array().unwrap();
    let mut ids = HashMap::new();
    for (i, step) in steps.iter().enumerate() {
        let id = step["id"].as_str().unwrap();
        ensure!(ids.insert(id, i).is_none(), "Step {id}.id: duplicate Step");
        record(&step["outputs"]).with_context(|| format!("Step {id}.outputs"))?;
    }
    let mut incoming = vec![0; steps.len()];
    for step in steps {
        let id = step["id"].as_str().unwrap();
        for (category, to) in recovery_edges(step) {
            let dest = ids
                .get(to)
                .with_context(|| format!("Step {id}.recovery.{category}: unknown Step {to}"))?;
            incoming[*dest] += 1;
        }
        if let Some(to) = step["loop"]["fallback"].as_str() {
            let dest = ids
                .get(to)
                .with_context(|| format!("Step {id}.loop.fallback: unknown Step {to}"))?;
            incoming[*dest] += 1;
        }
        if let Some(edges) = step["next"].as_array() {
            for (n, edge) in edges.iter().enumerate() {
                let to = edge["to"].as_str().unwrap();
                let dest = ids
                    .get(to)
                    .with_context(|| format!("Step {id}.next[{n}].to: unknown Step {to}"))?;
                ensure!(
                    edge.get("when").is_some() || n + 1 == edges.len(),
                    "Step {id}.next[{n}]: default must be last"
                );
                incoming[*dest] += 1;
            }
        }
    }
    // Only the first Step is an entry point. Visit joins once all paths are known.
    let mut ready = VecDeque::new();
    if incoming[0] == 0 {
        ready.push_back(0);
    }
    let mut visited = HashSet::new();
    let mut exits: Option<Availability> = None;
    let mut paths = vec![None; steps.len()];
    let mut initial = Availability::default();
    initial.declare("inputs", &definition["inputs"]);
    static LOOP: std::sync::LazyLock<Value> = std::sync::LazyLock::new(
        || serde_json::json!({"properties":{"index":{"type":"integer","minimum":1},"history":{"type":"array"}},"required":["index","history"]}),
    );
    initial.declare("loop", &LOOP);
    for step in steps {
        let id = step["id"].as_str().unwrap();
        for (name, schema) in step["outputs"]["properties"].as_object().unwrap() {
            initial
                .possible
                .insert(format!("loop.previous.{id}.outputs.{name}"), schema);
        }
    }
    paths[0] = Some(initial);
    while let Some(index) = ready.pop_front() {
        visited.insert(index);
        let step = &steps[index];
        let id = step["id"].as_str().unwrap();
        let mut fields = paths[index].take().unwrap();
        if ["timeout", "execution", "interrupted"]
            .iter()
            .any(|name| step["recovery"].get(name).is_some())
        {
            ensure!(
                step.get("command").is_some()
                    && matches!(step["profile"].as_str(), Some("developer" | "readOnly")),
                "Step {id}: local execution recovery requires an isolated Command Step"
            );
        }
        if step["command"]["resolveEnvironment"] == true {
            ensure!(
                matches!(step["profile"].as_str(), Some("developer" | "readOnly")),
                "Step {id}: environment references require Developer or Read-only"
            );
            for (name, value) in step["command"]["environment"]
                .as_object()
                .into_iter()
                .flatten()
            {
                let text = value.as_str().unwrap();
                if text.contains("{{") {
                    ensure!(
                        name.starts_with("AG_"),
                        "Step {id}: use AG_ for mapped variables"
                    );
                    fields
                        .check(text, Some(&serde_json::json!({"type":"string"})))
                        .with_context(|| format!("Step {id}.command.environment.{name}"))?;
                }
            }
        }
        if let Some(config) = step.get("review") {
            mapping(
                &fields,
                config,
                &crate::run::review::CONTRACT["inputs"],
                &format!("Step {id}.review"),
            )?;
            ensure!(
                step["outputs"] == crate::run::review::CONTRACT["outputs"],
                "Step {id}: use the Multi-Agent Review output schema"
            );
        }
        if let Some(config) = step.get("github") {
            crate::github::validate(config, &step["profile"], |text, kind| {
                fields.check(text, Some(&serde_json::json!({"type":kind})))
            })
            .with_context(|| format!("Step {id}.github"))?;
        }
        if let Some(child) = children.get(id) {
            let label = format!("Step {id}.subworkflow");
            ensure!(
                child.definition.get("outputs").is_some(),
                "{label}: child must declare outputs and result"
            );
            ensure!(
                child.definition["outputs"] == step["outputs"],
                "{label}: outputs must match child Workflow outputs"
            );
            mapping(
                &fields,
                &step["subworkflow"]["inputs"],
                &child.definition["inputs"],
                &format!("{label}.inputs"),
            )?;
        }
        if let Some(config) = step.get("typescript") {
            let label = format!("Step {id}.typescript.inputs");
            if config.get("target").is_some() {
                ensure!(
                    config["inputSchema"]["properties"]["revision"]["type"] == "string"
                        && config["inputs"]["revision"].is_string(),
                    "{label}: map a string revision for Deployment"
                );
            }
            record(&config["inputSchema"]).context(label.clone())?;
            mapping(&fields, &config["inputs"], &config["inputSchema"], &label)?;
        }
        if let Some(config) = step.get("parallel") {
            let writes = super::parallel::agents(step).any(|s| s["profile"] == "developer")
                || super::parallel::calls(step).any(|(key, _)| {
                    children[&key].has_executable_where(|s| {
                        s["profile"] == "developer" || s["profile"]["workspace"] == "write"
                    })
                });
            ensure!(
                writes == config.get("integration").is_some(),
                "Step {id}.parallel: configure integration.validation exactly when there are writers"
            );
            let results = &step["outputs"]["properties"]["results"];
            ensure!(
                results["type"] == "array"
                    && step["outputs"]["required"]
                        .as_array()
                        .is_some_and(|r| r.iter().any(|v| v == "results")),
                "Step {id}: require an outputs.results array"
            );
            let row = &results["items"];
            ensure!(
                row["type"] == "object"
                    && row["properties"]["id"]["type"] == "string"
                    && row["properties"]["outputs"]["type"] == "object",
                "Step {id}: outputs.results.items must declare a string id and object outputs"
            );
            if let Some(collection) = config["collection"].as_str() {
                fields
                    .check(collection, None)
                    .with_context(|| format!("Step {id}.parallel.collection"))?;
                let schema = fields.possible[super::Reference::parse(collection)?.path];
                let item = &schema["items"];
                ensure!(
                    schema["type"] == "array"
                        && item["type"] == "object"
                        && item["properties"].is_object()
                        && item["properties"]["id"]["type"] == "string"
                        && item["required"]
                            .as_array()
                            .is_some_and(|r| r.iter().any(|v| v == "id")),
                    "Step {id}: collection needs typed object items with a required string id"
                );
                // An item participates in the same field-reference contract as inputs.
                record(item).context("collection items")?;
                let mut local = fields.clone();
                local.declare("item", item);
                check_path(
                    id,
                    children,
                    config,
                    &format!("Step {id}, collection"),
                    local,
                )?;
            } else {
                super::parallel::dependencies(config, config["branches"].as_array().unwrap())
                    .with_context(|| format!("Step {id}.parallel"))?;
                for branch in config["branches"].as_array().unwrap() {
                    let name = branch["id"].as_str().unwrap();
                    check_path(
                        id,
                        children,
                        branch,
                        &format!("Step {id}, branch {name}"),
                        fields.clone(),
                    )?;
                }
            }
        }
        super::resolve_references(
            &step["result"],
            &step["outputs"],
            &format!("Step {id}.result"),
            &|text, target| {
                fields.check(text, Some(target))?;
                Ok(Value::Null)
            },
        )?;
        if let Some(agent) = step.get("agent") {
            ensure!(
                super::prompt(step, files).is_some_and(|p| !p.trim().is_empty()),
                "Step {id}.prompt: supply instructions"
            );
            if let Some(previous) = agent["resume"].as_str()
                && previous != "loop.previous"
            {
                ensure!(
                    fields.sessions.contains(previous),
                    "Step {id}.agent.resume: select a guaranteed earlier Agent Step"
                );
                let prior = &steps[ids[previous]];
                ensure!(
                    prior["agent"]["provider"] == agent["provider"]
                        && prior["profile"] == step["profile"],
                    "Step {id}.agent.resume: provider and profile must match"
                );
            }
            fields.sessions.insert(id.into());
        }
        if let Some(text) = super::prompt(step, files) {
            super::interpolate(text, |reference| {
                fields.check(reference, None)?;
                Ok(String::new())
            })
            .with_context(|| format!("Step {id}.prompt"))?;
        }
        for (category, to) in recovery_edges(step) {
            let dest = ids[to];
            let mut branch = fields.clone();
            // Test failures expose a validated Command result. No other failure
            // promises a value, including invalid agent output.
            branch.declare(&format!("steps.{id}.outputs"), &step["outputs"]);
            if category != "testFailure" {
                branch.certain.clone_from(&fields.certain);
            }
            if let Some(previous) = &mut paths[dest] {
                previous.merge(branch);
            } else {
                paths[dest] = Some(branch);
            }
            incoming[dest] -= 1;
            if incoming[dest] == 0 {
                ready.push_back(dest);
            }
        }
        fields.declare(&format!("steps.{id}.outputs"), &step["outputs"]);
        if let Some(until) = step["loop"].get("until") {
            let path = until["ref"].as_str().unwrap();
            let label = format!("Step {id}.loop.until");
            let schema = fields
                .possible
                .get(path)
                .with_context(|| format!("{label}: unavailable reference {path}"))?;
            if let Some(expected) = until.get("equals") {
                instance(schema, expected).context(label.clone())?;
                if let Some(value) = until.get("fallback") {
                    instance(schema, value).context(label)?;
                } else {
                    ensure!(
                        fields.certain.contains(path),
                        "{label}: {path} may be missing"
                    );
                }
            }
        }
        let can_exit = step["next"]
            .as_array()
            .and_then(|v| v.last())
            .is_none_or(|edge| edge.get("when").is_some());
        if can_exit && definition.get("outputs").is_some() {
            if let Some(exit) = &mut exits {
                exit.merge(fields.clone());
            } else {
                exits = Some(fields.clone());
            }
        }
        let fallback = step["loop"]
            .get("fallback")
            .map(|to| serde_json::json!({"to":to}));
        for (n, edge) in step["next"]
            .as_array()
            .into_iter()
            .flatten()
            .chain(fallback.iter())
            .enumerate()
        {
            let mut branch = fields.clone();
            if let Some(rule) = edge.get("when") {
                let path = rule["ref"].as_str().unwrap();
                let field = format!("Step {id}.next[{n}].when");
                let schema = fields
                    .possible
                    .get(path)
                    .with_context(|| format!("{field}: unavailable reference {path}"))?;
                if rule.get("exists").is_some() {
                    branch.certain.insert(path.into());
                } else {
                    if let Some(fallback) = rule.get("fallback") {
                        instance(schema, fallback).with_context(|| format!("{field}.fallback"))?;
                    } else {
                        ensure!(
                            fields.certain.contains(path),
                            "{field}: {path} may be missing"
                        );
                    }
                    instance(schema, &rule["equals"]).context(field)?;
                }
            }
            let dest = ids[edge["to"].as_str().unwrap()];
            if let Some(previous) = &mut paths[dest] {
                previous.merge(branch);
            } else {
                paths[dest] = Some(branch);
            }
            incoming[dest] -= 1;
            if incoming[dest] == 0 {
                ready.push_back(dest);
            }
        }
    }
    for (n, step) in steps.iter().enumerate() {
        ensure!(
            visited.contains(&n),
            "Step {}.next: cycle or unreachable Step",
            step["id"]
        );
    }
    if let Some(fields) = exits {
        let outputs = &definition["outputs"];
        record(outputs).context("Workflow outputs")?;
        mapping(&fields, &definition["result"], outputs, "Workflow result")?;
    }
    Ok(())
}

fn check_path<'a>(
    outer: &str,
    children: &std::collections::BTreeMap<String, super::Snapshot>,
    branch: &'a Value,
    label: &str,
    mut fields: Availability<'a>,
) -> Result<()> {
    let mut ids = HashSet::new();
    static BRANCH: std::sync::LazyLock<Value> = std::sync::LazyLock::new(|| {
        serde_json::json!({
            "properties":{"attempt":{"type":"integer"},"id":{"type":"string"}},"required":["attempt","id"]
        })
    });
    fields.declare("branch", &BRANCH);
    let mut milestones = HashSet::new();
    for inner in branch["steps"].as_array().unwrap() {
        let name = inner["id"].as_str().unwrap();
        let label = format!("{label}, Step {name}");
        ensure!(ids.insert(name), "{label}: duplicate Step");
        if let Some(milestone) = inner["milestone"].as_str() {
            ensure!(
                milestones.insert(milestone),
                "{label}: duplicate milestone {milestone}"
            );
        }
        if let Some(prompt) = inner["prompt"].as_str() {
            super::interpolate(prompt, |reference| {
                fields.check(reference, None)?;
                Ok(String::new())
            })
            .with_context(|| format!("{label}.prompt"))?;
        }
        if let Some(call) = inner.get("subworkflow") {
            let child = &children[&super::parallel::key(outer, branch, inner)];
            ensure!(
                child.definition["outputs"] == inner["outputs"],
                "{label}: outputs must match child Workflow outputs"
            );
            mapping(
                &fields,
                &call["inputs"],
                &child.definition["inputs"],
                &label,
            )?;
            ensure!(
                !child.has_executable_where(|s| s["profile"] == "fullAccess"),
                "Parallel calls require isolated profiles"
            );
        }
        record(&inner["outputs"]).context(label.clone())?;
        super::resolve_references(
            &inner["result"],
            &inner["outputs"],
            &label,
            &|text, target| {
                fields.check(text, Some(target))?;
                Ok(Value::Null)
            },
        )?;
        fields.declare(&format!("path.{name}.outputs"), &inner["outputs"]);
    }
    Ok(())
}
