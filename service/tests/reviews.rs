#[allow(dead_code)]
mod common;
use common::*;
use serde_json::{Value, json};
use std::{fs, path::Path};
use tempfile::TempDir;

struct Fixture {
    state: TempDir,
    repo: TempDir,
    base: String,
    head: String,
    service: Service,
}
impl Fixture {
    fn launch(state: &TempDir, at: i64) -> Service {
        launch_configured(state, None, true, |cmd| {
            cmd.env_clear()
                .env("PATH", "/usr/bin:/bin")
                .env("AGENT_GRAPH_TEST_PROVIDER", "1")
                .env("AGENT_GRAPH_TEST_NOW_MS", at.to_string());
        })
    }
    async fn new() -> Self {
        let state = TempDir::new().unwrap();
        let service = Self::launch(&state, 1000);
        let repo = TempDir::new().unwrap();
        let p = repo.path();
        git(p, &["init", "-b", "main", "--template="]);
        git(p, &["commit", "--allow-empty", "-m", "base"]);
        let base = git(p, &["rev-parse", "HEAD"]);
        fs::write(p.join("export"), "key without user\n").unwrap();
        git(p, &["add", "export"]);
        git(p, &["commit", "-m", "candidate"]);
        let head = git(p, &["rev-parse", "HEAD"]);
        fs::write(p.join("export"), "uncommitted").unwrap();
        request(&state, json!({"op":"registerProject","path":p})).await;
        let mut def: Value = serde_json::from_str(
            &fs::read_to_string(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../examples/multi-agent-review.workflow.json"
            ))
            .unwrap(),
        )
        .unwrap();
        let save=request(&state,json!({"op":"saveWorkflow","source":{"project":p,"file":"review.workflow.json"},"definition":def})).await;
        assert!(save["revision"].is_string(), "{save}");
        // The example lists its reviewers. These tests vary the strategy and
        // reviewers, so their copy reads both from inputs.
        let reviewer = json!({"type":"object","properties":{
            "id":{"type":"string","pattern":"^[a-zA-Z_][a-zA-Z0-9_-]*$"},"area":{"type":"string","pattern":"\\S"},
            "provider":{"type":"string","pattern":"\\S"},"model":{"type":"string","pattern":"\\S"},"effort":{"type":"string","pattern":"\\S"}},
            "required":["id","area","provider","model","effort"],"additionalProperties":false});
        def["inputs"]["properties"]["reviewers"] =
            json!({"type":"array","items":reviewer,"minItems":2,"maxItems":3});
        def["inputs"]["properties"]["strategy"] = json!({"type":"string","enum":
            ["unanimous","specialized","sequential","adjudicated","sequentialAdjudicated"]});
        def["inputs"]["required"] = json!(["repository", "base", "head", "reviewers", "strategy"]);
        def["steps"][0]["review"]["reviewers"] = json!("{{ inputs.reviewers }}");
        def["steps"][0]["review"]["strategy"] = json!("{{ inputs.strategy }}");
        // One pass of an inline Loop keeps the review one level down, as a delivery pass does.
        let caller = json!({"version":1,"name":"Delivery","inputs":def["inputs"],"steps":[{"id":"assess","loop":{"maxIterations":1,"steps":def["steps"]}}],"outputs":def["outputs"],"result":def["result"]});
        let save=request(&state,json!({"op":"saveWorkflow","source":{"project":p,"file":"parent.workflow.json"},"definition":caller})).await;
        assert!(save["revision"].is_string(), "{save}");
        Self {
            state,
            repo,
            base,
            head,
            service,
        }
    }
    async fn start(&self, strategy: &str) -> Client {
        let mut reviewers = vec![];
        for (id, area) in [("one", "Data isolation"), ("two", "Concurrency")] {
            reviewers.push(json!({"id":id,"area":area,"provider":"scripted","model":"fixture","effort":"high"}));
        }
        if matches!(strategy, "adjudicated" | "sequentialAdjudicated") {
            reviewers.push(json!({"id":"judge","area":"Dispute resolution","provider":"scripted","model":"fixture","effort":"high"}));
        }
        self.start_with(strategy, reviewers).await
    }
    async fn start_with(&self, strategy: &str, reviewers: Vec<Value>) -> Client {
        let inputs = json!({"repository":self.repo.path(),"base":self.base,"head":self.head,"strategy":strategy,"reviewers":reviewers});
        let mut r=request(&self.state,json!({"op":"startWorkflow","source":{"project":self.repo.path(),"file":"parent.workflow.json"},"inputs":inputs})).await;
        while let Some(decision) = r["run"]["authorization"]["pending"]["id"].as_str() {
            r=request(&self.state,json!({"op":"decide","id":r["run"]["id"],"decision":decision,"approve":true,"reason":"fixture"})).await;
        }
        assert_eq!(r["run"]["status"], "running", "{r}");
        connect(&self.state, json!({"op":"watch","after":0})).await
    }
    async fn reply(&self, msg: &Value, i: usize, text: &str) {
        let turn = &round(msg)["reviewers"][i]["session"]["turn"];
        let reply=request(&self.state,json!({"op":"sessionAction","id":msg["runs"][0]["id"],"turn":turn,"action":"reply","text":text})).await;
        assert!(reply["run"].is_object(), "{reply}");
    }
}
fn round(msg: &Value) -> &Value {
    &msg["runs"][0]["steps"][0]["iterations"][0]["steps"][0]["attempts"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()["resources"]["round"]
}
async fn until(client: &mut Client, ready: impl Fn(&Value) -> bool) -> Value {
    loop {
        let msg = receive(client).await;
        if ready(&msg) {
            return msg;
        }
        assert!(msg["runs"][0]["finishedAt"].is_null(), "{msg}");
    }
}
fn waiting(msg: &Value, i: usize) -> bool {
    round(msg)["reviewers"][i]["session"]["request"] == "Verdict?"
}
fn finished(msg: &Value) -> bool {
    !msg["runs"][0]["finishedAt"].is_null()
}
fn mixed_reviewers() -> Vec<Value> {
    vec![
        json!({"id":"one","area":"Data isolation","provider":"scripted","model":"fixture","effort":"high"}),
        json!({"id":"two","area":"Concurrency","provider":"scripted-claude","model":"fixture","effort":"high"}),
    ]
}

#[tokio::test]
async fn codex_and_claude_review_the_same_pinned_revision() {
    let f = Fixture::new().await;
    let mut c = f.start_with("specialized", mixed_reviewers()).await;
    let both = until(&mut c, |m| waiting(m, 0) && waiting(m, 1)).await;
    f.reply(&both, 1, "approve concurrency").await;
    let partial = until(&mut c, |m| {
        waiting(m, 0) && round(m)["reviewers"][1]["report"].is_object()
    })
    .await;
    let r = round(&partial);
    let rows = &r["reviewers"];
    assert_ne!(rows[0]["session"]["id"], rows[1]["session"]["id"]);
    for (i, provider) in ["scripted", "scripted-claude"].into_iter().enumerate() {
        let row = &rows[i];
        assert_eq!(row["session"]["provider"], provider);
        assert_eq!(row["session"]["model"], "fixture");
        assert_eq!(row["session"]["effort"], "high");
        assert!(
            row["prompt"]
                .as_str()
                .unwrap()
                .contains(r["diff"].as_str().unwrap())
        );
    }
    assert_eq!(rows[1]["report"]["verdict"], "approve");
    assert!(partial["runs"][0]["outputs"].is_null());
    f.reply(&partial, 0, "requestChanges").await;
    let done = until(&mut c, finished).await;
    let out = &done["runs"][0]["outputs"];
    assert_eq!(out["verdict"], "requestChanges");
    assert_eq!(out["reviewedHead"], f.head);
    assert_eq!(out["findings"][0]["reviewer"], "one");
    for (i, id) in ["one", "two"].into_iter().enumerate() {
        let report = &out["reports"][i];
        assert_eq!(report["reviewer"], id);
        assert_eq!(report["base"], f.base);
        assert_eq!(report["head"], f.head);
    }
}

#[tokio::test]
async fn unsupported_review_assignment_never_substitutes_another_session() {
    for (field, value) in [
        ("model", "Fixture"),
        ("effort", "low"),
        ("provider", "unavailable"),
    ] {
        let f = Fixture::new().await;
        let mut reviewers = mixed_reviewers();
        reviewers[0]["id"] = json!("autoA");
        reviewers[1][field] = json!(value);
        let mut c = f.start_with("specialized", reviewers).await;
        let done = until(&mut c, finished).await;
        assert_eq!(done["runs"][0]["status"], "failed");
        let rows = &round(&done)["reviewers"];
        assert_eq!(rows[0]["report"]["head"], f.head);
        assert_eq!(rows[1][field], value);
        assert!(rows[1]["session"].is_null());
        assert!(rows[1]["report"].is_null());
        assert!(
            rows[1]["error"]
                .as_str()
                .unwrap()
                .contains(if field == "provider" {
                    "Provider unavailable"
                } else {
                    "Unsupported model or effort"
                })
        );
        assert!(done["runs"][0]["outputs"].is_null());
    }
}

#[tokio::test]
async fn overlapping_fresh_read_only_sessions_return_attributed_split_decision() {
    let f = Fixture::new().await;
    let mut c = f.start("specialized").await;
    let both = until(&mut c, |m| waiting(m, 0) && waiting(m, 1)).await;
    let r = round(&both);
    assert_ne!(
        r["reviewers"][0]["session"]["id"],
        r["reviewers"][1]["session"]["id"]
    );
    assert!(r["diff"].as_str().unwrap().contains("+key without user"));
    assert!(!r["diff"].as_str().unwrap().contains("uncommitted"));
    for i in 0..2 {
        let prompt = r["reviewers"][i]["prompt"].as_str().unwrap();
        assert!(
            prompt.contains(r["diff"].as_str().unwrap()),
            "Same pinned diff in each Prompt"
        );
        assert!(!prompt.contains("Checked Concurrency"));
    }
    f.reply(&both, 1, "approve").await;
    let partial = until(&mut c, |m| {
        round(m)["reviewers"][1]["report"]["verdict"] == "approve"
    })
    .await;
    assert!(waiting(&partial, 0));
    f.reply(&partial, 0, "requestChanges").await;
    let done = until(&mut c, finished).await;
    let out = &done["runs"][0]["outputs"];
    assert_eq!(out["verdict"], "requestChanges", "{done}");
    assert_eq!(out["reviewedHead"], f.head);
    assert_eq!(out["findings"][0]["reviewer"], "one");
    assert_eq!(out["findings"][0]["evidence"], "Missing user ID");
    assert_eq!(out["reports"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn recovery_keeps_only_valid_reports_for_the_same_revision() {
    let mut f = Fixture::new().await;
    let mut c = f.start("unanimous").await;
    let both = until(&mut c, |m| waiting(m, 0) && waiting(m, 1)).await;
    let original = &round(&both)["reviewers"][0]["session"]["id"];
    f.reply(&both, 0, "approve").await;
    f.reply(&both, 1, "stale").await;
    let scheduled = until(&mut c, |m| {
        m["runs"][0]["steps"][0]["iterations"][0]["retryAt"] == 2000
    })
    .await;
    assert!(round(&scheduled)["reviewers"][1]["report"].is_null());
    assert!(scheduled["runs"][0]["outputs"].is_null());
    drop(f.service);
    f.service = Fixture::launch(&f.state, 2000);
    let mut c = connect(&f.state, json!({"op":"watch","after":0})).await;
    let mut current = until(&mut c, |m| waiting(m, 1)).await;
    let reviewers = &round(&current)["reviewers"];
    assert_eq!(reviewers[0], round(&scheduled)["reviewers"][0]);
    assert_ne!(
        reviewers[1]["session"]["id"],
        round(&both)["reviewers"][1]["session"]["id"]
    );
    assert!(
        reviewers[1]["prompt"]
            .as_str()
            .unwrap()
            .contains("Correct the previous result")
    );
    for invalid in [
        "stale",
        "wrongIdentity",
        "emptyEvidence",
        "noFindings",
        "missing",
        "malformed",
    ] {
        f.reply(&current, 1, invalid).await;
        let failed = until(&mut c, finished).await;
        assert_eq!(failed["runs"][0]["status"], "failed", "{invalid}");
        let attempts = &failed["runs"][0]["steps"][0]["iterations"][0]["steps"][0]["attempts"];
        assert_eq!(
            attempts.as_array().unwrap().last().unwrap()["recovery"]["category"],
            "invalidOutput",
            "{invalid}"
        );
        assert!(round(&failed)["reviewers"][1]["report"].is_null());
        assert!(round(&failed)["reviewers"][1]["error"].is_string());
        assert!(
            failed["runs"][0]["steps"][0]["attempts"]
                .as_array()
                .unwrap()
                .last()
                .unwrap()["outputs"]
                .is_null()
        );
        let retry = request(&f.state, json!({"op":"retry","id":1})).await;
        assert_eq!(retry["run"]["status"], "running", "{retry}");
        current = until(&mut c, |m| waiting(m, 1)).await;
        assert_eq!(&round(&current)["reviewers"][0]["session"]["id"], original);
        assert_eq!(
            round(&current)["reviewers"][0]["report"]["verdict"],
            "approve"
        );
    }
    f.reply(&current, 1, "approve").await;
    let done = until(&mut c, finished).await;
    assert_eq!(done["runs"][0]["status"], "succeeded");
}

#[tokio::test]
async fn sequential_critique_sees_first_report_and_unanimity_keeps_disagreement() {
    let f = Fixture::new().await;
    let mut c = f.start("sequential").await;
    let first = until(&mut c, |m| waiting(m, 0)).await;
    assert!(round(&first)["reviewers"][1]["prompt"].is_null());
    f.reply(&first, 0, "requestChanges").await;
    let second = until(&mut c, |m| waiting(m, 1)).await;
    assert!(
        round(&second)["reviewers"][1]["prompt"]
            .as_str()
            .unwrap()
            .contains("Missing user ID")
    );
    f.reply(&second, 1, "approve").await;
    let done = until(&mut c, finished).await;
    let out = &done["runs"][0]["outputs"];
    assert_eq!(out["verdict"], "requestChanges");
    assert_eq!(
        out["reports"][1]["critique"],
        "I disagree with the first report"
    );
}

#[tokio::test]
async fn adjudicator_gets_both_reports_and_must_explain_the_decision() {
    let f = Fixture::new().await;
    let mut c = f.start("adjudicated").await;
    let both = until(&mut c, |m| waiting(m, 0) && waiting(m, 1)).await;
    assert!(round(&both)["reviewers"][2]["prompt"].is_null());
    f.reply(&both, 0, "requestChanges").await;
    f.reply(&both, 1, "approve").await;
    let judge = until(&mut c, |m| waiting(m, 2)).await;
    let prompt = round(&judge)["reviewers"][2]["prompt"].as_str().unwrap();
    assert!(prompt.contains("Missing user ID") && prompt.contains("Checked Concurrency"));
    f.reply(&judge, 2, "approve").await;
    let done = until(&mut c, finished).await;
    let out = &done["runs"][0]["outputs"];
    assert_eq!(out["verdict"], "approve", "{out}");
    assert_eq!(
        out["rationale"],
        "Dismissed the first finding because the caller scopes the key"
    );
    assert_eq!(out["reports"][0]["verdict"], "requestChanges");
    assert_eq!(out["reports"][2]["reviewer"], "judge");
}
#[tokio::test]
async fn moving_candidate_during_review_blocks_approval_and_new_head_needs_fresh_sessions() {
    let mut f = Fixture::new().await;
    let mut c = f.start("unanimous").await;
    let first = until(&mut c, |m| waiting(m, 0) && waiting(m, 1)).await;
    f.reply(&first, 0, "approve").await;
    let partial = until(&mut c, |m| round(m)["reviewers"][0]["report"].is_object()).await;
    let path = Path::new(partial["runs"][0]["workspace"]["path"].as_str().unwrap());
    git(path, &["commit", "--allow-empty", "-m", "replacement"]);
    f.reply(&partial, 1, "approve").await;
    let stale = until(&mut c, finished).await;
    assert_eq!(stale["runs"][0]["status"], "failed");
    assert!(stale["runs"][0]["outputs"].is_null());
    git(
        f.repo.path(),
        &["commit", "--allow-empty", "-m", "replacement"],
    );
    f.head = git(f.repo.path(), &["rev-parse", "HEAD"]);
    let mut c = f.start("unanimous").await;
    let fresh = until(&mut c, |m| waiting(m, 0) && waiting(m, 1)).await;
    assert_eq!(round(&fresh)["head"], f.head);
    for i in 0..2 {
        assert!(round(&fresh)["reviewers"][i]["report"].is_null());
        assert_ne!(
            round(&fresh)["reviewers"][i]["session"]["id"],
            round(&first)["reviewers"][i]["session"]["id"]
        );
        f.reply(&fresh, i, "approve").await;
    }
    let done = until(&mut c, finished).await;
    assert_eq!(done["runs"][0]["outputs"]["approved"], true);
}

#[tokio::test]
async fn adjudication_after_critique_preserves_both_reports_across_restart() {
    let f = Fixture::new().await;
    let mut c = f.start("sequentialAdjudicated").await;
    let first = until(&mut c, |m| waiting(m, 0)).await;
    f.reply(&first, 0, "requestChanges").await;
    let second = until(&mut c, |m| waiting(m, 1)).await;
    f.reply(&second, 1, "approve").await;
    let interrupted = until(&mut c, |m| waiting(m, 2)).await;
    let prior = &round(&interrupted)["reviewers"];
    assert!(
        prior[2]["prompt"]
            .as_str()
            .unwrap()
            .contains("I disagree with the first report")
    );
    drop(f.service);
    let _service = Fixture::launch(&f.state, 2000);
    let retry = request(&f.state, json!({"op":"retry","id":1})).await;
    assert_eq!(retry["run"]["status"], "running", "{retry}");
    let mut c = connect(&f.state, json!({"op":"watch","after":0})).await;
    let recovered = until(&mut c, |m| waiting(m, 2)).await;
    let rows = &round(&recovered)["reviewers"];
    assert_eq!(rows[0], prior[0]);
    assert_eq!(rows[1], prior[1]);
    assert_ne!(rows[2]["session"]["id"], prior[2]["session"]["id"]);
    let reply=request(&f.state,json!({"op":"sessionAction","id":1,"turn":rows[2]["session"]["turn"],"action":"reply","text":"approve"})).await;
    assert!(reply["run"].is_object());
    assert_eq!(
        until(&mut c, finished).await["runs"][0]["status"],
        "succeeded"
    );
}

#[tokio::test]
async fn invalid_sibling_cannot_bypass_reviewer_rate_limit() {
    let mut f = Fixture::new().await;
    let mut c = f.start("unanimous").await;
    let both = until(&mut c, |m| waiting(m, 0) && waiting(m, 1)).await;
    f.reply(&both, 0, "malformed").await;
    f.reply(&both, 1, "quota").await;
    let pending = until(&mut c, |m| {
        m["runs"][0]["steps"][0]["iterations"][0]["retryAt"].is_number()
    })
    .await;
    let call = &pending["runs"][0]["steps"][0]["iterations"][0];
    assert_eq!(call["retryAt"], 2_000_000_000_000_i64);
    assert!(call["steps"][0]["attempts"][0]["outputs"].is_null());
    assert!(
        round(&pending)["reviewers"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["report"].is_null())
    );
    drop(f.service);
    f.service = Fixture::launch(&f.state, 2_000_000_000_000);
    let mut c = connect(&f.state, json!({"op":"watch","after":0})).await;
    let retry = until(&mut c, |m| waiting(m, 0) && waiting(m, 1)).await;
    for i in 0..2 {
        let row = &round(&retry)["reviewers"][i];
        assert_ne!(
            row["session"]["id"],
            round(&both)["reviewers"][i]["session"]["id"]
        );
        assert_eq!(
            row["prompt"]
                .as_str()
                .unwrap()
                .contains("Correct the previous result"),
            i == 0
        );
        f.reply(&retry, i, "approve").await;
    }
    assert_eq!(
        until(&mut c, finished).await["runs"][0]["status"],
        "succeeded"
    );
}

#[tokio::test]
async fn restart_cannot_complete_a_partial_review_after_head_moves() {
    let mut f = Fixture::new().await;
    let mut c = f.start("unanimous").await;
    let both = until(&mut c, |m| waiting(m, 0) && waiting(m, 1)).await;
    f.reply(&both, 0, "approve").await;
    let partial = until(&mut c, |m| round(m)["reviewers"][0]["report"].is_object()).await;
    drop(f.service);
    let path = Path::new(partial["runs"][0]["workspace"]["path"].as_str().unwrap());
    git(path, &["commit", "--allow-empty", "-m", "replacement"]);
    f.service = Fixture::launch(&f.state, 2000);
    let interrupted = request(&f.state, json!({"op":"watch","after":0})).await;
    assert_eq!(interrupted["runs"][0]["status"], "failed");
    assert_eq!(
        round(&interrupted)["reviewers"][0]["report"]["head"],
        f.head
    );
    assert!(round(&interrupted)["reviewers"][1]["report"].is_null());
    let retry = request(&f.state, json!({"op":"retry","id":1})).await;
    assert_eq!(retry["run"]["status"], "running");
    let mut c = connect(&f.state, json!({"op":"watch","after":0})).await;
    let done = until(&mut c, finished).await;
    assert_eq!(done["runs"][0]["status"], "failed");
    assert!(done["runs"][0]["steps"][0]["attempts"][1]["outputs"].is_null());
    let history = request(&f.state, json!({"op":"watch","after":0})).await;
    let events = history["events"].as_array().unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|e| e["kind"] == "reviewerStarted")
            .count(),
        2
    );
    assert!(
        events
            .iter()
            .all(|e| e["kind"] != "reviewFinished" || e["result"].is_null())
    );
}

#[tokio::test]
async fn reviewer_sign_in_does_not_clear_another_reviewers_quota_reset() {
    for mixed in [false, true] {
        let f = Fixture::new().await;
        let mut c = if mixed {
            f.start_with("specialized", mixed_reviewers()).await
        } else {
            f.start("unanimous").await
        };
        let both = until(&mut c, |m| waiting(m, 0) && waiting(m, 1)).await;
        f.reply(&both, 0, "quota").await;
        f.reply(&both, 1, "expired").await;
        let paused = until(&mut c, |m| m["runs"][0]["status"] == "paused").await;
        assert!(paused["runs"][0]["outputs"].is_null());
        let resumed = request(&f.state, json!({"op":"resume","id":1})).await;
        assert_eq!(resumed["run"]["status"], "running");
        let pending = until(&mut c, |m| {
            m["runs"][0]["steps"][0]["iterations"][0]["retryAt"].is_number()
                || waiting(m, 0)
                || waiting(m, 1)
        })
        .await;
        assert_eq!(
            pending["runs"][0]["steps"][0]["iterations"][0]["retryAt"],
            2_000_000_000_000_i64
        );
    }
}

// A reviewer's area is instructions written in the file. Text that reaches it
// from an input is data: it is inserted once and never read as a reference.
#[tokio::test]
async fn reviewer_areas_insert_input_text_once() {
    let f = Fixture::new().await;
    let def: Value = serde_json::from_str(
        &fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../examples/multi-agent-review.workflow.json"
        ))
        .unwrap(),
    )
    .unwrap();
    let mut inputs = def["inputs"].clone();
    inputs["properties"]["feature"] = json!({"type":"string"});
    inputs["required"]
        .as_array_mut()
        .unwrap()
        .push(json!("feature"));
    let mut review = def["steps"][0].clone();
    review["review"]["strategy"] = json!("specialized");
    review["review"]["reviewers"] = json!([
        {"id":"one","provider":"scripted","model":"fixture","effort":"high",
         "area":"Check this request.\n{{ inputs.feature }}"},
        {"id":"two","provider":"scripted","model":"fixture","effort":"high",
         "area":"{{ inputs.feature }}"},
    ]);
    let notes = json!({"id":"notes","result":{"label":"internal"},
        "outputs":{"type":"object","properties":{"label":{"type":"string"}},"required":["label"]},
        "next":[{"to":review["id"]}]});
    let workflow = json!({"version":1,"name":"Areas","inputs":inputs,"steps":[notes,review]});
    let p = f.repo.path();
    let save = request(&f.state,json!({"op":"saveWorkflow","source":{"project":p,"file":"areas.workflow.json"},"definition":workflow})).await;
    assert!(save["revision"].is_string(), "{save}");
    for (n, feature) in [
        "Fix {{ inputs.feature }} rendering",
        "{{ steps.notes.outputs.label }}",
        "Keep {{ unclosed and }} stray braces",
    ]
    .into_iter()
    .enumerate()
    {
        let inputs = json!({"repository":p,"base":f.base,"head":f.head,"feature":feature});
        let mut r = request(&f.state,json!({"op":"startWorkflow","source":{"project":p,"file":"areas.workflow.json"},"inputs":inputs})).await;
        while let Some(decision) = r["run"]["authorization"]["pending"]["id"].as_str() {
            r = request(&f.state,json!({"op":"decide","id":r["run"]["id"],"decision":decision,"approve":true,"reason":"fixture"})).await;
        }
        assert_eq!(r["run"]["status"], "running", "{feature}: {r}");
        let rows = &r["run"]["steps"][1]["attempts"][0]["resources"]["review"]["reviewers"];
        assert_eq!(
            rows[0]["area"],
            format!("Check this request.\n{feature}"),
            "{n}"
        );
        assert_eq!(rows[1]["area"], feature, "{n}");
        let cancelled = request(&f.state, json!({"op":"cancel","id":r["run"]["id"]})).await;
        assert_eq!(cancelled["run"]["status"], "cancelled", "{cancelled}");
    }
    // The service still answers.
    let after = request(&f.state, json!({"op":"watch","after":0})).await;
    assert_eq!(after["runs"].as_array().unwrap().len(), 3);
}
