//! Timed alerts share the coordinator clock and durable event cursor.
//! Reading the latest non-alert event avoids resetting a stall with our own alert.
use crate::{Run, Store};
use anyhow::Result;
use rusqlite::Connection;
use serde_json::json;

pub fn deadlines(
    db: &Connection,
    at: i64,
    mut next: Option<i64>,
    changed: &mut bool,
) -> Result<Option<i64>> {
    let mut q=db.prepare("SELECT state FROM runs WHERE json_type(state,'$.snapshot.definition.notifications') IS NOT NULL AND json_extract(state,'$.status')='running'")?;
    for row in q.query_map([], |r| r.get::<_, String>(0))? {
        let run: Run = serde_json::from_str(&row?)?;
        let settings = &run.snapshot.as_ref().unwrap().definition["notifications"];
        let (seq,last):(i64,i64)=db.query_row("SELECT seq,json_extract(event,'$.at') FROM events WHERE json_extract(event,'$.runId')=? AND json_extract(event,'$.kind') NOT IN ('stalled','thresholdExceeded') ORDER BY seq DESC LIMIT 1",[run.id],|r|Ok((r.get(0)?,r.get(1)?)))?;
        for (field, kind, since, cursor, message) in [
            (
                "stallSeconds",
                "stalled",
                last,
                seq,
                "No recent activity. Inspect the active Step.",
            ),
            (
                "thresholdSeconds",
                "thresholdExceeded",
                run.started_at,
                0,
                "Run duration threshold reached.",
            ),
        ] {
            let Some(seconds) = settings[field].as_i64() else {
                continue;
            };
            let deadline = since.saturating_add(1000 * seconds);
            if deadline > at {
                next = Some(next.map_or(deadline, |t| t.min(deadline)));
                continue;
            }
            let sent:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM events WHERE json_extract(event,'$.runId')=? AND seq>? AND json_extract(event,'$.kind')=?)",(run.id,cursor,kind),|r|r.get(0))?;
            if !sent {
                let mut e = run.event(kind, at);
                e["message"] = json!(message);
                Store::append_event(db, &e)?;
                *changed = true;
            }
        }
    }
    Ok(next)
}

use crate::Service;
use serde_json::Value;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[derive(Default)]
pub struct Viewers(AtomicUsize);
pub struct Watch<'a>(&'a Viewers);
impl Drop for Watch<'_> {
    fn drop(&mut self) {
        self.0.0.fetch_sub(1, Ordering::Relaxed);
    }
}
impl Viewers {
    pub fn watch(&self) -> Watch<'_> {
        self.0.fetch_add(1, Ordering::Relaxed);
        Watch(self)
    }
}

fn category(event: &Value) -> Option<(&'static str, &'static str)> {
    match event["recovery"]["category"].as_str() {
        Some("rateLimit") => return Some(("rates", "Rate limits")),
        Some("authentication") => return Some(("auth", "Authentication")),
        _ => {}
    }
    match event["kind"].as_str()? {
        "approvalRequested" => Some(("decisions", "Decisions")),
        "loopEvaluated" if event["outcome"] == "pause" => Some(("decisions", "Decisions")),
        "sessionWaiting" => Some(("questions", "Questions")),
        "succeeded" => Some(("completed", "Completion")),
        "failed" | "rejected" | "stepFailed" | "branchFailed" => Some(("failures", "Failures")),
        "githubFinished" if event["github"].get("environment").is_some() => {
            Some(("deployments", "Deployments"))
        }
        "deploymentVerified" | "deploymentFailed" | "deploymentUnknown" => {
            Some(("deployments", "Deployments"))
        }
        "stalled" => Some(("stalls", "Stalls")),
        "thresholdExceeded" => Some(("thresholds", "Thresholds")),
        _ => None,
    }
}

impl Store {
    pub fn notification_rule(&self, id: i64, prefs: Value) -> Result<Value> {
        let source = self
            .load_run(id)?
            .snapshot
            .context("Select a Workflow")?
            .key();
        self.db().execute("INSERT OR REPLACE INTO notifications VALUES(?,?,(SELECT coalesce(max(seq),0) FROM events))",(source,prefs.to_string()))?;
        Ok(json!({"saved":true}))
    }

    fn messages(&self, desktop: bool) -> Result<Vec<String>> {
        let mut query=self.db().prepare("SELECT e.event,n.settings,strftime('%H:%M','now','localtime') FROM notifications n JOIN events e ON e.seq>n.cursor JOIN runs r ON r.id=json_extract(e.event,'$.runId') WHERE json_extract(n.source,'$.file')=json_extract(r.state,'$.snapshot.source.file') AND json_extract(n.source,'$.project') IS json_extract(r.state,'$.snapshot.source.project') ORDER BY e.seq")?;
        let mut messages = vec![];
        if !desktop {
            for row in query.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })? {
                let (e, p, now) = row?;
                let event: Value = serde_json::from_str(&e)?;
                let prefs: Value = serde_json::from_str(&p)?;
                let Some((key, label)) = category(&event) else {
                    continue;
                };
                if prefs["native"] != true
                    || prefs["muted"]
                        .as_array()
                        .is_some_and(|list| list.iter().any(|v| v == key))
                {
                    continue;
                }
                if let (Some(from), Some(until)) = (prefs["from"].as_str(), prefs["until"].as_str())
                {
                    let now = now.as_str();
                    if if from < until {
                        now >= from && now < until
                    } else {
                        now >= from || now < until
                    } {
                        continue;
                    }
                }
                let message = format!("Run #{} · {label}", event["runId"]);
                if prefs["group"] != true || !messages.contains(&message) {
                    messages.push(message);
                }
            }
        }
        self.db().execute("UPDATE notifications SET cursor=(SELECT max(seq) FROM events) WHERE cursor<(SELECT max(seq) FROM events)",[])?;
        Ok(messages)
    }
}

use anyhow::Context;
impl Service {
    pub async fn notifications(self: Arc<Self>) {
        let mut changes = self.changes.subscribe();
        loop {
            let messages = self
                .store
                .lock()
                .unwrap()
                .messages(self.viewers.0.load(Ordering::Relaxed) > 0);
            if let Ok(messages) = messages
                && !messages.is_empty()
            {
                let _ = tokio::task::spawn_blocking(move || {
                    for message in messages {
                        #[cfg(debug_assertions)]
                        if let Some(path) = std::env::var_os("AGENT_GRAPH_TEST_ALERT_SOCKET") {
                            use std::io::Write;
                            if let Ok(mut stream) = std::os::unix::net::UnixStream::connect(path) {
                                let _ = stream.write_all(message.as_bytes());
                            }
                            continue;
                        }
                        let _ = std::process::Command::new("/usr/bin/notify-send")
                            .args(["--app-name=Agent Graph", "Agent Graph", &message])
                            .output();
                    }
                })
                .await;
            }
            if changes.changed().await.is_err() {
                break;
            }
        }
    }
}
