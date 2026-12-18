mod common;
use common::*;
use serde_json::{Value, json};
use std::fs;
use tempfile::TempDir;

fn record() -> Value {
    json!({"type":"object","properties":{"n":{"type":"integer"}},"required":["n"]})
}
fn write(state: &TempDir, file: &str, def: &Value) {
    let dir = state.path().join("agent-graph/workflows");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(file), def.to_string()).unwrap();
}
async fn trust(state: &TempDir, file: &str, trust: &str) {
    let reply = request(
        state,
        json!({"op":"setTrust","source":{"file":file},"trust":trust}),
    )
    .await;
    assert_eq!(reply["trust"], trust);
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
    let service = launch(&state);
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
    // The pause and its extension survive a restart.
    drop(service);
    let _service = launch(&state);
    let id = &paused["id"];
    assert!(request(&state, json!({"op":"resume","id":id})).await["error"].is_string());
    let extend = json!({"op":"extendLoop","id":id,"decision":paused["loopPause"]["id"],"additional":1,"reason":"One more"});
    let extended = request(&state, extend.clone()).await;
    let again = &extended["run"];
    assert_eq!(again["status"], "paused", "{extended}");
    assert_eq!(again["loopPause"]["limit"], 3);
    assert_ne!(again["loopPause"]["id"], paused["loopPause"]["id"]);
    assert_eq!(
        step(again, "spin")["iterations"].as_array().unwrap().len(),
        3
    );
    assert_eq!(again["snapshot"], paused["snapshot"]);
    assert!(request(&state, extend).await["error"].is_string());
    let extension = &events(&state, "loopExtended").await[0];
    assert_eq!(extension["limit"], json!(3));
    assert_eq!(extension["reason"], "One more");
    assert_eq!(extension["actor"], "local user");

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
            "/steps/1/loop/until",
            json!({"ref":"loop.index","equals":2}),
            "Step spin.loop: a Loop has no until. Put its Steps in loop.steps and route back to spin",
        ),
        (
            "/steps/1/outputs",
            record(),
            "Step spin.outputs: a Loop declares no outputs",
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
    let branch = json!({"id":"branch","result":{},"outputs":empty()});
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
        let error = reply["error"].as_str().unwrap_or_default();
        assert!(
            error.contains("Step spin: a Step does one kind of work. Keep one of")
                && error.contains(field),
            "{field}: {reply}"
        );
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
async fn nesting_counts_loop_bodies_up_to_sixteen_levels() {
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

// A file written before Workflows stopped calling each other names the Step to inline.
#[tokio::test]
async fn a_call_to_another_workflow_is_rejected_with_the_step_named() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let call = json!({"file":"other.workflow.json","scope":"global","inputs":{}});
    let path = |step: Value| json!({"concurrency":1,"branches":[{"id":"a","steps":[step]}]});
    let results =
        json!({"type":"object","properties":{"results":{"type":"array"}},"required":["results"]});
    for (step, expected) in [
        (
            json!({"id":"work","subworkflow":call,"outputs":record()}),
            "Step work.subworkflow: a Workflow cannot call another Workflow. Inline its Steps.",
        ),
        (
            json!({"id":"fan","parallel":path(json!({"id":"inner","subworkflow":call,"outputs":empty()})),"outputs":results}),
            "Step inner.subworkflow: a Workflow cannot call another Workflow. Inline its Steps.",
        ),
        (
            json!({"id":"spin","loop":{"steps":[{"id":"deep","subworkflow":call,"outputs":record()}]}}),
            "Step deep.subworkflow: a Workflow cannot call another Workflow. Inline its Steps.",
        ),
    ] {
        let reply = request(
            &state,
            json!({"op":"validateWorkflow","source":{"file":LOOPED},"definition":looped(json!([step]))}),
        )
        .await;
        assert_eq!(reply["error"], expected, "{reply}");
    }
}

// Combined scenarios carried over from called Workflows to Loop bodies.
fn returning(steps: Value, result: &str) -> Value {
    let mut def = looped(steps);
    def["outputs"] = record();
    def["result"] = json!({ "n": result });
    def
}

#[tokio::test]
async fn resuming_parallel_work_in_a_loop_body_admits_ready_paths_while_a_peer_still_runs() {
    let state = TempDir::new().unwrap();
    let service = launch_at(&state, Some(0));
    let wait = |seconds: u64| json!([{"id":"wait","outputs":record(),"result":{"n":1},"waitSeconds":seconds}]);
    let outputs = json!({"type":"object","properties":{"results":{"type":"array","items":{
        "type":"object","properties":{"id":{"type":"string"},"outputs":{"type":"object"}},"required":["id","outputs"]
    }}},"required":["results"]});
    let def = looped(json!([
        {"id":"pass","loop":{"maxIterations":1,"steps":[
            {"id":"fan","outputs":outputs,"parallel":{"concurrency":2,"branches":[
                {"id":"long","steps":wait(5)},{"id":"short","steps":wait(1)},{"id":"third","steps":wait(2)}
            ]},"next":[{"to":"work"}]},
            {"id":"work","result":{"n":"{{ inputs.n }}"},"outputs":record()}
        ]}}
    ]));
    let run = run_looped(&state, &def).await;
    let id = &run["id"];
    request(&state, json!({"op":"pause","id":id})).await;
    drop(service);
    let _service = launch_at(&state, Some(1000));
    let reply = request(&state, json!({"op":"resume","id":id})).await;
    let pass = &step(&reply["run"], "pass")["iterations"][0];
    let branches = &step(pass, "fan")["parallel"]["branches"];
    assert_eq!(branches[0]["status"], "running", "{reply}");
    assert_eq!(branches[1]["status"], "succeeded");
    assert_eq!(branches[2]["status"], "running");
}

#[tokio::test]
async fn a_body_result_uses_its_typed_fallback_when_the_pass_skips_the_step() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let def = |fallback: &str| {
        returning(
            json!([
                {"id":"pass","loop":{"maxIterations":1,"steps":[
                    {"id":"work","result":{"n":"{{ inputs.n }}"},"outputs":record(),
                     "next":[{"to":"review","when":{"ref":"inputs.n","equals":1}}]},
                    {"id":"review","outputs":record(),"result":{"n":2}}
                ]},"next":[{"to":"report"}]},
                {"id":"report","outputs":record(),"result":{"n":format!("{{{{ steps.review.outputs.n{fallback} }}}}")}}
            ]),
            "{{ steps.report.outputs.n }}",
        )
    };
    let run = run_looped(&state, &def(" ?? 0")).await;
    assert_eq!(run["status"], "succeeded", "{run}");
    assert_eq!(run["outputs"]["n"], 0, "{run}");
    // Without a fallback, or with one of the wrong type, the reference to a
    // body Step the pass can skip is rejected before the Run starts.
    for (fallback, expected) in [
        ("", "steps.review.outputs.n may be missing"),
        (" ?? \"zero\"", "Incompatible fallback"),
    ] {
        write(&state, LOOPED, &def(fallback));
        let reply = request(
            &state,
            json!({"op":"startWorkflow","source":{"file":LOOPED},"inputs":{"n":7}}),
        )
        .await;
        let error = reply["error"].as_str().unwrap_or_default();
        assert!(error.contains(expected), "{fallback}: {reply}");
    }
}

#[tokio::test]
async fn a_body_override_can_choose_local_data_but_cannot_change_the_gate_or_return_value() {
    let state = TempDir::new().unwrap();
    let service = launch_at(&state, Some(1000));
    let def = |result: &str| {
        returning(
            json!([
                {"id":"pass","loop":{"maxIterations":1,"steps":[
                    {"id":"choose","waitSeconds":2,"outputs":record(),"result":{"n":1},
                     "next":[{"to":"left","when":{"ref":"steps.choose.outputs.n","equals":1}},{"to":"right"}]},
                    {"id":"left","outputs":record(),"result":{"n":1},"next":[{"to":"work"}]},
                    {"id":"right","outputs":record(),"result":{"n":"{{ steps.choose.outputs.n }}"},"next":[{"to":"work"}]},
                    {"id":"work","approval":"Verify independently","outputs":record(),"result":{"n":"{{ inputs.n }}"}}
                ]}}
            ]),
            result,
        )
    };
    let path = |iteration: i64| json!([{"file":LOOPED,"iteration":iteration,"stepId":"choose","attempt":1}]);
    let change = |id: &Value, iteration: i64| {
        json!({"op":"overrideStep","id":id,"stepId":"choose","attempt":1,"reason":"Use alternate display",
            "branch":"right","outputs":{"n":8},"callPath":path(iteration)})
    };
    // The return value reads a Step the override would reach.
    let run = run_looped(&state, &def("{{ steps.right.outputs.n ?? 0 }}")).await;
    request(&state, json!({"op":"pause","id":run["id"]})).await;
    let refused = request(&state, change(&run["id"], 1)).await;
    let error = refused["error"].as_str().unwrap_or_default();
    assert!(error.contains("protected or external Step"), "{refused}");
    request(&state, json!({"op":"cancel","id":run["id"]})).await;

    let run = run_looped(&state, &def("{{ steps.work.outputs.n }}")).await;
    let id = &run["id"];
    request(&state, json!({"op":"pause","id":id})).await;
    // A stale call path is refused.
    let stale = request(&state, change(id, 2)).await;
    assert!(stale["error"].is_string(), "{stale}");
    let adjusted = request(&state, change(id, 1)).await;
    assert_eq!(adjusted["run"]["status"], "paused", "{adjusted}");
    drop(service);
    let _service = launch_at(&state, Some(5000));
    let reply = request(&state, json!({"op":"resume","id":id})).await;
    let gate = &reply["run"];
    assert_eq!(gate["authorization"]["pending"]["kind"], "gate", "{reply}");
    let pass = &step(gate, "pass")["iterations"][0];
    assert_eq!(outputs(pass, "right")["n"], 8);
    let finished = approve(&state, gate).await;
    assert_eq!(finished["status"], "succeeded", "{finished}");
    assert_eq!(finished["outputs"]["n"], 7);
}
