use super::{rules::Subscription, *};
use rusqlite::params;

impl Service {
    pub(super) fn poll_repositories(self: &Arc<Self>) -> Result<()> {
        let store = self.store.lock().unwrap();
        let at = now();
        let mut q=store.0.prepare("UPDATE subscriptions SET due=? WHERE due<=? AND json_extract(data,'$.rule.kind')='github' RETURNING id,data")?;
        for row in q.query_map((at + 60_000, at), |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })? {
            let (id, data) = row?;
            let sub: Subscription = serde_json::from_str(&data)?;
            let owner = self.clone();
            tokio::task::spawn_blocking(move || {
                if owner.poll(id, sub).is_err() {
                    eprintln!("Unable to record GitHub poll. Check service storage.");
                }
            });
        }
        Ok(())
    }

    fn poll(&self, id: i64, sub: Subscription) -> Result<()> {
        let grant = self.store.lock().unwrap().grant(&sub.digest);
        let events = grant
            .and_then(|_| crate::github::events(sub.source.project.as_ref().unwrap(), &sub.rule));
        let mut store = self.store.lock().unwrap();
        let tx = store.0.transaction()?;
        if !tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM subscriptions WHERE id=?)",
            [id],
            |r| r.get::<_, bool>(0),
        )? {
            return Ok(());
        }
        let mut info = json!({"source":sub.source,"generation":sub.generation,"trigger":sub.rule["id"],"sourceKind":"github","status":"listening","reason":"GitHub poll complete"});
        match events {
            Ok(events) => {
                // The first page establishes a baseline. Advance the deduplication
                // ledger in the same commit as all requests from this page.
                let first = tx.execute(
                    "INSERT OR IGNORE INTO deliveries VALUES (?,'baseline')",
                    [id],
                )? == 1;
                for event in events {
                    let key = workflow::revision(event["id"].to_string().as_bytes());
                    if tx.execute(
                        "INSERT OR IGNORE INTO deliveries VALUES (?,?)",
                        params![id, key],
                    )? == 1
                        && !first
                    {
                        sub.deliver(&tx, id, &event)?;
                    }
                }
            }
            Err(error) => {
                info["reason"] = json!(error.to_string());
                info["status"] = json!("failed");
            }
        }
        let event = json!({"at":now(),"kind":"githubPolled","request":info});
        tx.execute("INSERT INTO events(event) VALUES (?)", [event.to_string()])?;
        tx.commit()?;
        self.changes.send_replace(());
        Ok(())
    }
}
