mod cleanup;
use crate::{
    Operation, Run, Service,
    projects::{git, inspect},
    run::Status,
    store::Store,
};
use agent_graph_api::WorkspaceMode;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{fs, os::unix::fs::MetadataExt, path::PathBuf};
use tempfile::TempDir;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    #[serde(default)]
    pub(crate) sandbox_git: bool,
    retention_days: u16,
    recovered: bool,
    pub cleaned: bool,
    inode: u64,
    pub project: i64,
    pub(crate) source: PathBuf,
    pub path: PathBuf,
    mode: WorkspaceMode,
    pub(crate) branch: String,
    target: String,
    pub(crate) base: String,
}

// Keep the disposable directory guard until the Run and its start event commit.
pub fn prepare(
    project: i64,
    source: PathBuf,
    mode: WorkspaceMode,
    requested: Option<String>,
    retention_days: u16,
) -> Result<(Workspace, Option<TempDir>)> {
    let repo = inspect(&source)?;
    ensure!(
        mode != WorkspaceMode::Current || requested.is_none(),
        "Current checkout uses its checked out branch"
    );
    ensure!(
        mode != WorkspaceMode::Existing || requested.is_some(),
        "Choose an existing local branch"
    );
    let target = requested
        .or_else(|| repo["branch"].as_str().map(str::to_owned))
        .context("Select a local branch")?;
    ensure!(
        !target.starts_with('-')
            && repo["branches"]
                .as_array()
                .unwrap()
                .iter()
                .any(|b| b == &target),
        "Local branch unavailable. Refresh the project and select an existing branch."
    );
    let base = git(
        &source,
        &[
            "rev-parse",
            "--verify",
            &format!("refs/heads/{target}^{{commit}}"),
        ],
    )
    .context("Local branch unavailable")?;
    let checkout = |path: PathBuf, branch: String| -> Result<Workspace> {
        Ok(Workspace {
            sandbox_git: false,
            retention_days,
            recovered: false,
            cleaned: false,
            inode: path.metadata()?.ino(),
            project,
            path,
            source: source.clone(),
            mode: mode.clone(),
            branch,
            target: target.clone(),
            base: base.clone(),
        })
    };
    if mode == WorkspaceMode::Current {
        return Ok((checkout(source.clone(), target.clone())?, None));
    }
    let parent = agent_graph_api::state_dir()?
        .canonicalize()?
        .join("workspaces");
    fs::create_dir_all(&parent)?;
    ensure!(
        parent.canonicalize()? == parent,
        "Workspace directory replaced"
    );
    let dir = tempfile::Builder::new()
        .prefix("run-")
        .rand_bytes(16)
        .tempdir_in(parent)?;
    let path = dir.path().to_path_buf();
    let branch = if mode == WorkspaceMode::Existing {
        target.clone()
    } else {
        format!(
            "agent-graph/{}",
            path.file_name().unwrap().to_string_lossy()
        )
    };
    // A linked worktree would need write access to the source repository's metadata.
    // Fetch only this pinned history, without sharing objects or inheriting a remote.
    git(&path, &["init", "--template=", "-b", &branch])?;
    git(
        &path,
        &[
            "fetch",
            "--no-tags",
            "--no-write-fetch-head",
            "--",
            source.to_str().unwrap(),
            &base,
        ],
    )
    .context("Cannot copy the selected Git history")?;
    git(&path, &["reset", "--hard", &base]).context("Cannot create the isolated checkout")?;
    Ok((checkout(path, branch)?, Some(dir)))
}

impl Workspace {
    // Never mount a writer's checkout, index, refs, hooks or uncommitted
    // files in a reviewer session. Import only pinned objects in isolation.
    pub(crate) fn review_checkout(&self, base: &str, head: &str) -> Result<(Self, TempDir)> {
        let dir = tempfile::tempdir_in(self.path.parent().context("Missing Workspace directory")?)?;
        let path = dir.path().to_owned();
        let checkout = Self {
            sandbox_git: true,
            retention_days: 0,
            recovered: false,
            cleaned: false,
            inode: path.metadata()?.ino(),
            project: self.project,
            source: self.source.clone(),
            path,
            mode: WorkspaceMode::Isolated,
            branch: "review".into(),
            target: "review".into(),
            base: base.into(),
        };
        fs::write(
            checkout.path.join("objects.pack"),
            crate::execution::review_pack(self, head)?,
        )?;
        let script = r#"git init --template= -b review
            git index-pack --strict --stdin <objects.pack
            rm objects.pack
            git merge-base --is-ancestor "$1" "$2"
            git reset --hard "$2""#;
        let result = crate::execution::run(
            &checkout,
            &json!("developer"),
            &json!({"argv":["sh","-ec",script,"review",base,head]}),
            None,
            |_| Ok(()),
        )?;
        ensure!(
            result["exitCode"] == 0,
            "Cannot pin review checkout. Verify commits and ancestry."
        );
        Ok((checkout, dir))
    }
    pub(crate) fn open_for_step(&self, read_only: bool) -> Result<fs::File> {
        use std::os::unix::fs::OpenOptionsExt;
        ensure!(
            read_only || self.mode != WorkspaceMode::Current,
            "Command requires a private Workspace"
        );
        let dir = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(&self.path)?;
        ensure!(dir.metadata()?.ino() == self.inode, "Workspace replaced");
        Ok(dir)
    }
    fn retain_until(&self, run: &Run) -> Option<i64> {
        if matches!(run.status, Status::Cancelled | Status::Failed)
            && self.mode == WorkspaceMode::Isolated
            && !self.recovered
        {
            run.finished_at
                .map(|t| t + i64::from(self.retention_days) * 86_400_000)
        } else {
            None
        }
    }
    fn git(&self, args: &[&str]) -> Result<String> {
        if self.sandbox_git {
            crate::execution::inspect_git(self, args)
        } else {
            git(&self.path, args)
        }
    }
    pub fn verify(&self) -> Result<()> {
        ensure!(!self.cleaned, "Workspace already cleaned");
        ensure!(
            self.path.canonicalize().ok().as_ref() == Some(&self.path)
                && self.path.metadata()?.ino() == self.inode,
            "Workspace missing or replaced"
        );
        if self.mode == WorkspaceMode::Current {
            ensure!(
                self.git(&["symbolic-ref", "--short", "HEAD"])? == self.branch,
                "Current branch changed"
            );
        } else {
            let meta = self.path.join(".git");
            ensure!(
                meta.canonicalize()? == meta
                    && meta.is_dir()
                    && !meta.join("config").is_symlink()
                    && !meta.join("commondir").try_exists()?
                    && !meta.join("info/grafts").try_exists()?
                    && !meta.join("objects/info/alternates").try_exists()?
                    && !meta.join("shallow").try_exists()?,
                "Private Git directory changed"
            );
            // Do not run status with arbitrary writer-supplied filters or includes.
            let config =
                self.git(&["config", "--no-includes", "--file", ".git/config", "--list"])?;
            ensure!(
                config.lines().all(|entry| matches!(
                    entry,
                    "core.repositoryformatversion=0"
                        | "core.filemode=true"
                        | "core.logallrefupdates=true"
                        | "core.bare=false"
                ) || entry.starts_with("user.name=")
                    || entry.starts_with("user.email=")),
                "Private Git configuration changed. Recover and inspect manually."
            );
        }
        Ok(())
    }

    pub(crate) fn git_busy(&self) -> Result<bool> {
        let meta = self.path.join(".git");
        for marker in [
            "index.lock",
            "HEAD.lock",
            "packed-refs.lock",
            "MERGE_HEAD",
            "CHERRY_PICK_HEAD",
            "REVERT_HEAD",
            "rebase-apply",
            "rebase-merge",
            "sequencer",
            "BISECT_START",
        ] {
            if meta.join(marker).try_exists()? {
                return Ok(true);
            }
        }
        Ok(meta
            .join(format!("refs/heads/{}.lock", self.branch))
            .try_exists()?)
    }

    fn merged(&self, head: &str, parent: Option<&Workspace>, run: &Run) -> bool {
        if let Some(parent) = parent {
            parent
                .git(&[
                    "merge-base",
                    "--is-ancestor",
                    head,
                    &format!("refs/heads/{}", parent.branch),
                ])
                .is_ok()
        } else {
            run.verified_merge(head, &self.target)
                || git(
                    &self.source,
                    &[
                        "merge-base",
                        "--is-ancestor",
                        head,
                        &format!("refs/heads/{}", self.target),
                    ],
                )
                .is_ok()
        }
    }

    fn inspect(&self, run: &Run, parent: Option<&Workspace>, installs: &[[i64; 2]]) -> Result<Value> {
        self.verify()?;
        let root = if self.sandbox_git {
            std::path::Path::new("/workspace")
        } else {
            &self.path
        };
        let mut result = crate::projects::inspect_using(root, |args| self.git(args))?;
        result["path"] = json!(self.path);
        if self.mode == WorkspaceMode::Current {
            result["dirty"] = json!(!self.git(&["status", "--porcelain", "--ignore-submodules=all"])?.is_empty());
            result["blocked"] = json!("Pre-existing checkout");
            result["retainUntil"] = Value::Null;
            return Ok(result);
        }
        let head = result["head"].as_str().context("Missing commit")?;
        let tree = crate::execution::inspect_tree(self, run.finished_at.is_some())?;
        let generated = tree == "ignored"
            && self.sandbox_git
            && self.mode == WorkspaceMode::Isolated
            && !self.recovered
            && parent.is_none_or(|p| !p.recovered && p.mode == WorkspaceMode::Isolated)
            && run.status == Status::Succeeded
            && {
                // A parent's command output cannot attest files in a child.
                let mut evidence = if parent.is_none() {
                    run.build_evidence(head)
                } else {
                    json!({"windows":[]})
                };
                evidence["installs"] = json!(installs);
                crate::execution::verify_artifacts(self, &evidence).is_ok()
            };
        let dirty = matches!(tree.as_str(), "changes" | "index") || tree == "ignored" && !generated;
        let blocked = if run.finished_at.is_none() {
            Some("Run still active")
        } else if self.git_busy()? {
            Some("Git operation in progress")
        } else if tree == "changes" {
            Some("Uncommitted changes")
        } else if tree == "index" {
            Some("Hidden index changes or submodules")
        } else if tree == "unreachable" {
            Some("Unreachable work remains in Git")
        } else if tree == "ignored" && !generated {
            Some("Ignored files could not be verified as generated build outputs")
        } else if tree != "clean" && !generated {
            Some("Unknown Git inspection result")
        } else if result["branch"] != self.branch
            || self.git(&["for-each-ref", "--format=%(refname)"])?
                != format!("refs/heads/{}", self.branch)
            || self.path.join(".git/worktrees").try_exists()?
        {
            Some("Branch changed, extra refs or linked worktrees")
        } else if self.git(&["rev-parse", "--verify", "HEAD^{commit}"])? != head
            || self.git(&["symbolic-ref", "--short", "HEAD"])? != self.branch
        {
            Some("Workspace changed. Inspect again.")
        } else if parent.is_some()
            && self.git(&["merge-base", "--is-ancestor", &self.base, head]).is_err()
        {
            Some("Parallel history no longer contains its base")
        } else if !self.merged(head, parent, run) {
            Some("Commit unmerged or target unavailable")
        } else {
            None
        };
        result["dirty"] = json!(dirty);
        result["generated"] = json!(generated);
        result["blocked"] = json!(blocked);
        result["retainUntil"] = json!(self.retain_until(run));
        Ok(result)
    }
}

impl Service {
    pub fn sweep_workspaces(&self) -> Result<()> {
        let ids = {
            let store = self.store.lock().unwrap();
            cleanup::reconcile(store.db())?;
            cleanup::sessions(store.db())?;
            let mut query=store.db().prepare("SELECT id FROM runs WHERE json_extract(state,'$.workspace.mode')='isolated'
                AND json_extract(state,'$.workspace.cleaned')=0 AND json_extract(state,'$.workspace.recovered')=0
                AND json_extract(state,'$.status') IN ('cancelled','failed','succeeded') ORDER BY id")?;
            query
                .query_map([], |row| row.get(0))?
                .collect::<Result<Vec<i64>, _>>()?
        };
        for id in ids {
            // A missing project or uncertain Git result must not skip other Runs.
            if self
                .apply_workspace_action(id, Operation::CleanWorkspace { id }, true)
                .is_ok()
            {
                self.changes.send_replace(());
            }
        }
        Ok(())
    }

    pub fn workspace_action(&self, id: i64, op: Operation) -> Result<Value> {
        self.apply_workspace_action(id, op, false)
    }

    fn clean_parallel(&self, run: &Run, parent: &Workspace, children: &[Workspace]) -> Result<()> {
        ensure!(run.finished_at.is_some(), "Run still active");
        parent.verify()?;
        for child in children {
            let info = child
                .inspect(run, Some(parent), &[])
                .context("Parallel Workspace requires inspection")?;
            ensure!(
                info["blocked"].is_null(),
                "Parallel Workspace retained: {}",
                info["blocked"]
            );
        }
        let mut store = self.store.lock().unwrap();
        let mut latest = store.load_run(run.id)?;
        ensure!(
            latest.finished_at == run.finished_at
                && latest.status == run.status && !store.has_work(run.id)?
                && latest
                    .workspace
                    .as_ref()
                    .is_some_and(|w| !w.cleaned && w.recovered == parent.recovered),
            "Run active or changed"
        );
        ensure!(parent.mode != WorkspaceMode::Current, "Pre-existing checkout");
        let mut paths = vec![];
        let current = latest.parallel_workspaces();
        ensure!(current.len() == children.len(), "Parallel Workspaces changed");
        for (child, previous) in current.into_iter().zip(children) {
            ensure!(child.path == previous.path && child.inode == previous.inode,
                "Parallel Workspace replaced");
            parent.verify()?;
            let parked = cleanup::stage(store.db(), child)?;
            let info = parked.inspect(run, Some(parent), &[])?;
            ensure!(info["blocked"].is_null(), "Parallel Workspace changed");
            paths.push(child.path.clone());
            child.cleaned = true;
        }
        if let Some(effects) = &mut latest.remaining_effects {
            effects.retain(|effect| {
                !matches!(effect, crate::run::Effect::Retained(path) if paths.contains(path))
            });
        }
        cleanup::save(&mut store, &latest, "parallelWorkspacesCleaned", &paths)?;
        cleanup::reconcile(store.db())?;
        self.changes.send_replace(());
        Ok(())
    }

    fn apply_workspace_action(&self, id: i64, op: Operation, automatic: bool) -> Result<Value> {
        let clean = matches!(op, Operation::CleanWorkspace { .. });
        let result = self.workspace_operation(id, op, automatic);
        if clean {
            let store = self.store.lock().unwrap();
            cleanup::reconcile(store.db())?;
            if result.is_ok() {
                cleanup::sessions(store.db())?;
            }
        }
        result
    }

    fn workspace_operation(&self, id: i64, op: Operation, automatic: bool) -> Result<Value> {
        let mut run = self.store.lock().unwrap().load_run(id)?;
        let children: Vec<_> = run
            .parallel_workspaces()
            .into_iter()
            .map(|w| w.clone())
            .collect();
        let ws = run.workspace.as_ref().context("Run has no Workspace")?;
        if ws.cleaned && matches!(op, Operation::CleanWorkspace { .. }) {
            return Ok(json!({"run":run}));
        }
        if automatic {
            ensure!(
                ws.mode == WorkspaceMode::Isolated && !ws.recovered
                    && (run.status == Status::Succeeded
                        || ws.retain_until(&run).is_some_and(|due| due <= crate::now())),
                "Retention still active"
            );
        }
        let recover = matches!(op, Operation::RecoverWorkspace { .. });
        let installs = if !recover && ws.sandbox_git && run.status == Status::Succeeded {
            cleanup::install_windows(self.store.lock().unwrap().db(), id)?
        } else {
            Vec::new()
        };
        let inspected_head = if !recover {
            if !children.is_empty() && matches!(op, Operation::CleanWorkspace { .. }) {
                self.clean_parallel(&run, ws, &children)?;
            }
            let mut info = ws.inspect(&run, None, &installs)?;
            if info["blocked"].is_null() && self.store.lock().unwrap().has_work(id)? {
                info["blocked"] = json!("Worker still active");
            }
            if !children.is_empty() && matches!(op, Operation::InspectWorkspace { .. }) {
                info["parallel"] = json!(children);
                if info["blocked"].is_null()
                    && children.iter().any(|w| {
                        w.inspect(&run, Some(ws), &[])
                            .map_or(true, |v| !v["blocked"].is_null())
                    })
                {
                    info["blocked"] =
                        json!("Parallel Workspace retained. Inspect changes before cleanup.");
                }
            }
            if automatic && run.status == Status::Succeeded {
                ensure!(info["head"] != ws.base, "No new commit to merge");
            }
            if matches!(op, Operation::InspectWorkspace { .. }) {
                return Ok(info);
            }
            if let Some(reason) = info["blocked"].as_str() {
                anyhow::bail!("{reason}")
            }
            info["head"]
                .as_str()
                .context("Missing Workspace commit")?
                .to_string()
        } else {
            String::new()
        };
        // The initial inspection runs outside the scheduler lock. Recheck the
        // lifecycle and the parked checkout under lock to exclude retry/recovery.
        let mut store = self.store.lock().unwrap();
        let mut latest = store.load_run(id)?;
        ensure!(
            latest.finished_at.is_some() && latest.finished_at == run.finished_at
                && latest.status == run.status && (recover || !store.has_work(id)?),
            "Run active or changed"
        );
        let current = latest.workspace.as_mut().context("Run has no Workspace")?;
        ensure!(
            current.mode != WorkspaceMode::Current,
            "Pre-existing checkout"
        );
        ensure!(
            !current.cleaned && current.recovered == ws.recovered
                && current.path == ws.path && current.inode == ws.inode,
            "Workspace changed"
        );
        let mut paths = Vec::new();
        let kind = if recover {
            ensure!(!current.recovered, "Already recovered");
            current.recovered = true;
            "workspaceRecovered"
        } else {
            let parked = cleanup::stage(store.db(), current)?;
            let info = parked.inspect(&run, None, &installs)?;
            ensure!(info["blocked"].is_null() && info["head"] == inspected_head,
                "Workspace changed. Inspect again.");
            paths.push(current.path.clone());
            current.cleaned = true;
            if let Some(effects) = &mut latest.remaining_effects {
                effects.retain(|effect| {
                    !matches!(effect,crate::run::Effect::Retained(path) if path==&current.path)
                });
            }
            "workspaceCleaned"
        };
        cleanup::save(&mut store, &latest, kind, &paths)?;
        Ok(json!({"run":latest}))
    }
}

// Only verified object data enters the new checkout. No writable metadata,
// alternates, remotes or paths from another writer are shared with its tools.
impl Workspace {
    pub(crate) fn fork(&self, base: &str, history: &[u8]) -> Result<(Self, TempDir)> {
        self.open_for_step(false)?;
        let dir = tempfile::Builder::new()
            .prefix("branch-")
            .rand_bytes(16)
            .tempdir_in(self.path.parent().context("Missing Workspace root")?)?;
        let path = dir.path().to_owned();
        let branch = format!(
            "agent-graph/{}",
            path.file_name().unwrap().to_string_lossy()
        );
        git(&path, &["init", "--template=", "-b", &branch])?;
        let child = Self {
            inode: path.metadata()?.ino(),
            path,
            branch,
            base: base.to_owned(),
            sandbox_git: true,
            mode: WorkspaceMode::Isolated,
            ..self.clone()
        };
        crate::execution::import_pack(&child, history)?;
        child.update_git(&["reset", "--hard", base])?;
        Ok((child, dir))
    }

    pub(crate) fn update_git(&self, args: &[&str]) -> Result<()> {
        let mut argv = vec![
            "git",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "gc.auto=0",
        ];
        argv.extend_from_slice(args);
        let out = crate::execution::run(
            self,
            &json!("developer"),
            &json!({"argv":argv,"timeoutSeconds":45,
            "environment":crate::execution::git_env()}),
            None,
            |_| Ok(()),
        )?;
        ensure!(
            out["exitCode"] == 0,
            "Git {} failed. Inspect retained Workspace.",
            args[0]
        );
        Ok(())
    }

    pub(crate) fn clean_head(&self) -> Result<String> {
        self.verify()?;
        ensure!(
            !self.git_busy()?,
            "Finish the pending Git operation before integration"
        );
        // Inspect all entries inside the sandbox, including ignored files and
        // index flags which can make a changed checkout appear clean.
        let script = r#"
            test ! -e .git/info/grafts
            test ! -e .git/objects/info/alternates
            test ! -e .git/shallow
            test "$(git symbolic-ref --short HEAD)" = "$1"
            git -c core.fsmonitor=false status --porcelain --ignored -uall --ignore-submodules=none > /tmp/status
            test ! -s /tmp/status
            git ls-files -v --stage > /tmp/index
            grep -v '^H 100[67].. \|^H 120000 ' /tmp/index > /dev/null && exit 1
            head=$(git rev-parse --verify HEAD^{commit})
            git merge-base --is-ancestor "$2" "$head"
            echo "$head"
        "#;
        let out = crate::execution::run(
            self,
            &json!("readOnly"),
            &json!({
                "argv":["sh","-ec",script,"inspect",self.branch,self.base],"timeoutSeconds":15,
                "environment":crate::execution::git_env()
            }),
            None,
            |_| Ok(()),
        )?;
        ensure!(
            out["exitCode"] == 0,
            "Check the assigned branch, index and history. Commit all changes before integration."
        );
        let head = out["stdout"].as_str().unwrap().trim().to_owned();
        ensure!(
            head.len() == 40 && head.bytes().all(|b| b.is_ascii_hexdigit()),
            "Invalid commit"
        );
        Ok(head)
    }
}
