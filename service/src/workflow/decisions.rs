use super::check;
use serde_json::{Value, json};

fn graph() -> Value {
    json!({
        "version":1, "name":"Choose",
        "inputs":{"type":"object","properties":{"flag":{"type":"boolean"}}},
        "steps":[
            {"id":"choose","result":{"flag":"{{ inputs.flag ?? true }}"},
             "outputs":{"type":"object","properties":{"flag":{"type":"boolean"}},"required":["flag"]},
             "next":[{"to":"yes","when":{"ref":"inputs.flag","equals":true,"fallback":true}},{"to":"no"}]},
            {"id":"yes","result":{},"outputs":{"type":"object","properties":{}}},
            {"id":"no","result":{},"outputs":{"type":"object","properties":{}}}
        ]
    })
}

#[test]
fn every_step_requires_a_path_from_the_start() {
    let mut def = graph();
    assert!(check::graph(&def, &Default::default()).is_ok());
    def["steps"][0]["next"] = json!([{"to":"yes"}]);
    assert!(check::graph(&def, &Default::default()).is_err());
}

#[test]
fn optional_references_require_a_typed_default() {
    let mut def = graph();
    for (text, valid) in [
        ("{{ inputs.flag }}", false),
        ("{{ inputs.flag ?? false }}", true),
        ("{{ inputs.flag ?? 0 }}", false),
        ("{{ inputs.unknown ?? false }}", false),
    ] {
        def["steps"][0]["result"]["flag"] = json!(text);
        assert_eq!(
            check::graph(&def, &Default::default()).is_ok(),
            valid,
            "{text}"
        );
    }
    def["steps"][0]["result"]["flag"] = json!("{{ inputs.flag ?? false }}");
    def["steps"][0]["outputs"]["properties"]["flag"]["type"] = json!("string");
    assert!(check::graph(&def, &Default::default()).is_err());
}

fn start(db: &rusqlite::Connection, definition: Value, inputs: Value) -> (crate::Run, Vec<Value>) {
    let snapshot = super::Snapshot {
        source: agent_graph_api::Source {
            project: None,
            file: "choice.workflow.json".into(),
        },
        definition,
        inputs,
        revision: String::new(),
        files: Default::default(),
        children: Default::default(),
    };
    snapshot.validate_inputs(&snapshot.inputs).unwrap();
    check::graph(&snapshot.definition, &snapshot.files).unwrap();
    let auth = crate::approval::Authorization::new(
        &snapshot,
        Default::default(),
        &crate::authority::Actor::Agent("test".into()),
    );
    crate::Run::workflow(db, 1, "fixture".into(), 100, snapshot, None, auth)
}

#[test]
fn explicit_false_beats_route_and_result_defaults() {
    let db = rusqlite::Connection::open_in_memory().unwrap();
    for (inputs, flag, used, to) in [
        (json!({}), true, true, "yes"),
        (json!({"flag":false}), false, false, "no"),
        (json!({"flag":true}), true, false, "yes"),
    ] {
        let (run, events) = start(&db, graph(), inputs);
        let route = events.iter().find(|e| e["kind"] == "routed").unwrap();
        assert_eq!(route["to"], to);
        assert_eq!(route["conditions"][0]["usedFallback"], used);
        assert_eq!(route["conditions"][0]["value"], flag);
        assert_eq!(
            json!(run)["steps"][0]["attempts"][0]["outputs"]["flag"],
            flag
        );
    }
}

#[test]
fn retry_budget_counts_retries_and_waits_for_the_deadline() {
    let db = rusqlite::Connection::open_in_memory().unwrap();
    for limit in [0, 1, 2] {
        let mut def = graph();
        def["steps"][0]["result"] = json!({});
        def["steps"][0]["recovery"] = json!({"invalidOutput":{
            "maxRetries":limit, "delaySeconds":2, "fallback":"no"
        }});
        let (mut run, mut events) = start(&db, def, json!({}));
        for deadline in [2100, 4100].into_iter().take(limit) {
            assert_eq!(run.due(), Some(deadline));
            assert!(run.complete_wait(&db, deadline - 1).is_empty());
            events.extend(run.complete_wait(&db, deadline));
        }
        assert_eq!(run.due(), None);
        let state = json!(run);
        assert_eq!(state["status"], "succeeded");
        assert_eq!(
            state["steps"][0]["attempts"].as_array().unwrap().len(),
            limit + 1
        );
        assert_eq!(state["steps"][1]["attempts"], json!([]));
        assert_eq!(state["steps"][2]["attempts"][0]["status"], "succeeded");
        assert_eq!(
            events
                .iter()
                .filter(|e| e["kind"] == "retryScheduled")
                .count(),
            limit
        );
    }
}

#[test]
fn approval_ignores_nested_presentation_but_retains_executable_names() {
    use crate::approval::logic;
    let original = json!({"steps":[{"id":"fix","loop":{"steps":[
        {"id":"write","name":"Write","result":{"name":"branch","layout":0}}
    ]}}]});
    let mut edit = original.clone();
    let step = &mut edit["steps"][0]["loop"]["steps"][0];
    step["position"] = json!({"x":0,"y":1});
    step["name"] = json!("Moved");
    assert_eq!(logic(edit.clone()), logic(original.clone()));
    for key in ["name", "layout"] {
        let mut change = edit.clone();
        change["steps"][0]["loop"]["steps"][0]["result"][key] = json!("changed");
        assert_ne!(logic(change), logic(original.clone()));
    }
}

#[test]
fn cleanup_requires_exact_broker_merge_evidence() {
    use crate::Run;
    let mut state = json!(Run::start(1, "fixture".into(), 100, 1));
    let attempt = &mut state["steps"][0]["attempts"][0];
    attempt["status"] = json!("succeeded");
    attempt["resources"] = json!({"action":"merge","repository":"owner/project",
        "head":"tested","reviewedHead":"tested","target":"main"});
    attempt["external"] = json!({"kind":"journal","action":"execute"});
    attempt["outputs"] = json!({"repository":"owner/project","head":"tested",
        "target":"main","status":"merged","mergeRevision":"merged-head"});
    let saved = |row| serde_json::from_value::<Run>(row).unwrap();
    let run = saved(state.clone());
    assert!(run.verified_merge("tested", "main"));
    assert!(!run.verified_merge("older", "main"));
    assert!(!run.verified_merge("tested", "release"));
    for (path, wrong) in [
        ("/resources/reviewedHead", "older"),
        ("/outputs/head", "older"),
        ("/outputs/target", "release"),
        ("/outputs/repository", "other/project"),
        ("/outputs/status", "open"),
        ("/external/kind", "command"),
        ("/status", "failed"),
    ] {
        let mut stale = state.clone();
        *stale["steps"][0]["attempts"][0].pointer_mut(path).unwrap() = json!(wrong);
        assert!(!saved(stale).verified_merge("tested", "main"));
    }
}
