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
    if mode == WorkspaceMode::Current {
        return Ok((
            Workspace {
                sandbox_git: false,
                retention_days,
                recovered: false,
                cleaned: false,
                inode: source.metadata()?.ino(),
                project,
                path: source.clone(),
                source,
                mode,
                branch: target.clone(),
                target,
                base,
            },
            None,
        ));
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
    Ok((
        Workspace {
            sandbox_git: false,
            retention_days,
            recovered: false,
            cleaned: false,
            inode: path.metadata()?.ino(),
            project,
            source,
            path,
            mode,
            branch,
            target,
            base,
        },
        Some(dir),
    ))
}

impl Store {
    pub fn load_run(&self, id: i64) -> Result<Run> {
        let state: String = self
            .0
            .query_row("SELECT state FROM runs WHERE id=?", [id], |row| row.get(0))
            .context("Unknown Run")?;
        Ok(serde_json::from_str(&state)?)
    }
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
                    && !meta.join("commondir").try_exists()?,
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

    pub(crate) fn dirty(&self) -> Result<bool> {
        Ok(!self
            .git(&[
                "status",
                "--porcelain",
                "--ignored",
                "-uall",
                "--ignore-submodules=none",
            ])?
            .is_empty())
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

    fn inspect(&self, run: &Run, parent: Option<&Workspace>) -> Result<Value> {
        self.verify()?;
        let mut result = if self.sandbox_git {
            let mut details =
                crate::projects::inspect_using(std::path::Path::new("/workspace"), |args| {
                    self.git(args)
                })?;
            details["path"] = json!(self.path);
            details
        } else {
            inspect(&self.path)?
        };
        if self.mode != WorkspaceMode::Current {
            result["dirty"] = json!(self.dirty()?);
        }
        let blocked = if self.mode == WorkspaceMode::Current {
            Some("Pre-existing checkout")
        } else if run.finished_at.is_none() {
            Some("Run still active")
        } else if result["dirty"] == true {
            Some("Uncommitted changes")
        } else if self.git_busy()? {
            Some("Git operation in progress")
        } else if result["branch"] != self.branch
            || self.git(&["for-each-ref", "--format=%(refname)"])?
                != format!("refs/heads/{}", self.branch)
            || self.path.join(".git/worktrees").try_exists()?
        {
            Some("Branch changed, extra refs or linked worktrees")
        } else if self
            .git(&["ls-files", "-v", "--stage"])?
            .lines()
            .any(|l| !l.starts_with("H ") || l.starts_with("H 160000"))
        {
            Some("Hidden index changes or submodules")
        } else if !self.merged(
            result["head"].as_str().context("Missing commit")?,
            parent,
            run,
        ) {
            Some("Commit unmerged or target unavailable")
        } else if !self
            .git(&["fsck", "--no-progress", "--no-reflogs", "--unreachable"])?
            .is_empty()
        {
            Some("Unreachable work remains in Git")
        } else {
            None
        };
        result["blocked"] = json!(blocked);
        result["retainUntil"] = json!(self.retain_until(run));
        Ok(result)
    }
}

impl Service {
    pub fn sweep_workspaces(&self) -> Result<()> {
        let ids = {
            let store = self.store.lock().unwrap();
            let mut query=store.0.prepare("SELECT id FROM runs WHERE json_extract(state,'$.workspace.mode')='isolated'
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
                .inspect(run, Some(parent))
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
                && !store.has_command(run.id)?
                && latest
                    .workspace
                    .as_ref()
                    .is_some_and(|w| !w.cleaned && w.recovered == parent.recovered),
            "Run active or changed"
        );
        let mut removed = vec![];
        for child in latest.parallel_workspaces() {
            let head = child.clean_head()?;
            ensure!(
                child.merged(&head, Some(parent), run),
                "Parallel commit unmerged"
            );
            fs::remove_dir_all(&child.path)?;
            child.cleaned = true;
            removed.push(format!("Workspace retained at {}", child.path.display()));
        }
        if let Some(effects) = &mut latest.remaining_effects {
            effects.retain(|line| !removed.contains(line));
        }
        let tx = store.0.transaction()?;
        Store::save(
            &tx,
            &latest,
            vec![latest.event("parallelWorkspacesCleaned", crate::now())],
        )?;
        tx.commit()?;
        self.changes.send_replace(());
        Ok(())
    }

    fn apply_workspace_action(&self, id: i64, op: Operation, automatic: bool) -> Result<Value> {
        let mut run = self.store.lock().unwrap().load_run(id)?;
        let children: Vec<_> = run
            .parallel_workspaces()
            .into_iter()
            .map(|w| w.clone())
            .collect();
        let ws = run.workspace.as_ref().context("Run has no Workspace")?;
        if automatic {
            ensure!(
                !ws.recovered
                    && (run.status == Status::Succeeded
                        || ws.retain_until(&run).is_some_and(|due| due <= crate::now())),
                "Retention still active"
            );
        }
        let recover = matches!(op, Operation::RecoverWorkspace { .. });
        let inspected_head = if !recover {
            if !children.is_empty() && matches!(op, Operation::CleanWorkspace { .. }) {
                self.clean_parallel(&run, ws, &children)?;
            }
            let mut info = ws.inspect(&run, None)?;
            if !children.is_empty() && matches!(op, Operation::InspectWorkspace { .. }) {
                info["parallel"] = json!(children);
                if info["blocked"].is_null()
                    && children.iter().any(|w| {
                        w.inspect(&run, Some(ws))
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
        // Git inspection runs outside the scheduler lock. Recheck ownership and
        // lifecycle under lock so a retry or recovery cannot race removal.
        let mut store = self.store.lock().unwrap();
        let mut latest = store.load_run(id)?;
        ensure!(
            latest.finished_at.is_some() && latest.finished_at == run.finished_at,
            "Run active or changed"
        );
        let current = latest.workspace.as_mut().context("Run has no Workspace")?;
        ensure!(
            current.mode != WorkspaceMode::Current,
            "Pre-existing checkout"
        );
        ensure!(
            !current.cleaned && current.recovered == ws.recovered,
            "Workspace changed"
        );
        let kind = if recover {
            ensure!(!current.recovered, "Already recovered");
            current.recovered = true;
            "workspaceRecovered"
        } else {
            current.verify()?;
            // A large history check can take time. Reject changes made during it.
            ensure!(
                !current.git_busy()?
                    && current.git(&["rev-parse", "HEAD"])? == inspected_head
                    && current.git(&["symbolic-ref", "--short", "HEAD"])? == current.branch
                    && !current.dirty()?,
                "Workspace changed. Inspect again."
            );
            fs::remove_dir_all(&current.path).context("Could not remove the Workspace")?;
            current.cleaned = true;
            if let Some(effects) = &mut latest.remaining_effects {
                effects.retain(|effect| {
                    effect != &format!("Workspace retained at {}", current.path.display())
                });
            }
            "workspaceCleaned"
        };
        let tx = store.0.transaction()?;
        Store::save(&tx, &latest, vec![latest.event(kind, crate::now())])?;
        tx.commit()?;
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
            "environment":{"GIT_ALLOW_PROTOCOL":"","GIT_NO_REPLACE_OBJECTS":"1"}}),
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
                "environment":{"GIT_ALLOW_PROTOCOL":"","GIT_NO_REPLACE_OBJECTS":"1"}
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
