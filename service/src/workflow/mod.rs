mod check;
pub mod parallel;
mod prompts;
use agent_graph_api::{Operation, Source};
use anyhow::{Context, Result, ensure};
pub use check::instance;
use rusqlite::OptionalExtension;
use serde_json::{Value, json};
use std::{env, fs, path::PathBuf, sync::LazyLock};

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
            _ => unreachable!(),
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
                let snapshot = read(&source, &mut vec![])?;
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
                if grant.is_some()
                    && text.is_some()
                    && revision.is_some()
                    && crate::approval::Policy::load(&self.store.lock().unwrap().0, &key)?.trust
                        == agent_graph_api::Trust::Trusted
                {
                    ensure!(
                        !read(&source, &mut vec![])?.has_gate(),
                        "Trusted Workflow with gates requires owner review before editing Prompts"
                    );
                }
                let projects = if source.project.is_none() {
                    let store = self.store.lock().unwrap();
                    let mut query = store.0.prepare("SELECT path FROM projects")?;
                    query
                        .query_map([], |r| r.get::<_, String>(0))?
                        .collect::<Result<Vec<_>, _>>()?
                } else {
                    vec![]
                };
                prompts::edit(&source, &file, text, revision, grant.is_some(), projects)
            }
            Operation::LoadWorkflow { source } => load(&source),
            Operation::ValidateWorkflow { source, definition } => {
                let files = validate(&definition, &path(&source, false)?)?;
                let children = children(&source, &definition, &mut vec![])?;
                check::graph(&definition, &files, &children)?;
                Ok(json!({"valid":true}))
            }
            Operation::SaveWorkflow {
                source,
                definition,
                revision,
            } => {
                if revision.is_some()
                    && grant.is_some()
                    && crate::approval::Policy::load(&self.store.lock().unwrap().0, &key)?.trust
                        == agent_graph_api::Trust::Trusted
                {
                    let before = read(&source, &mut vec![])?;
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
                    let mut snapshot = read(&source, &mut vec![])?;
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
            _ => unreachable!(),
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
                .0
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
    Call,
    Parallel,
}
impl StepKind {
    pub(crate) fn of(def: &Value) -> Self {
        for (field, kind) in [
            ("review", Self::Review),
            ("agent", Self::Agent),
            ("command", Self::Command),
            ("github", Self::Github),
            ("typescript", Self::Script),
            ("subworkflow", Self::Call),
            ("parallel", Self::Parallel),
            ("waitSeconds", Self::Wait),
        ] {
            if def.get(field).is_some() {
                return kind;
            }
        }
        Self::Data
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
            Self::Call => "subworkflow",
            Self::Parallel => "parallel",
            Self::Data | Self::Wait => "outputs",
        }
    }
}
pub(crate) fn executable(step: &Value) -> bool {
    StepKind::of(step).executable()
}

fn validate(definition: &Value, file: &std::path::Path) -> Result<Files> {
    let commands = definition["steps"].as_array().is_some_and(|steps| {
        steps
            .iter()
            .any(|s| executable(s) || parallel::agents(s).next().is_some())
    });
    if commands {
        crate::execution::reject_credentials(definition)?;
    }
    static VALIDATOR: LazyLock<jsonschema::Validator> =
        LazyLock::new(|| jsonschema::validator_for(&schema()).unwrap());
    if let Err(e) = VALIDATOR.validate(definition) {
        let path = e.instance_path().to_string();
        if let Some(index) = path
            .strip_prefix("/steps/")
            .and_then(|p| p.split('/').next())
            .and_then(|p| p.parse::<usize>().ok())
            && let Some(id) = definition["steps"][index]["id"].as_str()
        {
            anyhow::bail!("Step {id} ({path}): {e}");
        }
        anyhow::bail!("Workflow {path}: {e}");
    }
    crate::triggers::validate(definition)?;
    let mut files = Files::new();
    for step in definition["steps"].as_array().unwrap() {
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
        let root = env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")))
            .context("Set HOME or XDG_CONFIG_HOME")?;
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

fn load(source: &Source) -> Result<Value> {
    let snapshot = read(source, &mut vec![])?;
    Ok(
        json!({"definition":snapshot.definition,"revision":snapshot.revision,"files":snapshot.files}),
    )
}

fn read(source: &Source, stack: &mut Vec<PathBuf>) -> Result<Snapshot> {
    let file = path(source, false)?;
    ensure!(
        !stack.contains(&file),
        "Subworkflow cycle at {}",
        source.file
    );
    ensure!(stack.len() < 16, "Subworkflow nesting exceeds 16 levels");
    ensure!(file.is_file(), "Missing Workflow {}", source.file);
    let data = fs::read(&file).with_context(|| format!("Cannot load {}", source.file))?;
    let definition = serde_json::from_slice(&data)?;
    let files = validate(&definition, &file)?;
    let children = children(source, &definition, stack)?;
    check::graph(&definition, &files, &children)?;
    Ok(Snapshot {
        source: source.clone(),
        definition,
        revision: revision(&data),
        files,
        children,
        inputs: Value::Null,
    })
}

fn children(
    source: &Source,
    definition: &Value,
    stack: &mut Vec<PathBuf>,
) -> Result<std::collections::BTreeMap<String, Snapshot>> {
    stack.push(path(source, false)?);
    let mut children = std::collections::BTreeMap::new();
    for step in definition["steps"].as_array().unwrap() {
        let direct = step
            .get("subworkflow")
            .map(|call| (step["id"].as_str().unwrap().to_string(), call));
        for (id, call) in direct.into_iter().chain(parallel::calls(step)) {
            let project = if call["scope"] == "project" {
                Some(source.project.clone().with_context(|| {
                    format!("Step {id}: project scope requires a Project Workflow")
                })?)
            } else {
                None
            };
            let child = Source {
                project,
                file: call["file"].as_str().unwrap().to_owned(),
            };
            let loaded =
                read(&child, stack).with_context(|| format!("Step {id}: {}", child.file))?;
            children.insert(id, loaded);
        }
    }
    stack.pop();
    Ok(children)
}

fn save(source: &Source, definition: Value, expected: Option<String>) -> Result<Value> {
    let file = path(source, true)?;
    let files = validate(&definition, &file)?;
    let children = children(source, &definition, &mut vec![])?;
    check::graph(&definition, &files, &children)?;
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
    let mut snapshot = read(&source, &mut vec![])?;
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
