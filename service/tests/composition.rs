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
