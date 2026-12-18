use super::{Operation, Run, now};
use anyhow::{Context, Result};
use rusqlite::OptionalExtension;
use rusqlite::{Connection, Transaction};
use serde_json::{Value, json};
use std::path::Path;

pub struct Store(Connection);

impl Store {
    pub(crate) fn append_event(db: &Connection, event: &Value) -> Result<()> {
        db.execute("INSERT INTO events(event) VALUES (?)", [event.to_string()])?;
        Ok(())
    }
    pub fn open(path: &Path) -> Result<Self> {
        let db = Connection::open(path)?;
        db.execute_batch("
            CREATE TABLE IF NOT EXISTS grants(source TEXT NOT NULL, label TEXT NOT NULL, digest TEXT UNIQUE NOT NULL, grant_json TEXT NOT NULL, PRIMARY KEY(source,label));
            CREATE TABLE IF NOT EXISTS authority(source TEXT PRIMARY KEY, policy TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS workspace_cleanup(original TEXT PRIMARY KEY, parked TEXT UNIQUE NOT NULL,
                device INTEGER NOT NULL, inode INTEGER NOT NULL, committed INTEGER NOT NULL DEFAULT 0);
            CREATE TABLE IF NOT EXISTS projects(id INTEGER PRIMARY KEY, path TEXT UNIQUE NOT NULL);
            CREATE TABLE IF NOT EXISTS runs (id INTEGER PRIMARY KEY, state TEXT NOT NULL, due INTEGER);
            CREATE INDEX IF NOT EXISTS scheduled ON runs(due) WHERE due IS NOT NULL;
            CREATE TEMP TABLE session_input(id INTEGER, reviewer INTEGER NOT NULL, input TEXT NOT NULL, PRIMARY KEY(id,reviewer));
            CREATE TABLE IF NOT EXISTS github_writes(key TEXT PRIMARY KEY);
            CREATE TABLE IF NOT EXISTS commands(id INTEGER PRIMARY KEY, claimed INTEGER NOT NULL DEFAULT 0);
            CREATE TABLE IF NOT EXISTS subscriptions(id INTEGER PRIMARY KEY AUTOINCREMENT, source TEXT NOT NULL, data TEXT NOT NULL, due INTEGER);
            CREATE TABLE IF NOT EXISTS deliveries(subscription INTEGER REFERENCES subscriptions(id) ON DELETE CASCADE, delivery TEXT, PRIMARY KEY(subscription,delivery));
            CREATE TABLE IF NOT EXISTS requests(id INTEGER PRIMARY KEY AUTOINCREMENT, data TEXT NOT NULL, queued INTEGER DEFAULT 0);
            CREATE TABLE IF NOT EXISTS notifications(source TEXT PRIMARY KEY,settings TEXT NOT NULL,cursor INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS events (seq INTEGER PRIMARY KEY, event TEXT NOT NULL);
            CREATE INDEX IF NOT EXISTS run_activity ON events(json_extract(event,'$.runId'),seq);
            CREATE INDEX IF NOT EXISTS alert_runs ON runs(id) WHERE json_type(state,'$.snapshot.definition.notifications') IS NOT NULL AND json_extract(state,'$.status')='running';
        ")?;
        // Import only service-originated conversation allocations on upgrade.
        // Ambiguous keys and arbitrary history fields in outputs are ineligible.
        let registered: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='session_dirs')",
            [],
            |r| r.get(0),
        )?;
        if !registered {
            db.execute_batch("BEGIN;
                CREATE TABLE session_dirs(history TEXT PRIMARY KEY, run INTEGER NOT NULL, device INTEGER, inode INTEGER);
                INSERT INTO session_dirs(history,run)
                SELECT json_extract(event,'$.data.history'),min(json_extract(event,'$.runId'))
                FROM events WHERE json_extract(event,'$.kind')='sessionStarted'
                  AND json_type(event,'$.data.history')='text'
                GROUP BY json_extract(event,'$.data.history')
                HAVING count(DISTINCT json_extract(event,'$.runId'))=1;
                COMMIT;")?;
        }
        Ok(Self(db))
    }

    // A cursor can never acknowledge a change without its corresponding Run state.
    pub(crate) fn save(tx: &Transaction, run: &Run, events: Vec<Value>) -> Result<()> {
        tx.execute(
            "UPDATE runs SET state=?, due=? WHERE id=?",
            (serde_json::to_string(run)?, run.due(), run.id),
        )?;
        if run.work_pending() {
            tx.execute("INSERT OR IGNORE INTO commands(id) VALUES (?)", [run.id])?;
        } else if run.status == crate::run::Status::Cancelled {
            tx.execute("DELETE FROM commands WHERE id=? AND claimed=0", [run.id])?;
        }
        for event in &events {
            Self::append_event(tx, event)?;
        }
        if matches!(
            run.status,
            crate::run::Status::Succeeded | crate::run::Status::Failed
        ) && events.iter().any(|e| {
            matches!(
                e["kind"].as_str(),
                Some("succeeded" | "failed" | "rejected")
            )
        }) {
            crate::triggers::workflow_finished(tx, run)?;
        }
        Ok(())
    }

    fn occupied(db: &Connection, except: i64, ws: &crate::workspace::Workspace) -> Result<bool> {
        Ok(db.query_row(
            "SELECT EXISTS(SELECT 1 FROM runs WHERE id<>? AND json_extract(state,'$.workspace.path')=?
                AND json_extract(state,'$.status') IN ('running','paused'))",
            (except,ws.path.to_str()),
            |r| r.get(0),
        )?)
    }

    pub fn start(
        &mut self,
        seconds: u32,
        workspace: Option<crate::workspace::Workspace>,
    ) -> Result<Value> {
        if !(1..=86400).contains(&seconds) {
            return Ok(json!({"error":"Wait must be 1 to 86400 whole seconds"}));
        }
        if let Some(ws) = &workspace
            && Self::occupied(&self.0, 0, ws)?
        {
            return Ok(
                json!({"error":"Checkout in use by another Run. Choose an isolated Workspace."}),
            );
        }
        self.create(None, |_, id, host, at| {
            let mut run = Run::start(id, host, at, seconds);
            run.workspace = workspace;
            let events = vec![run.event("started", at)];
            (run, events)
        })
    }

    pub fn start_workflow(
        &mut self,
        snapshot: crate::workflow::Snapshot,
        actor: &crate::authority::Actor,
        request: Option<i64>,
        workspace: Option<crate::workspace::Workspace>,
    ) -> Result<Value> {
        if let Some(ws) = &workspace {
            anyhow::ensure!(
                !Self::occupied(&self.0, 0, ws)?,
                "Checkout in use by another Run"
            );
        }
        let policy = crate::approval::Policy::load(&self.0, &snapshot.key())?;
        let authorization = crate::approval::Authorization::new(&snapshot, policy, actor);
        self.create(request, |db, id, host, at| {
            let (run, mut events) =
                Run::workflow(db, id, host, at, snapshot, workspace, authorization);
            events[0]["actor"] = json!(actor.label());
            (run, events)
        })
    }

    fn create(
        &mut self,
        request: Option<i64>,
        start: impl FnOnce(&Connection, i64, String, i64) -> (Run, Vec<Value>),
    ) -> Result<Value> {
        let tx = self.0.transaction()?;
        tx.execute("INSERT INTO runs(state) VALUES ('{}')", [])?;
        let at = now();
        let (run, events) = start(
            &tx,
            tx.last_insert_rowid(),
            hostname::get()?.to_string_lossy().into(),
            at,
        );
        if let Some(id) = request {
            crate::triggers::finish(
                &tx,
                id,
                "started",
                "Inputs validated. Workflow started.",
                Some(run.id),
            )?;
        }
        Self::save(&tx, &run, events)?;
        tx.commit()?;
        Ok(json!({"run":run}))
    }

    pub fn intervene(
        &mut self,
        id: i64,
        op: Operation,
        actor: &crate::authority::Actor,
    ) -> Result<Value> {
        let tx = self.0.transaction()?;
        let data: Option<String> = tx
            .query_row("SELECT state FROM runs WHERE id=?", [id], |r| r.get(0))
            .optional()?;
        let Some(data) = data else {
            return Ok(json!({"error":"Unknown Run"}));
        };
        let mut run: Run = serde_json::from_str(&data)?;
        // Refused before the checkout is inspected: nothing of this Run runs again.
        if let Some(refusal) = run.refusal() {
            return Ok(json!({"error":refusal}));
        }
        if matches!(op, Operation::Retry { .. })
            && let Some(ws) = &run.workspace
        {
            if let Err(error) = ws.verify() {
                return Ok(json!({"error":error.to_string()}));
            }
            if Self::occupied(&tx, id, ws)? {
                return Ok(json!({"error":"Checkout in use by another Run"}));
            }
        }
        let events = match run.intervene(&tx, op, now(), actor) {
            Ok(events) => events,
            Err(error) => return Ok(json!({"error":error})),
        };
        Self::save(&tx, &run, events)?;
        tx.commit()?;
        Ok(json!({"run":run}))
    }

    // Decide once, as the service loads its state, which stored Runs depend on
    // a call to another Workflow. Fail the unfinished ones and drop their queued
    // work before recovery, dispatch, timers or decisions can reach them.
    pub fn retire_callers(&mut self) -> Result<()> {
        let tx = self.0.transaction()?;
        let states = tx
            .prepare("SELECT state FROM runs WHERE json_extract(state,'$.status') IN ('running','paused')")?
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        let at = now();
        for state in states {
            let mut run: Run = serde_json::from_str(&state)?;
            if let Some(events) = run.retire(at) {
                tx.execute("DELETE FROM commands WHERE id=?", [run.id])?;
                Self::save(&tx, &run, events)?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn tick(&mut self) -> Result<(Option<i64>, bool)> {
        let tx = self.0.transaction()?;
        let at = now();
        let mut changed = false;
        // Resolve every expired deadline at this instant before publishing a snapshot.
        let next = loop {
            let due: Option<i64> = tx.query_row("SELECT min(due) FROM runs", [], |r| r.get(0))?;
            let Some(deadline) = due.filter(|d| *d <= at) else {
                break due;
            };
            let data: String = tx.query_row(
                "SELECT state FROM runs WHERE due=? LIMIT 1",
                [deadline],
                |r| r.get(0),
            )?;
            let mut run: Run = serde_json::from_str(&data)?;
            let events = run.complete_wait(&tx, at);
            Self::save(&tx, &run, events)?;
            changed = true;
        };
        let next = crate::alerts::deadlines(&tx, at, next, &mut changed)?;
        tx.commit()?;
        Ok((next, changed))
    }

    pub fn snapshot(&self, after: i64) -> Result<Value> {
        let latest: i64 =
            self.0
                .query_row("SELECT coalesce(max(seq),0) FROM events", [], |row| {
                    row.get(0)
                })?;
        if !(0..=latest).contains(&after) {
            return Ok(json!({"error":"Unknown event cursor. Reconnect from 0."}));
        }
        let mut runs = vec![];
        let mut query = self.0.prepare("SELECT state FROM runs ORDER BY id DESC")?;
        for row in query.query_map([], |r| r.get::<_, String>(0))? {
            runs.push(serde_json::from_str::<Value>(&row?)?);
        }
        let mut events = vec![];
        let mut cursor = after;
        let mut query = self
            .0
            .prepare("SELECT seq,event FROM events WHERE seq>? ORDER BY seq")?;
        let mut rows = query.query([after])?;
        while let Some(row) = rows.next()? {
            cursor = row.get(0)?;
            let mut event: Value = serde_json::from_str(&row.get::<_, String>(1)?)?;
            event["seq"] = json!(cursor);
            events.push(event);
        }
        Ok(json!({"cursor":cursor,"runs":runs,"events":events}))
    }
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

impl Store {
    pub(crate) fn transaction(&mut self) -> rusqlite::Result<Transaction<'_>> {
        self.0.transaction()
    }
    pub(crate) fn db(&self) -> &Connection {
        &self.0
    }
    pub(crate) fn publish(&self, event: &Value) -> Result<()> {
        Self::append_event(&self.0, event)
    }
    pub(crate) fn has_intent(&self, key: &str) -> Result<bool> {
        Ok(self.0.query_row(
            "SELECT EXISTS(SELECT 1 FROM github_writes WHERE key GLOB ?)",
            [key],
            |row| row.get(0),
        )?)
    }
    pub(crate) fn release_refused(&self, key: &str) -> Result<()> {
        self.0
            .execute("DELETE FROM github_writes WHERE key=?", [key])?;
        Ok(())
    }
    pub(crate) fn begin_intent(&self, id: i64, key: &str) -> Result<bool> {
        anyhow::ensure!(
            self.load_run(id)?.status == crate::run::Status::Running,
            "GitHub write stopped. Inspect remote state."
        );
        Ok(self
            .0
            .execute("INSERT OR IGNORE INTO github_writes(key) VALUES (?)", [key])?
            == 1)
    }
    pub(crate) fn claim_work(&self) -> Result<Vec<i64>> {
        // Reserve worker capacity for control requests.
        let mut q = self.0.prepare(
            "UPDATE commands SET claimed=1 WHERE id IN (
                    SELECT id FROM commands WHERE claimed=0 ORDER BY id
                    LIMIT (SELECT max(0,8-count(*)) FROM commands WHERE claimed=1)
                ) RETURNING id",
        )?;
        Ok(q.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?)
    }
}
