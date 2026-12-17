use super::{connect, launch, receive, request};
use serde_json::{Value, json};
use tempfile::TempDir;

fn workflow() -> Value {
    json!({
        "version":1, "name":"Review", "layout":{"zoom":1.25,"groups":["checks"]},
        "inputs":{"type":"object","properties":{"approved":{"type":"boolean"}},"required":["approved"]},
        "steps":[{"id":"review","position":{"x":-7,"y":50},
            "result":{"ok":"{{ inputs.approved }}"},
            "outputs":{"type":"object","properties":{"ok":{"type":"boolean"}},"required":["ok"]}
        }]
    })
}

fn project(state: &TempDir) -> Value {
    json!({"project":state.path(),"file":"review.workflow.json"})
}

#[tokio::test]
async fn editors_round_trip_the_same_definition_in_separate_scopes() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let source = project(&state);
    let create = json!({"op":"saveWorkflow","source":source,"definition":workflow()});
    let saved = request(&state, create).await;
    assert_eq!(saved["definition"], workflow(), "{saved}");
    let file = state
        .path()
        .join(".agent-graph/workflows/review.workflow.json");
    let content = std::fs::read_to_string(file).unwrap();
    assert!(content.contains("\n  \"name\": \"Review\""));
    assert_eq!(serde_json::from_str::<Value>(&content).unwrap(), workflow());
    let global = json!({"file":"review.workflow.json"});
    let mut changed = workflow();
    changed["name"] = json!("Global");
    let created = request(
        &state,
        json!({"op":"saveWorkflow","source":global,"definition":changed}),
    )
    .await;
    assert_eq!(created["definition"], changed);
    let loaded = request(&state, json!({"op":"loadWorkflow","source":source})).await;
    assert_eq!(loaded, saved);
    let schema = request(&state, json!({"op":"workflowSchema"})).await;
    assert_eq!(schema["properties"]["steps"]["type"], "array");
}

async fn save(state: &TempDir, definition: Value) -> Value {
    request(
        state,
        json!({"op":"saveWorkflow","source":project(state),"definition":definition}),
    )
    .await
}

#[tokio::test]
async fn stale_and_create_only_saves_preserve_external_edits() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let saved = save(&state, workflow()).await;
    let mut edit = json!({"op":"saveWorkflow","source":project(&state),"definition":workflow(),"revision":saved["revision"]});
    edit["definition"]["name"] = json!("Reviewed");
    let updated = request(&state, edit.clone()).await;
    assert_ne!(updated["revision"], saved["revision"]);
    edit["revision"] = updated["revision"].clone();
    let file = state
        .path()
        .join(".agent-graph/workflows/review.workflow.json");
    std::fs::write(&file, b"local changes").unwrap();
    for result in [request(&state, edit).await, save(&state, workflow()).await] {
        assert!(
            result["error"].as_str().unwrap().contains("revision"),
            "{result}"
        );
    }
    assert_eq!(std::fs::read_to_string(file).unwrap(), "local changes");
}

fn conditional() -> Value {
    let mut definition = workflow();
    definition["steps"][0]["next"] = json!([
        {"to":"ship","when":{"ref":"steps.review.outputs.ok","equals":true}},
        {"to":"fix"}
    ]);
    for id in ["ship", "fix"] {
        definition["steps"].as_array_mut().unwrap().push(json!({
            "id":id,"result":{},"outputs":{"type":"object","properties":{}}
        }));
    }
    definition
}

async fn start_graph(state: &TempDir, inputs: Value) -> Value {
    // Exercise graph execution after the owner has selected Trusted.
    let access = request(
        state,
        json!({"op":"setTrust","source":project(state),"trust":"trusted"}),
    )
    .await;
    assert_eq!(access["trust"], "trusted", "{access}");
    request(
        state,
        json!({"op":"startWorkflow","source":project(state),"inputs":inputs}),
    )
    .await
}

#[tokio::test]
async fn conditional_paths_publish_evaluated_rules_and_only_run_the_selected_step() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let saved = save(&state, conditional()).await;
    assert!(saved["revision"].is_string(), "{saved}");
    let mut stream = connect(&state, json!({"op":"watch","after":0})).await;
    receive(&mut stream).await;
    for (approved, destination, chosen, skipped) in [(true, "ship", 1, 2), (false, "fix", 2, 1)] {
        let result = start_graph(&state, json!({"approved":approved})).await;
        let run = &result["run"];
        assert_eq!(run["status"], "succeeded", "{result}");
        assert_eq!(run["steps"][0]["attempts"][0]["outputs"]["ok"], approved);
        assert_eq!(run["steps"][chosen]["attempts"][0]["status"], "succeeded");
        assert_eq!(run["steps"][skipped]["attempts"], json!([]));
        let frame = receive(&mut stream).await;
        let route = frame["events"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["kind"] == "routed")
            .unwrap();
        assert_eq!(route["stepId"], "review");
        assert_eq!(route["to"], destination);
        assert_eq!(
            route["conditions"][0],
            json!({"rule":{"ref":"steps.review.outputs.ok","equals":true},"value":approved,"matched":approved})
        );
    }
}

#[tokio::test]
async fn reject_invalid_inputs_and_malformed_graphs_before_recording_a_run() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let mut bad = conditional();
    for (pointer, invalid, field) in [
        ("/steps/1/id", json!("review"), "review"),
        ("/steps/0/next/0/to", json!("gone"), "review.next"),
        ("/steps/0/next/1/to", json!("review"), "review"),
        ("/steps/0/next/0/when/equals", json!("yes"), "review.next"),
        (
            "/steps/0/result/ok",
            json!("{{ inputs.missing }}"),
            "review.result.ok",
        ),
        (
            "/steps/0/result/ok",
            json!("{{ steps.ship.outputs.later }}"),
            "review.result.ok",
        ),
        (
            "/steps/0/outputs/properties/ok/type",
            json!("string"),
            "review.result.ok",
        ),
    ] {
        *bad.pointer_mut(pointer).unwrap() = invalid;
        let reply = save(&state, bad).await;
        assert!(
            reply["error"].as_str().is_some_and(|s| s.contains(field)),
            "{pointer}: {reply}"
        );
        bad = conditional();
    }
    let saved = save(&state, conditional()).await;
    assert!(saved["revision"].is_string(), "{saved}");
    for inputs in [json!({}), json!({"approved":"false"})] {
        let denied = start_graph(&state, inputs).await;
        assert!(
            denied["error"]
                .as_str()
                .is_some_and(|e| e.contains("approved")),
            "{denied}"
        );
    }
    assert_eq!(
        request(&state, json!({"op":"watch","after":0})).await["cursor"],
        0
    );
}

fn joined() -> Value {
    let mut def = conditional();
    for n in [1, 2] {
        def["steps"][n]["next"] = json!([{"to":"summary"}]);
    }
    def["steps"][1]["result"] = json!({"url":"deployed"});
    let schema = json!({"type":"object","properties":{"url":{"type":"string"}},"required":["url"]});
    def["steps"][1]["outputs"] = schema.clone();
    def["steps"].as_array_mut().unwrap().push(
        json!({"id":"summary","result":{"url":"{{ steps.ship.outputs.url }}"},"outputs":schema}),
    );
    def
}

#[tokio::test]
async fn joins_require_compatible_fallbacks_or_guards_for_missing_outputs() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let mut def = joined();
    for reference in [
        "{{ steps.ship.outputs.url }}",
        "{{ steps.ship.outputs.url ?? false }}",
    ] {
        def["steps"][3]["result"]["url"] = json!(reference);
        let reply = save(&state, def.clone()).await;
        assert!(
            reply["error"]
                .as_str()
                .is_some_and(|s| s.contains("summary.result.url")),
            "{reply}"
        );
    }
    def["steps"][3]["result"]["url"] = json!("{{ steps.ship.outputs.url ?? \"unavailable\" }}");
    def["steps"][3]["next"] =
        json!([{"to":"link","when":{"ref":"steps.ship.outputs.url","exists":true}}]);
    let mut link = joined()["steps"][3].clone();
    link["id"] = json!("link");
    def["steps"].as_array_mut().unwrap().push(link);
    let saved = save(&state, def).await;
    assert!(saved["revision"].is_string(), "{saved}");
    for (approved, url) in [(false, "unavailable"), (true, "deployed")] {
        let reply = start_graph(&state, json!({"approved":approved})).await;
        let steps = &reply["run"]["steps"];
        assert_eq!(steps[3]["attempts"][0]["outputs"]["url"], url, "{reply}");
        assert_eq!(
            steps[4]["attempts"].as_array().unwrap().len(),
            usize::from(approved)
        );
    }
}

#[tokio::test]
async fn malformed_result_fails_before_routing_and_retries_only_the_failed_step() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let mut def = conditional();
    def["steps"][0]["result"]["ok"] = json!("bad result");
    let saved = save(&state, def).await;
    assert!(saved["revision"].is_string(), "{saved}");
    let reply = start_graph(&state, json!({"approved":true})).await;
    let run = &reply["run"];
    assert_eq!(run["status"], "failed", "{reply}");
    let retry = request(&state, json!({"op":"retry","id":run["id"]})).await;
    assert_eq!(retry["run"]["steps"][0]["attempts"][1]["status"], "failed");
    let frame = request(&state, json!({"op":"watch","after":0})).await;
    let retried = frame["events"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["kind"] == "retried")
        .unwrap();
    assert_eq!(retried["attempt"], 2);
    assert!(
        !frame["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "routed")
    );
    for attempt in frame["runs"][0]["steps"][0]["attempts"].as_array().unwrap() {
        assert!(attempt["outputs"].is_null());
        assert!(
            attempt["error"]
                .as_str()
                .unwrap()
                .contains("review.outputs/ok")
        );
    }
    assert_eq!(frame["runs"][0]["steps"][2]["attempts"], json!([]));
}

#[tokio::test]
async fn restart_and_retry_keep_the_graph_prompt_and_script_but_fresh_launch_recaptures_them() {
    let state = TempDir::new().unwrap();
    let service = launch(&state);
    let mut def = conditional();
    let dir = state.path().join(".agent-graph/workflows");
    std::fs::create_dir_all(&dir).unwrap();
    let prompt = dir.join("check.md");
    let script = dir.join("check.ts");
    std::fs::write(&prompt, "Approved? {{ steps.review.outputs.ok }}").unwrap();
    std::fs::write(&script, "// v1").unwrap();
    def["steps"][1]["waitSeconds"] = json!(1);
    def["steps"][1]["promptFile"] = json!("check.md");
    def["steps"][1]["scriptFile"] = json!("check.ts");
    let saved = save(&state, def.clone()).await;
    assert!(saved["revision"].is_string(), "{saved}");
    let reply = start_graph(&state, json!({"approved":true})).await;
    let run = &reply["run"];
    assert_eq!(run["status"], "running", "{reply}");
    assert_eq!(run["snapshot"]["files"]["check.ts"], "// v1");
    let id = &run["id"];
    request(&state, json!({"op":"cancel","id":id})).await;
    drop(service);
    std::fs::write(&prompt, "Updated").unwrap();
    std::fs::write(&script, "// v2").unwrap();
    def["name"] = json!("Updated");
    def["steps"][1]
        .as_object_mut()
        .unwrap()
        .remove("waitSeconds");
    std::fs::write(dir.join("review.workflow.json"), def.to_string()).unwrap();
    let _service = launch(&state);
    let retry = request(&state, json!({"op":"retry","id":id})).await;
    assert_eq!(retry["run"]["snapshot"], run["snapshot"]);
    let mut stream = connect(&state, json!({"op":"watch","after":0})).await;
    let mut frame = receive(&mut stream).await;
    if frame["runs"][0]["status"] == "running" {
        frame = receive(&mut stream).await;
    }
    let completed = &frame["runs"][0];
    assert_eq!(completed["status"], "succeeded");
    assert_eq!(completed["steps"][0], run["steps"][0]);
    assert_eq!(
        completed["steps"][1]["attempts"][1]["prompt"],
        "Approved? true"
    );
    let stale=request(&state,json!({"op":"startWorkflow","source":project(&state),"inputs":{"approved":true},"revision":saved["revision"]})).await;
    assert!(stale["error"].is_string());
    let fresh = start_graph(&state, json!({"approved":true})).await;
    assert_eq!(fresh["run"]["snapshot"]["definition"], def);
    assert_eq!(fresh["run"]["snapshot"]["files"]["check.ts"], "// v2");
    assert_eq!(fresh["run"]["steps"][1]["attempts"][0]["prompt"], "Updated");
}

#[tokio::test]
async fn file_edits_are_revalidated_including_asset_paths_and_prompt_references() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    save(&state, workflow()).await;
    let dir = state.path().join(".agent-graph/workflows");
    let file = dir.join("review.workflow.json");
    let secret = state.path().join("other.md");
    std::fs::write(&secret, "outside").unwrap();
    std::os::unix::fs::symlink(&secret, dir.join("linked.md")).unwrap();
    for (field, value) in [
        ("promptFile", "../../other.md"),
        ("promptFile", "linked.md"),
        ("scriptFile", "missing.ts"),
        ("prompt", "Review {{ inputs.unknown }}"),
        ("promptFile", "invalid.txt"),
    ] {
        let mut def = workflow();
        def["steps"][0][field] = json!(value);
        std::fs::write(&file, def.to_string()).unwrap();
        let denied = start_graph(&state, json!({"approved":true})).await;
        assert!(
            denied["error"]
                .as_str()
                .is_some_and(|s| s.contains(&format!("review.{field}"))),
            "{denied}"
        );
    }
    let mut def = workflow();
    def["steps"][0]["waitSeconds"] = json!(-1);
    std::fs::write(&file, def.to_string()).unwrap();
    let invalid = start_graph(&state, json!({"approved":true})).await;
    assert!(
        invalid["error"]
            .as_str()
            .is_some_and(|s| s.contains("review") && s.contains("waitSeconds")),
        "{invalid}"
    );
    assert_eq!(
        request(&state, json!({"op":"watch","after":0})).await["cursor"],
        0
    );
}

#[tokio::test]
async fn optional_input_fallback_in_condition_records_which_value_was_used() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let mut def = conditional();
    def["inputs"]["required"] = json!([]);
    def["steps"][0]["result"]["ok"] = json!("{{ inputs.approved ?? false }}");
    def["steps"][0]["next"][0]["when"] = json!({"ref":"inputs.approved","equals":true});
    let bad = save(&state, def.clone()).await;
    assert!(bad["error"].as_str().unwrap().contains("review.next[0]"));
    def["steps"][0]["next"][0]["when"]["fallback"] = json!(false);
    let saved = save(&state, def).await;
    assert!(saved["revision"].is_string(), "{saved}");
    let result = start_graph(&state, json!({})).await;
    assert_eq!(result["run"]["status"], "succeeded");
    let history = request(&state, json!({"op":"watch","after":0})).await;
    let route = history["events"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["kind"] == "routed")
        .unwrap();
    assert_eq!(route["to"], "fix");
    assert_eq!(route["conditions"][0]["value"], false);
    assert_eq!(route["conditions"][0]["usedFallback"], true);
}

#[tokio::test]
async fn nested_result_fields_are_checked_and_resolved_without_stringifying_values() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let mut def = workflow();
    def["steps"][0]["outputs"] = json!({
        "type":"object","properties":{"flags":{"type":"array","items":{"type":"boolean"}}},"required":["flags"]
    });
    def["steps"][0]["result"] = json!({"flags":["{{ inputs.unknown }}"]});
    let invalid = save(&state, def.clone()).await;
    assert!(
        invalid["error"]
            .as_str()
            .is_some_and(|s| s.contains("review.result.flags[0]")),
        "{invalid}"
    );
    def["steps"][0]["result"]["flags"][0] = json!("{{ inputs.approved }}");
    let saved = save(&state, def).await;
    assert!(saved["revision"].is_string(), "{saved}");
    let result = start_graph(&state, json!({"approved":false})).await;
    assert_eq!(
        result["run"]["steps"][0]["attempts"][0]["outputs"]["flags"],
        json!([false])
    );
}

#[tokio::test]
async fn paused_example_preserves_the_selected_path_and_resumes_after_restart() {
    let state = TempDir::new().unwrap();
    let service = launch(&state);
    let example =
        serde_json::from_str(include_str!("../../../examples/review.workflow.json")).unwrap();
    let saved = save(&state, example).await;
    assert!(saved["revision"].is_string(), "{saved}");
    let mut live = connect(&state, json!({"op":"watch","after":0})).await;
    receive(&mut live).await;
    let started = start_graph(&state, json!({"issue":9,"approved":false})).await;
    let id = &started["run"]["id"];
    request(&state, json!({"op":"pause","id":id})).await;
    let checkpoint = loop {
        let frame = receive(&mut live).await;
        if frame["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "routed")
        {
            break frame;
        }
    };
    assert_eq!(checkpoint["runs"][0]["status"], "paused");
    assert_eq!(checkpoint["runs"][0]["steps"][2]["attempts"], json!([]));
    drop(service);
    let _service = launch(&state);
    let resumed = request(&state, json!({"op":"resume","id":id})).await;
    assert_eq!(resumed["run"]["status"], "succeeded");
    assert_eq!(
        resumed["run"]["steps"][2]["attempts"][0]["prompt"],
        "Revise the change for issue 9."
    );
    assert_eq!(resumed["run"]["steps"][1]["attempts"], json!([]));
}

#[tokio::test]
async fn check_unsaved_graph_and_prompt_paths_without_creating_a_workflow_or_run() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let mut draft =
        json!({"op":"validateWorkflow","source":project(&state),"definition":conditional()});
    let checked = request(&state, draft.clone()).await;
    assert_eq!(checked, json!({"valid":true}), "{checked}");
    draft["definition"]["steps"][0]["promptFile"] = json!("../escape.md");
    let rejected = request(&state, draft).await;
    assert!(
        rejected["error"]
            .as_str()
            .unwrap()
            .contains("review.promptFile")
    );
    assert!(!state.path().join(".agent-graph").exists());
    assert_eq!(
        request(&state, json!({"op":"watch","after":0})).await["cursor"],
        0
    );
}
