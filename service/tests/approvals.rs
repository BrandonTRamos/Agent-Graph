mod common;
use common::*;
use serde_json::{Value, json};
use tempfile::TempDir;

#[tokio::test]
async fn ordinary_socket_clients_cannot_claim_desktop_authority() {
    let state = TempDir::new().unwrap();
    let _service = launch_unprivileged(&state);
    for op in [
        json!({"op":"watch","after":0}),
        json!({"op":"start","seconds":1}),
        json!({"op":"start","seconds":1,"actor":"desktop"}),
    ] {
        let reply = request(&state, op).await;
        assert!(reply["error"].is_string(), "{reply}");
    }
}

fn source() -> Value {
    json!({"file":"release.workflow.json"})
}
fn definition() -> Value {
    let schema = json!({"type":"object","properties":{}});
    json!({"version":1,"name":"Release","inputs":schema,
        "steps":[{"id":"publish","result":{},"outputs":schema}]})
}
async fn create(state: &TempDir, def: Value) {
    let reply = request(
        state,
        json!({"op":"saveWorkflow","source":source(),"definition":def}),
    )
    .await;
    assert!(reply["revision"].is_string(), "{reply}");
}
fn start() -> Value {
    json!({"op":"startWorkflow","source":source(),"inputs":{}})
}
fn decide(run: &Value, approve: bool) -> Value {
    json!({"op":"decide","id":run["id"],"decision":run["authorization"]["pending"]["id"],
        "approve":approve,"reason":"Reviewed the scope"})
}

#[tokio::test]
async fn approval_tracks_execution_across_file_edits_and_uses_only_the_reviewed_snapshot() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let dir = state.path().join("agent-graph/workflows");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("check.md"), "Before").unwrap();
    let mut def = definition();
    def["steps"][0]["promptFile"] = json!("check.md");
    create(&state, def.clone()).await;
    let first = request(&state, start()).await;
    assert_eq!(first["run"]["status"], "paused", "{first}");
    assert_eq!(first["run"]["steps"][0]["attempts"], json!([]));
    let approve = decide(&first["run"], true);
    let done = request(&state, approve.clone()).await;
    assert_eq!(done["run"]["status"], "succeeded", "{done}");
    assert!(request(&state, approve).await["error"].is_string());
    def["layout"] = json!({"zoom":2});
    def["steps"][0]["position"] = json!({"x":45,"y":90});
    def["description"] = json!("New caption");
    std::fs::write(dir.join("release.workflow.json"), def.to_string()).unwrap();
    assert_eq!(request(&state, start()).await["run"]["status"], "succeeded");
    std::fs::write(dir.join("check.md"), "After").unwrap();
    let changed = request(&state, start()).await;
    let pending = &changed["run"]["authorization"]["pending"];
    assert_eq!(
        pending["changes"],
        json!([{"path":"/files/check.md","before":"Before","after":"After"}])
    );
    std::fs::write(dir.join("check.md"), "Unreviewed").unwrap();
    let done = request(&state, decide(&changed["run"], true)).await;
    assert_eq!(done["run"]["steps"][0]["attempts"][0]["prompt"], "After");
    assert_eq!(request(&state, start()).await["run"]["status"], "paused");
}

#[tokio::test]
async fn resume_and_cancel_retry_cannot_bypass_or_reuse_a_pending_decision() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    create(&state, definition()).await;
    let first = request(&state, start()).await;
    let id = &first["run"]["id"];
    assert!(request(&state, json!({"op":"resume","id":id})).await["error"].is_string());
    let cancelled = request(&state, json!({"op":"cancel","id":id})).await;
    assert!(cancelled["run"]["authorization"]["pending"].is_null());
    let retry = request(&state, json!({"op":"retry","id":id})).await;
    assert_eq!(retry["run"]["status"], "paused");
    assert!(request(&state, decide(&first["run"], true)).await["error"].is_string());
    assert_eq!(
        request(&state, decide(&retry["run"], true)).await["run"]["status"],
        "succeeded"
    );
}

#[tokio::test]
async fn a_gate_survives_restart_rejection_blocks_the_effect_and_other_runs_stay_pending() {
    let state = TempDir::new().unwrap();
    let service = launch(&state);
    let mut def = definition();
    def["steps"][0]["approval"] = json!("Publish the build");
    create(&state, def).await;
    let first = request(&state, start()).await;
    let gate = request(&state, decide(&first["run"], true)).await;
    assert_eq!(
        gate["run"]["authorization"]["pending"]["detail"],
        "Publish the build"
    );
    let second = request(&state, start()).await;
    drop(service);
    let _service = launch(&state);
    let frame = request(&state, json!({"op":"watch","after":0})).await;
    assert_eq!(frame["runs"][1], gate["run"]);
    let rejected = request(&state, decide(&gate["run"], false)).await;
    assert_eq!(rejected["run"]["status"], "failed");
    assert_eq!(rejected["run"]["steps"][0]["attempts"], json!([]));
    let history = request(&state, json!({"op":"watch","after":frame["cursor"]})).await;
    assert_eq!(history["runs"][0], second["run"]);
    let event = &history["events"][0];
    assert_eq!(event["kind"], "rejected");
    assert_eq!(event["reason"], "Reviewed the scope");
    assert_eq!(event["actor"], "local user");
    assert!(event["at"].is_number());
    let retried = request(&state, json!({"op":"retry","id":gate["run"]["id"]})).await;
    assert_eq!(retried["run"]["status"], "paused");
    assert!(request(&state, decide(&gate["run"], true)).await["error"].is_string());
    assert_eq!(
        request(&state, decide(&retried["run"], true)).await["run"]["status"],
        "succeeded"
    );
}

async fn trust(state: &TempDir, level: &str) {
    let reply = request(
        state,
        json!({"op":"setTrust","source":source(),"trust":level}),
    )
    .await;
    assert_eq!(reply["trust"], level, "{reply}");
}
#[tokio::test]
async fn trust_is_scoped_persistent_and_every_run_requires_a_fresh_decision() {
    let state = TempDir::new().unwrap();
    let service = launch(&state);
    create(&state, definition()).await;
    let policy = json!({"op":"access","source":source()});
    assert_eq!(request(&state, policy.clone()).await["trust"], "onChange");
    trust(&state, "everyRun").await;
    let first = request(&state, start()).await;
    let approved = request(&state, decide(&first["run"], true)).await;
    assert_eq!(approved["run"]["status"], "succeeded");
    assert_eq!(request(&state, start()).await["run"]["status"], "paused");
    trust(&state, "trusted").await;
    drop(service);
    let _service = launch(&state);
    assert_eq!(request(&state, start()).await["run"]["status"], "succeeded");
    let reset = request(&state, json!({"op":"reimport","source":source()})).await;
    assert_eq!(reset["trust"], "onChange");
    assert_eq!(request(&state, start()).await["run"]["status"], "paused");
}

#[tokio::test]
async fn trusted_steps_still_require_full_access_and_a_gate_per_attempt() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let mut def = definition();
    def["steps"][0]["profile"] = json!("fullAccess");
    def["steps"][0]["approval"] = json!("Publish");
    create(&state, def.clone()).await;
    trust(&state, "trusted").await;
    for remember in [false, true] {
        let first = request(&state, start()).await;
        assert_eq!(first["run"]["authorization"]["pending"]["kind"], "gate");
        let full = request(&state, decide(&first["run"], true)).await;
        assert_eq!(
            full["run"]["authorization"]["pending"]["kind"],
            "fullAccess"
        );
        let mut allow = decide(&full["run"], true);
        allow["remember"] = json!(remember);
        assert_eq!(request(&state, allow).await["run"]["status"], "succeeded");
    }
    let next = request(&state, start()).await;
    assert_eq!(
        request(&state, decide(&next["run"], true)).await["run"]["status"],
        "succeeded"
    );
    def["steps"][0]["prompt"] = json!("Changed");
    std::fs::write(
        state
            .path()
            .join("agent-graph/workflows/release.workflow.json"),
        def.to_string(),
    )
    .unwrap();
    let next = request(&state, start()).await;
    let full = request(&state, decide(&next["run"], true)).await;
    assert_eq!(
        full["run"]["authorization"]["pending"]["kind"],
        "fullAccess"
    );
}

async fn grant(state: &TempDir, label: &str, author: bool, level: &str) -> String {
    let reply = request(
        state,
        json!({"op":"grant","source":source(),"label":label,"author":author,"level":level}),
    )
    .await;
    assert!(reply["token"].is_string(), "{reply}");
    reply["token"].as_str().unwrap().into()
}

async fn agent_stream(state: &TempDir, token: &str, op: Value) -> Client {
    use futures_util::SinkExt;
    use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};
    let socket = tokio::net::UnixStream::connect(state.path().join("agent-graph/control.sock"))
        .await
        .unwrap();
    let mut req = "ws://localhost/".into_client_request().unwrap();
    req.headers_mut()
        .insert("authorization", format!("Bearer {token}").parse().unwrap());
    let (mut client, _) = tokio_tungstenite::client_async(req, socket).await.unwrap();
    client.send(Message::text(op.to_string())).await.unwrap();
    client
}

async fn agent(state: &TempDir, token: &str, op: Value) -> Value {
    receive(&mut agent_stream(state, token, op).await).await
}

#[tokio::test]
async fn independent_grants_scope_reads_controls_and_decisions_to_a_workflow() {
    let state = TempDir::new().unwrap();
    let service = launch(&state);
    let mut gated = definition();
    gated["steps"][0]["approval"] = json!("Publish");
    create(&state, gated.clone()).await;
    let author = grant(&state, "Editor", true, "none").await;
    let observer = grant(&state, "Reader", false, "observe").await;
    let operator = grant(&state, "Operator", false, "operate").await;
    let supervisor = grant(&state, "Lead", false, "override").await;
    request(&state, json!({"op":"start","seconds":30})).await;
    drop(service);
    let _service = launch_unprivileged(&state);
    let watch = json!({"op":"watch","after":0});
    let load = json!({"op":"loadWorkflow","source":source()});
    let validate = json!({"op":"validateWorkflow","source":source(),"definition":gated});
    assert_eq!(
        agent(&state, &author, validate.clone()).await,
        json!({"valid":true})
    );
    for token in [&observer, &operator, &supervisor] {
        assert_eq!(
            agent(&state, token, validate.clone()).await["error"],
            "Authoring grant required"
        );
    }
    let mut other = validate;
    other["source"]["file"] = json!("other.workflow.json");
    assert_eq!(
        agent(&state, &author, other).await["error"],
        "No grant for this Workflow"
    );
    assert!(agent(&state, &author, load.clone()).await["definition"].is_object());
    for (token, op) in [
        (&author, start()),
        (&author, watch.clone()),
        (&observer, start()),
        (&operator, load),
        (&supervisor, json!({"op":"cancel","id":1})),
        (
            &supervisor,
            json!({"op":"startWorkflow","source":{"file":"other.workflow.json"},"inputs":{}}),
        ),
    ] {
        let result = agent(&state, token, op).await;
        assert!(result["error"].is_string(), "{result}");
    }
    let first = agent(&state, &operator, start()).await;
    assert_eq!(
        first["run"]["authorization"]["pending"]["kind"], "gate",
        "{first}"
    );
    for op in [
        decide(&first["run"], true),
        decide(&first["run"], false),
        json!({"op":"resume","id":2}),
        json!({"op":"setTrust","source":source(),"trust":"trusted"}),
        json!({"op":"grant","source":source(),"author":true,"label":"Self","level":"override"}),
    ] {
        assert!(agent(&state, &supervisor, op).await["error"].is_string());
    }
    let frame = agent(&state, &observer, watch).await;
    assert_eq!(frame["runs"], json!([first["run"]]));
    assert_eq!(frame["events"][0]["actor"], "agent:Operator");
    assert!(
        frame["events"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["runId"] == 2)
    );
    assert!(agent(&state, &observer, json!({"op":"cancel","id":2})).await["error"].is_string());
    let cancelled = agent(&state, &operator, json!({"op":"cancel","id":2})).await;
    assert_eq!(cancelled["run"]["status"], "cancelled");
}

#[tokio::test]
async fn revocation_ends_live_observation_and_reimport_drops_all_grants() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    create(&state, definition()).await;
    let reader = grant(&state, "Reader", false, "observe").await;
    let watch = json!({"op":"watch","after":0});
    let mut live = agent_stream(&state, &reader, watch.clone()).await;
    assert_eq!(receive(&mut live).await["runs"], json!([]));
    request(
        &state,
        json!({"op":"revoke","source":source(),"label":"Reader"}),
    )
    .await;
    assert!(receive(&mut live).await["error"].is_string());
    let editor = grant(&state, "Editor", true, "override").await;
    request(&state, start()).await;
    let reset = request(&state, json!({"op":"reimport","source":source()})).await;
    assert_eq!(reset["grants"], json!([]));
    assert!(agent(&state, &editor, start()).await["error"].is_string());
    let reader = grant(&state, "Reader", false, "observe").await;
    assert_eq!(agent(&state, &reader, watch).await["runs"], json!([]));
}

#[tokio::test]
async fn removing_a_gate_cannot_authorize_the_edited_workflow() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let mut def = definition();
    def["steps"][0]["approval"] = json!("Publish");
    create(&state, def).await;
    let editor = grant(&state, "Editor", true, "override").await;
    let load = json!({"op":"loadWorkflow","source":source()});
    let old = agent(&state, &editor, load).await;
    let edit = json!({"op":"saveWorkflow","source":source(),"revision":old["revision"],"definition":definition()});
    trust(&state, "trusted").await;
    assert!(agent(&state, &editor, edit.clone()).await["error"].is_string());
    let gate = agent(&state, &editor, start()).await;
    assert_eq!(gate["run"]["authorization"]["pending"]["kind"], "gate");
    trust(&state, "onChange").await;
    assert!(agent(&state, &editor, edit).await["error"].is_string());
    let unchanged = agent(&state, &editor, start()).await;
    assert_eq!(unchanged["run"]["authorization"]["pending"]["kind"], "gate");
    assert_eq!(
        request(&state, decide(&gate["run"], false)).await["run"]["status"],
        "failed"
    );
}

#[tokio::test]
async fn creating_an_import_at_a_vacated_path_does_not_reuse_grants_or_trust() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    create(&state, definition()).await;
    trust(&state, "trusted").await;
    let key = grant(&state, "Old", true, "operate").await;
    std::fs::remove_file(
        state
            .path()
            .join("agent-graph/workflows/release.workflow.json"),
    )
    .unwrap();
    create(&state, definition()).await;
    assert!(agent(&state, &key, start()).await["error"].is_string());
    assert_eq!(request(&state, start()).await["run"]["status"], "paused");
}

#[tokio::test]
async fn retry_records_gate_decisions_against_the_new_attempt() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let mut def = definition();
    def["steps"][0]["approval"] = json!("Publish");
    def["steps"][0]["waitSeconds"] = json!(60);
    create(&state, def).await;
    trust(&state, "trusted").await;
    let first = request(&state, start()).await;
    let id = &first["run"]["id"];
    let running = request(&state, decide(&first["run"], true)).await;
    assert_eq!(running["run"]["status"], "running");
    request(&state, json!({"op":"cancel","id":id})).await;
    let retry = request(&state, json!({"op":"retry","id":id})).await;
    let denied = request(&state, decide(&retry["run"], false)).await;
    assert_eq!(denied["run"]["status"], "failed");
    assert_eq!(
        denied["run"]["steps"][0]["attempts"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let frame = request(&state, json!({"op":"watch","after":0})).await;
    for event in frame["events"].as_array().unwrap().iter().rev().take(2) {
        assert_eq!(event["attempt"], 2, "{event}");
    }
}

#[tokio::test]
async fn parallel_work_waits_for_the_owners_decision_before_admitting_any_branch() {
    let state = TempDir::new().unwrap();
    let _service = launch_at(&state, Some(1));
    let mut def: Value =
        serde_json::from_str(include_str!("../../examples/parallel.workflow.json")).unwrap();
    def["steps"][0]["approval"] = json!("Deliver these issues");
    let mut launch = start();
    launch["inputs"]["issues"] = def["inputs"]["properties"]["issues"]["default"].clone();
    create(&state, def).await;
    trust(&state, "trusted").await;
    let waiting = request(&state, launch).await;
    assert_eq!(
        waiting["run"]["authorization"]["pending"]["stepId"],
        "delivery"
    );
    assert!(waiting["run"]["steps"][0]["parallel"].is_null());
    let running = request(&state, decide(&waiting["run"], true)).await;
    let branches = &running["run"]["steps"][0]["parallel"]["branches"];
    assert_eq!(branches[0]["status"], "running", "{running}");
    assert_eq!(branches[1]["status"], "blocked");
    assert_eq!(branches[2]["status"], "running");
}

#[tokio::test]
async fn override_extends_exhausted_loops_but_cannot_remove_or_skip_nested_gates() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let schema = json!({"type":"object","properties":{}});
    let mut def = definition();
    def["steps"] = json!([{"id":"publish","loop":{"maxIterations":1,"steps":[
        {"id":"check","approval":"Check each pass","result":{},"outputs":schema,"next":[{"to":"publish"}]}
    ]}}]);
    create(&state, def).await;
    trust(&state, "trusted").await;
    let operator = grant(&state, "runner", false, "operate").await;
    let token = grant(&state, "owner", true, "override").await;
    let gate = agent(&state, &token, start()).await;
    let id = &gate["run"]["id"];
    let extend = |decision: &Value| json!({"op":"extendLoop","id":id,"decision":decision,"additional":1,"reason":"one more check"});
    assert!(
        agent(
            &state,
            &token,
            extend(&gate["run"]["authorization"]["pending"]["id"])
        )
        .await["error"]
            .is_string()
    );
    let paused = request(&state, decide(&gate["run"], true)).await;
    let op = extend(&paused["run"]["loopPause"]["id"]);
    assert!(agent(&state, &operator, op.clone()).await["error"].is_string());
    let next = agent(&state, &token, op).await;
    assert_eq!(
        next["run"]["authorization"]["pending"]["kind"], "gate",
        "{next}"
    );
    assert!(agent(&state, &token, decide(&next["run"], true)).await["error"].is_string());
    let loaded = agent(
        &state,
        &token,
        json!({"op":"loadWorkflow","source":source()}),
    )
    .await;
    let remove=agent(&state,&token,json!({"op":"saveWorkflow","source":source(),"revision":loaded["revision"],"definition":definition()})).await;
    assert!(remove["error"].is_string(), "{remove}");
}

#[tokio::test]
async fn local_starts_skip_every_run_review_but_never_decide_or_select_a_workspace() {
    let state = TempDir::new().unwrap();
    let service = launch(&state);
    let mut def = definition();
    def["steps"][0]["approval"] = json!("Publish");
    def["steps"][0]["profile"] = json!("fullAccess");
    create(&state, def).await;
    trust(&state, "everyRun").await;
    drop(service);
    let local = launch_unprivileged(&state);
    let gate = request(&state, start()).await;
    assert_eq!(
        gate["run"]["authorization"]["pending"]["kind"], "gate",
        "{gate}"
    );
    let mut custom = start();
    custom["mode"] = json!("current");
    for op in [
        custom,
        decide(&gate["run"], true),
        json!({"op":"grant","source":source(),"author":true,"label":"Self","level":"override"}),
        json!({"op":"setTrust","source":source(),"trust":"trusted"}),
        json!({"op":"cancel","id":1}),
        json!({"op":"watch","after":0}),
    ] {
        assert!(request(&state, op).await["error"].is_string());
    }
    drop(local);
    let desktop = launch(&state);
    let full = request(&state, decide(&gate["run"], true)).await;
    assert_eq!(
        full["run"]["authorization"]["pending"]["kind"],
        "fullAccess"
    );
    drop(desktop);
    let _local = launch_unprivileged(&state);
    assert!(request(&state, decide(&full["run"], true)).await["error"].is_string());
}

#[tokio::test]
async fn rejected_start_requires_a_new_decision_and_cannot_be_remembered() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    create(&state, definition()).await;
    let first = request(&state, start()).await;
    let run = &first["run"];
    let mut invalid = decide(run, true);
    invalid["remember"] = json!(true);
    assert!(
        request(&state, invalid).await["error"]
            .as_str()
            .unwrap()
            .contains("Only Full access")
    );
    let rejected = request(&state, decide(run, false)).await;
    assert_eq!(rejected["run"]["status"], "failed");
    let retry = request(&state, json!({"op":"retry","id":run["id"]})).await;
    assert_eq!(retry["run"]["status"], "paused", "{retry}");
    let pending = &retry["run"]["authorization"]["pending"];
    assert_eq!(pending["kind"], "start");
    assert_eq!(
        pending["changes"],
        run["authorization"]["pending"]["changes"]
    );
    assert_ne!(pending["id"], run["authorization"]["pending"]["id"]);
    assert!(request(&state, decide(run, true)).await["error"].is_string());
    assert_eq!(
        request(&state, decide(&retry["run"], true)).await["run"]["status"],
        "succeeded"
    );
}

#[tokio::test]
async fn global_observer_cannot_enumerate_projects_or_change_notification_policy() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    create(&state, definition()).await;
    let token = grant(&state, "observer", false, "observe").await;
    assert_eq!(
        agent(&state, &token, json!({"op":"projects"})).await,
        json!({"projects":[]})
    );
    let run = request(&state, start()).await;
    let change = json!({"op":"setNotifications","id":run["run"]["id"],"native":true,"group":false,"muted":["unknown"]});
    assert!(
        agent(&state, &token, change.clone()).await["error"]
            .as_str()
            .unwrap()
            .contains("desktop")
    );
    assert_eq!(
        request(&state, change).await["error"],
        "Invalid notification category"
    );
}

#[tokio::test]
async fn tokenless_peer_can_read_schema_but_cannot_elevate_through_a_desktop_symlink() {
    let state = TempDir::new().unwrap();
    let _service = launch_configured(&state, None, false, |cmd| {
        let link = std::path::Path::new(cmd.get_program()).with_file_name("agent-graph");
        std::fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink(std::env::current_exe().unwrap(), link).unwrap();
    });
    assert!(request(&state, json!({"op":"workflowSchema"})).await["$defs"].is_object());
    assert!(request(&state, json!({"op":"watch","after":0})).await["error"].is_string());
}
