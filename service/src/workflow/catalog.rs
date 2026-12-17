use crate::Service;
use anyhow::{Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
};

#[derive(Serialize)]
struct CatalogSource {
    #[serde(skip_serializing_if = "Option::is_none")]
    project: Option<PathBuf>,
    file: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    source: CatalogSource,
    scope: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    project_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    project_name: Option<String>,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    steps: Vec<Value>,
    step_count: usize,
    key_step_count: usize,
    input_count: usize,
    trigger_count: usize,
    has_approvals: bool,
    subworkflows: Vec<Call>,
    used_by: BTreeSet<String>,
    is_subworkflow: bool,
    #[serde(skip)]
    explicit_workflow: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Call {
    step_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    step_name: Option<String>,
    file: String,
    scope: String,
    is_loop: bool,
}

impl Call {
    fn from_step(step: &Value) -> Option<Self> {
        let call = step.get("subworkflow")?;
        Some(Self {
            step_id: step["id"].as_str()?.into(),
            step_name: step["name"].as_str().map(str::to_owned),
            file: call["file"].as_str()?.into(),
            scope: call["scope"].as_str()?.into(),
            is_loop: step.get("loop").is_some(),
        })
    }
}

impl Service {
    pub(crate) fn list_workflows(&self) -> Result<Value> {
        let projects = {
            let store = self.store.lock().unwrap();
            let mut query = store
                .db()
                .prepare("SELECT id, path FROM projects ORDER BY id")?;
            query
                .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
                .collect::<Result<Vec<_>, _>>()?
        };
        let mut entries = Vec::new();
        let global = agent_graph_api::xdg_home("XDG_CONFIG_HOME", ".config")?;
        if let Ok(root) = global.canonicalize() {
            scan(&root, None, &mut entries);
        }
        for (id, path) in projects {
            let root = Path::new(&path);
            if root.canonicalize().is_ok_and(|actual| actual == root) {
                scan(root, Some(id), &mut entries);
            }
        }

        // A project reference is relative to the caller. Only global calls cross projects.
        let mut parents = BTreeMap::<_, BTreeSet<_>>::new();
        for entry in &entries {
            for call in &entry.subworkflows {
                let project = match call.scope.as_str() {
                    "global" => None,
                    "project" if entry.project_id.is_some() => entry.project_id,
                    _ => continue,
                };
                if project == entry.project_id && entry.source.file == call.file {
                    continue;
                }
                parents
                    .entry((project, call.file.clone()))
                    .or_default()
                    .insert(entry.name.clone());
            }
        }
        for entry in &mut entries {
            if let Some(names) = parents.remove(&(entry.project_id, entry.source.file.clone())) {
                entry.used_by = names;
                entry.is_subworkflow |= !entry.explicit_workflow;
            }
        }
        entries.sort_by(|a, b| a.sort_key().cmp(&b.sort_key()));
        Ok(json!({"workflows":entries}))
    }
}

fn scan(root: &Path, project_id: Option<i64>, entries: &mut Vec<Entry>) {
    let project = project_id.map(|id| (id, root));
    let config = if project.is_some() {
        ".agent-graph"
    } else {
        "agent-graph"
    };
    let mut folder = root.to_owned();
    for component in [config, "workflows"] {
        folder.push(component);
        if !folder.symlink_metadata().is_ok_and(|meta| meta.is_dir()) {
            return;
        }
    }
    let Ok(files) = fs::read_dir(folder) else {
        return;
    };
    for file in files.flatten() {
        if let Ok(kind) = file.file_type()
            && !kind.is_symlink()
            && !kind.is_dir()
            && let Ok(name) = file.file_name().into_string()
            && let Some(stem) = name.strip_suffix(".workflow.json")
        {
            let definition = if kind.is_file() {
                read_definition(&file.path())
            } else {
                Err(anyhow::anyhow!("Expected a regular workflow file"))
            };
            let (definition, error) = match definition {
                Ok(value) => (value, None),
                Err(e) => (Value::Null, Some(e.to_string())),
            };
            entries.push(Entry::new(project, &name, stem, &definition, error));
        }
    }
}

fn read_definition(path: &Path) -> Result<Value> {
    use std::os::unix::fs::OpenOptionsExt;
    const LIMIT: u64 = 1024 * 1024;
    // Refuse a file replaced with a symlink between enumeration and open.
    let file = fs::File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    ensure!(
        file.metadata()?.is_file(),
        "Expected a regular workflow file"
    );
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= LIMIT, "Workflow exceeds 1 MiB");
    Ok(serde_json::from_slice(&bytes)?)
}

fn nonempty(value: &Value) -> Option<&str> {
    value.as_str().filter(|s| !s.trim().is_empty())
}

fn humanize(stem: &str) -> String {
    let words = stem
        .split(['-', '_', '.'])
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let mut chars = words.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => "Untitled workflow".into(),
    }
}

impl Entry {
    fn sort_key(&self) -> (bool, Option<&str>, Option<i64>, &str, &str) {
        (
            self.project_id.is_none(),
            self.project_name.as_deref(),
            self.project_id,
            &self.name,
            &self.source.file,
        )
    }

    fn new(
        project: Option<(i64, &Path)>,
        file: &str,
        stem: &str,
        def: &Value,
        error: Option<String>,
    ) -> Self {
        let mut steps = vec![];
        let mut subworkflows = vec![];
        for step in def["steps"].as_array().into_iter().flatten() {
            steps.push(catalog_step(step));
            collect_calls(step, &mut subworkflows);
        }
        Self {
            source: CatalogSource {
                project: project.map(|(_, path)| path.to_owned()),
                file: file.to_owned(),
            },
            scope: if project.is_some() {
                "project"
            } else {
                "global"
            },
            project_id: project.map(|(id, _)| id),
            project_name: project.map(|(_, path)| {
                path.file_name()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy()
                    .into_owned()
            }),
            name: nonempty(&def["name"]).map_or_else(|| humanize(stem), str::to_owned),
            description: nonempty(&def["description"]).map(str::to_owned),
            step_count: steps.len(),
            key_step_count: steps.iter().filter(|s| s["internal"] == false).count(),
            has_approvals: steps.iter().any(|s| s["approval"] == true),
            steps,
            input_count: def["inputs"]["properties"]
                .as_object()
                .map_or(0, |p| p.len()),
            trigger_count: def["triggers"].as_array().map_or(0, Vec::len),
            subworkflows,
            used_by: BTreeSet::new(),
            explicit_workflow: def["metadata"]["role"] == "workflow",
            is_subworkflow: def["metadata"]["role"] == "subworkflow"
                || def["metadata"]["internal"] == true,
            error,
        }
    }
}

// Count only top-level steps in the outline, but resolve calls at every depth.
fn collect_calls(step: &Value, calls: &mut Vec<Call>) {
    calls.extend(Call::from_step(step));
    for nested in step["loop"]["steps"].as_array().into_iter().flatten() {
        collect_calls(nested, calls);
    }
    if let Some(parallel) = step.get("parallel") {
        for branch in
            std::iter::once(parallel).chain(parallel["branches"].as_array().into_iter().flatten())
        {
            for nested in branch["steps"].as_array().into_iter().flatten() {
                collect_calls(nested, calls);
            }
        }
    }
}

// Catalog previews also cover incomplete edits, before execution validation.
fn catalog_step(step: &Value) -> Value {
    let kind = [
        "loop",
        "subworkflow",
        "review",
        "agent",
        "github",
        "typescript",
        "command",
        "parallel",
        "waitSeconds",
    ]
    .into_iter()
    .find(|key| step.get(key).is_some())
    .unwrap_or("data");
    let kind = match kind {
        "typescript" if step["profile"] == "deployment" => "deployment",
        "waitSeconds" => "wait",
        other => other,
    };
    let internal = step["metadata"]
        .get("internal")
        .map_or(kind == "data", |v| v == true);
    let mut summary = json!({
        "id":step["id"].as_str().unwrap_or_default(),
        "name":step["name"].as_str(),
        "kind":kind,
        "group":nonempty(&step["position"]["editorGroup"]),
        "internal":internal,
        "summary":step["metadata"]["summary"].as_str(),
        "approval":nonempty(&step["approval"]).is_some(),
        "subworkflowFile":step["subworkflow"]["file"].as_str(),
        "subworkflowScope":step["subworkflow"]["scope"].as_str(),
        "loopMaxIterations":step["loop"]["maxIterations"].as_i64(),
    });
    summary.as_object_mut().unwrap().retain(|_, v| !v.is_null());
    summary
}
