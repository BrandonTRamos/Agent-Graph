// Runs stored before Workflows stopped calling other Workflows still list and
// open. When the service loads its state it fails each one that has not
// finished, so nothing queued, parked or awaiting a decision can act again.
#[allow(dead_code)]
mod common;
use common::*;
use serde_json::{Value, json};
use std::os::unix::fs::MetadataExt;
use tempfile::TempDir;

const FIXTURE: &str = include_str!("fixtures/legacy-runs.json");
const REFUSED: &str = "calls another Workflow, which Agent Graph no longer runs";

// Store the Runs, events and queued work captured from the service at bd65868.
// Run 7 queued a command that writes a marker in its Workspace. Point that
// Workspace at a real checkout so the command could run if it were dispatched.
fn restore(state: &TempDir, workspace: &TempDir) -> Value {
    let mut fixture: Value = serde_json::from_str(FIXTURE).unwrap();
    let path = workspace.path().canonicalize().unwrap();
    git(&path, &["init", "-b", "main", "--template="]);
    git(&path, &["commit", "--allow-empty", "-m", "base"]);
    for run in fixture["runs"].as_array_mut().unwrap() {
        if run["id"] == 7 {
            let ws = &mut run["state"]["workspace"];
            ws["path"] = json!(path);
            ws["inode"] = json!(path.metadata().unwrap().ino());
            ws["base"] = json!(git(&path, &["rev-parse", "HEAD"]));
        }
    }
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
    for work in fixture["commands"].as_array().unwrap() {
        db.execute(
            "INSERT INTO commands(id, claimed) VALUES (?1, ?2)",
            [work["id"].as_i64(), work["claimed"].as_i64()],
        )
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

fn events(frame: &Value, id: i64) -> Vec<&Value> {
    frame["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["runId"] == id)
        .collect()
}

struct Upgraded {
    state: TempDir,
    workspace: TempDir,
    fixture: Value,
    _service: Service,
}

// Fill a fresh store while the service is stopped, then start it at `at`.
async fn upgrade(at: impl FnOnce(&Value) -> i64) -> Upgraded {
    let state = TempDir::new().unwrap();
    let workspace = TempDir::new().unwrap();
    drop(launch_at(&state, Some(0)));
    let fixture = restore(&state, &workspace);
    let service = launch_at(&state, Some(at(&fixture)));
    Upgraded {
        state,
        workspace,
        fixture,
        _service: service,
    }
}

#[tokio::test]
async fn unfinished_stored_runs_that_call_workflows_fail_on_load_and_keep_their_evidence() {
    let up = upgrade(|_| 0).await;
    let state = &up.state;
    // An unrelated Run started after the upgrade.
    let unrelated = request(state, json!({"op":"start","seconds":30})).await;
    assert_eq!(unrelated["run"]["status"], "running", "{unrelated}");
    let unrelated = unrelated["run"]["id"].as_i64().unwrap();

    let frame = request(state, json!({"op":"watch","after":0})).await;
    let stored = up.fixture["runs"].as_array().unwrap();
    assert_eq!(frame["runs"].as_array().unwrap().len(), stored.len() + 1);
    for old in stored {
        let id = old["id"].as_i64().unwrap();
        let listed = run(&frame, id);
        assert_eq!(listed["snapshot"], old["state"]["snapshot"]);
        assert_eq!(listed["steps"].as_array().unwrap().len(), 1);
        // Every recorded event is kept.
        let recorded = up.fixture["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["runId"] == id);
        let history = events(&frame, id);
        // Runs 6 and 8 also had an active Parallel Branch to retire.
        let added: &[&str] = match id {
            1 | 2 => &[],
            6 | 8 => &["branchCancelled", "failed"],
            _ => &["failed"],
        };
        let suffix = &history[recorded.clone().count()..];
        assert_eq!(suffix.iter().map(|e| &e["kind"]).collect::<Vec<_>>(), added);
        for (kept, old) in history.into_iter().zip(recorded) {
            let mut kept = kept.clone();
            kept.as_object_mut().unwrap().remove("seq");
            assert_eq!(&kept, old);
        }
        if old["state"]["status"] == "succeeded" {
            assert_eq!(listed["status"], "succeeded");
            continue;
        }
        // Unfinished: failed once, with one message, and nothing left to act on.
        assert_eq!(listed["status"], "failed", "{listed}");
        assert!(listed["finishedAt"].is_number());
        assert!(listed["authorization"]["pending"].is_null(), "{listed}");
        assert!(listed["loopPause"].is_null(), "{listed}");
        let failed: Vec<_> = events(&frame, id)
            .into_iter()
            .filter(|e| e["kind"] == "failed")
            .collect();
        assert_eq!(failed.len(), 1, "{id}");
        assert!(
            failed[0]["error"].as_str().unwrap().contains(REFUSED),
            "{failed:?}"
        );
        let error = &listed["steps"][0]["attempts"][0]["error"];
        assert!(error.as_str().unwrap().contains(REFUSED), "{listed}");
    }
    // Finished passes and path results stay readable.
    let until = &run(&frame, 1)["steps"][0]["iterations"];
    assert_eq!(until.as_array().unwrap().len(), 3);
    assert_eq!(until[2]["outputs"]["n"], 3);
    let path = &run(&frame, 2)["steps"][0]["parallel"]["branches"][0]["steps"][0];
    assert_eq!(path["iterations"][0]["outputs"]["n"], 1, "{path}");
    // The command queued inside a called Workflow keeps its record and never runs.
    let queued = &run(&frame, 7)["steps"][0]["iterations"][0]["steps"][0]["attempts"][0];
    assert_eq!(queued["resources"]["workspace"], "write", "{queued}");
    assert!(queued["status"] != "running", "{queued}");

    // Every action on a stored Run is refused without a panic.
    let old = |id: usize| &stored[id - 1]["state"];
    let decision = |id: usize| old(id)["authorization"]["pending"]["id"].clone();
    for (op, id) in [
        (
            json!({"op":"extendLoop","id":3,"decision":old(3)["loopPause"]["id"],"additional":1,"reason":"One more"}),
            3,
        ),
        (
            json!({"op":"decide","id":4,"decision":decision(4),"approve":true,"reason":"Checked"}),
            4,
        ),
        (
            json!({"op":"decide","id":6,"decision":decision(6),"approve":true,"reason":"Checked"}),
            6,
        ),
        (
            json!({"op":"decide","id":6,"decision":decision(6),"approve":false,"reason":"No"}),
            6,
        ),
        (json!({"op":"retry","id":5}), 5),
        (json!({"op":"retry","id":7}), 7),
        (json!({"op":"retry","id":8}), 8),
        (json!({"op":"retry","id":1}), 1),
        (json!({"op":"resume","id":6}), 6),
        (json!({"op":"cancel","id":8}), 8),
        (
            json!({"op":"overrideStep","id":4,"stepId":"call","attempt":1,"reason":"Skip","outputs":{"n":1}}),
            4,
        ),
    ] {
        let reply = request(state, op.clone()).await;
        assert!(reply["error"].is_string(), "{op}: {reply}");
        let frame = request(state, json!({"op":"watch","after":0})).await;
        assert!(
            matches!(
                run(&frame, id)["status"].as_str(),
                Some("failed" | "succeeded")
            ),
            "{op}"
        );
    }
    for id in [3, 5, 7, 8] {
        let reply = request(state, json!({"op":"retry","id":id})).await;
        assert!(reply.to_string().contains(REFUSED), "{reply}");
    }

    // Cross a real scheduling checkpoint. A second startup must not
    // dispatch old work, rewrite completed history or append failures again.
    let due = run(&frame, unrelated)["steps"][0]["attempts"][0]["dueAt"]
        .as_i64()
        .unwrap();
    drop(up._service);
    let _restart = launch_at(state, Some(due));
    assert!(!up.workspace.path().join("marker").exists());
    let after = request(state, json!({"op":"watch","after":0})).await;
    assert_eq!(after["runs"].as_array().unwrap().len(), stored.len() + 1);
    assert_eq!(run(&after, unrelated)["status"], "succeeded");
    for old in stored {
        let id = old["id"].as_i64().unwrap();
        assert_eq!(run(&after, id), run(&frame, id));
        assert_eq!(events(&after, id), events(&frame, id));
    }
    assert!(
        events(&after, 7)
            .iter()
            .all(|e| e["kind"] != "commandFinished")
    );
}

// A Wait parked inside a called Workflow, directly or on a Parallel path,
// fails with the same message when its time has passed, never with a path error.
#[tokio::test]
async fn stored_waits_inside_called_workflows_fail_clearly_when_due() {
    let up = upgrade(|fixture| {
        fixture["runs"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|r| r["due"].as_i64())
            .max()
            .unwrap()
            + 1
    })
    .await;
    let frame = request(&up.state, json!({"op":"watch","after":0})).await;
    for id in [5, 8] {
        let waiting = run(&frame, id);
        assert_eq!(waiting["status"], "failed", "{waiting}");
        assert!(waiting.to_string().contains(REFUSED), "{waiting}");
        assert!(
            !waiting.to_string().contains("Branch a failed"),
            "{waiting}"
        );
    }
}
