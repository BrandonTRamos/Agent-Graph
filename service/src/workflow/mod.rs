mod catalog;
mod check;
pub mod parallel;
mod prompts;
use agent_graph_api::{Operation, Source};
use anyhow::{Context, Result, bail, ensure};
pub use check::instance;
use rusqlite::OptionalExtension;
use serde_json::{Value, json};
use std::{fs, path::PathBuf, sync::LazyLock};

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct WorkspaceChoice {
    mode: agent_graph_api::WorkspaceMode,
    branch: Option<String>,
    retention_days: Option<u16>,
}

impl super::Service {
    // File access and schema validation must not hold the scheduler's store lock.
    pub fn workflow_action(
        &self,
        mut op: Operation,
        grant: Option<&crate::authority::Grant>,
    ) -> Result<Value> {
        let source = match &mut op {
            Operation::SetTriggers { source, .. }
            | Operation::Grant { source, .. }
            | Operation::Revoke { source, .. }
            | Operation::Access { source }
            | Operation::SetTrust { source, .. }
            | Operation::Reimport { source }
            | Operation::Prompt { source, .. }
            | Operation::LoadWorkflow { source }
            | Operation::ValidateWorkflow { source, .. }
            | Operation::SaveWorkflow { source, .. }
            | Operation::StartWorkflow { source, .. } => source,
            _ => anyhow::bail!("Operation unavailable in this context"),
        };
        if let Some(project) = &mut source.project {
            ensure!(project.is_absolute(), "Expected absolute project directory");
            *project = project.canonicalize()?;
        }
        path(source, false)?;
        let key = serde_json::to_string(source)?;
        let actor = grant
            .map(|g| g.authorize(&key, &op))
            .transpose()?
            .unwrap_or_else(|| "local user".into());
        let trusted_author = || -> Result<bool> {
            Ok(grant.is_some()
                && crate::approval::Policy::load(self.store.lock().unwrap().db(), &key)?.trust
                    == agent_graph_api::Trust::Trusted)
        };
        match &op {
            Operation::Grant { .. }
            | Operation::Revoke { .. }
            | Operation::Access { .. }
            | Operation::SetTrust { .. }
            | Operation::Reimport { .. } => {
                return self.store.lock().unwrap().access(&key, op);
            }
            _ => {}
        }
        match op {
            Operation::SetTriggers {
                source,
                revision,
                label,
            } => {
                let snapshot = read(&source)?;
                ensure!(
                    snapshot.revision == revision,
                    "Workflow changed. Reload before enabling Triggers."
                );
                self.subscribe(snapshot, label)
            }
            Operation::Prompt {
                source,
                file,
                text,
                revision,
            } => {
                if text.is_some() && revision.is_some() && trusted_author()? {
                    ensure!(
                        !read(&source)?.has_gate(),
                        "Trusted Workflow with gates requires owner review before editing Prompts"
                    );
                }
                prompts::edit(&source, &file, text, revision, grant.is_some())
            }
            Operation::LoadWorkflow { source } => load(&source),
            Operation::ValidateWorkflow { source, definition } => {
                checked(&source, &definition, &path(&source, false)?)?;
                Ok(json!({"valid":true}))
            }
            Operation::SaveWorkflow {
                source,
                definition,
                revision,
            } => {
                if revision.is_some() && trusted_author()? {
                    let before = read(&source)?;
                    if before.has_gate() {
                        // An author must not remove a gate, move the protected action
                        // ahead of it or reroute around it under automatic trust.
                        ensure!(
                            crate::approval::logic(before.definition)
                                == crate::approval::logic(definition.clone()),
                            "Trusted Workflow contains Human Approval Gates. Ask the owner to require review before editing execution."
                        );
                    }
                }
                let creating = revision.is_none();
                let reply = save(&source, definition, revision)?;
                if creating {
                    self.store
                        .lock()
                        .unwrap()
                        .access(&key, Operation::Reimport { source })?;
                    self.changes.send_replace(());
                }
                Ok(reply)
            }
            Operation::StartWorkflow {
                mode,
                branch,
                retention_days,
                trigger,
                source,
                inputs,
                revision,
            } => {
                let snapshot = if let Some(id) = &trigger {
                    let mut snapshot = read(&source)?;
                    ensure!(
                        revision.is_none_or(|r| r == snapshot.revision),
                        "Workflow revision changed. Reload before starting."
                    );
                    let kind = if grant.is_some() { "agent" } else { "manual" };
                    let rule = snapshot.definition["triggers"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .find(|r| r["id"] == *id && r["kind"] == kind)
                        .context("No matching Trigger for this caller")?;
                    ensure!(inputs.is_object(), "Expected event object");
                    let mapped = crate::triggers::map(rule, &inputs)?
                        .context("Event did not match Trigger filter")?;
                    snapshot.validate_inputs(&mapped)?;
                    snapshot.inputs = mapped;
                    snapshot
                } else {
                    capture(source, inputs, revision)?
                };
                let custom = mode != agent_graph_api::WorkspaceMode::Isolated
                    || branch.is_some()
                    || retention_days.is_some();
                ensure!(
                    !custom || (grant.is_none() && snapshot.source.project.is_some()),
                    "Workspace selection requires a person and a registered Project"
                );
                self.admit(
                    snapshot,
                    &actor,
                    grant,
                    trigger,
                    WorkspaceChoice {
                        mode,
                        branch,
                        retention_days,
                    },
                )
            }
            _ => anyhow::bail!("Operation unavailable in this context"),
        }
    }
    pub(crate) fn launch(
        &self,
        snapshot: Snapshot,
        actor: &str,
        request: Option<i64>,
        choice: WorkspaceChoice,
    ) -> Result<Value> {
        if let Some(path) = &snapshot.source.project {
            let path = path.canonicalize()?;
            let project = self
                .store
                .lock()
                .unwrap()
                .db()
                .query_row(
                    "SELECT id FROM projects WHERE path=?",
                    [path.to_str().context("Expected UTF-8 path")?],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(project) = project {
                if choice.mode == agent_graph_api::WorkspaceMode::Current {
                    ensure!(
                        !snapshot.has_executable_where(|s| s["profile"] != "readOnly"),
                        "Current checkout is read-only. Select a private Workspace for writers."
                    );
                }
                return self.start_in_workspace(
                    project,
                    path,
                    choice.mode,
                    choice.branch,
                    choice.retention_days,
                    |store, workspace| {
                        store.start_workflow(snapshot, actor, request, Some(workspace))
                    },
                );
            }
        }
        ensure!(
            choice.mode == agent_graph_api::WorkspaceMode::Isolated
                && choice.branch.is_none()
                && choice.retention_days.is_none(),
            "Register the Project first"
        );
        self.store
            .lock()
            .unwrap()
            .start_workflow(snapshot, actor, request, None)
    }
}

pub fn schema() -> Value {
    let schema: Value =
        serde_json::from_str(include_str!("../../../workflow.schema.json")).unwrap();
    #[cfg(debug_assertions)]
    if crate::provider::scripted_enabled() {
        let mut test = schema;
        test["$defs"]["step"]["properties"]["agent"]["properties"]["provider"]["enum"]
            .as_array_mut()
            .unwrap()
            .extend(["scripted", "scripted-claude", "scripted-agy"].map(Value::from));
        return test;
    }
    schema
}

type Files = std::collections::BTreeMap<String, String>;

// A borrowed view preserves extension fields and the exact JSON saved in
// the snapshot. Only this boundary classifies validated Step definitions.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum StepKind {
    Data,
    Wait,
    Agent,
    Command,
    Review,
    Script,
    Github,
    Loop,
    Parallel,
}
// A Step does exactly one kind of work, named by one of these fields. The
// schema states the same rule. A Wait is a result with waitSeconds.
const KINDS: [(&str, StepKind); 8] = [
    ("review", StepKind::Review),
    ("agent", StepKind::Agent),
    ("command", StepKind::Command),
    ("github", StepKind::Github),
    ("typescript", StepKind::Script),
    ("loop", StepKind::Loop),
    ("parallel", StepKind::Parallel),
    ("result", StepKind::Data),
];
impl StepKind {
    pub(crate) fn of(def: &Value) -> Self {
        // Runs stored before Workflows stopped calling other Workflows.
        if def.get("subworkflow").is_some() {
            return Self::Loop;
        }
        match KINDS.iter().find(|(field, _)| def.get(*field).is_some()) {
            Some((_, kind)) if *kind != Self::Data => *kind,
            _ if def.get("waitSeconds").is_some() => Self::Wait,
            _ => Self::Data,
        }
    }
    pub(crate) fn executable(self) -> bool {
        matches!(
            self,
            Self::Agent | Self::Command | Self::Review | Self::Script | Self::Github
        )
    }
    pub(crate) fn field(self) -> &'static str {
        match self {
            Self::Agent => "agent",
            Self::Command => "command",
            Self::Review => "review",
            Self::Script => "typescript",
            Self::Github => "github",
            Self::Loop => "loop",
            Self::Parallel => "parallel",
            Self::Data | Self::Wait => "outputs",
        }
    }
}
pub(crate) fn executable(step: &Value) -> bool {
    StepKind::of(step).executable()
}

/// The Steps of an inline Loop body.
pub(crate) fn body(step: &Value) -> Option<&Value> {
    step["loop"].get("steps")
}

/// Every Step in a list, followed by the Steps of its inline Loop bodies.
pub(crate) fn all_steps(steps: &Value) -> Vec<&Value> {
    let mut all = vec![];
    for step in steps.as_array().into_iter().flatten() {
        all.push(step);
        all.extend(body(step).map(all_steps).unwrap_or_default());
    }
    all
}

// Name the innermost Step at a schema error path such as /steps/2/loop/steps/0/next.
fn step_at<'a>(definition: &'a Value, path: &str) -> Option<&'a str> {
    let parts: Vec<_> = path.split('/').skip(1).collect();
    let (mut node, mut id) = (definition, None);
    let mut i = 0;
    while parts.get(i) == Some(&"steps") {
        node = node["steps"].get(parts.get(i + 1)?.parse::<usize>().ok()?)?;
        id = node["id"].as_str().or(id);
        if parts.get(i + 2) != Some(&"loop") {
            break;
        }
        node = &node["loop"];
        i += 3;
    }
    id
}

// The only fields of a Step whose Loop holds its body. The schema says the same.
const INLINE_FIELDS: [&str; 7] = [
    "id", "name", "position", "metadata", "approval", "loop", "next",
];

/// The first Step, on the main graph, in a Loop body or on a Parallel path, that
/// calls another Workflow. Only files and Runs from before ADR 0025 have one.
pub(crate) fn caller(steps: &Value) -> Option<&str> {
    all_steps(steps).into_iter().find_map(|step| {
        let paths = step["parallel"]["branches"]
            .as_array()
            .into_iter()
            .flatten();
        let path_steps = std::iter::once(&step["parallel"])
            .chain(paths)
            .flat_map(|path| path["steps"].as_array().into_iter().flatten());
        std::iter::once(step)
            .chain(path_steps)
            .find(|s| s.get("subworkflow").is_some())
            .map(|s| s["id"].as_str().unwrap_or("?"))
    })
}

// Explain removed and inline Loop rules before the schema reports a mismatch.
fn check_shape(steps: &Value) -> Result<()> {
    if let Some(id) = caller(steps) {
        bail!("Step {id}.subworkflow: a Workflow cannot call another Workflow. Inline its Steps.");
    }
    for step in all_steps(steps) {
        let id = step["id"].as_str().unwrap_or("?");
        let kinds: Vec<_> = KINDS
            .iter()
            .map(|(field, _)| *field)
            .filter(|field| step.get(field).is_some())
            .collect();
        ensure!(
            kinds.len() <= 1,
            "Step {id}: a Step does one kind of work. Keep one of {}.",
            kinds.join(", ")
        );
        ensure!(
            step["loop"].get("until").is_none(),
            "Step {id}.loop: a Loop has no until. Put its Steps in loop.steps and route back to {id} to request another pass."
        );
        if body(step).is_none() {
            continue;
        }
        // The body does the work. The Loop Step only names, places and routes it.
        for field in step.as_object().unwrap().keys() {
            ensure!(
                INLINE_FIELDS.contains(&field.as_str()),
                "Step {id}.{field}: a Loop declares no {field}. Its body Steps do the work and later Steps read them directly."
            );
        }
    }
    Ok(())
}

fn validate(definition: &Value, file: &std::path::Path) -> Result<Files> {
    let steps = all_steps(&definition["steps"]);
    let commands = steps
        .iter()
        .any(|s| executable(s) || parallel::agents(s).next().is_some());
    if commands {
        crate::execution::reject_credentials(definition)?;
    }
    check_shape(&definition["steps"])?;
    static VALIDATOR: LazyLock<jsonschema::Validator> =
        LazyLock::new(|| jsonschema::validator_for(&schema()).unwrap());
    if let Err(e) = VALIDATOR.validate(definition) {
        let path = e.instance_path().to_string();
        if let Some(id) = step_at(definition, &path) {
            anyhow::bail!("Step {id} ({path}): {e}");
        }
        anyhow::bail!("Workflow {path}: {e}");
    }
    crate::triggers::validate(definition)?;
    let mut files = Files::new();
    for step in steps {
        for (field, suffix) in [("promptFile", ".md"), ("scriptFile", ".ts")] {
            if let Some(name) = step[field].as_str() {
                let label = format!("Step {}.{field}", step["id"].as_str().unwrap());
                let mut asset = file.parent().unwrap().to_owned();
                ensure!(name.ends_with(suffix), "{label}: expected {suffix}");
                for part in std::path::Path::new(name).components() {
                    ensure!(
                        matches!(part, std::path::Component::Normal(_)),
                        "{label}: expected relative path within Workflow directory"
                    );
                    asset.push(part);
                    ensure!(!asset.is_symlink(), "{label}: symlinks not allowed");
                }
                ensure!(asset.is_file(), "{label}: missing file {name}");
                if !files.contains_key(name) {
                    files.insert(name.into(), fs::read_to_string(&asset).context(label)?);
                }
            }
        }
    }
    if commands {
        crate::execution::reject_credentials(&json!(files))?;
    }
    Ok(files)
}

fn path(source: &Source, create: bool) -> Result<PathBuf> {
    ensure!(
        source.file.ends_with(".workflow.json") && !source.file.contains('/'),
        "Expected a .workflow.json filename"
    );
    let (mut root, folder) = if let Some(project) = &source.project {
        ensure!(
            project.is_absolute() && project.is_dir(),
            "Expected absolute project directory"
        );
        let root = project.canonicalize()?;
        ensure!(
            !root.starts_with(agent_graph_api::state_dir()?.canonicalize()?),
            "Choose a project outside Agent Graph state and managed Workspaces"
        );
        (root, ".agent-graph")
    } else {
        let root = agent_graph_api::xdg_home("XDG_CONFIG_HOME", ".config")?;
        (root, "agent-graph")
    };
    for component in [folder, "workflows"] {
        root.push(component);
        ensure!(!root.is_symlink(), "Workflow directory cannot be a symlink");
        if create {
            fs::create_dir_all(&root)?;
        }
    }
    root.push(&source.file);
    ensure!(!root.is_symlink(), "Workflow file cannot be a symlink");
    Ok(root)
}

pub(crate) use crate::digest as revision;

pub(crate) fn load(source: &Source) -> Result<Value> {
    let snapshot = read(source)?;
    Ok(
        json!({"definition":snapshot.definition,"revision":snapshot.revision,"files":snapshot.files}),
    )
}

// Levels of nesting, counting the file and each inline Loop body on a path.
// A deeper Run could not be stored and read back.
const DEPTH: usize = 16;

fn read(source: &Source) -> Result<Snapshot> {
    let file = path(source, false)?;
    ensure!(file.is_file(), "Missing Workflow {}", source.file);
    let data = fs::read(&file).with_context(|| format!("Cannot load {}", source.file))?;
    let definition = serde_json::from_slice(&data)?;
    let (files, children) = checked(source, &definition, &file)?;
    Ok(Snapshot {
        source: source.clone(),
        definition,
        revision: revision(&data),
        files,
        children,
        inputs: Value::Null,
    })
}

fn checked(
    source: &Source,
    definition: &Value,
    file: &std::path::Path,
) -> Result<(Files, std::collections::BTreeMap<String, Snapshot>)> {
    let files = validate(definition, file)?;
    let children = bodies(&definition["steps"], 1, &|body| Snapshot {
        source: source.clone(),
        definition: json!({"inputs":definition["inputs"],"steps":body}),
        revision: String::new(),
        files: files.clone(),
        children: Default::default(),
        inputs: Value::Null,
    })?;
    check::graph(definition, &files)?;
    Ok((files, children))
}

// An inline Loop body becomes an anonymous child keyed by the Loop's ID, so
// passes reuse the nested-invocation scheduler. It shares the file's source,
// inputs and assets, and runs under the file's approval.
fn bodies(
    steps: &Value,
    depth: usize,
    inline: &impl Fn(&Value) -> Snapshot,
) -> Result<std::collections::BTreeMap<String, Snapshot>> {
    let mut children = std::collections::BTreeMap::new();
    for step in steps.as_array().unwrap() {
        if let Some(body) = body(step) {
            let id = step["id"].as_str().unwrap();
            ensure!(
                depth < DEPTH,
                "Step {id}.loop: nesting exceeds {DEPTH} levels"
            );
            let mut child = inline(body);
            child.children = bodies(body, depth + 1, inline)?;
            children.insert(id.to_string(), child);
        }
    }
    Ok(children)
}

fn save(source: &Source, definition: Value, expected: Option<String>) -> Result<Value> {
    let file = path(source, true)?;
    let (files, _) = checked(source, &definition, &file)?;
    let data = serde_json::to_string_pretty(&definition)? + "\n";
    use std::io::Write;
    let mut temp = tempfile::NamedTempFile::new_in(file.parent().unwrap())?;
    temp.write_all(data.as_bytes())?;
    temp.as_file().sync_all()?;
    let conflict = "Workflow revision changed. Reload before saving.";
    // Serialize the revision check and atomic replacement across editor requests.
    static SAVES: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = SAVES.lock().unwrap();
    if let Some(expected) = expected {
        ensure!(file.is_file() && !file.is_symlink(), conflict);
        ensure!(
            revision(&fs::read(&file).context(conflict)?) == expected,
            conflict
        );
        temp.persist(file)?;
    } else {
        temp.persist_noclobber(file).context(conflict)?;
    }
    Ok(json!({"definition":definition,"revision":revision(data.as_bytes()),"files":files}))
}

#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct Snapshot {
    pub source: Source,
    pub definition: Value,
    pub(crate) revision: String,
    pub inputs: Value,
    pub files: Files,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub children: std::collections::BTreeMap<String, Snapshot>,
}

impl Snapshot {
    pub(crate) fn has_executable_where(&self, predicate: fn(&Value) -> bool) -> bool {
        self.definition["steps"]
            .as_array()
            .unwrap()
            .iter()
            .any(|step| {
                (executable(step) && predicate(step)) || parallel::agents(step).any(predicate)
            })
            || self
                .children
                .values()
                .any(|child| child.has_executable_where(predicate))
    }

    pub fn validate_inputs(&self, inputs: &Value) -> Result<()> {
        if self.has_executable_where(|_| true) {
            crate::execution::reject_credentials(inputs)?;
        }
        check::instance(&self.definition["inputs"], inputs).context("inputs")?;
        parallel::check_inputs(&self.definition, inputs)
    }
    fn has_gate(&self) -> bool {
        self.definition["steps"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s.get("approval").is_some())
            || self.children.values().any(Self::has_gate)
    }
}

pub(crate) fn capture(source: Source, inputs: Value, expected: Option<String>) -> Result<Snapshot> {
    let mut snapshot = read(&source)?;
    ensure!(
        expected.is_none_or(|r| r == snapshot.revision),
        "Workflow revision changed. Reload before starting."
    );
    snapshot.validate_inputs(&inputs)?;
    snapshot.inputs = inputs;
    Ok(snapshot)
}

pub struct Reference<'a> {
    pub path: &'a str,
    pub fallback: Option<Value>,
}

impl<'a> Reference<'a> {
    pub fn parse(text: &'a str) -> Result<Self> {
        let body = text
            .strip_prefix("{{")
            .and_then(|s| s.strip_suffix("}}"))
            .context("Malformed reference")?;
        let (path, fallback) = match body.split_once("??") {
            Some((path, value)) => (
                path,
                Some(serde_json::from_str(value.trim()).context("Expected JSON fallback")?),
            ),
            None => (body, None),
        };
        Ok(Self {
            path: path.trim(),
            fallback,
        })
    }
}

pub fn prompt<'a>(step: &'a Value, files: &'a Files) -> Option<&'a str> {
    step["prompt"]
        .as_str()
        .or_else(|| files.get(step["promptFile"].as_str()?).map(String::as_str))
}

// A TypeScript Step holds its source inline or names a file beside the Workflow.
pub fn script<'a>(step: &'a Value, files: &'a Files) -> Option<&'a str> {
    step["script"]
        .as_str()
        .or_else(|| files.get(step["scriptFile"].as_str()?).map(String::as_str))
}

pub fn interpolate(
    mut text: &str,
    mut render: impl FnMut(&str) -> Result<String>,
) -> Result<String> {
    let mut result = String::new();
    while let Some((prefix, rest)) = text.split_once("{{") {
        result.push_str(prefix);
        let (expression, tail) = rest.split_once("}}").context("Unclosed reference")?;
        result.push_str(&render(&format!("{{{{{expression}}}}}"))?);
        text = tail;
    }
    result.push_str(text);
    Ok(result)
}

/// Validation and execution visit the same reference positions. Resolved values are
/// data, so never expand references embedded in user-supplied strings a second time.
pub fn resolve_references(
    value: &Value,
    schema: &Value,
    path: &str,
    map: &impl Fn(&str, &Value) -> Result<Value>,
) -> Result<Value> {
    match value {
        Value::Array(items) => items
            .iter()
            .enumerate()
            .map(|(i, item)| {
                resolve_references(item, &schema["items"], &format!("{path}[{i}]"), map)
            })
            .collect::<Result<Vec<_>>>()
            .map(Value::Array),
        Value::Object(fields) => fields
            .iter()
            .map(|(name, item)| {
                let val = resolve_references(
                    item,
                    &schema["properties"][name],
                    &format!("{path}.{name}"),
                    map,
                )?;
                Ok((name.clone(), val))
            })
            .collect::<Result<serde_json::Map<_, _>>>()
            .map(Value::Object),
        Value::String(text) if text.contains("{{") => {
            map(text, schema).with_context(|| path.to_owned())
        }
        other => Ok(other.clone()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    // The schema alone, as an editor or another tool would apply it.
    #[test]
    fn the_schema_admits_nothing_beside_an_inline_body() {
        let validator = jsonschema::validator_for(&super::schema()).unwrap();
        let record = json!({"type":"object","properties":{}});
        let body = json!([{"id":"tick","result":{},"outputs":record}]);
        let workflow = |extra: serde_json::Value| {
            let mut step = json!({"id":"spin","loop":{"steps":body}});
            step.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            json!({"name":"Looped","version":1,"inputs":record,"steps":[step]})
        };
        assert!(validator.is_valid(&workflow(json!({"approval":"Check","next":[]}))));
        for extra in [
            json!({"command":{"argv":["true"]},"profile":"developer"}),
            json!({"agent":{"provider":"codex","model":"m","effort":"low"},"profile":"readOnly","prompt":"Go"}),
            json!({"parallel":{"steps":[{"id":"b","result":{},"outputs":record}]}}),
            json!({"result":{},"outputs":record}),
            json!({"waitSeconds":5}),
            json!({"recovery":{}}),
        ] {
            assert!(!validator.is_valid(&workflow(extra.clone())), "{extra}");
        }
    }

    // The schema alone gives a Step exactly one kind of work, as the service does.
    #[test]
    fn the_schema_admits_one_kind_of_work_per_step() {
        let validator = jsonschema::validator_for(&super::schema()).unwrap();
        let record = json!({"type":"object","properties":{}});
        let script = json!({"id":"s","profile":"readOnly","script":"export default () => ({})",
            "typescript":{"inputSchema":record,"inputs":{}},"outputs":record});
        let workflow = |step: &serde_json::Value| json!({"name":"Mixed","version":1,"inputs":record,"steps":[step]});
        assert!(validator.is_valid(&workflow(&script)));
        for (field, value) in [
            ("command", json!({"argv":["true"]})),
            ("github", json!({"action":"readiness","repository":"o/r"})),
            ("result", json!({})),
            (
                "agent",
                json!({"provider":"codex","model":"m","effort":"low"}),
            ),
        ] {
            let mut mixed = script.clone();
            mixed[field] = value;
            assert!(!validator.is_valid(&workflow(&mixed)), "{field}");
        }
        let mut wait = json!({"id":"w","waitSeconds":5,"result":{},"outputs":record});
        assert!(validator.is_valid(&workflow(&wait)));
        wait.as_object_mut().unwrap().remove("result");
        assert!(!validator.is_valid(&workflow(&wait)));
        // A script file belongs to a TypeScript Step, or is frozen beside Data.
        let data = json!({"id":"d","scriptFile":"check.ts","result":{},"outputs":record});
        assert!(validator.is_valid(&workflow(&data)));
        let agent = json!({"id":"a","profile":"readOnly","prompt":"Go","scriptFile":"check.ts","outputs":record,
            "agent":{"provider":"codex","model":"m","effort":"low"}});
        assert!(!validator.is_valid(&workflow(&agent)));
    }
}
