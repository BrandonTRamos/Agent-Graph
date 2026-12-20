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
    // A path that cannot run, such as the exit of a Loop that always repeats.
    // Its Steps are still checked, but it never weakens a path that can.
    unreachable: bool,
}

impl<'a> Availability<'a> {
    fn declare(&mut self, prefix: &str, schema: &'a Value) {
        for (key, field) in schema["properties"].as_object().into_iter().flatten() {
            self.possible.insert(format!("{prefix}.{key}"), field);
        }
        for key in schema["required"].as_array().into_iter().flatten() {
            self.certain
                .insert(format!("{prefix}.{}", key.as_str().unwrap()));
        }
    }

    fn merge(&mut self, other: Self) {
        if other.unreachable && !self.unreachable {
            return;
        }
        if self.unreachable && !other.unreachable {
            *self = other;
            return;
        }
        self.possible.extend(other.possible);
        self.sessions.retain(|key| other.sessions.contains(key));
        self.certain.retain(|key| other.certain.contains(key));
    }

    fn check_mapping(&self, text: &str, target: &Value) -> Result<Value> {
        self.check(text, Some(target))?;
        Ok(Value::Null)
    }
    fn arrive(
        self,
        slot: &mut Option<Self>,
        incoming: &mut usize,
        dest: usize,
        ready: &mut VecDeque<usize>,
    ) {
        if let Some(previous) = slot {
            previous.merge(self);
        } else {
            *slot = Some(self);
        }
        *incoming -= 1;
        if *incoming == 0 {
            ready.push_back(dest);
        }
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
        fields.check_mapping(text, target)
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

// Where each Step lives: None at the top level, otherwise the ID of its Loop.
type Owners<'a> = HashMap<&'a str, Option<&'a str>>;

fn owners<'a>(steps: &'a Value, scope: Option<&'a str>, all: &mut Owners<'a>) -> Result<()> {
    for step in steps.as_array().unwrap() {
        let id = step["id"].as_str().unwrap();
        ensure!(
            all.insert(id, scope).is_none(),
            "Step {id}.id: duplicate Step"
        );
        if let Some(body) = super::body(step) {
            owners(body, Some(id), all)?;
        }
    }
    Ok(())
}

// Explain why a route target is not a Step of this scope.
fn crossing(owners: &Owners, scope: Option<&str>, to: &str) -> String {
    let Some(mut owner) = owners.get(to).copied() else {
        return format!("unknown Step {to}");
    };
    let mut entered = to;
    while owner != scope {
        let Some(id) = owner else {
            let id = scope.unwrap();
            return format!("{to} is outside Loop {id}. Route to {id} to request another pass");
        };
        entered = id;
        owner = owners[id];
    }
    format!("{to} is inside Loop {entered}. Route to {entered} instead")
}

static LOOP: std::sync::LazyLock<Value> = std::sync::LazyLock::new(
    || serde_json::json!({"properties":{"index":{"type":"integer","minimum":1},"history":{"type":"array"}},"required":["index","history"]}),
);

impl<'a> Availability<'a> {
    // Replace the loop variables and agent sessions with those of another scope.
    fn scoped(mut self, from: &Self) -> Self {
        let looping = |key: &String| key.starts_with("loop.");
        self.possible.retain(|key, _| !looping(key));
        self.certain.retain(|key| !looping(key));
        for (key, schema) in from.possible.iter().filter(|(key, _)| looping(key)) {
            self.possible.insert(key.clone(), schema);
        }
        self.certain
            .extend(from.certain.iter().filter(|key| looping(key)).cloned());
        self.sessions.clone_from(&from.sessions);
        self
    }

    // A pass sees everything before its Loop plus its own loop variables.
    // Sessions stay within the pass that opened them.
    fn pass(&self, body: &'a Value) -> Self {
        let mut own = Self::default();
        own.declare("loop", &LOOP);
        own.previous(body);
        self.clone().scoped(&own)
    }

    fn previous(&mut self, steps: &'a Value) {
        for step in super::all_steps(steps) {
            let id = step["id"].as_str().unwrap();
            for (name, schema) in step["outputs"]["properties"]
                .as_object()
                .into_iter()
                .flatten()
            {
                self.possible
                    .insert(format!("loop.previous.{id}.outputs.{name}"), schema);
            }
        }
    }
}

// All Commands, including those inside Loops, share one Workspace manifest.
// Identical declarations refresh a digest. Nested ones would give the same
// files two owners and leave one digest stale after a rebuild.
fn disposable_outputs(steps: &Value) -> Result<()> {
    let mut owners = std::collections::BTreeMap::new();
    for step in super::all_steps(steps) {
        let Some(roots) = step["command"]["disposableOutputs"].as_array() else {
            continue;
        };
        let id = step["id"].as_str().unwrap();
        ensure!(
            step["profile"] == "developer",
            "Step {id}: Disposable outputs require Developer"
        );
        for root in roots {
            let path = root.as_str().unwrap();
            ensure!(
                path.split('/')
                    .all(|part| !matches!(part, "" | "." | ".." | ".git")),
                "Step {id}: choose Workspace-relative output directories"
            );
            owners.entry(path).or_insert(id);
        }
    }
    for (&path, &id) in &owners {
        for (slash, _) in path.match_indices('/') {
            let ancestor = &path[..slash];
            if let Some(other) = owners.get(ancestor) {
                anyhow::bail!(
                    "Step {id}: output directory {path} is inside {ancestor} declared by Step {other}. Use separate directories or repeat the same root."
                );
            }
        }
    }
    Ok(())
}

pub fn graph(definition: &Value, files: &super::Files) -> Result<()> {
    record(&definition["inputs"]).context("inputs")?;
    let mut all = Owners::new();
    owners(&definition["steps"], None, &mut all)?;
    disposable_outputs(&definition["steps"])?;
    let mut initial = Availability::default();
    initial.declare("inputs", &definition["inputs"]);
    initial.declare("loop", &LOOP);
    initial.previous(&definition["steps"]);
    let ends = walk(&all, files, &definition["steps"], None, initial)?;
    if definition.get("outputs").is_some()
        && let Some(fields) = ends.exit
    {
        let outputs = &definition["outputs"];
        record(outputs).context("Workflow outputs")?;
        mapping(&fields, &definition["result"], outputs, "Workflow result")?;
    }
    Ok(())
}

// What is available where a pass, or the top-level graph, ends.
struct Ends<'a> {
    // No route taken: the graph finishes and an enclosing Loop exits.
    exit: Option<Availability<'a>>,
    // A route to the enclosing Loop: the pass asks for another.
    again: Option<Availability<'a>>,
}

fn walk<'a>(
    owners: &Owners<'a>,
    files: &'a super::Files,
    steps: &'a Value,
    scope: Option<&'a str>,
    start: Availability<'a>,
) -> Result<Ends<'a>> {
    let steps = steps.as_array().unwrap();
    let ids: HashMap<_, _> = steps
        .iter()
        .enumerate()
        .map(|(i, step)| (step["id"].as_str().unwrap(), i))
        .collect();
    // A route to the enclosing Loop arrives at a virtual Step after the last.
    let again = steps.len();
    let resolve = |to: &str, field: String| -> Result<usize> {
        if Some(to) == scope {
            return Ok(again);
        }
        ids.get(to)
            .copied()
            .with_context(|| format!("{field}: {}", crossing(owners, scope, to)))
    };
    for step in steps {
        if super::body(step).is_none() {
            let id = step["id"].as_str().unwrap();
            record(&step["outputs"]).with_context(|| format!("Step {id}.outputs"))?;
        }
    }
    let mut incoming = vec![0; steps.len() + 1];
    for step in steps {
        let id = step["id"].as_str().unwrap();
        for (category, to) in recovery_edges(step) {
            incoming[resolve(to, format!("Step {id}.recovery.{category}"))?] += 1;
        }
        if let Some(to) = step["loop"]["fallback"].as_str() {
            incoming[resolve(to, format!("Step {id}.loop.fallback"))?] += 1;
        }
        if let Some(edges) = step["next"].as_array() {
            for (n, edge) in edges.iter().enumerate() {
                let to = edge["to"].as_str().unwrap();
                incoming[resolve(to, format!("Step {id}.next[{n}].to"))?] += 1;
                ensure!(
                    edge.get("when").is_some() || n + 1 == edges.len(),
                    "Step {id}.next[{n}]: default must be last"
                );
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
    let mut paths = vec![None; steps.len() + 1];
    paths[0] = Some(start);
    while let Some(index) = ready.pop_front() {
        if index == again {
            continue;
        }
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
        if crate::execution::offline::reserved(&step["command"]) {
            crate::execution::offline::validate(&step["profile"], &step["command"])
                .with_context(|| format!("Step {id}: invalid reserved offline Command"))?;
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
            // A reviewer's area is instructions, so it may embed references.
            let mut config = config.clone();
            for (n, row) in config["reviewers"]
                .as_array_mut()
                .into_iter()
                .flatten()
                .enumerate()
            {
                if let Some(text) = row["area"].as_str().filter(|t| t.contains("{{")) {
                    super::interpolate(text, |reference| {
                        fields.check(reference, None)?;
                        Ok(String::new())
                    })
                    .with_context(|| format!("Step {id}.review.reviewers[{n}].area"))?;
                    row["area"] = serde_json::json!("area");
                }
            }
            mapping(
                &fields,
                &config,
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
        // Steps after an inline Loop read its final pass. A loop.fallback
        // receives a final pass that asked for another.
        let mut repeated = None;
        if let Some(body) = super::body(step) {
            let ends = walk(owners, files, body, Some(id), fields.pass(body))?;
            let absent = || Availability {
                unreachable: true,
                ..fields.clone()
            };
            repeated = Some(ends.again.map_or_else(absent, |a| a.scoped(&fields)));
            fields = ends.exit.map_or_else(absent, |e| e.scoped(&fields));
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
            crate::execution::offline::check_integration(&config["integration"])?;
            ensure!(
                config["integration"]["validation"]
                    .get("disposableOutputs")
                    .is_none(),
                "Step {id}: integration validation already runs in a disposable copy. Remove disposableOutputs"
            );
            let writes = super::parallel::agents(step).any(|s| s["profile"] == "developer");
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
                check_path(config, &format!("Step {id}, collection"), local)?;
            } else {
                super::parallel::dependencies(config, config["branches"].as_array().unwrap())
                    .with_context(|| format!("Step {id}.parallel"))?;
                for branch in config["branches"].as_array().unwrap() {
                    let name = branch["id"].as_str().unwrap();
                    check_path(branch, &format!("Step {id}, branch {name}"), fields.clone())?;
                }
            }
        }
        super::resolve_references(
            &step["result"],
            &step["outputs"],
            &format!("Step {id}.result"),
            &|text, target| fields.check_mapping(text, target),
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
            let dest = ids.get(to).copied().unwrap_or(again);
            let mut branch = fields.clone();
            // Test failures expose a validated Command result. No other failure
            // promises a value, including invalid agent output.
            branch.declare(&format!("steps.{id}.outputs"), &step["outputs"]);
            if category != "testFailure" {
                branch.certain.clone_from(&fields.certain);
            }
            branch.arrive(&mut paths[dest], &mut incoming[dest], dest, &mut ready);
        }
        fields.declare(&format!("steps.{id}.outputs"), &step["outputs"]);
        let can_exit = step["next"]
            .as_array()
            .and_then(|v| v.last())
            .is_none_or(|edge| edge.get("when").is_some());
        if can_exit {
            if let Some(exit) = &mut exits {
                exit.merge(fields.clone());
            } else {
                exits = Some(fields.clone());
            }
        }
        let fallback = step["loop"]
            .get("fallback")
            .map(|to| serde_json::json!({"to":to}));
        let routes = step["next"].as_array().map_or(0, Vec::len);
        for (n, edge) in step["next"]
            .as_array()
            .into_iter()
            .flatten()
            .chain(fallback.iter())
            .enumerate()
        {
            let fields = match &repeated {
                Some(fields) if n == routes => fields,
                _ => &fields,
            };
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
            let dest = ids
                .get(edge["to"].as_str().unwrap())
                .copied()
                .unwrap_or(again);
            branch.arrive(&mut paths[dest], &mut incoming[dest], dest, &mut ready);
        }
    }
    for (n, step) in steps.iter().enumerate() {
        ensure!(
            visited.contains(&n),
            "Step {}.next: cycle or unreachable Step",
            step["id"]
        );
    }
    Ok(Ends {
        exit: exits,
        again: paths[again].take(),
    })
}

fn check_path<'a>(branch: &'a Value, label: &str, mut fields: Availability<'a>) -> Result<()> {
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
        record(&inner["outputs"]).context(label.clone())?;
        super::resolve_references(
            &inner["result"],
            &inner["outputs"],
            &label,
            &|text, target| fields.check_mapping(text, target),
        )?;
        fields.declare(&format!("path.{name}.outputs"), &inner["outputs"]);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn join_waits_for_both_paths_and_keeps_only_shared_guarantees() {
        let shared = json!({"properties":{"id":{"type":"integer"}},"required":["id"]});
        let branch = json!({"properties":{"note":{"type":"string"}},"required":["note"]});
        let mut common = Availability::default();
        common.declare("inputs", &shared);
        common.sessions.insert("shared".into());
        let mut left = common.clone();
        left.declare("left", &branch);
        left.sessions.insert("left".into());
        let mut right = common;
        right.declare("right", &branch);

        let mut slot = None;
        let mut incoming = 2;
        let mut ready = VecDeque::new();
        left.arrive(&mut slot, &mut incoming, 7, &mut ready);
        assert!(ready.is_empty());
        right.arrive(&mut slot, &mut incoming, 7, &mut ready);
        assert_eq!(ready, [7]);
        let joined = slot.unwrap();
        assert_eq!(joined.sessions, HashSet::from(["shared".into()]));
        joined.check("{{inputs.id}}", None).unwrap();
        for path in ["left.note", "right.note"] {
            assert!(joined.check(&format!("{{{{{path}}}}}"), None).is_err());
            joined
                .check(&format!(r#"{{{{{path} ?? ""}}}}"#), None)
                .unwrap();
        }
    }

    #[test]
    fn unreachable_path_cannot_add_fields_or_weaken_guarantees_in_either_order() {
        let schema = json!({"properties":{"id":{"type":"integer"}},"required":["id"]});
        let mut live = Availability::default();
        live.declare("live", &schema);
        live.sessions.insert("active".into());
        let mut dead = Availability {
            unreachable: true,
            ..Default::default()
        };
        dead.declare("dead", &schema);
        for (mut first, second) in [(live.clone(), dead.clone()), (dead, live)] {
            first.merge(second);
            assert!(!first.unreachable);
            assert!(first.sessions.contains("active"));
            first.check("{{live.id}}", None).unwrap();
            assert!(first.check("{{dead.id ?? 0}}", None).is_err());
        }
    }

    #[test]
    fn integer_to_number_fallback_must_satisfy_both_schemas() {
        let source = json!({"properties":{"count":{"type":"integer","minimum":1}}});
        let target = json!({"type":"number","maximum":5});
        let mut fields = Availability::default();
        fields.declare("inputs", &source);
        for (value, valid) in [
            ("0", false),
            ("1", true),
            ("2.5", false),
            ("5", true),
            ("6", false),
        ] {
            let reference = format!("{{{{inputs.count ?? {value}}}}}");
            assert_eq!(
                fields.check(&reference, Some(&target)).is_ok(),
                valid,
                "{reference}"
            );
        }
    }

    #[test]
    fn nested_loop_replaces_outer_history_and_sessions_but_keeps_workflow_inputs() {
        let inputs = json!({"properties":{"id":{"type":"integer"}},"required":["id"]});
        let outer_body = json!([{"id":"parent","outputs":inputs}]);
        let inner_body = json!([{"id":"child","outputs":inputs}]);
        let mut fields = Availability::default();
        fields.declare("inputs", &inputs);
        let mut outer = fields.pass(&outer_body);
        outer.sessions.insert("review".into());
        let inner = outer.pass(&inner_body);
        assert!(inner.sessions.is_empty());
        inner.check("{{inputs.id}}", None).unwrap();
        inner.check("{{loop.index}}", None).unwrap();
        assert!(
            inner
                .check("{{loop.previous.parent.outputs.id ?? 0}}", None)
                .is_err()
        );
        assert!(
            inner
                .check("{{loop.previous.child.outputs.id}}", None)
                .is_err()
        );
        inner
            .check("{{loop.previous.child.outputs.id ?? 0}}", None)
            .unwrap();
        let restored = inner.scoped(&outer);
        assert!(restored.sessions.contains("review"));
        restored
            .check("{{loop.previous.parent.outputs.id ?? 0}}", None)
            .unwrap();
        assert!(
            restored
                .check("{{loop.previous.child.outputs.id ?? 0}}", None)
                .is_err()
        );
    }
}
