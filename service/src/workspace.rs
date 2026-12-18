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
use std::time::{Duration, Instant};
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

    // A writer between builds can invalidate one root while leaving others
    // untouched. Only that root needs proof of replacement at the next build.
    pub(crate) fn output_roots(&self, command: &Value) -> Option<(Vec<String>, Vec<String>)> {
        if !self.sandbox_git || self.mode != WorkspaceMode::Isolated || self.recovered {
            return None;
        }
        let roots: Vec<String> =
            serde_json::from_value(command.get("disposableOutputs")?.clone()).ok()?;
        let before = crate::execution::output_fingerprints(self, &roots, false, None).ok()?;
        let mut changed = Vec::new();
        for (root, digest) in roots.iter().zip(before) {
            if digest != "absent" && self.output_manifest.get(root) != Some(&digest) {
                changed.push(root.clone());
            }
        }
        Some((roots, changed))
    }

    fn ignored_blocker(
        &self,
        run: &Run,
        parent: Option<&Workspace>,
        head: &str,
        service: &Service,
    ) -> Option<&'static str> {
        if matches!(run.status, Status::Failed | Status::Cancelled) {
            return Some(
                "Ignored files retained. Save any work you need outside the Workspace, remove only disposable files, then inspect again.",
            );
        }
        if !self.sandbox_git
            || self.mode != WorkspaceMode::Isolated
            || self.recovered
            || parent.is_some_and(|p| p.recovered || p.mode != WorkspaceMode::Isolated)
            || run.status != Status::Succeeded
        {
            return Some("Ignored files retained");
        }
        let mut unverified = Vec::new();
        if !self.output_manifest.is_empty() {
            let roots: Vec<_> = self.output_manifest.keys().cloned().collect();
            let actual = match crate::execution::output_fingerprints(self, &roots, true, None) {
                Ok(actual) => actual,
                Err(e) if e.is::<crate::execution::ArtifactTimeout>() => {
                    return Some("Ignored file verification timed out");
                }
                Err(_) => {
                    return Some("Ignored files outside recorded outputs or unsafe output tree");
                }
            };
            for ((root, expected), digest) in self.output_manifest.iter().zip(actual) {
                if digest == "absent" {
                    continue;
                }
                let expected = if let Some(hash) = expected.strip_prefix("unverified:") {
                    unverified.push(root);
                    hash
                } else {
                    expected.as_str()
                };
                if digest != expected {
                    return Some("Ignored files differ from recorded command outputs");
                }
            }
            if unverified.is_empty() {
                return None;
            }
        }
        // Legacy copies require complete verification. For a recorded build,
        // only roots with possible survivors still need independent proof.
        let mut evidence = if parent.is_none() {
            run.build_evidence(head)
        } else {
            json!({"windows":[]})
        };
        if !unverified.is_empty() {
            evidence["verifyRoots"] = json!(unverified);
        }
        // Only the frozen legacy build used a persistent npm cache. A tool
        // call on its own must never opt a fresh Workspace into log cleanup.
        evidence["installs"] = if evidence["windows"].as_array().is_none_or(Vec::is_empty) {
            json!([])
        } else if let Ok(windows) =
            cleanup::install_windows(service.store.lock().unwrap().db(), run.id)
        {
            json!(windows)
        } else {
            return Some("Ignored files retained. Cannot read installation history");
        };
        match crate::execution::verify_artifacts(self, &evidence) {
            Ok(true) => None,
            Ok(false) if !unverified.is_empty() => Some(
                "Ignored output changed before the build and full replacement could not be verified",
            ),
            Ok(false) => Some("Ignored files could not be verified as generated build outputs"),
            Err(e) if e.is::<crate::execution::ArtifactTimeout>() => {
                Some("Ignored file verification timed out")
            }
            Err(_) => Some(
                "Ignored files retained. Check the original offline SDK export and sandbox availability",
            ),
        }
    }

    fn inspect(
        &self,
        run: &Run,
        parent: Option<&Workspace>,
        service: &Service,
        automatic: bool,
    ) -> Result<Value> {
        self.verify()?;
        let root = if self.sandbox_git {
            std::path::Path::new("/workspace")
        } else {
            &self.path
        };
        let mut result = crate::projects::inspect_using(root, |args| self.git(args))?;
        result["path"] = json!(self.path);
        if self.mode == WorkspaceMode::Current {
            result["dirty"] = json!(
                !self
                    .git(&["status", "--porcelain", "--ignore-submodules=all"])?
                    .is_empty()
            );
            result["blocked"] = json!("Pre-existing checkout");
            result["retainUntil"] = Value::Null;
            return Ok(result);
        }
        let head = result["head"].as_str().context("Missing commit")?;
        let mut blocked = if run.finished_at.is_none() {
            Some("Run still active")
        } else if self.git_busy()? {
            Some("Git operation in progress")
        } else if automatic
            && parent.is_none()
            && run.status == Status::Succeeded
            && head == self.base
        {
            Some("No new commit to merge")
        } else if result["branch"] != self.branch
            || self.git(&["for-each-ref", "--count=2", "--format=%(refname)"])?
                != format!("refs/heads/{}", self.branch)
            || self.path.join(".git/worktrees").try_exists()?
        {
            Some("Branch changed, extra refs or linked worktrees")
        } else if parent.is_some()
            && self
                .git(&["merge-base", "--is-ancestor", &self.base, head])
                .is_err()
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
        let tree = crate::execution::inspect_tree(self, blocked.is_none()).map_err(|error| {
            if automatic {
                error.context(DeferSweep)
            } else {
                error
            }
        })?;
        let files = inspect_files(&tree, blocked, || {
            self.ignored_blocker(run, parent, head, service)
        });
        blocked = files.blocked;
        if blocked.is_none()
            && (self.git_busy()?
                || self.git(&["rev-parse", "--verify", "HEAD^{commit}"])? != head
                || self.git(&["symbolic-ref", "--short", "HEAD"])? != self.branch
                || !self.merged(head, parent, run))
        {
            blocked = Some("Workspace changed. Inspect again.");
        }
        if automatic && let Some(reason) = blocked {
            return Err(anyhow::Error::msg(reason).context(DeferSweep));
        }
        let generated = tree == "ignored" && blocked.is_none();
        result["dirty"] = json!(!files.clean && !generated);
        result["generated"] = json!(generated);
        if let Some(error) = files.error {
            result["inspectionError"] = json!(error);
        }
        result["blocked"] = json!(blocked);
        result["retainUntil"] = json!(self.retain_until(run));
        Ok(result)
    }
}

struct FileInspection {
    clean: bool,
    blocked: Option<&'static str>,
    error: Option<&'static str>,
}

// Keep a prior blocker (such as an unmerged commit) visible even if the
// probe failed. Only a positive status can establish that files are clean.
fn inspect_files(
    tree: &str,
    prior: Option<&'static str>,
    verify_ignored: impl FnOnce() -> Option<&'static str>,
) -> FileInspection {
    let mut error = None;
    let blocked = match tree {
        "clean" => prior,
        "unreachable" => prior.or(Some("Unreachable work remains in Git")),
        "changes" => prior.or(Some("Uncommitted changes")),
        "index" => prior.or(Some("Hidden index changes or submodules")),
        "ignored" => prior.or_else(verify_ignored),
        _ => {
            error = Some(if tree == "timeout" {
                "Workspace Git inspection timed out"
            } else {
                "Unknown Git inspection result"
            });
            prior.or(error)
        }
    };
    FileInspection {
        clean: matches!(tree, "clean" | "unreachable"),
        blocked,
        error,
    }
}

#[test]
fn incomplete_inspection_never_reports_clean_files() {
    for status in ["timeout", "unexpected"] {
        for prior in [None, Some("Commit unmerged")] {
            let files = inspect_files(status, prior, || panic!("unexpected artifact check"));
            assert!(!files.clean);
            assert!(files.error.is_some());
            assert_eq!(files.blocked, prior.or(files.error));
            if status == "timeout" {
                assert_eq!(files.error, Some("Workspace Git inspection timed out"));
            }
        }
    }
    let files = inspect_files("ignored", Some("Commit unmerged"), || panic!("unmerged"));
    assert!(!files.clean && files.error.is_none());
    let files = inspect_files("unreachable", None, || unreachable!());
    assert!(files.clean && files.blocked.is_some());
}

// Only expensive failures after the merge check cause backoff. A delay
// can postpone a sweep, never authorize deletion or skip manual checks.
#[derive(Debug)]
struct DeferSweep;

impl std::fmt::Display for DeferSweep {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Workspace verification deferred")
    }
}

#[derive(Default)]
pub(crate) struct Sweep {
    delays: BTreeMap<(i64, i64), (Instant, Duration)>,
}

impl Sweep {
    fn due(&self, key: (i64, i64), now: Instant) -> bool {
        self.delays.get(&key).is_none_or(|(until, _)| *until <= now)
    }

    fn defer(&mut self, key: (i64, i64), now: Instant) {
        let delay = self
            .delays
            .get(&key)
            .map_or(Duration::from_secs(120), |(_, previous)| *previous * 2)
            .min(Duration::from_secs(3600));
        self.delays.insert(key, (now + delay, delay));
    }
}

#[test]
fn verification_backoff_is_bounded_and_specific_to_one_completion() {
    let mut sweep = Sweep::default();
    let mut now = Instant::now();
    for seconds in [120, 240, 480, 960, 1920, 3600, 3600] {
        sweep.defer((1, 100), now);
        assert!(sweep.due((2, 100), now));
        assert!(sweep.due((1, 101), now));
        now += Duration::from_secs(seconds);
        assert!(!sweep.due((1, 100), now - Duration::from_secs(1)));
        assert!(sweep.due((1, 100), now));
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

    pub(crate) fn sweep_workspaces(&self, sweep: &mut Sweep) -> Result<()> {
        self.reclaim_storage();
        let candidates = {
            let store = self.store.lock().unwrap();
            let mut query = store.db().prepare(
                "SELECT id, json_extract(state,'$.finishedAt') FROM runs
                 WHERE json_extract(state,'$.workspace.mode')='isolated'
                   AND json_extract(state,'$.workspace.cleaned')=0
                   AND json_extract(state,'$.workspace.recovered')=0
                   AND json_extract(state,'$.finishedAt') IS NOT NULL
                   AND (json_extract(state,'$.status')='succeeded' OR
                       (json_extract(state,'$.status') IN ('cancelled','failed') AND
                        json_extract(state,'$.finishedAt') + json_extract(state,'$.workspace.retentionDays') * 86400000 <= ?))
                 ORDER BY id"
            )?;
            query
                .query_map([crate::now()], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<Result<Vec<(i64, i64)>, _>>()?
        };
        sweep
            .delays
            .retain(|key, _| candidates.binary_search(key).is_ok());
        for key @ (id, _) in candidates {
            if !sweep.due(key, Instant::now()) {
                continue;
            }
            let lock = self.workspace_lock(id);
            let guard = lock.lock().unwrap();
            match self.apply_workspace_action(id, Operation::CleanWorkspace { id }, true, &guard) {
                Err(error) if error.is::<DeferSweep>() => sweep.defer(key, Instant::now()),
                result => {
                    sweep.delays.remove(&key);
                    if result.is_ok() {
                        self.changes.send_replace(());
                    }
                }
            }
        }
        Ok(())
    }

    fn pending_cleanup(
        &self,
        ws: &Workspace,
        children: &[Workspace],
    ) -> Result<Option<&'static str>> {
        let store = self.store.lock().unwrap();
        let mut pending = store
            .db()
            .prepare("SELECT EXISTS(SELECT 1 FROM workspace_cleanup WHERE original=?)")?;
        for copy in std::iter::once(ws).chain(children) {
            if pending.query_row([copy.path.to_str()], |r| r.get::<_, bool>(0))? {
                return Ok(Some(if copy.path == ws.path {
                    "Cleanup pending. Check private state permissions and disk space"
                } else {
                    "Parallel Workspace cleanup pending. Check private state permissions and disk space"
                }));
            }
        }
        Ok(None)
    }

    pub(crate) fn apply_workspace_action(
        &self,
        id: i64,
        op: Operation,
        automatic: bool,
        _guard: &std::sync::MutexGuard<'_, ()>,
    ) -> Result<Value> {
        let mut run = self.store.lock().unwrap().load_run(id)?;
        let mut children: Vec<_> = run
            .all_parallel_workspaces()
            .into_iter()
            .map(|w| w.clone())
            .collect();
        let ws = run.workspace.as_ref().context("Run has no Workspace")?;
        let clean = matches!(op, Operation::CleanWorkspace { .. });
        // A Parallel copy may have committed its cleanup while the parent
        // awaited merge. Retry committed removals before checking the journal.
        // Automatic sweeps already do this once for the whole batch.
        if clean && !automatic {
            self.reclaim_storage();
        }
        if automatic {
            ensure!(
                ws.mode == WorkspaceMode::Isolated
                    && !ws.recovered
                    && (run.status == Status::Succeeded
                        || ws.retain_until(&run).is_some_and(|due| due <= crate::now())),
                "Retention still active"
            );
        }
        let inspect = matches!(op, Operation::InspectWorkspace { .. });
        if clean || inspect {
            if let Some(reason) = self.pending_cleanup(ws, &children)? {
                ensure!(inspect, "{reason}");
                return Ok(json!({
                    "path":ws.path, "branch":ws.branch, "head":null, "dirty":true,
                    "generated":false, "retainUntil":ws.retain_until(&run), "blocked":reason,
                    "cleanupPending":true
                }));
            }
            if ws.cleaned {
                if clean {
                    return Ok(json!({"run":run}));
                }
                return Ok(json!({
                    "path":ws.path, "branch":ws.branch, "head":null, "dirty":false,
                    "generated":false, "retainUntil":null, "blocked":"Workspace already cleaned",
                    "cleanupPending":false
                }));
            }
        }
        children.retain(|w| !w.cleaned);
        if inspect {
            let mut info = ws.inspect(&run, None, self, false)?;
            if info["blocked"].is_null() && self.store.lock().unwrap().has_work(id)? {
                info["blocked"] = json!("Worker still active");
            }
            if !children.is_empty() {
                info["parallel"] = json!(children);
                if info["blocked"].is_null()
                    && children.iter().any(|w| {
                        w.inspect(&run, Some(ws), self, false)
                            .map_or(true, |v| !v["blocked"].is_null())
                    })
                {
                    info["blocked"] =
                        json!("Parallel Workspace retained. Inspect changes before cleanup.");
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
                .map_err(|e| {
                    let reason = format!("Parallel Workspace retained: {e}");
                    e.context(reason)
                })?;
            self.changes.send_replace(());
        }
        let latest = self.remove_copies(&run, std::slice::from_ref(ws), None, automatic)?;
        // The commit retires the checkout even if recursive removal failed.
        // Notify watchers on that path too, and never acknowledge a pending
        // deletion as complete on either the initial request or a retry.
        if let Some(reason) = self.pending_cleanup(ws, &children)? {
            self.changes.send_replace(());
            anyhow::bail!("{reason}");
        }
        Ok(json!({"run":latest}))
    }

    fn remove_copies(
        &self,
        run: &Run,
        copies: &[Workspace],
        parent: Option<&Workspace>,
        automatic: bool,
    ) -> Result<Run> {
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
            let parked = copies
                .iter()
                .map(|ws| cleanup::stage(store.db(), ws))
                .collect::<Result<Vec<_>>>();
            if parked.is_err() {
                cleanup::warn(cleanup::restore(store.db(), Some(&paths)));
            }
            parked?
        };
        let verified = parked
            .iter()
            .zip(heads)
            .try_for_each(|(ws, head)| -> Result<()> {
                if let Some(parent) = parent {
                    parent.verify()?;
                }
                let info = ws.inspect(run, parent, self, automatic)?;
                ensure!(
                    info["blocked"].is_null() && info["head"] == head,
                    "Workspace changed. Inspect again."
                );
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
    ensure!(
        latest.finished_at.is_some()
            && latest.finished_at == run.finished_at
            && latest.status == run.status
            && !store.has_work(run.id)?
            && latest.workspace.as_ref().is_some_and(|ws| !ws.cleaned
                && ws.recovered == previous.recovered
                && ws.path == previous.path
                && ws.inode == previous.inode),
        "Run active or changed"
    );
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
