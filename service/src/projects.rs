use super::{Operation, Service};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::Command,
};

pub(super) fn git(path: &Path, args: &[&str]) -> Result<String> {
    let output = host_command(path, "/usr/bin/git")
        .args([
            "--no-optional-locks",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.fsmonitor=false",
        ])
        .args(args)
        .output()
        .context("Install Git and check the repository path")?;
    ensure!(
        output.status.success(),
        "Git could not read this repository. Check permissions and repository state."
    );
    Ok(String::from_utf8(output.stdout)
        .context("Expected UTF-8 Git names")?
        .trim_end_matches('\n')
        .to_owned())
}

pub(super) fn host_command(path: &Path, binary: &str) -> Command {
    let mut cmd = Command::new(binary);
    cmd.current_dir(path)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_ALLOW_PROTOCOL", "file")
        .env("GIT_NO_REPLACE_OBJECTS", "1");
    cmd
}

pub(super) fn inspect(path: &Path) -> Result<Value> {
    let mut details = inspect_using(path, |args| git(path, args))?;
    let dirty = !git(path, &["status", "--porcelain", "--ignore-submodules=all"])?.is_empty();
    details["dirty"] = json!(dirty);
    Ok(details)
}

pub(super) fn inspect_using(
    path: &Path,
    run_git: impl Fn(&[&str]) -> Result<String>,
) -> Result<Value> {
    ensure!(
        Path::new(&run_git(&["rev-parse", "--show-toplevel"])?) == path,
        "Select the root of a Git checkout"
    );
    let head = run_git(&["rev-parse", "--verify", "HEAD^{commit}"])
        .context("Git checkout needs an initial commit")?;
    let branches = run_git(&["for-each-ref", "--format=%(refname:strip=2)", "refs/heads/"])?;
    let branch = run_git(&["symbolic-ref", "--short", "HEAD"]).ok();
    Ok(
        json!({"path":path,"branch":branch,"head":head,"branches":branches.lines().collect::<Vec<_>>()}),
    )
}

impl Service {
    pub(crate) fn projects(&self, scope: Option<&Path>) -> Result<Value> {
        let paths = {
            let store = self.store.lock().unwrap();
            let mut query = store
                .db()
                .prepare("SELECT id,path FROM projects ORDER BY id")?;
            query
                .query_map([], |r| {
                    Ok((r.get::<_, i64>(0)?, PathBuf::from(r.get::<_, String>(1)?)))
                })?
                .collect::<Result<Vec<_>, _>>()?
        };
        let projects: Vec<_> = paths
            .into_iter()
            .filter(|(_, path)| scope.is_none_or(|p| p == path))
            .map(|(id, path)| {
                let mut project = inspect(&path)
                    .unwrap_or_else(|error| json!({"path":path,"error":error.to_string()}));
                project["id"] = json!(id);
                // A workflow grant cannot enumerate other definitions in its project.
                if scope.is_none() && project.get("error").is_none() {
                    let folder = path.join(".agent-graph/workflows");
                    if folder.canonicalize().is_ok_and(|actual| actual == folder)
                        && let Ok(entries) = std::fs::read_dir(folder)
                    {
                        let mut names: Vec<_> = entries
                            .flatten()
                            .filter(|entry| entry.file_type().is_ok_and(|t| t.is_file()))
                            .filter_map(|entry| entry.file_name().into_string().ok())
                            .filter(|file| file.ends_with(".workflow.json"))
                            .collect();
                        names.sort();
                        if !names.is_empty() {
                            project["workflows"] = json!(names);
                        }
                    }
                }
                project
            })
            .collect();
        Ok(json!({"projects":projects}))
    }

    pub fn project_action(&self, op: Operation) -> Result<Value> {
        match op {
            Operation::RegisterProject { path } => {
                ensure!(
                    path.is_absolute(),
                    "Enter an absolute path to a Git checkout"
                );
                let path = path
                    .canonicalize()
                    .context("Git checkout not found. Check the path and permissions.")?;
                let state = agent_graph_api::state_dir()?.canonicalize()?;
                ensure!(
                    !path.starts_with(&state) && !state.starts_with(&path),
                    "Choose a Git checkout separate from Agent Graph state and managed Workspaces"
                );
                let mut project = inspect(&path)?;
                let store = self.store.lock().unwrap();
                let id: i64 = store.db().query_row(
                    "INSERT INTO projects(path) VALUES (?)
                     ON CONFLICT(path) DO UPDATE SET path=excluded.path RETURNING id",
                    [path.to_str().context("Expected UTF-8 path")?],
                    |r| r.get(0),
                )?;
                project["id"] = json!(id);
                Ok(json!({"project":project}))
            }
            Operation::GithubReadiness { project } => {
                let path: String = self
                    .store
                    .lock()
                    .unwrap()
                    .db()
                    .query_row("SELECT path FROM projects WHERE id=?", [project], |row| {
                        row.get(0)
                    })
                    .context("Unknown Project")?;
                crate::github::readiness(Path::new(&path))
            }
            Operation::Projects => self.projects(None),
            Operation::StartProject {
                project,
                seconds,
                mode,
                branch,
                retention_days,
            } => {
                ensure!(
                    (1..=86400).contains(&seconds),
                    "Wait must be 1 to 86400 whole seconds"
                );
                let path: String = self
                    .store
                    .lock()
                    .unwrap()
                    .db()
                    .query_row("SELECT path FROM projects WHERE id=?", [project], |row| {
                        row.get(0)
                    })
                    .context("Unknown project")?;
                self.start_in_workspace(
                    project,
                    PathBuf::from(path),
                    mode,
                    branch,
                    retention_days,
                    |store, workspace| store.start(seconds, Some(workspace)),
                )
            }
            Operation::InspectWorkspace { id }
            | Operation::RecoverWorkspace { id }
            | Operation::CleanWorkspace { id } => self.workspace_action(id, op),
            _ => anyhow::bail!("Operation unavailable in this context"),
        }
    }

    pub(super) fn start_in_workspace(
        &self,
        project: i64,
        path: PathBuf,
        mode: agent_graph_api::WorkspaceMode,
        branch: Option<String>,
        retention_days: Option<u16>,
        start: impl FnOnce(&mut crate::Store, crate::workspace::Workspace) -> Result<Value>,
    ) -> Result<Value> {
        let (workspace, dir) =
            crate::workspace::prepare(project, path, mode, branch, retention_days.unwrap_or(7))?;
        let reply = start(&mut self.store.lock().unwrap(), workspace)?;
        if reply.get("run").is_some()
            && let Some(dir) = dir
        {
            let _ = dir.keep();
        }
        Ok(reply)
    }
}
