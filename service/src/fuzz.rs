// Test-only bridge for scripts/fuzz. Each invocation owns a private home,
// a fresh Store and exactly one input. No scheduler, CLI or external work.
use crate::{Service, Store, authority};
use anyhow::Result;
use serde_json::{Value, json};
use std::{fs, sync::Mutex};
use tokio::sync::{Notify, watch};

fn workflow(case: &Value) -> Result<Value> {
    let service = Service {
        viewers: Default::default(),
        desktop: authority::Desktop::installed(),
        admission: Default::default(),
        workspace_locks: Default::default(),
        reclaim: Default::default(),
        permissions: Default::default(),
        store: Mutex::new(Store::open(std::path::Path::new(":memory:"))?),
        reschedule: Notify::new(),
        workers_finished: Default::default(),
        changes: watch::channel(()).0,
    };
    let project = tempfile::tempdir()?;
    let source = json!({"file":"sample.workflow.json","project":project.path()});
    let call = |op| service.action(serde_json::from_value(op)?, None);
    let base = json!({"version":1,"name":"Original","inputs":{"type":"object","properties":{}},
        "steps":[{"id":"original","result":{},"outputs":{"type":"object","properties":{}}}]});
    let before = call(json!({"op":"saveWorkflow","source":source,"definition":base}))?;
    let file = project
        .path()
        .join(".agent-graph/workflows/sample.workflow.json");
    let bytes = fs::read(&file)?;
    let raw = case["raw"].as_str().unwrap();
    let validate = serde_json::from_str(&format!(
        r#"{{"op":"validateWorkflow","source":{source},"definition":{raw}}}"#
    ));
    let parsed = validate.is_ok();
    let valid = validate.is_ok_and(|op| {
        service
            .action(op, None)
            .is_ok_and(|reply| reply["valid"] == true)
    });
    let rev = &before["revision"];
    let save = serde_json::from_str(&format!(
        r#"{{"op":"saveWorkflow","source":{source},"revision":{rev},"definition":{raw}}}"#
    ));
    let saved = save.ok().and_then(|op| service.action(op, None).ok());
    let loaded = call(json!({"op":"loadWorkflow","source":source})).ok();
    let unchanged = fs::read(&file).ok().as_ref() == Some(&bytes)
        && loaded.as_ref() == Some(&before)
        && fs::read_dir(file.parent().unwrap())?.count() == 1;
    let mut result = json!({"parsed":parsed,"valid":valid,"unchanged":unchanged,"written":saved.is_some(),
        "consistent":saved==loaded,"saved":loaded.as_ref().map(|v| &v["definition"])});
    if saved.is_some() && case.get("inputs").is_some() {
        let start = serde_json::from_value(
            json!({"op":"startWorkflow","source":source,"inputs":case["inputs"]}),
        )?;
        if service.local_agent_action(start).is_ok() {
            result["watch"] = service.store.lock().unwrap().watch(0, None)?;
        }
    }
    Ok(result)
}

#[test]
fn observe() -> Result<()> {
    if std::env::var("AG_FUZZ").as_deref() != Ok("1") {
        assert!(
            serde_json::from_str::<crate::Operation>(r#"{"op":"saveWorkflow","definition":{}}"#)
                .is_err()
        );
        return Ok(());
    }
    let case: Value = serde_json::from_reader(std::io::stdin().lock())?;
    let observation = if let Some(raw) = case["provider"].as_str() {
        let parsed = serde_json::from_str::<Value>(raw);
        json!({"parsed":parsed.is_ok(),"accepted":parsed.as_ref().is_ok_and(crate::provider::result_frame)})
    } else {
        let state = agent_graph_api::state_dir()?;
        anyhow::ensure!(state.parent() == Some(std::env::current_dir()?.as_path()));
        fs::create_dir(state)?;
        workflow(&case)?
    };
    println!("OBSERVED {observation}");
    Ok(())
}
