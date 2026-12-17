use super::{launch_at, request};
use serde_json::{Value, json};
use tempfile::TempDir;

fn work(id: &str, seconds: u32, value: Value) -> Value {
    json!({"id":id,"waitSeconds":seconds,"result":{"value":value},
        "outputs":{"type":"object","properties":{"value":{"type":"integer"}},"required":["value"]}})
}
fn path(id: &str, seconds: u32, value: i32) -> Value {
    json!({"id":id,"steps":[work("produce",seconds,json!(value))]})
}
fn workflow(parallel: Value) -> Value {
    let outputs = json!({"type":"object","properties":{"results":{"type":"array","items":{
        "type":"object","properties":{"id":{"type":"string"},"outputs":{"type":"object"}},"required":["id","outputs"]
    }}},"required":["results"]});
    json!({"version":1,"name":"Batch","inputs":{"type":"object","properties":{}},
      "steps":[{"id":"batch","parallel":parallel,"outputs":outputs,"next":[{"to":"collect"}]},
        {"id":"collect","result":{"results":"{{ steps.batch.outputs.results }}"},"outputs":outputs}]})
}
async fn start(state: &TempDir, definition: Value, inputs: Value) -> Value {
    let source = json!({"file":"batch.workflow.json"});
    let saved = request(
        state,
        json!({"op":"saveWorkflow","source":source,"definition":definition}),
    )
    .await;
    assert!(saved["error"].is_null(), "{saved}");
    let access = request(
        state,
        json!({"op":"setTrust","source":source,"trust":"trusted"}),
    )
    .await;
    assert_eq!(access["trust"], "trusted", "{access}");
    request(
        state,
        json!({"op":"startWorkflow","source":source,"inputs":inputs}),
    )
    .await
}
async fn watch(state: &TempDir) -> Value {
    request(state, json!({"op":"watch","after":0})).await
}
fn states(run: &Value) -> Vec<&str> {
    run["steps"][0]["parallel"]["branches"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["status"].as_str().unwrap())
        .collect()
}
#[tokio::test]
async fn cap_and_join_survive_restarts_and_reverse_completion() {
    let state = TempDir::new().unwrap();
    let service = launch_at(&state, Some(0));
    let definition = workflow(
        json!({"concurrency":2,"branches":[path("slow",3,10),path("fast",1,20),path("last",1,30)]}),
    );
    let started = start(&state, definition, json!({})).await;
    assert_eq!(states(&started["run"]), ["running", "running", "ready"]);
    drop(service);
    let service = launch_at(&state, Some(1000));
    let checkpoint = watch(&state).await;
    assert_eq!(
        states(&checkpoint["runs"][0]),
        ["running", "succeeded", "running"]
    );
    drop(service);
    let _service = launch_at(&state, Some(3000));
    let done = watch(&state).await;
    let run = &done["runs"][0];
    assert_eq!(run["status"], "succeeded", "{done}");
    assert_eq!(
        run["steps"][1]["attempts"][0]["outputs"]["results"],
        json!([
            {"id":"slow","outputs":{"value":10}},{"id":"fast","outputs":{"value":20}},{"id":"last","outputs":{"value":30}}
        ])
    );
    let finished: Vec<_> = done["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == "branchSucceeded")
        .map(|e| e["branchId"].as_str().unwrap())
        .collect();
    assert_eq!(finished, ["fast", "last", "slow"]);
}

fn dynamic() -> Value {
    let mut definition = workflow(
        json!({"concurrency":2,"collection":"{{ steps.discover.outputs.items }}","steps":[
            work("copy",1,json!("{{ item.ticket }}")), work("report",1,json!("{{ path.copy.outputs.value }}"))
        ]}),
    );
    definition["inputs"] = json!({"type":"object","properties":{"items":{"type":"array","items":{"type":"object",
        "properties":{"id":{"type":"string"},"ticket":{"type":"integer"}},"required":["id","ticket"]}}},"required":["items"]});
    let discover = json!({"id":"discover","result":{"items":"{{ inputs.items }}"},"outputs":definition["inputs"],"next":[{"to":"batch"}]});
    definition["steps"]
        .as_array_mut()
        .unwrap()
        .insert(0, discover);
    definition
}

#[tokio::test]
async fn runtime_items_keep_typed_values_in_their_own_paths() {
    let state = TempDir::new().unwrap();
    let service = launch_at(&state, Some(0));
    let started = start(
        &state,
        dynamic(),
        json!({"items":[{"id":"42","ticket":42},{"id":"24","ticket":24}]}),
    )
    .await;
    assert_eq!(started["run"]["status"], "running", "{started}");
    drop(service);
    drop(launch_at(&state, Some(1000)));
    let _service = launch_at(&state, Some(2000));
    let done = watch(&state).await;
    assert_eq!(
        done["runs"][0]["steps"][2]["attempts"][0]["outputs"]["results"],
        json!([
            {"id":"42","outputs":{"value":42}},{"id":"24","outputs":{"value":24}}
        ]),
        "{done}"
    );
    let empty = request(
        &state,
        json!({"op":"startWorkflow","source":{"file":"batch.workflow.json"},"inputs":{"items":[]}}),
    )
    .await;
    assert_eq!(
        empty["run"]["steps"][2]["attempts"][0]["outputs"]["results"],
        json!([])
    );
}

fn delivery() -> Value {
    let mut def = dynamic();
    let parallel = &mut def["steps"][1]["parallel"];
    parallel["concurrency"] = json!(4);
    parallel["steps"][0]["milestone"] = json!("implementationCompleted");
    parallel["steps"][1]["milestone"] = json!("pullRequestMerged");
    let mut verify = work("deploy", 1, json!("{{ item.ticket }}"));
    verify["milestone"] = json!("deploymentVerified");
    parallel["steps"].as_array_mut().unwrap().push(verify);
    def
}
fn dependent(id: &str, milestone: &str) -> Value {
    json!({"id":id,"ticket":3,"dependsOn":[{"branchId":"base","milestone":milestone}]})
}

#[tokio::test]
async fn each_item_waits_for_its_exact_milestone() {
    let state = TempDir::new().unwrap();
    let mut service = launch_at(&state, Some(0));
    let inputs = json!({"items":[dependent("publish","deploymentVerified"),dependent("test","implementationCompleted"),
        dependent("sync","pullRequestMerged"),{"id":"base","ticket":1}]});
    let started = start(&state, delivery(), inputs.clone()).await;
    let branches = &started["run"]["steps"][1]["parallel"]["branches"];
    assert_eq!(branches[0]["status"], "blocked", "{started}");
    assert_eq!(branches[0]["waitingFor"], inputs["items"][0]["dependsOn"]);
    for (time, id) in [(1000, "test"), (2000, "sync"), (3000, "publish")] {
        drop(service);
        service = launch_at(&state, Some(time));
        let view = watch(&state).await;
        let branches = &view["runs"][0]["steps"][1]["parallel"]["branches"];
        if time < 3000 {
            assert_eq!(branches[0]["status"], "blocked");
        }
        let starts: Vec<_> = view["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| {
                e["kind"] == "branchStepStarted" && e["branchStepId"] == "copy" && e["at"] == time
            })
            .collect();
        assert_eq!(starts.len(), 1, "{view}");
        assert_eq!(starts[0]["branchId"], id);
    }
}

#[tokio::test]
async fn reject_impossible_dependencies_before_launch() {
    let state = TempDir::new().unwrap();
    let _service = launch_at(&state, Some(0));
    let source = json!({"file":"batch.workflow.json"});
    let mut base = path("base", 1, 10);
    base["steps"][0]["milestone"] = json!("merged");
    let mut next = path("next", 1, 20);
    next["steps"][0]["milestone"] = json!("verified");
    next["dependsOn"] = json!([{"branchId":"base","milestone":"merged"}]);
    base["dependsOn"] = json!([{"branchId":"next","milestone":"verified"}]);
    let cycle = workflow(json!({"concurrency":2,"branches":[base,next]}));
    let saved = request(
        &state,
        json!({"op":"saveWorkflow","source":source,"definition":cycle}),
    )
    .await;
    let error = saved["error"].as_str().unwrap_or_default();
    assert!(
        error.contains("cycle") && error.contains("base") && error.contains("batch"),
        "{saved}"
    );
    let mut def = delivery();
    def["steps"][1]["parallel"]["collection"] = json!("{{ inputs.items }}");
    let saved = request(
        &state,
        json!({"op":"saveWorkflow","source":source,"definition":def}),
    )
    .await;
    assert!(saved["error"].is_null(), "{saved}");
    for (items, expected) in [
        (json!([dependent("test", "merged")]), "base"),
        (
            json!([dependent("test","published"),{"id":"base","ticket":1}]),
            "published",
        ),
        (json!([dependent("base", "pullRequestMerged")]), "cycle"),
        (
            json!([{"id":"dup","ticket":1},{"id":"dup","ticket":2}]),
            "duplicate",
        ),
        (
            json!([{"id":"dup","ticket":1,"dependsOn":"other"}]),
            "dependsOn",
        ),
    ] {
        let reply = request(
            &state,
            json!({"op":"startWorkflow","source":source,"inputs":{"items":items}}),
        )
        .await;
        assert!(
            reply["error"]
                .as_str()
                .is_some_and(|e| e.contains(expected) && e.contains("batch")),
            "{reply}"
        );
    }
    assert_eq!(watch(&state).await["runs"], json!([]));
}

fn recovery() -> Value {
    let mut verify = work("verify", 1, json!("{{ branch.attempt }}"));
    verify["milestone"] = json!("deploymentVerified");
    verify["outputs"]["properties"]["value"]["minimum"] = json!(2);
    let mut base = path("base", 1, 10);
    base["steps"][0]["milestone"] = json!("pullRequestMerged");
    base["steps"].as_array_mut().unwrap().push(verify);
    let mut child = path("child", 1, 20);
    child["dependsOn"] = dependent("child", "deploymentVerified")["dependsOn"].clone();
    workflow(
        json!({"concurrency":2,"branches":[base,child,path("other",3,30),path("queued",1,40)]}),
    )
}

#[tokio::test]
async fn independent_work_finishes_then_retry_restores_only_the_missing_milestone() {
    let state = TempDir::new().unwrap();
    let service = launch_at(&state, Some(0));
    start(&state, recovery(), json!({})).await;
    drop(service);
    drop(launch_at(&state, Some(1000)));
    let service = launch_at(&state, Some(2000));
    let view = watch(&state).await;
    assert_eq!(
        states(&view["runs"][0]),
        ["failed", "blocked", "running", "running"]
    );
    assert_eq!(view["runs"][0]["status"], "running");
    assert_eq!(
        view["runs"][0]["steps"][0]["parallel"]["branches"][0]["milestones"],
        json!(["pullRequestMerged"])
    );
    drop(service);
    let service = launch_at(&state, Some(3000));
    let failed = watch(&state).await;
    assert_eq!(failed["runs"][0]["status"], "failed");
    let retry = request(&state, json!({"op":"retry","id":1})).await;
    assert_eq!(
        states(&retry["run"]),
        ["running", "blocked", "succeeded", "succeeded"]
    );
    drop(service);
    let service = launch_at(&state, Some(4000));
    assert_eq!(
        states(&watch(&state).await["runs"][0]),
        ["succeeded", "running", "succeeded", "succeeded"]
    );
    drop(service);
    let _service = launch_at(&state, Some(5000));
    let done = watch(&state).await;
    assert_eq!(done["runs"][0]["status"], "succeeded");
    let branches = &done["runs"][0]["steps"][0]["parallel"]["branches"];
    assert_eq!(
        branches[0]["steps"][0]["attempts"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        branches[0]["steps"][1]["attempts"][1]["outputs"]["value"],
        2
    );
    for i in 1..4 {
        assert_eq!(
            branches[i]["steps"][0]["attempts"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }
}

#[tokio::test]
async fn fail_fast_cancels_in_flight_and_stops_admission() {
    let state = TempDir::new().unwrap();
    let service = launch_at(&state, Some(0));
    let mut def = recovery();
    def["steps"][0]["parallel"]["failurePolicy"] = json!("failFast");
    start(&state, def, json!({})).await;
    drop(service);
    drop(launch_at(&state, Some(1000)));
    drop(launch_at(&state, Some(2000)));
    let _service = launch_at(&state, Some(5000));
    let view = watch(&state).await;
    let failed = &view["runs"][0];
    assert_eq!(failed["status"], "failed");
    assert_eq!(states(failed), ["failed", "blocked", "cancelled", "ready"]);
    let other = &failed["steps"][0]["parallel"]["branches"][2]["steps"][0]["attempts"][0];
    assert_eq!(other["status"], "cancelled");
    assert_eq!(other["finishedAt"], 2000);
    let retry = request(&state, json!({"op":"retry","id":1})).await;
    assert_eq!(
        states(&retry["run"]),
        ["running", "blocked", "running", "ready"]
    );
}

#[tokio::test]
async fn pause_all_drains_active_waits_but_needs_resume_before_more_work() {
    let state = TempDir::new().unwrap();
    let service = launch_at(&state, Some(0));
    let mut def = recovery();
    def["steps"][0]["parallel"]["failurePolicy"] = json!("pauseAll");
    start(&state, def, json!({})).await;
    drop(service);
    drop(launch_at(&state, Some(1000)));
    let service = launch_at(&state, Some(2000));
    let view = watch(&state).await;
    assert_eq!(view["runs"][0]["status"], "paused");
    assert_eq!(
        states(&view["runs"][0]),
        ["failed", "blocked", "running", "ready"]
    );
    drop(service);
    let service = launch_at(&state, Some(3000));
    let view = watch(&state).await;
    assert_eq!(
        states(&view["runs"][0]),
        ["failed", "blocked", "succeeded", "ready"]
    );
    let resumed = request(&state, json!({"op":"resume","id":1})).await;
    assert_eq!(
        states(&resumed["run"]),
        ["running", "blocked", "succeeded", "running"]
    );
    drop(service);
    drop(launch_at(&state, Some(4000)));
    let _service = launch_at(&state, Some(5000));
    assert_eq!(watch(&state).await["runs"][0]["status"], "succeeded");
}

#[tokio::test]
async fn cancelling_parallel_waits_removes_all_deadlines_until_retry() {
    let state = TempDir::new().unwrap();
    let service = launch_at(&state, Some(0));
    start(&state, recovery(), json!({})).await;
    let cancelled = request(&state, json!({"op":"cancel","id":1})).await;
    assert_eq!(
        states(&cancelled["run"]),
        ["cancelled", "blocked", "cancelled", "ready"]
    );
    drop(service);
    let _service = launch_at(&state, Some(5000));
    assert_eq!(watch(&state).await["runs"][0], cancelled["run"]);
    let retry = request(&state, json!({"op":"retry","id":1})).await;
    assert_eq!(
        states(&retry["run"]),
        ["running", "blocked", "running", "ready"]
    );
}

#[tokio::test]
async fn malformed_item_result_cannot_release_a_milestone_or_reach_consumers() {
    let state = TempDir::new().unwrap();
    let service = launch_at(&state, Some(0));
    let mut base = path("base", 1, 1);
    base["steps"][0]["milestone"] = json!("approved");
    let mut next = path("next", 1, 2);
    next["dependsOn"] = dependent("next", "approved")["dependsOn"].clone();
    let mut def = workflow(json!({"concurrency":1,"branches":[base,next]}));
    def["steps"][0]["outputs"]["properties"]["results"]["items"]["properties"]["outputs"]["properties"] =
        json!({"value":{"type":"integer","minimum":2}});
    start(&state, def, json!({})).await;
    drop(service);
    let _service = launch_at(&state, Some(1000));
    let view = watch(&state).await;
    let run = &view["runs"][0];
    assert_eq!(states(run), ["failed", "blocked"]);
    assert_eq!(run["status"], "failed");
    assert_eq!(run["steps"][1]["attempts"], json!([]));
    assert!(
        !view["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "milestoneReached")
    );
}

#[tokio::test]
async fn reject_ambiguous_parallel_steps_and_invalid_collection_contracts() {
    let state = TempDir::new().unwrap();
    let _service = launch_at(&state, Some(0));
    let source = json!({"file":"batch.workflow.json"});
    let mut mixed = dynamic();
    mixed["steps"][1]["result"] = json!({});
    mixed["steps"][1]["waitSeconds"] = json!(1);
    let mut cap = dynamic();
    cap["steps"][1]["parallel"]["concurrency"] = json!(0);
    let mut cross = dynamic();
    cross["steps"][1]["parallel"]["steps"][0]["result"]["value"] =
        json!("{{ path.report.outputs.value }}");
    let mut typed = dynamic();
    typed["steps"][1]["parallel"]["steps"][1]["result"]["value"] = json!("{{ item.id }}");
    let mut rows = dynamic();
    rows["steps"][1]["outputs"]["properties"]["results"]["items"] = json!({"type":"string"});
    for definition in [mixed, cap, cross, typed, rows] {
        let saved = request(
            &state,
            json!({"op":"saveWorkflow","source":source,"definition":definition}),
        )
        .await;
        assert!(
            saved["error"].as_str().is_some_and(|e| e.contains("batch")),
            "{saved}"
        );
    }
}

#[tokio::test]
async fn manual_resume_does_not_retry_a_failure_under_continue_independent() {
    let state = TempDir::new().unwrap();
    let service = launch_at(&state, Some(0));
    start(&state, recovery(), json!({})).await;
    drop(service);
    drop(launch_at(&state, Some(1000)));
    let service = launch_at(&state, Some(2000));
    let paused = request(&state, json!({"op":"pause","id":1})).await;
    assert_eq!(paused["run"]["status"], "paused");
    drop(service);
    let _service = launch_at(&state, Some(3000));
    let resumed = request(&state, json!({"op":"resume","id":1})).await;
    assert_eq!(resumed["run"]["status"], "failed");
    assert_eq!(
        states(&resumed["run"]),
        ["failed", "blocked", "succeeded", "succeeded"]
    );
}

#[tokio::test]
async fn example_keeps_ui_blocked_through_merge_and_joins_in_issue_order() {
    let state = TempDir::new().unwrap();
    let service = launch_at(&state, Some(0));
    let def: Value =
        serde_json::from_str(include_str!("../../../examples/parallel.workflow.json")).unwrap();
    let inputs = json!({"issues":def["inputs"]["properties"]["issues"]["default"]});
    let started = start(&state, def, inputs).await;
    assert_eq!(states(&started["run"]), ["running", "blocked", "running"]);
    drop(service);
    drop(launch_at(&state, Some(2000)));
    let service = launch_at(&state, Some(4000));
    let merged = watch(&state).await;
    assert_eq!(
        states(&merged["runs"][0]),
        ["running", "blocked", "running"]
    );
    assert_eq!(
        merged["runs"][0]["steps"][0]["parallel"]["branches"][0]["milestones"],
        json!(["implementationCompleted", "pullRequestMerged"])
    );
    drop(service);
    for time in [8000, 10000, 12000] {
        let _service = launch_at(&state, Some(time));
        assert_eq!(
            states(&watch(&state).await["runs"][0]),
            ["succeeded", "running", "succeeded"]
        );
    }
    let _service = launch_at(&state, Some(16000));
    let view = watch(&state).await;
    let run = &view["runs"][0];
    assert_eq!(run["status"], "succeeded");
    assert_eq!(
        run["steps"][0]["attempts"][0]["outputs"]["results"],
        json!([
            {"id":"api","outputs":{"verifiedTicket":10}},
            {"id":"ui","outputs":{"verifiedTicket":11}},
            {"id":"docs","outputs":{"verifiedTicket":12}}
        ])
    );
}

#[tokio::test]
async fn parallel_calls_freeze_children_wait_for_gates_and_release_real_results() {
    let state = TempDir::new().unwrap();
    let service = launch_at(&state, Some(0));
    let source = json!({"file":"child.workflow.json","project":null});
    let output = work("work", 1, json!(42))["outputs"].clone();
    let child = json!({"version":1,"name":"Child","inputs":{"type":"object","properties":{}},"steps":[work("work",1,json!(42))],"outputs":output,"result":{"value":"{{ steps.work.outputs.value }}"}});
    let saved = request(
        &state,
        json!({"op":"saveWorkflow","source":source,"definition":child}),
    )
    .await;
    assert!(saved["revision"].is_string(), "{saved}");
    let call = json!({"id":"invoke","subworkflow":{"scope":"global","file":"child.workflow.json","inputs":{}},"milestone":"verified","outputs":output});
    let batch = workflow(
        json!({"concurrency":2,"branches":[{"id":"a","steps":[call]},{"id":"b","steps":[call]}]}),
    );
    let reply = start(&state, batch, json!({})).await;
    let gate = &reply["run"]["authorization"]["pending"];
    assert_eq!(gate["source"], source, "{reply}");
    let approved = request(
        &state,
        json!({"op":"decide","id":1,"decision":gate["id"],"approve":true,"reason":"Review child"}),
    )
    .await;
    assert_eq!(
        states(&approved["run"]),
        ["running", "running"],
        "{approved}"
    );
    drop(service);
    std::fs::remove_file(
        state
            .path()
            .join("agent-graph/workflows/child.workflow.json"),
    )
    .unwrap();
    let _service = launch_at(&state, Some(1000));
    let done = watch(&state).await;
    assert_eq!(done["runs"][0]["status"], "succeeded", "{done}");
    for branch in done["runs"][0]["steps"][0]["parallel"]["branches"]
        .as_array()
        .unwrap()
    {
        assert_eq!(branch["milestones"], json!(["verified"]));
        assert_eq!(branch["steps"][0]["attempts"][0]["outputs"]["value"], 42);
    }
}
