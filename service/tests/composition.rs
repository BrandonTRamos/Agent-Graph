mod common;
use common::*;
use serde_json::{Value, json};
use std::fs;
use tempfile::TempDir;

fn record() -> Value {
    json!({"type":"object","properties":{"n":{"type":"integer"}},"required":["n"]})
}
fn workflow(step: Value) -> Value {
    json!({"name":"Nested","version":1,"inputs":record(),"steps":[step],"outputs":record(),"result":{"n":"{{ steps.work.outputs.n }}"}})
}
fn leaf() -> Value {
    workflow(json!({"id":"work","result":{"n":"{{ inputs.n }}"},"outputs":record()}))
}
fn call(file: &str) -> Value {
    workflow(
        json!({"id":"work","subworkflow":{"file":file,"scope":"global","inputs":{"n":"{{ inputs.n }}"}},"outputs":record()}),
    )
}
fn write(state: &TempDir, file: &str, def: &Value) {
    let dir = state.path().join("agent-graph/workflows");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(file), def.to_string()).unwrap();
}
const ROOT: &str = "root.workflow.json";
const CHILD: &str = "child.workflow.json";
const LEAF: &str = "leaf.workflow.json";
fn start() -> Value {
    json!({"op":"startWorkflow","source":{"file":ROOT},"inputs":{"n":7}})
}
#[tokio::test]
async fn direct_and_indirect_cycles_rejected_before_run_creation() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    write(&state, CHILD, &call(ROOT));
    for file in [ROOT, CHILD] {
        write(&state, ROOT, &call(file));
        let reply = request(&state, start()).await;
        assert!(
            reply["error"]
                .as_str()
                .is_some_and(|e| e.contains("cycle") && e.contains(ROOT) && e.contains("work")),
            "{reply}"
        );
    }
    assert_eq!(
        request(&state, json!({"op":"watch","after":0})).await["runs"],
        json!([])
    );
}

#[tokio::test]
async fn project_calls_global_through_a_frozen_child_and_reviews_nested_changes_after_restart() {
    let state = TempDir::new().unwrap();
    let project = TempDir::new().unwrap();
    let service = launch(&state);
    let mut root = call(CHILD);
    root["steps"][0]["subworkflow"]["scope"] = json!("project");
    let dir = project.path().join(".agent-graph/workflows");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(ROOT), root.to_string()).unwrap();
    fs::write(dir.join(CHILD), call(LEAF).to_string()).unwrap();
    let mut def = leaf();
    def["steps"][0]["promptFile"] = json!("p.md");
    def["steps"][0]["scriptFile"] = json!("s.ts");
    write(&state, LEAF, &def);
    let files = state.path().join("agent-graph/workflows");
    fs::write(files.join("p.md"), "old {{ inputs.n }}").unwrap();
    fs::write(files.join("s.ts"), "original").unwrap();
    let mut launch_op = start();
    launch_op["source"]["project"] = json!(project.path());
    let reply = request(&state, launch_op.clone()).await;
    let run = &reply["run"];
    assert_eq!(
        run["snapshot"]["children"]["work"]["children"]["work"]["files"]["s.ts"], "original",
        "{reply}"
    );
    fs::write(files.join("p.md"), "new").unwrap();
    fs::write(files.join("s.ts"), "edited").unwrap();
    let child = approve(&state, run).await;
    assert_eq!(
        child["authorization"]["pending"]["source"]["file"], CHILD,
        "{child}"
    );
    drop(service);
    let _service = launch(&state);
    let grand = approve(&state, &child).await;
    assert_eq!(grand["authorization"]["pending"]["source"]["file"], LEAF);
    let done = approve(&state, &grand).await;
    assert_eq!(done["status"], "succeeded", "{done}");
    assert_eq!(done["outputs"], json!({"n":7}));
    assert_eq!(
        done["steps"][0]["iterations"][0]["steps"][0]["iterations"][0]["steps"][0]["attempts"][0]["prompt"],
        "old 7"
    );
    let next = request(&state, launch_op.clone()).await;
    let changes = &next["run"]["authorization"]["pending"]["changes"];
    assert_eq!(
        changes[0]["path"],
        "/children/work/children/work/files/p.md"
    );
    assert_eq!(changes[1]["after"], "edited");
    def["layout"] = json!({"zoom":2});
    write(&state, LEAF, &def);
    fs::write(files.join("p.md"), "old {{ inputs.n }}").unwrap();
    fs::write(files.join("s.ts"), "original").unwrap();
    assert_eq!(
        request(&state, launch_op).await["run"]["status"],
        "succeeded"
    );
}

async fn trust(state: &TempDir, file: &str, trust: &str) {
    let reply = request(
        state,
        json!({"op":"setTrust","source":{"file":file},"trust":trust}),
    )
    .await;
    assert_eq!(reply["trust"], trust);
}
fn repeat(until: i64) -> Value {
    let mut def = call(CHILD);
    def["steps"][0]["loop"] = json!({"until":{"ref":"loop.index","equals":until}});
    def
}
#[tokio::test]
async fn each_iteration_requires_fresh_child_approval_and_fifth_exit_succeeds() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    write(&state, ROOT, &repeat(5));
    let mut child = leaf();
    child["steps"][0]["result"]["n"] = json!("{{ loop.index }}");
    child["steps"][0]["prompt"] = json!("Previous {{ loop.previous.work.outputs.n ?? 0 }}");
    write(&state, CHILD, &child);
    trust(&state, ROOT, "trusted").await;
    trust(&state, CHILD, "everyRun").await;
    let reply = request(&state, start()).await;
    let mut run = reply["run"].clone();
    for i in 1..=5 {
        assert_eq!(run["status"], "paused", "{reply} {run}");
        assert_eq!(run["authorization"]["pending"]["call"]["iteration"], i);
        let stale = run.clone();
        run = approve(&state, &run).await;
        assert!(request(&state,json!({"op":"decide","id":run["id"],"decision":stale["authorization"]["pending"]["id"],"approve":true,"reason":"stale"})).await["error"].is_string());
    }
    assert_eq!(run["status"], "succeeded");
    assert_eq!(run["outputs"]["n"], 5);
    let passes = run["steps"][0]["iterations"].as_array().unwrap();
    assert_eq!(passes.len(), 5);
    assert_eq!(passes[0]["steps"][0]["attempts"][0]["prompt"], "Previous 0");
    assert_eq!(passes[4]["steps"][0]["attempts"][0]["prompt"], "Previous 4");
    let frame = request(&state, json!({"op":"watch","after":0})).await;
    let decisions: Vec<_> = frame["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == "loopEvaluated")
        .collect();
    assert_eq!(decisions.len(), 5);
    assert_eq!(decisions[4]["outcome"], "exit");
    assert_eq!(decisions[4]["value"], 5);
}

#[tokio::test]
async fn overrun_waits_for_a_recorded_run_local_extension_across_restart() {
    let state = TempDir::new().unwrap();
    let service = launch(&state);
    write(&state, ROOT, &repeat(6));
    write(&state, CHILD, &leaf());
    for file in [ROOT, CHILD] {
        trust(&state, file, "trusted").await;
    }
    let reply = request(&state, start()).await;
    let run = &reply["run"];
    assert_eq!(run["status"], "paused");
    assert_eq!(run["loopPause"]["limit"], 5);
    assert_eq!(run["steps"][0]["iterations"].as_array().unwrap().len(), 5);
    drop(service);
    let _service = launch(&state);
    let id = &run["id"];
    assert!(request(&state, json!({"op":"resume","id":id})).await["error"].is_string());
    let extend = json!({"op":"extendLoop","id":id,"decision":run["loopPause"]["id"],"additional":1,"reason":"Allow final test"});
    let done = request(&state, extend.clone()).await;
    assert_eq!(done["run"]["status"], "succeeded", "{done}");
    assert_eq!(
        done["run"]["steps"][0]["iterations"]
            .as_array()
            .unwrap()
            .len(),
        6
    );
    assert_eq!(done["run"]["snapshot"], run["snapshot"]);
    assert!(request(&state, extend).await["error"].is_string());
    let frame = request(&state, json!({"op":"watch","after":0})).await;
    let extension = frame["events"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["kind"] == "loopExtended")
        .unwrap();
    assert_eq!(extension["reason"], "Allow final test");
    assert_eq!(extension["actor"], "local user");
    assert_eq!(extension["limit"], 6);
    assert_eq!(
        request(&state, start()).await["run"]["loopPause"]["limit"],
        5
    );
}

#[tokio::test]
async fn failure_and_fallback_only_apply_when_another_pass_is_needed() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    write(&state, CHILD, &leaf());
    for file in [ROOT, CHILD] {
        trust(&state, file, "trusted").await;
    }
    let mut def = repeat(3);
    let config = &mut def["steps"][0]["loop"];
    config["maxIterations"] = json!(2);
    config["onLimit"] = json!("fail");
    write(&state, ROOT, &def);
    let reply = request(&state, start()).await;
    assert_eq!(reply["run"]["status"], "failed", "{reply}");
    let retry = request(&state, json!({"op":"retry","id":reply["run"]["id"]})).await;
    assert_eq!(retry["run"]["status"], "failed");
    assert_eq!(
        retry["run"]["steps"][0]["iterations"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    def["steps"][0]["loop"]["onLimit"] = json!("fallback");
    def["steps"][0]["loop"]["fallback"] = json!("stop");
    def["steps"][0]["next"] = json!([{"to":"normal"}]);
    for name in ["normal", "stop"] {
        def["steps"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":name,"outputs":record(),"result":{"n":1}}));
    }
    for (until, chosen, skipped) in [(3, 2, 1), (2, 1, 2)] {
        def["steps"][0]["loop"]["until"]["equals"] = json!(until);
        write(&state, ROOT, &def);
        let reply = request(&state, start()).await;
        assert_eq!(reply["run"]["status"], "succeeded", "{reply}");
        assert_eq!(
            reply["run"]["steps"][chosen]["attempts"][0]["status"],
            "succeeded"
        );
        assert_eq!(reply["run"]["steps"][skipped]["attempts"], json!([]));
    }
}

#[tokio::test]
async fn invalid_contracts_and_loop_references_are_rejected_before_saving() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    write(&state, CHILD, &leaf());
    for (path, bad) in [
        ("/steps/0/subworkflow/inputs", json!({})),
        ("/steps/0/subworkflow/inputs/n", json!("seven")),
        ("/steps/0/subworkflow/inputs/n", json!("{{ inputs.typo }}")),
        ("/steps/0/outputs/properties/n/type", json!("string")),
        ("/steps/0/loop/until/ref", json!("steps.nope.outputs.n")),
        ("/steps/0/loop/until/equals", json!("two")),
        ("/result/n", json!("{{ steps.typo.outputs.n }}")),
        ("/result/n", json!("{{ loop.previous.work.outputs.n }}")),
    ] {
        let mut def = repeat(2);
        *def.pointer_mut(path).unwrap() = bad;
        let validation = request(
            &state,
            json!({"op":"validateWorkflow","source":{"file":ROOT},"definition":def}),
        )
        .await;
        assert!(validation["error"].is_string(), "{path}: {validation}");
        let reply = request(
            &state,
            json!({"op":"saveWorkflow","source":{"file":ROOT},"definition":def}),
        )
        .await;
        assert!(reply["error"].is_string(), "{path}: {reply}");
    }
}

#[tokio::test]
async fn cancel_retry_cannot_transfer_a_child_approval_to_the_parent() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    write(&state, ROOT, &call(CHILD));
    write(&state, CHILD, &leaf());
    trust(&state, ROOT, "trusted").await;
    let first = request(&state, start()).await;
    let id = &first["run"]["id"];
    request(&state, json!({"op":"cancel","id":id})).await;
    let next = request(&state, json!({"op":"retry","id":id})).await;
    let pending = &next["run"]["authorization"]["pending"];
    assert_eq!(pending["source"]["file"], CHILD, "{next}");
    assert_ne!(
        pending["id"],
        first["run"]["authorization"]["pending"]["id"]
    );
    assert_eq!(approve(&state, &next["run"]).await["status"], "succeeded");
}

#[tokio::test]
async fn retry_resumes_the_same_iteration_then_skips_the_review_without_reusing_its_output() {
    let state = TempDir::new().unwrap();
    let service = launch(&state);
    let mut body = leaf();
    let mut review = call(LEAF)["steps"][0].clone();
    review["id"] = json!("review");
    review["next"] = json!([{"to":"work"}]);
    body["steps"] = json!([
    {"id":"pick","outputs":record(),"result":{"n":"{{ loop.index }}"},"next":[{"to":"review","when":{"ref":"loop.index","equals":1}},{"to":"work"}]},
    review,
    {"id":"work","outputs":{"type":"object","properties":{"n":{"type":"integer"},"before":{"type":"integer"},"past":{"type":"array"}},"required":["n"]},
    "result":{"n":"{{ steps.review.outputs.n ?? 0 }}","before":"{{ loop.previous.review.outputs.n ?? -1 }}","past":"{{ loop.history }}"}}
    ]);
    let mut nested = leaf();
    let mut branch = record();
    branch["properties"]["n"]["minimum"] = json!(2);
    nested["steps"] = json!([
    {"id":"parallel","parallel":{"concurrency":1,"branches":[{"id":"a","steps":[{"id":"test","outputs":branch,"result":{"n":"{{ branch.attempt }}"}}]}]},
    "outputs":{"type":"object","properties":{"results":{"type":"array","items":{"type":"object","properties":{"id":{"type":"string"},"outputs":{"type":"object"}}}}},"required":["results"]},"next":[{"to":"work"}]},
    nested["steps"][0]
    ]);
    write(&state, LEAF, &nested);
    write(&state, CHILD, &body);
    write(&state, ROOT, &repeat(3));
    for file in [ROOT, CHILD] {
        trust(&state, file, "trusted").await;
    }
    trust(&state, LEAF, "everyRun").await;
    let run = request(&state, start()).await;
    let failed = approve(&state, &run["run"]).await;
    assert_eq!(failed["status"], "failed");
    drop(service);
    write(&state, LEAF, &leaf());
    let _service = launch(&state);
    let done = request(&state, json!({"op":"retry","id":failed["id"]})).await;
    assert_eq!(done["run"]["status"], "succeeded", "{done}");
    let iterations = &done["run"]["steps"][0]["iterations"];
    let attempts = &iterations[0]["steps"][1]["iterations"][0]["steps"][0]["attempts"];
    assert_eq!(attempts[0]["status"], "failed");
    assert_eq!(attempts[1]["status"], "succeeded");
    assert_eq!(iterations[1]["steps"][1]["iterations"], Value::Null);
    let results = |i: usize| &iterations[i]["steps"][2]["attempts"][0]["outputs"];
    assert_eq!(results(0)["n"], 7);
    assert_eq!(results(1)["n"], 0);
    assert_eq!(results(1)["before"], 7);
    assert_eq!(results(2)["before"], -1);
    assert_eq!(results(2)["past"][0]["steps"]["review"]["outputs"]["n"], 7);
    assert!(results(2)["past"][1]["steps"].get("review").is_none());
}

#[tokio::test]
async fn cancelled_child_wait_cannot_wake_after_restart_and_retry_uses_the_frozen_prompt() {
    let state = TempDir::new().unwrap();
    let service = launch_at(&state, Some(0));
    let mut child = leaf();
    child["steps"][0]["waitSeconds"] = json!(1);
    child["steps"][0]["prompt"] = json!("First");
    write(&state, CHILD, &child);
    write(&state, ROOT, &call(CHILD));
    for file in [ROOT, CHILD] {
        trust(&state, file, "trusted").await;
    }
    let reply = request(&state, start()).await;
    let id = &reply["run"]["id"];
    request(&state, json!({"op":"cancel","id":id})).await;
    drop(service);
    write(&state, CHILD, &leaf());
    let _service = launch_at(&state, Some(2000));
    let frame = request(&state, json!({"op":"watch","after":0})).await;
    let run = &frame["runs"][0];
    assert_eq!(run["status"], "cancelled");
    let retry = request(&state, json!({"op":"retry","id":id})).await;
    let attempts = &retry["run"]["steps"][0]["iterations"][0]["steps"][0]["attempts"];
    assert_eq!(attempts[0]["status"], "cancelled");
    assert_eq!(attempts[1]["prompt"], "First");
}

#[tokio::test]
async fn loop_input_mapping_and_until_use_this_pass_and_the_previous_return_value() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let mut root = repeat(2);
    root["steps"][0]["subworkflow"]["inputs"]["n"] = json!("{{ loop.index }}");
    root["steps"][0]["loop"]["until"] =
        json!({"ref":"loop.previous.work.outputs.n","equals":2,"fallback":0});
    write(&state, ROOT, &root);
    write(&state, CHILD, &leaf());
    for file in [ROOT, CHILD] {
        trust(&state, file, "trusted").await;
    }
    let reply = request(&state, start()).await;
    assert_eq!(reply["run"]["outputs"]["n"], 3, "{reply}");
}

#[tokio::test]
async fn resuming_a_nested_parallel_step_admits_ready_work_while_a_peer_still_runs() {
    let state = TempDir::new().unwrap();
    let service = launch_at(&state, Some(0));
    let mut body = leaf();
    let steps = |seconds: u64| json!([{"id":"wait","outputs":record(),"result":{"n":1},"waitSeconds":seconds}]);
    let outputs = json!({"type":"object","properties":{"results":{"type":"array","items":{"type":"object","properties":{"id":{"type":"string"},"outputs":{"type":"object"}}}}},"required":["results"]});
    body["steps"] = json!([{"id":"parallel","outputs":outputs,"parallel":{"concurrency":2,"branches":[
 {"id":"long","steps":steps(5)},{"id":"short","steps":steps(1)},{"id":"third","steps":steps(2)}
 ]},"next":[{"to":"work"}]},body["steps"][0]]);
    write(&state, CHILD, &body);
    write(&state, ROOT, &call(CHILD));
    for file in [ROOT, CHILD] {
        trust(&state, file, "trusted").await;
    }
    let reply = request(&state, start()).await;
    let id = &reply["run"]["id"];
    request(&state, json!({"op":"pause","id":id})).await;
    drop(service);
    let _service = launch_at(&state, Some(1000));
    let reply = request(&state, json!({"op":"resume","id":id})).await;
    let branches = &reply["run"]["steps"][0]["iterations"][0]["steps"][0]["parallel"]["branches"];
    assert_eq!(branches[0]["status"], "running");
    assert_eq!(branches[1]["status"], "succeeded");
    assert_eq!(branches[2]["status"], "running");
}

#[tokio::test]
async fn child_return_mapping_uses_a_typed_fallback_on_a_separate_exit() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let mut child = leaf();
    child["steps"][0]["next"] = json!([{"to":"review","when":{"ref":"inputs.n","equals":1}}]);
    child["steps"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"review","outputs":record(),"result":{"n":2}}));
    child["result"]["n"] = json!("{{ steps.review.outputs.n ?? 0 }}");
    write(&state, CHILD, &child);
    write(&state, ROOT, &call(CHILD));
    for file in [ROOT, CHILD] {
        trust(&state, file, "trusted").await;
    }
    let reply = request(&state, start()).await;
    assert_eq!(reply["run"]["outputs"]["n"], 0, "{reply}");
    child["result"]["n"] = json!("{{ steps.review.outputs.n }}");
    write(&state, CHILD, &child);
    assert!(request(&state, start()).await["error"].is_string());
}

#[tokio::test]
async fn nested_override_can_choose_local_data_but_cannot_change_the_gate_or_return_value() {
    let state = TempDir::new().unwrap();
    let service = launch_at(&state, Some(1000));
    let mut def = leaf();
    def["steps"] = json!([
      {"id":"choose","waitSeconds":2,"outputs":record(),"result":{"n":1},"next":[{"to":"left","when":{"ref":"steps.choose.outputs.n","equals":1}},{"to":"right"}]},
      {"id":"left","outputs":record(),"result":{"n":1},"next":[{"to":"work"}]},
      {"id":"right","outputs":record(),"result":{"n":"{{ steps.choose.outputs.n }}"},"next":[{"to":"work"}]},
      {"id":"work","approval":"Verify independently","outputs":record(),"result":{"n":"{{ inputs.n }}"}}
    ]);
    write(&state, CHILD, &def);
    write(&state, ROOT, &call(CHILD));
    trust(&state, ROOT, "trusted").await;
    trust(&state, CHILD, "trusted").await;
    let started = request(&state, start()).await;
    assert_eq!(started["run"]["status"], "running", "{started}");
    request(&state, json!({"op":"pause","id":1})).await;
    let mut change = json!({"op":"overrideStep","id":1,"stepId":"choose","attempt":1,"reason":"Use alternate display","branch":"right","outputs":{"n":8},"callPath":[{"file":CHILD,"iteration":2,"stepId":"choose","attempt":1}]});
    assert!(request(&state, change.clone()).await["error"].is_string());
    change["callPath"][0]["iteration"] = json!(1);
    let adjusted = request(&state, change).await;
    assert_eq!(adjusted["run"]["status"], "paused", "{adjusted}");
    drop(service);
    let _service = launch_at(&state, Some(5000));
    let reply = request(&state, json!({"op":"resume","id":1})).await;
    let gate = &reply["run"];
    assert_eq!(gate["authorization"]["pending"]["kind"], "gate", "{reply}");
    assert_eq!(
        gate["steps"][0]["iterations"][0]["steps"][2]["attempts"][0]["outputs"]["n"],
        8
    );
    let finished = approve(&state, gate).await;
    assert_eq!(finished["outputs"]["n"], 7);
}

// Inline Loops: the body lives in the same file and shares its scope.
const LOOPED: &str = "looped.workflow.json";
fn empty() -> Value {
    json!({"type":"object","properties":{}})
}
fn looped(steps: Value) -> Value {
    json!({"name":"Looped","version":1,"inputs":record(),"steps":steps})
}
async fn run_looped(state: &TempDir, def: &Value) -> Value {
    write(state, LOOPED, def);
    trust(state, LOOPED, "trusted").await;
    let reply = request(
        state,
        json!({"op":"startWorkflow","source":{"file":LOOPED},"inputs":{"n":7}}),
    )
    .await;
    assert!(reply["run"].is_object(), "{reply}");
    reply["run"].clone()
}
async fn events(state: &TempDir, kind: &str) -> Vec<Value> {
    let frame = request(state, json!({"op":"watch","after":0})).await;
    frame["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == kind)
        .cloned()
        .collect()
}
fn step<'a>(run: &'a Value, id: &str) -> &'a Value {
    run["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == id)
        .unwrap()
}
fn outputs<'a>(run: &'a Value, id: &str) -> &'a Value {
    &step(run, id)["attempts"][0]["outputs"]
}
// A body that routes back until the third pass. Pass two produces an invalid
// result, so its recovery fallback asks for another pass instead.
fn counted() -> Value {
    let probe = json!({"type":"object","required":["n","previous","history","base"],"properties":{
        "n":{"type":"integer","not":{"const":2}},"previous":{"type":"integer"},
        "history":{"type":"array"},"base":{"type":"integer"}}});
    looped(json!([
        {"id":"seed","result":{"n":"{{ inputs.n }}"},"outputs":record(),"next":[{"to":"count"}]},
        {"id":"count","name":"Count to three","loop":{"maxIterations":5,"steps":[
            {"id":"probe","outputs":probe,
             "result":{"n":"{{ loop.index }}","previous":"{{ loop.previous.probe.outputs.n ?? 0 }}",
                "history":"{{ loop.history }}","base":"{{ steps.seed.outputs.n }}"},
             "recovery":{"invalidOutput":{"maxRetries":0,"fallback":"count"}},
             "next":[{"to":"finish","when":{"ref":"loop.index","equals":3}},{"to":"count"}]},
            {"id":"finish","result":{"n":"{{ steps.probe.outputs.n }}"},"outputs":record()}
        ]},"next":[{"to":"report"}]},
        {"id":"report","outputs":{"type":"object","properties":{"n":{"type":"integer"},"history":{"type":"array"}}},
         "result":{"n":"{{ steps.finish.outputs.n }}","history":"{{ steps.probe.outputs.history }}"}}
    ]))
}

#[tokio::test]
async fn inline_loop_repeats_by_route_and_fallback_then_later_steps_read_the_final_pass() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let run = run_looped(&state, &counted()).await;
    assert_eq!(run["status"], "succeeded", "{run}");
    let passes = step(&run, "count")["iterations"].as_array().unwrap();
    assert_eq!(passes.len(), 3);
    assert_eq!(passes[0]["repeat"], true);
    assert_eq!(passes[1]["repeat"], true);
    assert!(passes[2].get("repeat").is_none());
    let first = outputs(&passes[0], "probe");
    assert_eq!(first, &json!({"n":1,"previous":0,"history":[],"base":7}));
    let failed = &step(&passes[1], "probe")["attempts"][0];
    assert_eq!(failed["status"], "failed");
    assert_eq!(failed["recovery"]["fallback"], "count");
    let last = outputs(&passes[2], "probe");
    // The previous pass failed before producing a value.
    assert_eq!(last["previous"], 0);
    assert_eq!(last["history"][0]["steps"]["probe"]["outputs"]["n"], 1);
    assert!(last["history"][1]["steps"]["probe"].is_null());
    assert_eq!(outputs(&run, "count"), &json!({}));
    assert_eq!(outputs(&run, "report")["n"], 3);
    assert_eq!(
        outputs(&run, "report")["history"].as_array().unwrap().len(),
        2
    );
    let decisions = events(&state, "loopEvaluated").await;
    let outcomes: Vec<_> = decisions.iter().map(|e| &e["outcome"]).collect();
    assert_eq!(outcomes, ["repeat", "repeat", "exit"]);
    assert_eq!(decisions[0]["reason"], "Pass routed back for another");
    assert_eq!(decisions[2]["reason"], "Pass ended without routing back");
    assert!(decisions[0].get("rule").is_none());
    let back: Vec<_> = events(&state, "routed")
        .await
        .into_iter()
        .filter(|e| e["to"] == "count" && e["callPath"].is_array())
        .collect();
    assert_eq!(back.len(), 2);
    assert_eq!(back[0]["callPath"][0]["stepId"], "probe");
    assert_eq!(back[1]["reason"], "invalidOutput");
    assert_eq!(back[1]["callPath"][0]["iteration"], 2);
}

#[tokio::test]
async fn inline_loop_limit_pauses_for_extension_fails_or_takes_its_fallback() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let spin = |on_limit: &str| {
        let mut def = looped(json!([
            {"id":"spin","loop":{"maxIterations":2,"onLimit":on_limit,"steps":[
                {"id":"tick","result":{"n":"{{ loop.index }}"},"outputs":record(),"next":[{"to":"spin"}]}
            ]},"next":[{"to":"done"}]},
            {"id":"done","result":{},"outputs":empty()}
        ]));
        if on_limit == "fallback" {
            def["steps"][0]["loop"]["fallback"] = json!("after");
            def["steps"].as_array_mut().unwrap().push(
                json!({"id":"after","result":{"n":"{{ steps.tick.outputs.n }}"},"outputs":record()}),
            );
        }
        def
    };
    let paused = run_looped(&state, &spin("pause")).await;
    assert_eq!(paused["status"], "paused", "{paused}");
    assert_eq!(paused["loopPause"]["stepId"], "spin");
    assert_eq!(paused["loopPause"]["limit"], 2);
    assert!(paused["authorization"]["pending"].is_null());
    let id = &paused["id"];
    assert!(request(&state, json!({"op":"resume","id":id})).await["error"].is_string());
    let extended = request(&state, json!({"op":"extendLoop","id":id,"decision":paused["loopPause"]["id"],"additional":1,"reason":"One more"})).await;
    let again = &extended["run"];
    assert_eq!(again["status"], "paused", "{extended}");
    assert_eq!(again["loopPause"]["limit"], 3);
    assert_ne!(again["loopPause"]["id"], paused["loopPause"]["id"]);
    assert_eq!(
        step(again, "spin")["iterations"].as_array().unwrap().len(),
        3
    );
    assert_eq!(events(&state, "loopExtended").await[0]["limit"], json!(3));

    let failed = run_looped(&state, &spin("fail")).await;
    assert_eq!(failed["status"], "failed", "{failed}");
    let error = step(&failed, "spin")["attempts"][0]["error"]
        .as_str()
        .unwrap();
    assert!(error.contains("exhausted its limit of 2"), "{error}");
    assert_eq!(step(&failed, "done")["attempts"], json!([]));

    let fallback = run_looped(&state, &spin("fallback")).await;
    assert_eq!(fallback["status"], "succeeded", "{fallback}");
    assert_eq!(outputs(&fallback, "after")["n"], 2);
    assert_eq!(step(&fallback, "done")["attempts"], json!([]));
}

#[tokio::test]
async fn nested_inline_loops_keep_their_own_index_and_expose_final_values() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let counted =
        |id: &str, to: &str| json!([{"to":to,"when":{"ref":"loop.index","equals":2}},{"to":id}]);
    let def = looped(json!([
        {"id":"outer","loop":{"steps":[
            {"id":"inner","loop":{"steps":[
                {"id":"leaf","result":{"n":"{{ loop.index }}"},"outputs":record(),"next":counted("inner","innerDone")},
                {"id":"innerDone","result":{},"outputs":empty()}
            ]},"next":[{"to":"check"}]},
            {"id":"check","outputs":{"type":"object","required":["n","leaf"],"properties":{"n":{"type":"integer"},"leaf":{"type":"integer"}}},
             "result":{"n":"{{ loop.index }}","leaf":"{{ steps.leaf.outputs.n }}"},"next":counted("outer","outerDone")},
            {"id":"outerDone","result":{},"outputs":empty()}
        ]},"next":[{"to":"report"}]},
        {"id":"report","outputs":{"type":"object","properties":{"n":{"type":"integer"},"leaf":{"type":"integer"}}},
         "result":{"n":"{{ steps.check.outputs.n }}","leaf":"{{ steps.leaf.outputs.n }}"}}
    ]));
    let run = run_looped(&state, &def).await;
    assert_eq!(run["status"], "succeeded", "{run}");
    let passes = step(&run, "outer")["iterations"].as_array().unwrap();
    assert_eq!(passes.len(), 2);
    for (i, pass) in passes.iter().enumerate() {
        assert_eq!(
            step(pass, "inner")["iterations"].as_array().unwrap().len(),
            2
        );
        assert_eq!(outputs(pass, "check"), &json!({"n":i+1,"leaf":2}));
    }
    assert_eq!(outputs(&run, "report"), &json!({"n":2,"leaf":2}));
    let paths: Vec<_> = events(&state, "loopEvaluated")
        .await
        .into_iter()
        .filter(|e| e["callPath"][0]["stepId"] == "inner")
        .collect();
    assert_eq!(paths.len(), 4);
}

#[tokio::test]
async fn retry_and_restart_mid_pass_keep_completed_body_steps() {
    let state = TempDir::new().unwrap();
    let service = launch_at(&state, Some(1000));
    let def = looped(json!([
        {"id":"pass","loop":{"maxIterations":1,"steps":[
            {"id":"mark","result":{"n":"{{ loop.index }}"},"outputs":record(),"next":[{"to":"hold"}]},
            {"id":"hold","waitSeconds":60,"result":{},"outputs":empty()}
        ]}}
    ]));
    let run = run_looped(&state, &def).await;
    assert_eq!(run["status"], "running", "{run}");
    let id = &run["id"];
    let mark = step(&step(&run, "pass")["iterations"][0], "mark")["attempts"].clone();
    request(&state, json!({"op":"cancel","id":id})).await;
    let retried = request(&state, json!({"op":"retry","id":id})).await["run"].clone();
    assert_eq!(retried["status"], "running", "{retried}");
    let pass = &step(&retried, "pass")["iterations"][0];
    assert_eq!(step(pass, "mark")["attempts"], mark);
    let hold = step(pass, "hold")["attempts"].as_array().unwrap();
    assert_eq!(hold.len(), 2);
    assert_eq!(hold[0]["status"], "cancelled");
    drop(service);
    let _service = launch_at(&state, Some(70_000));
    let mut client = connect(&state, json!({"op":"watch","after":0})).await;
    let done = loop {
        let frame = receive(&mut client).await;
        if frame["runs"][0]["status"] == "succeeded" {
            break frame["runs"][0].clone();
        }
    };
    let pass = &step(&done, "pass")["iterations"][0];
    assert_eq!(step(pass, "mark")["attempts"], mark);
    assert_eq!(step(pass, "hold")["attempts"][1]["status"], "succeeded");
}

#[tokio::test]
async fn a_body_gate_asks_on_every_pass_under_one_execution_review() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let mut def = looped(json!([
        {"id":"repeat","loop":{"steps":[
            {"id":"check","name":"Check","approval":"Check this pass","result":{"n":"{{ loop.index }}"},"outputs":record(),
             "next":[{"to":"repeat","when":{"ref":"loop.index","equals":1}}]}
        ]}}
    ]));
    write(&state, LOOPED, &def);
    trust(&state, LOOPED, "everyRun").await;
    let launch_op = json!({"op":"startWorkflow","source":{"file":LOOPED},"inputs":{"n":7}});
    let mut run = request(&state, launch_op.clone()).await["run"].clone();
    let mut kinds = vec![];
    while run["status"] == "paused" {
        let pending = &run["authorization"]["pending"];
        kinds.push((
            pending["kind"].clone(),
            pending["call"]["iteration"].clone(),
        ));
        run = approve(&state, &run).await;
    }
    assert_eq!(run["status"], "succeeded", "{run}");
    assert_eq!(
        kinds,
        [
            (json!("start"), Value::Null),
            (json!("gate"), json!(1)),
            (json!("gate"), json!(2))
        ]
    );
    // Presentation inside a body needs no review. Behavior does.
    trust(&state, LOOPED, "onChange").await;
    def["steps"][0]["loop"]["steps"][0]["name"] = json!("Renamed only");
    write(&state, LOOPED, &def);
    let quiet = request(&state, launch_op.clone()).await;
    assert_eq!(quiet["run"]["authorization"]["pending"]["kind"], "gate");
    def["steps"][0]["loop"]["steps"][0]["result"]["n"] = json!(5);
    write(&state, LOOPED, &def);
    let changed = request(&state, launch_op).await;
    let pending = &changed["run"]["authorization"]["pending"];
    assert_eq!(pending["kind"], "start");
    assert_eq!(
        pending["changes"][0]["path"],
        "/definition/steps/0/loop/steps/0/result/n"
    );
}

#[tokio::test]
async fn inline_loop_rules_are_enforced_with_the_step_named() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let base = || {
        looped(json!([
            {"id":"seed","result":{"n":1},"outputs":record(),"next":[{"to":"spin"}]},
            {"id":"spin","loop":{"steps":[
                {"id":"tick","result":{"n":"{{ loop.index }}"},"outputs":record(),
                 "next":[{"to":"tock","when":{"ref":"loop.index","equals":1}}]},
                {"id":"tock","result":{"n":2},"outputs":record()}
            ]},"next":[{"to":"after"}]},
            {"id":"after","result":{"n":"{{ steps.tick.outputs.n }}"},"outputs":record()}
        ]))
    };
    let valid = request(
        &state,
        json!({"op":"validateWorkflow","source":{"file":LOOPED},"definition":base()}),
    )
    .await;
    assert_eq!(valid["valid"], true, "{valid}");
    let cases: Vec<(&str, Value, &str)> = vec![
        (
            "/steps/1/loop/steps/1/next",
            json!([{"to":"after"}]),
            "Step tock.next[0].to: after is outside Loop spin. Route to spin to request another pass",
        ),
        (
            "/steps/0/next/0/to",
            json!("tick"),
            "Step seed.next[0].to: tick is inside Loop spin. Route to spin instead",
        ),
        (
            "/steps/1/loop/steps/1/id",
            json!("seed"),
            "Step seed.id: duplicate Step",
        ),
        (
            "/steps/2/result/n",
            json!("{{ steps.tock.outputs.n }}"),
            "steps.tock.outputs.n may be missing",
        ),
        (
            "/steps/1/subworkflow",
            json!({"scope":"global","file":CHILD,"inputs":{}}),
            "Step spin.subworkflow: an inline Loop declares no subworkflow",
        ),
        (
            "/steps/1/loop/until",
            json!({"ref":"loop.index","equals":2}),
            "Step spin.loop: an inline Loop has no until",
        ),
        (
            "/steps/1/outputs",
            record(),
            "Step spin.outputs: an inline Loop declares no outputs",
        ),
        (
            "/steps/1/loop/steps/1/next",
            json!([{"to":"nowhere"}]),
            "Step tock.next[0].to: unknown Step nowhere",
        ),
        (
            "/steps/1/loop/steps/1/waitSeconds",
            json!(0),
            "Step tock (/steps/1/loop/steps/1/waitSeconds)",
        ),
    ];
    for (path, value, expected) in cases {
        let mut def = base();
        let (parent, key) = path.rsplit_once('/').unwrap();
        let target = def.pointer_mut(parent).unwrap();
        match target {
            Value::Array(items) => items[key.parse::<usize>().unwrap()] = value,
            _ => target[key] = value,
        }
        let reply = request(
            &state,
            json!({"op":"validateWorkflow","source":{"file":LOOPED},"definition":def}),
        )
        .await;
        let error = reply["error"].as_str().unwrap_or_default();
        assert!(error.contains(expected), "{path}: {reply}");
    }
    // Another kind of work beside a body would run in its place.
    let branch = json!({"id":"branch","subworkflow":{"file":CHILD,"scope":"global","inputs":{}},"outputs":empty()});
    for (field, extra) in [
        (
            "command",
            json!({"command":{"argv":["true"]},"profile":"developer"}),
        ),
        (
            "agent",
            json!({"agent":{"provider":"codex","model":"m","effort":"low"},"profile":"readOnly","prompt":"Go"}),
        ),
        ("parallel", json!({"parallel":{"steps":[branch]}})),
    ] {
        let mut def = base();
        def["steps"][1]
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let reply = request(
            &state,
            json!({"op":"validateWorkflow","source":{"file":LOOPED},"definition":def}),
        )
        .await;
        let expected = format!("Step spin.{field}: an inline Loop declares no {field}");
        let error = reply["error"].as_str().unwrap_or_default();
        assert!(error.contains(&expected), "{field}: {reply}");
    }
}

#[tokio::test]
async fn body_full_access_asks_on_every_pass_unless_remembered() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let def = looped(json!([
        {"id":"repeat","loop":{"steps":[
            {"id":"wide","profile":"fullAccess","result":{"n":"{{ loop.index }}"},"outputs":record(),
             "next":[{"to":"repeat","when":{"ref":"loop.index","equals":1}}]}
        ]}}
    ]));
    let mut run = run_looped(&state, &def).await;
    let mut asked = vec![];
    while run["status"] == "paused" {
        let pending = &run["authorization"]["pending"];
        asked.push((
            pending["kind"].clone(),
            pending["call"]["iteration"].clone(),
        ));
        run = approve(&state, &run).await;
    }
    assert_eq!(run["status"], "succeeded", "{run}");
    assert_eq!(
        asked,
        [
            (json!("fullAccess"), json!(1)),
            (json!("fullAccess"), json!(2))
        ]
    );
    let next = request(
        &state,
        json!({"op":"startWorkflow","source":{"file":LOOPED},"inputs":{"n":7}}),
    )
    .await["run"]
        .clone();
    let remembered = request(&state, json!({"op":"decide","id":next["id"],"decision":next["authorization"]["pending"]["id"],"approve":true,"reason":"Remember","remember":true})).await;
    assert_eq!(remembered["run"]["status"], "succeeded", "{remembered}");
}

// Loops nested `depth` deep around one empty Data Step.
fn nested(depth: usize, leaf: Value) -> Value {
    let mut steps = json!([leaf]);
    for level in (1..=depth).rev() {
        steps = json!([{"id":format!("level{level}"),"loop":{"maxIterations":1,"steps":steps}}]);
    }
    looped(steps)
}

#[tokio::test]
async fn nesting_counts_loop_bodies_and_calls_up_to_sixteen_levels() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let data = json!({"id":"leaf","result":{},"outputs":empty()});
    let source = json!({"file":LOOPED});
    // The file and 16 Loops are 17 levels. Neither validate, save nor load admits it.
    let deep = nested(16, data.clone());
    let expected = "Step level16.loop: nesting exceeds 16 levels";
    for op in ["validateWorkflow", "saveWorkflow"] {
        let reply = request(&state, json!({"op":op,"source":source,"definition":deep})).await;
        let error = reply["error"].as_str().unwrap_or_default();
        assert!(error.contains(expected), "{op}: {reply}");
    }
    write(&state, LOOPED, &deep);
    let loaded = request(&state, json!({"op":"loadWorkflow","source":source})).await;
    assert!(
        loaded["error"]
            .as_str()
            .unwrap_or_default()
            .contains(expected),
        "{loaded}"
    );
    // A call to another file counts as a level too.
    write(&state, LEAF, &leaf());
    let call = json!({"id":"leaf","subworkflow":{"file":LEAF,"scope":"global","inputs":{"n":1}},"outputs":record()});
    let reply = request(
        &state,
        json!({"op":"validateWorkflow","source":source,"definition":nested(15, call)}),
    )
    .await;
    let error = reply["error"].as_str().unwrap_or_default();
    assert!(
        error.contains("Step leaf") && error.contains("nesting exceeds 16 levels"),
        "{reply}"
    );
    // Sixteen levels run, and Watch still reads every Run.
    let run = run_looped(&state, &nested(15, data)).await;
    assert_eq!(run["status"], "succeeded", "{run}");
    let frame = request(&state, json!({"op":"watch","after":0})).await;
    assert_eq!(frame["runs"][0]["status"], "succeeded", "{frame}");
}

// A Loop that never exits normally, or never repeats, has no such path.
// Validation merges only the paths that can run.
#[tokio::test]
async fn only_paths_a_loop_can_take_reach_later_steps() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let validate = |def: Value| {
        let state = &state;
        async move {
            request(
                state,
                json!({"op":"validateWorkflow","source":{"file":LOOPED},"definition":def}),
            )
            .await
        }
    };
    let finish = |mut def: Value, result: Value| {
        def["outputs"] = record();
        def["result"] = result;
        def
    };
    // Always repeats: only the limit fallback leaves the Loop.
    let always = looped(json!([
        {"id":"spin","loop":{"maxIterations":2,"onLimit":"fallback","fallback":"after","steps":[
            {"id":"tick","result":{"n":"{{ loop.index }}"},"outputs":record(),"next":[{"to":"spin"}]}
        ]},"next":[{"to":"done"}]},
        {"id":"done","result":{"n":5},"outputs":record()},
        {"id":"after","result":{"n":"{{ steps.tick.outputs.n }}"},"outputs":record()}
    ]));
    let def = finish(always.clone(), json!({"n":"{{ steps.after.outputs.n }}"}));
    assert_eq!(validate(def.clone()).await["valid"], true);
    let run = run_looped(&state, &def).await;
    assert_eq!(run["status"], "succeeded", "{run}");
    assert_eq!(run["outputs"], json!({"n":2}));
    // The Step behind the impossible exit gives the Workflow nothing to rely on.
    let def = finish(always, json!({"n":"{{ steps.done.outputs.n }}"}));
    let reply = validate(def).await;
    assert!(
        reply["error"]
            .as_str()
            .is_some_and(|e| e.contains("steps.done.outputs.n")),
        "{reply}"
    );
    // Never repeats: the limit fallback cannot be taken.
    let never = |result: Value| {
        looped(json!([
            {"id":"once","loop":{"maxIterations":1,"onLimit":"fallback","fallback":"report","steps":[
                {"id":"tick","result":{"n":"{{ loop.index }}"},"outputs":record(),
                 "next":[{"to":"tock","when":{"ref":"inputs.n","equals":0}}]},
                {"id":"tock","result":{"n":0},"outputs":record()}
            ]},"next":[{"to":"report"}]},
            {"id":"report","result":result,"outputs":record()}
        ]))
    };
    let def = never(json!({"n":"{{ steps.tick.outputs.n }}"}));
    assert_eq!(validate(def.clone()).await["valid"], true);
    let run = run_looped(&state, &def).await;
    assert_eq!(run["status"], "succeeded", "{run}");
    assert_eq!(outputs(&run, "report")["n"], 1);
    // A body Step skipped on a real exit still needs a guard.
    let reply = validate(never(json!({"n":"{{ steps.tock.outputs.n }}"}))).await;
    assert!(
        reply["error"]
            .as_str()
            .is_some_and(|e| e.contains("steps.tock.outputs.n may be missing")),
        "{reply}"
    );
}
