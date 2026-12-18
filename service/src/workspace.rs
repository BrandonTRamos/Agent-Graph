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
use std::{collections::BTreeMap, fs, os::unix::fs::MetadataExt, path::PathBuf};
use tempfile::TempDir;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    #[serde(default)]
    pub(crate) sandbox_git: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) output_manifest: BTreeMap<String, String>,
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
            output_manifest: BTreeMap::new(),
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
            output_manifest: BTreeMap::new(),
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

    // Only enroll directories created by the command. A later command may
    // refresh a digest only if the previous snapshot still matches exactly.
    pub(crate) fn output_roots(&self, command: &Value) -> Option<Vec<String>> {
        if !self.sandbox_git || self.mode != WorkspaceMode::Isolated || self.recovered {
            return None;
        }
        let roots: Vec<String> = serde_json::from_value(command.get("disposableOutputs")?.clone()).ok()?;
        let before = crate::execution::output_fingerprints(self, &roots, false).ok()?;
        roots.iter().zip(before).all(|(root, digest)| {
            digest == "absent" || self.output_manifest.get(root) == Some(&digest)
        }).then_some(roots)
    }

    fn ignored_blocker(
        &self,
        run: &Run,
        parent: Option<&Workspace>,
        head: &str,
        service: &Service,
    ) -> Option<&'static str> {
        if !self.sandbox_git || self.mode != WorkspaceMode::Isolated || self.recovered
            || parent.is_some_and(|p| p.recovered || p.mode != WorkspaceMode::Isolated)
            || run.status != Status::Succeeded
        {
            return Some("Ignored files retained");
        }
        if !self.output_manifest.is_empty() {
            let roots: Vec<_> = self.output_manifest.keys().cloned().collect();
            let matches = crate::execution::output_fingerprints(self, &roots, true).is_ok_and(|actual| {
                actual.iter().zip(self.output_manifest.values())
                    .all(|(digest, expected)| digest == "absent" || digest == expected)
            });
            return (!matches).then_some("Ignored files differ from recorded command outputs or could not be verified");
        }
        // Legacy copies have no fingerprints. Never fall back on a mismatch.
        let mut evidence = if parent.is_none() {
            run.build_evidence(head)
        } else {
            json!({"windows":[]})
        };
        evidence["installs"] = if parent.is_some() {
            json!([])
        } else if let Ok(windows) = cleanup::install_windows(service.store.lock().unwrap().db(), run.id) {
            json!(windows)
        } else {
            return Some("Ignored files retained. Cannot read installation history");
        };
        match crate::execution::verify_artifacts(self, &evidence) {
            Ok(true) => None,
            Ok(false) => Some("Ignored files could not be verified as generated build outputs"),
            Err(_) => Some("Ignored files retained. Check the original offline SDK export and sandbox availability"),
        }
    }

    fn inspect(&self, run: &Run, parent: Option<&Workspace>, service: &Service, automatic: bool) -> Result<Value> {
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
        let mut blocked = if run.finished_at.is_none() {
            Some("Run still active")
        } else if self.git_busy()? {
            Some("Git operation in progress")
        } else if automatic && parent.is_none() && run.status == Status::Succeeded && head == self.base {
            Some("No new commit to merge")
        } else if result["branch"] != self.branch
            || self.git(&["for-each-ref", "--count=2", "--format=%(refname)"])?
                != format!("refs/heads/{}", self.branch)
            || self.path.join(".git/worktrees").try_exists()?
        {
            Some("Branch changed, extra refs or linked worktrees")
        } else if parent.is_some()
            && self.git(&["merge-base", "--is-ancestor", &self.base, head]).is_err()
        {
            Some("Parallel history no longer contains its base")
        } else if !self.merged(head, parent, run) {
            Some("Commit unmerged or target unavailable")
        } else {
            None
        };
        // Manual inspection still reports file status. A sweep can skip the
        // entire tree for unmerged or otherwise ineligible checkouts.
        if automatic && let Some(reason) = blocked {
            anyhow::bail!("{reason}");
        }
        let tree = crate::execution::inspect_tree(self, blocked.is_none())?;
        if blocked.is_none() {
            blocked = match tree.as_str() {
                "changes" => Some("Uncommitted changes"),
                "index" => Some("Hidden index changes or submodules"),
                "unreachable" => Some("Unreachable work remains in Git"),
                "ignored" => self.ignored_blocker(run, parent, head, service),
                "clean" => None,
                _ => Some("Unknown Git inspection result"),
            };
        }
        if blocked.is_none() && (self.git_busy()?
            || self.git(&["rev-parse", "--verify", "HEAD^{commit}"])? != head
            || self.git(&["symbolic-ref", "--short", "HEAD"])? != self.branch
            || !self.merged(head, parent, run))
        {
            blocked = Some("Workspace changed. Inspect again.");
        }
        let generated = tree == "ignored" && blocked.is_none();
        let dirty = matches!(tree.as_str(), "changes" | "index") || tree == "ignored" && !generated;
        result["dirty"] = json!(dirty);
        result["generated"] = json!(generated);
        result["blocked"] = json!(blocked);
        result["retainUntil"] = json!(self.retain_until(run));
        Ok(result)
    }
}

pub(crate) fn recover_cleanup(store: &Store) {
    cleanup::warn(cleanup::recover(store.db()));
}

impl Service {
    // Retry, inspect and recovery must not see the intermediate parked name.
    // Unrelated Runs and the scheduler remain free during Git and hashing.
    pub(crate) fn workspace_lock(&self, id: i64) -> std::sync::Arc<std::sync::Mutex<()>> {
        let mut locks = self.workspace_locks.lock().unwrap();
        locks.retain(|_, lock| lock.strong_count() != 0);
        if let Some(lock) = locks.get(&id).and_then(std::sync::Weak::upgrade) {
            return lock;
        }
        let lock = std::sync::Arc::new(std::sync::Mutex::new(()));
        locks.insert(id, std::sync::Arc::downgrade(&lock));
        lock
    }

    fn reclaim_storage(&self) {
        let _guard = self.reclaim.lock().unwrap();
        cleanup::warn(cleanup::sessions(self.store.lock().unwrap().db()));
        cleanup::warn(cleanup::reap(self));
    }

    pub fn sweep_workspaces(&self) -> Result<()> {
        self.reclaim_storage();
        let ids = {
            let store = self.store.lock().unwrap();
            let mut query=store.db().prepare("SELECT id FROM runs WHERE json_extract(state,'$.workspace.mode')='isolated'
                AND json_extract(state,'$.workspace.cleaned')=0 AND json_extract(state,'$.workspace.recovered')=0
                AND json_extract(state,'$.status') IN ('cancelled','failed','succeeded') ORDER BY id")?;
            query.query_map([], |row| row.get(0))?.collect::<Result<Vec<i64>, _>>()?
        };
        for id in ids {
            if self.apply_workspace_action(id, Operation::CleanWorkspace { id }, true).is_ok() {
                self.changes.send_replace(());
            }
        }
        Ok(())
    }

    pub fn workspace_action(&self, id: i64, op: Operation) -> Result<Value> {
        self.apply_workspace_action(id, op, false)
    }

    fn apply_workspace_action(&self, id: i64, op: Operation, automatic: bool) -> Result<Value> {
        let lock = self.workspace_lock(id);
        let _guard = lock.lock().unwrap();
        let mut run = self.store.lock().unwrap().load_run(id)?;
        let children: Vec<_> = run.parallel_workspaces().into_iter().map(|w| w.clone()).collect();
        let ws = run.workspace.as_ref().context("Run has no Workspace")?;
        let clean = matches!(op, Operation::CleanWorkspace { .. });
        if ws.cleaned && clean {
            self.reclaim_storage();
            return Ok(json!({"run":run}));
        }
        if automatic {
            ensure!(ws.mode == WorkspaceMode::Isolated && !ws.recovered
                && (run.status == Status::Succeeded
                    || ws.retain_until(&run).is_some_and(|due| due <= crate::now())),
                "Retention still active");
        }
        if matches!(op, Operation::InspectWorkspace { .. }) {
            let pending = self.store.lock().unwrap().db().query_row(
                "SELECT EXISTS(SELECT 1 FROM workspace_cleanup WHERE original=?)",
                [ws.path.to_str()], |r| r.get::<_, bool>(0))?;
            if pending {
                return Ok(json!({"path":ws.path,"branch":ws.branch,"dirty":true,
                    "blocked":"Cleanup pending. Check private state permissions and disk space"}));
            }
            let mut info = ws.inspect(&run, None, self, false)?;
            if info["blocked"].is_null() && self.store.lock().unwrap().has_work(id)? {
                info["blocked"] = json!("Worker still active");
            }
            if !children.is_empty() {
                info["parallel"] = json!(children);
                if info["blocked"].is_null() && children.iter().any(|w| {
                    w.inspect(&run, Some(ws), self, false).map_or(true, |v| !v["blocked"].is_null())
                }) {
                    info["blocked"] = json!("Parallel Workspace retained. Inspect changes before cleanup.");
                }
            }
            return Ok(info);
        }
        ensure!(run.finished_at.is_some(), "Run still active");
        ensure!(ws.mode != WorkspaceMode::Current, "Pre-existing checkout");
        if matches!(op, Operation::RecoverWorkspace { .. }) {
            let mut store = self.store.lock().unwrap();
            let mut latest = checked_run(&store, &run)?;
            ensure!(!ws.recovered, "Already recovered");
            latest.workspace.as_mut().unwrap().recovered = true;
            cleanup::save(&mut store, &latest, "workspaceRecovered", &[])?;
            return Ok(json!({"run":latest}));
        }
        ensure!(clean, "Unknown Workspace operation");
        if !children.is_empty() {
            ws.verify()?;
            self.remove_copies(&run, &children, Some(ws), automatic)
                .map_err(|e| anyhow::anyhow!("Parallel Workspace retained: {e}"))?;
            self.changes.send_replace(());
        }
        let latest = self.remove_copies(&run, std::slice::from_ref(ws), None, automatic)?;
        Ok(json!({"run":latest}))
    }

    fn remove_copies(&self, run: &Run, copies: &[Workspace], parent: Option<&Workspace>, automatic: bool) -> Result<Run> {
        let mut heads = Vec::new();
        for ws in copies {
            let info = ws.inspect(run, parent, self, automatic)?;
            if let Some(reason) = info["blocked"].as_str() {
                anyhow::bail!("{reason}");
            }
            heads.push(info["head"].clone());
        }
        let paths: Vec<_> = copies.iter().map(|w| w.path.clone()).collect();
        let parked = {
            let store = self.store.lock().unwrap();
            checked_run(&store, run)?;
            let parked = copies.iter().map(|ws| cleanup::stage(store.db(), ws)).collect::<Result<Vec<_>>>();
            if parked.is_err() {
                cleanup::warn(cleanup::restore(store.db(), Some(&paths)));
            }
            parked?
        };
        let verified = parked.iter().zip(heads).try_for_each(|(ws, head)| -> Result<()> {
            if let Some(parent) = parent {
                parent.verify()?;
            }
            let info = ws.inspect(run, parent, self, automatic)?;
            ensure!(info["blocked"].is_null() && info["head"] == head, "Workspace changed. Inspect again.");
            Ok(())
        });
        let result = {
            let mut store = self.store.lock().unwrap();
            let result = verified.and_then(|_| {
                let mut latest = checked_run(&store, run)?;
                let current = if parent.is_some() {
                    latest.parallel_workspaces()
                } else {
                    vec![latest.workspace.as_mut().unwrap()]
                };
                ensure!(current.len() == copies.len(), "Workspace list changed");
                for (ws, previous) in current.into_iter().zip(copies) {
                    ensure!(ws.path == previous.path && ws.inode == previous.inode, "Workspace replaced");
                    ws.cleaned = true;
                }
                if let Some(effects) = &mut latest.remaining_effects {
                    effects.retain(|effect| !matches!(effect, crate::run::Effect::Retained(path) if paths.contains(path)));
                }
                let kind = if parent.is_some() { "parallelWorkspacesCleaned" } else { "workspaceCleaned" };
                cleanup::save(&mut store, &latest, kind, &paths)?;
                Ok(latest)
            });
            if result.is_err() {
                cleanup::warn(cleanup::restore(store.db(), Some(&paths)));
            }
            result
        };
        let latest = result?;
        self.reclaim_storage();
        Ok(latest)
    }
}

fn checked_run(store: &Store, run: &Run) -> Result<Run> {
    let latest = store.load_run(run.id)?;
    let previous = run.workspace.as_ref().context("Missing Workspace")?;
    ensure!(latest.finished_at.is_some() && latest.finished_at == run.finished_at
        && latest.status == run.status && !store.has_work(run.id)?
        && latest.workspace.as_ref().is_some_and(|ws| !ws.cleaned && ws.recovered == previous.recovered
            && ws.path == previous.path && ws.inode == previous.inode), "Run active or changed");
    Ok(latest)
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
            output_manifest: BTreeMap::new(),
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
