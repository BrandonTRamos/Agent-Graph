use super::*;
use agent_graph_api::Source;
use anyhow::{Context, bail};
use workflow::{Reference, revision};

pub(super) fn validate(def: &Value) -> Result<()> {
    let mut ids = std::collections::HashSet::new();
    for rule in def["triggers"].as_array().into_iter().flatten() {
        crate::execution::reject_credentials(rule)?;
        let id = rule["id"].as_str().unwrap();
        ensure!(ids.insert(id), "Duplicate Trigger {id}");
        if rule["kind"] == "schedule" {
            ensure!(
                rule["everySeconds"].is_i64(),
                "Trigger {id}: enter whole seconds without a decimal point"
            );
        }
        for name in def["inputs"]["required"].as_array().into_iter().flatten() {
            ensure!(
                rule["inputs"].get(name.as_str().unwrap()).is_some(),
                "Trigger {id}: missing {name}"
            );
        }
        for (name, value) in rule["inputs"].as_object().unwrap() {
            let schema = &def["inputs"]["properties"][name];
            ensure!(!schema.is_null(), "Trigger {id}: unknown input {name}");
            if let Some(text) = value.as_str().filter(|s| s.contains("{{")) {
                let reference = Reference::parse(text)?;
                ensure!(
                    reference.path.starts_with("event.")
                        && reference.path.split('.').all(|s| !s.is_empty()),
                    "Trigger {id}: expected event field"
                );
                if let Some(default) = reference.fallback {
                    workflow::instance(schema, &default)?
                }
            } else {
                workflow::instance(schema, value)
                    .with_context(|| format!("Trigger {id}: invalid {name}"))?
            }
        }
    }
    Ok(())
}

fn field<'a>(event: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(event, |v, key| {
        if v.is_array() {
            v.get(key.parse::<usize>().ok()?)
        } else {
            v.get(key)
        }
    })
}

pub(crate) fn map(rule: &Value, event: &Value) -> Result<Option<Value>> {
    if rule["filter"]
        .as_object()
        .into_iter()
        .flatten()
        .any(|(key, v)| field(event, key) != Some(v))
    {
        return Ok(None);
    }
    let mut inputs = rule["inputs"].clone();
    for value in inputs.as_object_mut().unwrap().values_mut() {
        if let Some(text) = value.as_str().filter(|s| s.starts_with("{{")) {
            let reference = Reference::parse(text)?;
            *value = field(event, &reference.path[6..])
                .cloned()
                .or(reference.fallback)
                .context("Missing event field")?;
        }
    }
    crate::execution::reject_credentials(&inputs)?;
    Ok(Some(inputs))
}

#[derive(Serialize, Deserialize)]
pub(super) struct Subscription {
    pub source: Source,
    pub rule: Value,
    pub(super) digest: String,
    pub(super) generation: u64,
    config: String,
}

fn config(snapshot: &Snapshot) -> String {
    revision(
        json!([
            snapshot.definition["triggers"],
            snapshot.definition["overlap"]
        ])
        .to_string()
        .as_bytes(),
    )
}

pub(super) fn check(db: &Connection, id: i64, snapshot: &Snapshot) -> Result<()> {
    let data: String = db
        .query_row("SELECT data FROM subscriptions WHERE id=?", [id], |r| {
            r.get(0)
        })
        .context("Trigger disabled")?;
    let sub: Subscription = serde_json::from_str(&data)?;
    ensure!(
        sub.config == config(snapshot),
        "Trigger rules changed. Review and enable again."
    );
    Ok(())
}

impl Subscription {
    pub fn deliver(&self, db: &Connection, id: i64, event: &Value) -> Result<bool> {
        let inputs = map(&self.rule, event);
        if matches!(inputs, Ok(None)) {
            return Ok(false);
        }
        let info = json!({
            "source":self.source,"generation":self.generation,
            "sourceKind":self.rule["kind"],"trigger":self.rule["id"]
        });
        let req = enqueue(
            db,
            &Request {
                subscription: Some(id),
                workspace: Default::default(),
                info,
                inputs: inputs
                    .as_ref()
                    .ok()
                    .and_then(|v| v.clone())
                    .unwrap_or_default(),
                digest: Some(self.digest.clone()),
                revision: None,
                actor: format!("trigger:{}", self.rule["id"].as_str().unwrap()),
            },
        )?;
        if inputs.is_err() {
            finish(
                db,
                req,
                "failed",
                "Missing event field or unsafe input. Check Trigger mappings.",
                None,
            )?;
        }
        Ok(true)
    }
}

impl Service {
    pub(crate) fn subscribe(&self, snapshot: Snapshot, label: Option<String>) -> Result<Value> {
        let mut store = self.store.lock().unwrap();
        let key = snapshot.key();
        let tx = store.transaction()?;
        tx.execute("DELETE FROM subscriptions WHERE source=?", [&key])?;
        if let Some(label) = &label {
            let (digest, grant): (String, String) = tx
                .query_row(
                    "SELECT digest,grant_json FROM grants WHERE source=? AND label=?",
                    (&key, label),
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .context("Choose an Operate grant")?;
            let grant: Grant = serde_json::from_str(&grant)?;
            ensure!(grant.can_operate(), "Operate grant required");
            for rule in snapshot.definition["triggers"]
                .as_array()
                .into_iter()
                .flatten()
            {
                let due = match rule["kind"].as_str().unwrap() {
                    "schedule" => Some(now() + rule["everySeconds"].as_i64().unwrap() * 1000),
                    "agent" | "manual" => continue,
                    "workflow" | "webhook" => None,
                    "github" => {
                        let path = snapshot
                            .source
                            .project
                            .as_ref()
                            .and_then(|p| p.to_str())
                            .context("GitHub polling requires a Project Workflow")?;
                        ensure!(
                            tx.query_row(
                                "SELECT EXISTS(SELECT 1 FROM projects WHERE path=?)",
                                [path],
                                |r| r.get::<_, bool>(0)
                            )?,
                            "Register the project before polling"
                        );
                        Some(now())
                    }
                    _ => bail!("Unsupported Trigger"),
                };
                let subscription = Subscription {
                    source: snapshot.source.clone(),
                    rule: rule.clone(),
                    digest: digest.clone(),
                    generation: Policy::load(&tx, &key)?.generation,
                    config: config(&snapshot),
                };
                tx.execute(
                    "INSERT INTO subscriptions(source,data,due) VALUES (?,?,?)",
                    (&key, serde_json::to_string(&subscription)?, due),
                )?;
            }
        }
        check_cycle(&tx, &snapshot.source)?;
        tx.commit()?;
        self.changes.send_replace(());
        Ok(json!({"enabled":label.is_some()}))
    }

    pub(super) fn schedules(&self) -> Result<()> {
        let mut store = self.store.lock().unwrap();
        let at = now();
        let tx = store.transaction()?;
        let due = tx
            .prepare("SELECT id,data,due FROM subscriptions WHERE due<=? AND json_extract(data,'$.rule.kind')='schedule' ORDER BY due,id")?
            .query_map([at], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let mut changed = false;
        for (id, data, due) in due {
            let sub: Subscription = serde_json::from_str(&data)?;
            let interval = sub.rule["everySeconds"].as_i64().unwrap() * 1000;
            let latest = due + (at - due) / interval * interval;
            changed |= sub.deliver(&tx, id, &json!({"kind":"schedule","dueAt":latest}))?;
            tx.execute(
                "UPDATE subscriptions SET due=? WHERE id=?",
                (latest + interval, id),
            )?;
        }
        tx.commit()?;
        if changed {
            self.changes.send_replace(())
        }
        Ok(())
    }
}

fn workflows(db: &Connection) -> Result<Vec<(i64, Subscription)>> {
    let mut stmt = db.prepare(
        "SELECT id,data FROM subscriptions WHERE json_extract(data,'$.rule.kind')='workflow'",
    )?;
    let mut subscriptions = vec![];
    for row in stmt.query_map([], |r| Ok((r.get(0)?, r.get::<_, String>(1)?)))? {
        let (id, data) = row?;
        subscriptions.push((id, serde_json::from_str(&data)?));
    }
    Ok(subscriptions)
}

fn check_cycle(db: &Connection, source: &Source) -> Result<()> {
    let edges = workflows(db)?;
    let mut visited = std::collections::HashSet::new();
    let mut stack = vec![source.file.as_str()];
    while let Some(file) = stack.pop() {
        if !visited.insert(file) {
            continue;
        }
        for (_, sub) in &edges {
            if sub.source.project == source.project && sub.rule["file"] == file {
                ensure!(
                    sub.source.file != source.file,
                    "Workflow Trigger cycle at {}",
                    source.file
                );
                stack.push(&sub.source.file);
            }
        }
    }
    Ok(())
}

// Enqueue in the terminal Run transaction. A crash cannot lose the event or
// observe the old Run as active after consuming the event.
pub(crate) fn workflow_finished(db: &Connection, run: &crate::Run) -> Result<()> {
    if run.adjusted() {
        return Ok(());
    }
    let Some(snapshot) = &run.snapshot else {
        return Ok(());
    };
    for (id, sub) in workflows(db)? {
        if sub.source.project == snapshot.source.project && sub.rule["file"] == snapshot.source.file
        {
            let event = json!({
                "kind":"workflow","file":snapshot.source.file,"status":run.status,
                "runId":run.id,"inputs":snapshot.inputs,"outputs":run.outputs
            });
            sub.deliver(db, id, &event)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_require_all_fields_and_distinguish_missing_from_null() {
        let rule = json!({"filter":{"items.0.id":7,"deleted":null},"inputs":{"id":"{{event.items.0.id}}"}});
        for event in [
            json!({"items":[{"id":7}]}),
            json!({"items":[{"id":"7"}],"deleted":null}),
            json!({"items":[],"deleted":null}),
        ] {
            assert_eq!(map(&rule, &event).unwrap(), None, "{event}");
        }
        let event = json!({"items":[{"id":7}],"deleted":null});
        assert_eq!(map(&rule, &event).unwrap(), Some(json!({"id":7})));
    }

    #[test]
    fn filtered_events_skip_missing_input_errors() {
        let rule = json!({"filter":{"merged":true},"inputs":{"branch":"{{event.head.ref}}"}});
        assert_eq!(map(&rule, &json!({"merged":false})).unwrap(), None);
        let error = map(&rule, &json!({"merged":true})).unwrap_err();
        assert!(error.to_string().contains("Missing event field"));
    }

    #[test]
    fn mapping_preserves_present_values_and_uses_typed_defaults_for_missing_indices() {
        let rule = json!({"inputs":{
            "first":"{{event.items.0 ?? 1}}",
            "second":"{{event.items.1 ?? true}}",
            "third":"{{event.items.2 ?? [1,2]}}",
            "label":"fixed"
        }});
        let event = json!({"items":[null,false]});
        assert_eq!(
            map(&rule, &event).unwrap(),
            Some(json!({
                "first":null,"second":false,"third":[1,2],"label":"fixed"
            }))
        );
    }

    #[test]
    fn mapped_nested_credentials_are_rejected_without_echoing_the_value() {
        let rule = json!({"inputs":{"data":"{{event.payload}}"}});
        let event = json!({"payload":[{"password":"synthetic-private-value"}]});
        let error = map(&rule, &event).unwrap_err().to_string();
        assert!(error.contains("Credential detected"));
        assert!(!error.contains("synthetic-private-value"));
    }

    #[test]
    fn invalid_event_input_is_a_failed_request_without_retaining_the_payload() {
        let store = Store::open(":memory:".as_ref()).unwrap();
        let sub = Subscription {
            source: Source {
                project: None,
                file: "build.workflow.json".into(),
            },
            rule: json!({"id":"push","kind":"webhook","inputs":{"data":"{{event.data}}"}}),
            generation: 0,
            digest: "fixture".into(),
            config: String::new(),
        };
        for event in [json!({}), json!({"data":{"password":"private-canary"}})] {
            assert!(sub.deliver(store.db(), 1, &event).unwrap());
        }
        let frame = store.snapshot(0).unwrap();
        assert!(!frame.to_string().contains("private-canary"));
        assert_eq!(
            frame["events"]
                .as_array()
                .unwrap()
                .iter()
                .map(|e| e["request"]["status"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["requested", "failed", "requested", "failed"]
        );
        assert_eq!(
            store
                .db()
                .query_row("SELECT count(*) FROM requests", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            0
        );
    }

    #[test]
    fn event_fallback_and_literal_must_both_match_the_input_schema() {
        let mut def = json!({"inputs":{"properties":{"id":{"type":"integer","minimum":1}}},"triggers":[{"id":"push","inputs":{}}]});
        for (value, valid) in [
            (json!(0), false),
            (json!(1), true),
            (json!("{{event.id ?? 0}}"), false),
            (json!("{{event.id ?? 1}}"), true),
            (json!("{{event..id}}"), false),
        ] {
            def["triggers"][0]["inputs"]["id"] = value.clone();
            assert_eq!(validate(&def).is_ok(), valid, "{value}");
        }
    }
}
