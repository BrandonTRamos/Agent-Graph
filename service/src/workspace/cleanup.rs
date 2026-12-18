//! Move a checked tree out of the way before committing its removal. A crash
//! before commit restores the original name. After commit, partial deletion
//! can resume without Git metadata and without touching a reused Run path.
use super::*;
use rusqlite::Connection;
use std::{ffi::CString, path::Path};

fn rename(from: &Path, to: &Path) -> Result<()> {
    let from = CString::new(from.as_os_str().as_encoded_bytes())?;
    let to = CString::new(to.as_os_str().as_encoded_bytes())?;
    if unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            from.as_ptr(),
            libc::AT_FDCWD,
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    } != 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

// SQLite INTEGER is signed. Cast both ways at the boundary to preserve the
// complete bit pattern even on filesystems with high-bit inode numbers.
fn identity(row: &rusqlite::Row<'_>, index: usize) -> rusqlite::Result<Option<u64>> {
    Ok(row.get::<_, Option<i64>>(index)?.map(|bits| bits as u64))
}

fn owned(path: &Path, device: u64, inode: u64) -> Result<()> {
    let meta = path.symlink_metadata()?;
    ensure!(
        meta.is_dir()
            && meta.dev() == device
            && meta.ino() == inode
            && meta.uid() == unsafe { libc::geteuid() }
            && path.canonicalize()? == path,
        "Cleanup directory replaced"
    );
    Ok(())
}

pub(super) fn stage(db: &Connection, ws: &Workspace) -> Result<Workspace> {
    let root = agent_graph_api::state_dir()?
        .canonicalize()?
        .join("workspaces");
    ensure!(
        ws.mode != WorkspaceMode::Current && ws.path.parent() == Some(root.as_path()),
        "Expected managed Workspace"
    );
    let mut parked = ws.clone();
    parked.path = park(db, &root, &ws.path, ws.inode)?;
    Ok(parked)
}

fn park(db: &Connection, root: &Path, path: &Path, inode: u64) -> Result<PathBuf> {
    let dev = root.metadata()?.dev();
    owned(path, dev, inode)?;
    let parked = root.join(format!(".cleanup-{}", crate::random_uuid()?));
    db.execute(
        "INSERT INTO workspace_cleanup(original,parked,device,inode) VALUES(?,?,?,?)",
        (path.to_str(), parked.to_str(), dev as i64, inode as i64),
    )?;
    rename(path, &parked)?;
    owned(&parked, dev, inode)?;
    fs::File::open(root)?.sync_all()?;
    Ok(parked)
}

struct Pending {
    original: PathBuf,
    parked: PathBuf,
    device: u64,
    inode: u64,
}

fn pending(db: &Connection, committed: bool) -> Result<Vec<Pending>> {
    let mut stmt =
        db.prepare("SELECT original,parked,device,inode FROM workspace_cleanup WHERE committed=?")?;
    let rows = stmt.query_map([committed], |r| {
        Ok(Pending {
            original: PathBuf::from(r.get::<_, String>(0)?),
            parked: PathBuf::from(r.get::<_, String>(1)?),
            device: r.get::<_, i64>(2)? as u64,
            inode: r.get::<_, i64>(3)? as u64,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

impl Pending {
    fn finish(&self, committed: bool) -> Result<()> {
        match self.parked.symlink_metadata() {
            Ok(_) => {
                owned(&self.parked, self.device, self.inode)?;
                if committed {
                    fs::remove_dir_all(&self.parked)?;
                } else {
                    rename(&self.parked, &self.original)?;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
        fs::File::open(self.parked.parent().context("Missing cleanup root")?)?.sync_all()?;
        Ok(())
    }

    fn forget(&self, db: &Connection) -> Result<()> {
        db.execute(
            "DELETE FROM workspace_cleanup WHERE parked=?",
            [self.parked.to_str()],
        )?;
        Ok(())
    }
}

pub(super) fn warn(result: Result<()>) {
    if result.is_err() {
        eprintln!("Workspace cleanup pending. Check private state permissions and disk space.");
    }
}

// At startup no operation is live. During normal operation only roll back
// our own paths, under both the Run lock and store lock.
pub(super) fn restore(db: &Connection, paths: Option<&[PathBuf]>) -> Result<()> {
    for entry in pending(db, false)? {
        if paths.is_none_or(|paths| paths.contains(&entry.original)) {
            warn(entry.finish(false).and_then(|_| entry.forget(db)));
        }
    }
    Ok(())
}

pub(super) fn recover(db: &Connection) -> Result<()> {
    restore(db, None)?;
    for entry in pending(db, true)? {
        warn(entry.finish(true).and_then(|_| entry.forget(db)));
    }
    Ok(())
}

pub(super) fn reap(service: &Service) -> Result<()> {
    let entries = pending(service.store.lock().unwrap().db(), true)?;
    for entry in entries {
        // No Git operations or recursive deletion under the scheduler lock.
        warn(
            entry
                .finish(true)
                .and_then(|_| entry.forget(service.store.lock().unwrap().db())),
        );
    }
    Ok(())
}

pub(super) fn save(store: &mut Store, run: &Run, kind: &str, paths: &[PathBuf]) -> Result<()> {
    let tx = store.transaction()?;
    for path in paths {
        ensure!(
            tx.execute(
                "UPDATE workspace_cleanup SET committed=1 WHERE original=?",
                [path.to_str()]
            )? == 1,
            "Missing cleanup intent"
        );
    }
    Store::save(&tx, run, vec![run.event(kind, crate::now())])?;
    tx.commit()?;
    Ok(())
}

// Session directories are private to a conversation. No Run can resume
// another Run's conversation. Keep all events and Attempt records intact.
pub(super) fn sessions(db: &Connection) -> Result<()> {
    let mut stmt = db.prepare(
        "SELECT s.history,s.device,s.inode,json_extract(r.state,'$.finishedAt')
         FROM session_dirs s JOIN runs r ON r.id=s.run
         WHERE json_extract(r.state,'$.status') IN ('succeeded','failed','cancelled')
           AND json_extract(r.state,'$.finishedAt') IS NOT NULL
           AND (json_extract(r.state,'$.workspace.cleaned')=1 OR
                (json_extract(r.state,'$.status')='succeeded' AND json_extract(r.state,'$.finishedAt')<=?))
           AND coalesce(json_extract(r.state,'$.workspace.recovered'),0)=0
           AND NOT EXISTS (SELECT 1 FROM commands WHERE id=r.id)")?;
    let rows = stmt
        .query_map([crate::now().saturating_sub(7 * 86_400_000)], |r| {
            Ok((
                r.get::<_, String>(0)?,
                identity(r, 1)?,
                identity(r, 2)?,
                r.get::<_, i64>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let root = agent_graph_api::state_dir()?
        .canonicalize()?
        .join("sessions");
    for (key, device, inode, finished) in rows {
        if !crate::provider::valid_uuid(&key) {
            continue;
        }
        let path = root.join(&key);
        match path.symlink_metadata() {
            Ok(meta) => {
                // Legacy keys are backed by Host sessionStarted events. Do
                // not adopt a directory replaced after the Run finished.
                if inode.is_none() && meta.ctime() * 1000 + meta.ctime_nsec() / 1_000_000 > finished
                {
                    continue;
                }
                let device = device.unwrap_or(root.metadata()?.dev());
                if owned(&path, device, inode.unwrap_or(meta.ino())).is_err() {
                    continue;
                }
                if inode.is_none() {
                    db.execute(
                        "UPDATE session_dirs SET device=?,inode=? WHERE history=?",
                        (meta.dev() as i64, meta.ino() as i64, &key),
                    )?;
                }
                // Commit retirement while recovery and retry are excluded.
                // The same journal then handles recursive deletion off-lock.
                let retire = || -> Result<()> {
                    let parked = park(db, &root, &path, meta.ino())?;
                    let tx = db.unchecked_transaction()?;
                    ensure!(
                        tx.execute(
                            "UPDATE workspace_cleanup SET committed=1 WHERE parked=?",
                            [parked.to_str()]
                        )? == 1,
                        "Missing transcript cleanup intent"
                    );
                    tx.execute("DELETE FROM session_dirs WHERE history=?", [&key])?;
                    tx.commit()?;
                    Ok(())
                };
                if let Err(error) = retire() {
                    warn(Err(error));
                    warn(restore(db, Some(std::slice::from_ref(&path))));
                }
                continue;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(_) => continue,
        }
        db.execute("DELETE FROM session_dirs WHERE history=?", [&key])?;
    }
    Ok(())
}

// Match contiguous Host tool calls in event order. A failed launch, another
// call, a different Attempt or a reviewer/branch cannot extend a window.
const INSTALL: &str = r#"npm --prefix desktop ci --offline --ignore-scripts --cache="$PWD/target/npm-cache" --no-fund --no-audit"#;

pub(super) fn install_windows(db: &Connection, id: i64) -> Result<Vec<[i64; 2]>> {
    let mut stmt = db.prepare(
        "SELECT event FROM events WHERE json_extract(event,'$.runId')=?
          AND json_extract(event,'$.kind') IN ('agentTool','agentToolResult')
          AND json_type(event,'$.reviewerIndex') IS NULL
          AND json_type(event,'$.branchId') IS NULL
          AND json_type(event,'$.resolutionAttempt') IS NULL ORDER BY seq",
    )?;
    let mut pending = None;
    let mut windows = vec![];
    for row in stmt.query_map([id], |r| r.get::<_, String>(0))? {
        let event: Value = serde_json::from_str(&row?)?;
        let scope = json!([event["stepId"], event["attempt"], event["callPath"]]);
        let at = event["at"].as_i64().context("Invalid tool timestamp")?;
        if event["kind"] == "agentTool" {
            let command = event["data"]["command"].as_str().unwrap_or_default();
            pending = command
                .lines()
                .any(|line| {
                    line.trim()
                        .split([';', '&', '|'])
                        .any(|part| part.trim() == INSTALL)
                })
                .then_some((scope, at));
        } else if let Some((start_scope, start)) = pending.take()
            && scope == start_scope
            && start <= at
            && event["data"]["timedOut"] == false
        {
            windows.push([start, at]);
        }
    }
    Ok(windows)
}

#[test]
fn sqlite_preserves_high_inode_bits() {
    let db = Connection::open_in_memory().unwrap();
    for inode in [0, 1 << 63, u64::MAX] {
        let value = db
            .query_row("SELECT ?", [inode as i64], |r| identity(r, 0))
            .unwrap();
        assert_eq!(value, Some(inode));
    }
}

#[test]
fn interrupted_cleanup_restores_or_finishes_only_the_parked_inode() -> Result<()> {
    let dir = TempDir::new()?;
    let root = dir.path();
    let file = root.join("test.sqlite");
    let path = root.join("run-test");
    fs::create_dir(&path)?;
    fs::write(path.join("keep"), "unfinished")?;
    let inode = path.metadata()?.ino();
    {
        let store = Store::open(&file)?;
        park(store.db(), root, &path, inode)?;
    }
    let parked = {
        let mut store = Store::open(&file)?;
        recover(store.db())?;
        assert_eq!(fs::read_to_string(path.join("keep"))?, "unfinished");
        let parked = park(store.db(), root, &path, inode)?;
        let run = Run::start(1, "host".into(), 1, 1);
        save(
            &mut store,
            &run,
            "workspaceCleaned",
            std::slice::from_ref(&path),
        )?;
        parked
    };
    fs::create_dir(&path)?;
    fs::write(path.join("unrelated"), "new")?;
    let store = Store::open(&file)?;
    recover(store.db())?;
    recover(store.db())?;
    assert!(!parked.exists());
    assert_eq!(fs::read_to_string(path.join("unrelated"))?, "new");
    Ok(())
}

#[test]
fn npm_tool_intervals_require_matching_run_attempt_and_scope() -> Result<()> {
    let store = Store::open(Path::new(":memory:"))?;
    let tool = json!({"kind":"agentTool","runId":1,"stepId":"loop","attempt":1,
        "callPath":[{"iteration":1}],"at":12,"data":{"command":format!("set -e\n{INSTALL} && echo ok")}});
    let result = json!({"kind":"agentToolResult","runId":1,"stepId":"loop","attempt":1,
        "callPath":[{"iteration":1}],"at":18,"data":{"exitCode":0,"timedOut":false}});
    for field in ["runId", "attempt", "callPath", "reviewerIndex", "branchId"] {
        let mut other = result.clone();
        other[field] = json!(2);
        store.publish(&tool)?;
        store.publish(&other)?;
    }
    assert!(install_windows(store.db(), 1)?.is_empty());
    store.publish(&tool)?;
    store.publish(&result)?;
    assert_eq!(install_windows(store.db(), 1)?, vec![[12, 18]]);
    Ok(())
}
