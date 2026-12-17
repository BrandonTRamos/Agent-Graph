// Runs stored before Workflows stopped calling other Workflows still list and
// open. Continuing one that calls another Workflow fails with a clear message.
mod common;
use common::*;
use serde_json::{Value, json};
use tempfile::TempDir;

const FIXTURE: &str = include_str!("fixtures/legacy-runs.json");

// Store the Runs and events captured from the pre-change service at bd65868.
fn restore(state: &TempDir) -> Value {
    let fixture: Value = serde_json::from_str(FIXTURE).unwrap();
    let db = rusqlite::Connection::open(state.path().join("agent-graph/state.sqlite")).unwrap();
    for run in fixture["runs"].as_array().unwrap() {
        db.execute(
            "INSERT INTO runs(id, state, due) VALUES (?1, ?2, ?3)",
            rusqlite::params![
                run["id"].as_i64(),
                run["state"].to_string(),
                run["due"].as_i64()
            ],
        )
        .unwrap();
    }
    for event in fixture["events"].as_array().unwrap() {
        db.execute("INSERT INTO events(event) VALUES (?1)", [event.to_string()])
            .unwrap();
    }
    fixture
}

fn run(frame: &Value, id: i64) -> &Value {
    frame["runs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == id)
        .unwrap()
}

#[tokio::test]
async fn stored_runs_with_called_workflows_list_open_and_refuse_to_continue() {
    let state = TempDir::new().unwrap();
    // Create the store, then fill it while the service is stopped.
    drop(launch(&state));
    let fixture = restore(&state);
    let _service = launch_at(&state, Some(0));

    let frame = request(&state, json!({"op":"watch","after":0})).await;
    let stored = fixture["runs"].as_array().unwrap();
    assert_eq!(frame["runs"].as_array().unwrap().len(), stored.len());
    assert_eq!(
        frame["events"].as_array().unwrap().len(),
        fixture["events"].as_array().unwrap().len()
    );
    for old in stored {
        let id = old["id"].as_i64().unwrap();
        let listed = run(&frame, id);
        assert_eq!(listed["status"], old["state"]["status"], "{listed}");
        assert_eq!(listed["snapshot"], old["state"]["snapshot"]);
        assert_eq!(listed["steps"].as_array().unwrap().len(), 1);
    }
    // Finished passes and path results stay readable.
    let until = &run(&frame, 1)["steps"][0]["iterations"];
    assert_eq!(until.as_array().unwrap().len(), 3);
    assert_eq!(until[2]["outputs"]["n"], 3);
    let path = &run(&frame, 2)["steps"][0]["parallel"]["branches"][0]["steps"][0];
    assert_eq!(path["iterations"][0]["outputs"]["n"], 1, "{path}");

    let refused = "calls another Workflow, which Agent Graph no longer runs";
    let limit = run(&frame, 3);
    let extend = json!({"op":"extendLoop","id":3,"decision":limit["loopPause"]["id"],
        "additional":1,"reason":"One more"});
    let gate = run(&frame, 4);
    let decide = json!({"op":"decide","id":4,"decision":gate["authorization"]["pending"]["id"],
        "approve":true,"reason":"Checked"});
    // Continuing fails the Run with a clear message, never a panic.
    let extended = request(&state, extend).await;
    assert_eq!(extended["run"]["status"], "failed", "{extended}");
    let error = &extended["run"]["steps"][0]["attempts"][0]["error"];
    assert_eq!(
        error,
        "Step repeat calls another Workflow, which Agent Graph no longer runs. Inspect this Run or start a new one."
    );
    let decided = request(&state, decide).await;
    assert!(decided.to_string().contains(refused), "{decided}");
    // Cancelling works; a retry fails with the same message.
    let cancelled = request(&state, json!({"op":"cancel","id":5})).await;
    assert_eq!(cancelled["run"]["status"], "cancelled", "{cancelled}");
    let retry = request(&state, json!({"op":"retry","id":5})).await;
    assert_eq!(retry["run"]["status"], "failed", "{retry}");
    let error = &retry["run"]["steps"][0]["attempts"][1]["error"];
    assert!(error.as_str().unwrap().contains(refused), "{retry}");

    // The service is still serving every stored Run.
    let after = request(&state, json!({"op":"watch","after":0})).await;
    assert_eq!(after["runs"].as_array().unwrap().len(), stored.len());
}

// A Run waiting inside a called Workflow fails clearly when its timer fires.
#[tokio::test]
async fn a_stored_wait_inside_a_called_workflow_fails_when_due() {
    let state = TempDir::new().unwrap();
    drop(launch_at(&state, Some(0)));
    let fixture = restore(&state);
    let due = fixture["runs"][4]["due"].as_i64().unwrap();
    let _service = launch_at(&state, Some(due + 1));
    let mut watch = connect(&state, json!({"op":"watch","after":0})).await;
    let waiting = loop {
        let frame = receive(&mut watch).await;
        let waiting = run(&frame, 5).clone();
        if waiting["status"] != "running" {
            break waiting;
        }
    };
    assert_eq!(waiting["status"], "failed", "{waiting}");
    assert!(waiting.to_string().contains("no longer runs"), "{waiting}");
}
