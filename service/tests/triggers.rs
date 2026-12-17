mod common;
use common::*;
use serde_json::{Value, json};
use tempfile::TempDir;

fn source() -> Value {
    json!({"file":"triage.workflow.json"})
}
fn definition(policy: &str) -> Value {
    json!({"version":1,"name":"Triage",
      "inputs":{"type":"object","properties":{"repo":{"type":"string"},"issue":{"type":"integer"}},"required":["repo","issue"]},
      "overlap":{"policy":policy,"groupBy":["repo","issue"]},
      "steps":[{"id":"work","waitSeconds":10,"result":{},"outputs":{"type":"object","properties":{}}}]})
}
async fn save(state: &TempDir, def: Value) -> Value {
    let reply = request(
        state,
        json!({"op":"saveWorkflow","source":source(),"definition":def}),
    )
    .await;
    assert!(reply["revision"].is_string(), "{reply}");
    reply["revision"].clone()
}
fn start(repo: &str, issue: i64) -> Value {
    json!({"op":"startWorkflow","source":source(),"inputs":{"repo":repo,"issue":issue}})
}

#[tokio::test]
async fn skip_matches_only_the_same_repository_and_issue_including_pending_approval() {
    let state = TempDir::new().unwrap();
    let _service = launch_at(&state, Some(1000));
    save(&state, definition("skip")).await;
    for (repo, issue) in [("a", 1), ("a", 2), ("b", 1)] {
        let reply = request(&state, start(repo, issue)).await;
        assert_eq!(reply["run"]["status"], "paused", "{reply}");
    }
    let duplicate = request(&state, start("a", 1)).await;
    assert_eq!(duplicate["request"]["status"], "skipped", "{duplicate}");
    let frame = request(&state, json!({"op":"watch","after":0})).await;
    assert_eq!(frame["runs"].as_array().unwrap().len(), 3);
    let event = frame["events"].as_array().unwrap().last().unwrap();
    assert_eq!(event["request"]["sourceKind"], "manual");
    assert!(
        event["request"]["reason"]
            .as_str()
            .unwrap()
            .contains("Run 1")
    );
}

async fn until(state: &TempDir, condition: impl Fn(&Value) -> bool) -> Value {
    let mut watch = connect(state, json!({"op":"watch","after":0})).await;
    loop {
        let frame = receive(&mut watch).await;
        if condition(&frame) {
            return frame;
        }
    }
}

#[tokio::test]
async fn queue_survives_restart_and_starts_once_after_the_first_run_finishes() {
    let state = TempDir::new().unwrap();
    let service = launch_at(&state, Some(1000));
    save(&state, definition("queue")).await;
    request(
        &state,
        json!({"op":"setTrust","source":source(),"trust":"trusted"}),
    )
    .await;
    assert_eq!(
        request(&state, start("a", 1)).await["run"]["status"],
        "running"
    );
    let second = request(&state, start("a", 1)).await;
    assert_eq!(second["request"]["status"], "queued", "{second}");
    drop(service);
    let _service = launch_at(&state, Some(11000));
    let frame = until(&state, |f| f["runs"][0]["id"] == 2).await;
    assert_eq!(frame["runs"][1]["status"], "succeeded");
    assert_eq!(frame["runs"][0]["status"], "running");
    assert_eq!(
        frame["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["request"]["id"] == second["request"]["id"]
                && e["request"]["status"] == "started")
            .count(),
        1
    );
}

#[tokio::test]
async fn replacement_withdraws_old_approval_before_new_start() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    save(&state, definition("replace")).await;
    let old = request(&state, start("a", 1)).await;
    let new = request(&state, start("a", 1)).await;
    assert!(new["request"]["status"] == "queued" || new["run"]["id"] == 2);
    let frame = until(&state, |f| f["runs"][0]["id"] == 2).await;
    assert_eq!(frame["runs"][1]["status"], "cancelled");
    assert_eq!(frame["runs"][0]["status"], "paused");
    let events = request(&state, json!({"op":"watch","after":0})).await;
    let seq = |kind: &str| {
        events["events"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["kind"] == kind && (kind == "cancelled" || e["runId"] == 2))
            .unwrap()["seq"]
            .as_i64()
            .unwrap()
    };
    assert!(seq("cancelled") < seq("started"));
    assert!(request(&state,json!({"op":"decide","id":1,"decision":old["run"]["authorization"]["pending"]["id"],"approve":true,"reason":"old"})).await["error"].is_string());
}

async fn enable(state: &TempDir, source: Value, rev: Value) {
    let set = json!({"op":"setTriggers","source":source,"revision":rev,"label":"scheduler"});
    for level in ["observe", "operate"] {
        request(
            state,
            json!({"op":"grant","source":source,"author":false,"level":level,"label":"scheduler"}),
        )
        .await;
        let reply = request(state, set.clone()).await;
        if level == "observe" {
            assert!(
                reply["error"].as_str().unwrap().contains("Operate"),
                "{reply}"
            )
        } else {
            assert_eq!(reply["enabled"], true, "{reply}")
        }
    }
}

#[tokio::test]
async fn recurring_schedules_resume_once_and_recheck_operate_and_inputs() {
    let state = TempDir::new().unwrap();
    let service = launch_at(&state, Some(1000));
    let mut def = definition("parallel");
    def["triggers"] = json!([
        {"id":"clock","kind":"schedule","everySeconds":10,"inputs":{"repo":"a","issue":"{{event.dueAt}}"}},
        {"id":"bad","kind":"schedule","everySeconds":10,"inputs":{"repo":"a","issue":"{{event.kind}}"}}]);
    let revision = save(&state, def).await;
    enable(&state, source(), revision).await;
    drop(service);
    let service = launch_at(&state, Some(10999));
    assert_eq!(
        request(&state, json!({"op":"watch","after":0})).await["runs"],
        json!([])
    );
    drop(service);
    let service = launch_at(&state, Some(11000));
    until(&state, |f| {
        f["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["request"]["status"] == "failed" && e["request"]["trigger"] == "bad")
    })
    .await;
    let frame = request(&state, json!({"op":"watch","after":0})).await;
    assert_eq!(
        frame["runs"][0]["snapshot"]["inputs"],
        json!({"repo":"a","issue":11000})
    );
    assert_eq!(frame["runs"][0]["status"], "paused");
    drop(service);
    let service = launch_at(&state, Some(21000));
    until(&state, |f| f["runs"].as_array().unwrap().len() == 2).await;
    request(
        &state,
        json!({"op":"revoke","label":"scheduler","source":source()}),
    )
    .await;
    drop(service);
    let _service = launch_at(&state, Some(31000));
    let frame = until(&state, |f| {
        f["events"].as_array().unwrap().iter().any(|e| {
            e["request"]["reason"]
                .as_str()
                .is_some_and(|s| s.contains("revoked"))
        })
    })
    .await;
    assert_eq!(frame["runs"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn workflow_events_select_success_or_failure_and_map_typed_inputs() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let mut def = definition("parallel");
    def["triggers"] = json!(["succeeded", "failed"].map(|status| json!({
        "kind":"workflow","file":"upstream.workflow.json","filter":{"status":status},
        "id":status,"inputs":{"repo":"{{event.status}}","issue":"{{event.inputs.issue}}"}})));
    let rev = save(&state, def).await;
    enable(&state, source(), rev).await;
    let source = json!({"file":"upstream.workflow.json"});
    let mut up = definition("parallel");
    up["inputs"]["properties"]["issue"] = json!({"type":"integer"});
    up["steps"][0] = json!({"id":"step","result":{"number":"{{inputs.issue}}"},"outputs":{"type":"object","properties":{"number":{"type":"integer","minimum":1}}}});
    let saved = request(
        &state,
        json!({"op":"saveWorkflow","source":source,"definition":up}),
    )
    .await;
    assert!(saved["revision"].is_string(), "{saved}");
    request(
        &state,
        json!({"op":"setTrust","source":source,"trust":"trusted"}),
    )
    .await;
    for (issue, status) in [(1, "succeeded"), (0, "failed")] {
        let r = request(
            &state,
            json!({"op":"startWorkflow","source":source,"inputs":{"repo":"x","issue":issue}}),
        )
        .await;
        assert_eq!(r["run"]["status"], status, "{r}");
        let frame = until(&state, |f| {
            f["runs"][0]["snapshot"]["inputs"]["repo"] == status
        })
        .await;
        assert_eq!(frame["runs"][0]["snapshot"]["inputs"]["issue"], issue);
        assert_eq!(frame["runs"][0]["status"], "paused");
    }
}
