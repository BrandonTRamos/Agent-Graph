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
    // Three deadlines passed while offline. Only the latest is delivered,
    // and the next interval stays anchored to the original schedule.
    let service = launch_at(&state, Some(45999));
    let latest = until(&state, |f| f["runs"].as_array().unwrap().len() == 2).await;
    assert_eq!(latest["runs"][0]["snapshot"]["inputs"]["issue"], 41000);
    request(
        &state,
        json!({"op":"revoke","label":"scheduler","source":source()}),
    )
    .await;
    drop(service);
    let _service = launch_at(&state, Some(51000));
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
        let history = request(&state, json!({"op":"watch","after":0})).await;
        let events = history["events"].as_array().unwrap();
        let outcome = events
            .iter()
            .position(|e| e["runId"] == r["run"]["id"] && e["kind"] == status)
            .unwrap();
        let triggered = events
            .iter()
            .position(|e| {
                e["request"]["trigger"] == status && e["request"]["status"] == "requested"
            })
            .unwrap();
        assert!(
            outcome < triggered,
            "The upstream outcome should precede the downstream request"
        );
        assert_eq!(frame["runs"][0]["snapshot"]["inputs"]["issue"], issue);
        assert_eq!(frame["runs"][0]["status"], "paused");
    }
}

#[tokio::test]
async fn only_authenticated_valid_distinct_webhooks_can_request_a_run() {
    use std::{fs, net::TcpListener, os::unix::fs::PermissionsExt};
    let state = TempDir::new().unwrap();
    let addr = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let service = launch(&state);
    let mut def = definition("parallel");
    def["triggers"] = json!([{"kind":"webhook","id":"ticket","filter":{"action":"open"},"inputs":{"repo":"{{event.repo}}","issue":"{{event.issue}}"}}]);
    let rev = save(&state, def).await;
    enable(&state, source(), rev).await;
    assert!(std::net::TcpStream::connect(addr).is_err());
    drop(service);
    let secret = "disposable-test-only-dummy-auth-value";
    let file = state.path().join("agent-graph/webhooks.json");
    fs::write(
        &file,
        json!({"listen":addr,"routes":[{"source":source(),"trigger":"ticket","secret":secret}]})
            .to_string(),
    )
    .unwrap();
    fs::set_permissions(file, fs::Permissions::from_mode(0o600)).unwrap();
    let _service = launch(&state);
    let client: ureq::Agent = ureq::Agent::config_builder()
        .proxy(None)
        .http_status_as_error(false)
        .build()
        .into();
    let post = |path: &str, key: &str, payload: &str| {
        client
            .post(format!("http://{addr}/{path}"))
            .header("Authorization", format!("Bearer {key}"))
            .header("X-Delivery-Id", "123")
            .header("Content-Type", "application/json")
            .send(payload)
            .unwrap()
            .status()
            .as_u16()
    };
    let event = r#"{"action":"open","repo":"test/demo","issue":9}"#;
    assert_eq!(post("control", secret, event), 404);
    assert_eq!(post("events", "wrong", event), 401);
    assert_eq!(post("events", secret, "{"), 400);
    assert_eq!(post("events", secret, r#"{"op":"watch","after":0}"#), 204);
    assert_eq!(
        post(
            "events",
            secret,
            r#"{"action":"open","repo":"a","issue":"bad"}"#
        ),
        400
    );
    assert_eq!(
        request(&state, json!({"op":"watch","after":0})).await["events"],
        json!([])
    );
    assert_eq!(post("events", secret, event), 202);
    assert_eq!(post("events", secret, event), 204);
    let frame = until(&state, |f| f["runs"][0]["status"] == "paused").await;
    assert_eq!(
        frame["runs"][0]["snapshot"]["inputs"],
        json!({"repo":"test/demo","issue":9})
    );
    assert!(!frame.to_string().contains(secret));
}

#[tokio::test]
async fn retry_cannot_revive_the_cancelled_run_alongside_its_replacement() {
    let state = TempDir::new().unwrap();
    let _service = launch_at(&state, Some(1000));
    save(&state, definition("replace")).await;
    request(&state, start("a", 1)).await;
    request(&state, start("a", 1)).await;
    let retry = request(&state, json!({"op":"retry","id":1})).await;
    assert!(
        retry["error"]
            .as_str()
            .is_some_and(|e| e.contains("active")),
        "{retry}"
    );
}

#[tokio::test]
async fn invalid_trigger_settings_are_rejected_before_subscription() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let rule =
        json!({"kind":"schedule","id":"daily","everySeconds":60,"inputs":{"repo":"a","issue":1}});
    for rules in [
        json!([rule, rule]),
        json!([{"kind":"schedule","id":"bad","everySeconds":1.0,"inputs":{"repo":"a","issue":1}}]),
        json!([{"kind":"webhook","id":"bad","inputs":{"repo":"a","issue":"{{steps.other.outputs.n}}"}}]),
    ] {
        let mut def = definition("parallel");
        def["triggers"] = rules;
        let reply = request(
            &state,
            json!({"op":"validateWorkflow","source":source(),"definition":def}),
        )
        .await;
        assert!(reply["error"].is_string(), "{reply} for {def}");
    }
}

#[tokio::test]
async fn queued_schedule_rechecks_the_bound_credential_and_current_trust() {
    for rotate in [true, false] {
        let state = TempDir::new().unwrap();
        let service = launch_at(&state, Some(1000));
        let mut def = definition("queue");
        def["triggers"] = json!([{"id":"clock","kind":"schedule","everySeconds":5,"inputs":{"repo":"a","issue":1}}]);
        let revision = save(&state, def).await;
        enable(&state, source(), revision).await;
        request(
            &state,
            json!({"op":"setTrust","source":source(),"trust":"trusted"}),
        )
        .await;
        assert_eq!(
            request(&state, start("a", 1)).await["run"]["status"],
            "running"
        );
        drop(service);
        let _service = launch_at(&state, Some(6000));
        let queued = until(&state, |f| {
            f["events"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["request"]["status"] == "queued")
        })
        .await;
        let ticket = &queued["events"].as_array().unwrap().last().unwrap()["request"];
        assert_eq!(ticket["sourceKind"], "schedule");
        if rotate {
            request(&state, json!({"op":"grant","source":source(),"author":false,"level":"operate","label":"scheduler"})).await;
        } else {
            request(
                &state,
                json!({"op":"setTrust","source":source(),"trust":"everyRun"}),
            )
            .await;
        }
        request(&state, json!({"op":"cancel","id":1})).await;
        let outcome = until(&state, |f| {
            f["events"].as_array().unwrap().iter().any(|e| {
                e["request"]["id"] == ticket["id"]
                    && matches!(e["request"]["status"].as_str(), Some("failed" | "started"))
            })
        })
        .await;
        if rotate {
            assert_eq!(outcome["runs"].as_array().unwrap().len(), 1);
            assert!(
                outcome["events"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|e| e["request"]["id"] == ticket["id"]
                        && e["request"]["reason"].as_str().unwrap().contains("revoked"))
            );
        } else {
            let next = &outcome["runs"][0];
            assert_eq!(next["id"], 2);
            assert_eq!(next["status"], "paused");
            assert_eq!(next["authorization"]["trust"], "everyRun");
            assert!(next["authorization"]["pending"].is_object());
        }
    }
}

#[path = "common/bridge.rs"]
mod bridge;
#[path = "common/overlap.rs"]
mod overlap;

#[tokio::test]
async fn incoming_triggers_obey_every_policy_while_a_matching_run_awaits_approval() {
    use std::{fs, net::TcpListener, os::unix::fs::PermissionsExt};
    for policy in ["skip", "queue", "replace", "parallel"] {
        for kind in ["manual", "agent", "schedule", "workflow", "webhook"] {
            let state = TempDir::new().unwrap();
            let mut service = launch_at(&state, Some(1000));
            let mut def = definition(policy);
            let mut rule = json!({"id":"incoming","kind":kind,"inputs":{"repo":"a","issue":1}});
            if kind == "schedule" {
                rule["everySeconds"] = json!(10);
            }
            if kind == "workflow" {
                rule["file"] = json!("upstream.workflow.json");
                rule["filter"] = json!({"status":"succeeded"});
            }
            def["triggers"] = json!([rule]);
            let revision = save(&state, def).await;
            if !matches!(kind, "manual" | "agent") {
                enable(&state, source(), revision).await;
            }
            let first = request(&state, start("a", 1)).await;
            assert_eq!(first["run"]["status"], "paused", "{first}");
            let trigger = json!({"source":source(),"inputs":{},"trigger":"incoming"});
            match kind {
                "manual" => {
                    let mut op = trigger;
                    op["op"] = json!("startWorkflow");
                    request(&state, op).await;
                }
                "agent" => {
                    bridge::Client::connect(&state, &source(), false, "operate")
                        .await
                        .call("startWorkflow", trigger)
                        .await;
                }
                "schedule" => {
                    drop(service);
                    service = launch_at(&state, Some(11000));
                }
                "workflow" => {
                    let up = json!({"file":"upstream.workflow.json"});
                    let mut def = definition("parallel");
                    def["steps"][0]
                        .as_object_mut()
                        .unwrap()
                        .remove("waitSeconds");
                    request(
                        &state,
                        json!({"op":"saveWorkflow","source":up,"definition":def}),
                    )
                    .await;
                    request(
                        &state,
                        json!({"op":"setTrust","source":up,"trust":"trusted"}),
                    )
                    .await;
                    let mut op = start("a", 1);
                    op["source"] = up;
                    let result = request(&state, op).await;
                    assert_eq!(result["run"]["status"], "succeeded", "{result}");
                }
                "webhook" => {
                    drop(service);
                    let addr = TcpListener::bind("127.0.0.1:0")
                        .unwrap()
                        .local_addr()
                        .unwrap();
                    let secret = "disposable-test-only-dummy-auth-value";
                    let file = state.path().join("agent-graph/webhooks.json");
                    fs::write(&file,json!({"listen":addr,"routes":[{"source":source(),"trigger":"incoming","secret":secret}]}).to_string()).unwrap();
                    fs::set_permissions(file, fs::Permissions::from_mode(0o600)).unwrap();
                    service = launch_at(&state, Some(1000));
                    let client: ureq::Agent =
                        ureq::Agent::config_builder().proxy(None).build().into();
                    let reply = client
                        .post(format!("http://{addr}/events"))
                        .header("Authorization", format!("Bearer {secret}"))
                        .header("X-Delivery-Id", "matrix")
                        .header("Content-Type", "application/json")
                        .send("{}")
                        .unwrap();
                    assert_eq!(reply.status(), 202);
                }
                _ => unreachable!(),
            }
            overlap::verify(&state, kind, policy).await;
            drop(service);
        }
    }
}
