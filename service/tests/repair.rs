#[allow(dead_code)]
mod common;
use common::*;
use serde_json::{Value, json};
use std::{fs, path::Path};
use tempfile::TempDir;

const ASSERTION: &str = "FAIL  tests/export.test.ts:42\nExpected jobs.length to be 1\nReceived 2\n";

// Two requests observe the same initial state before either can insert.
const TEST: &str = include_str!("common/export.c");

fn example(file: &str) -> Value {
    serde_json::from_str(
        &fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../examples")
                .join(file),
        )
        .unwrap(),
    )
    .unwrap()
}
fn launch_fixture(state: &TempDir, at: i64) -> Service {
    launch_configured(state, None, true, |cmd| {
        cmd.env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("AGENT_GRAPH_TEST_PROVIDER", "1")
            .env("AGENT_GRAPH_TEST_NOW_MS", at.to_string());
    })
}
struct Fixture {
    state: TempDir,
    repo: TempDir,
    service: Service,
    client: Client,
}
fn repair(run: &Value) -> &Value {
    &step(run, "repair")["iterations"][0]
}
fn passes(run: &Value) -> &Vec<Value> {
    step(repair(run), "repairLoop")["iterations"]
        .as_array()
        .unwrap()
}
fn step<'a>(run: &'a Value, id: &str) -> &'a Value {
    run["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == id)
        .unwrap()
}
fn last(step: &Value) -> &Value {
    step["attempts"]
        .as_array()
        .and_then(|a| a.last())
        .unwrap_or(&Value::Null)
}
fn round(pass: &Value) -> &Value {
    &last(step(pass, "review"))["resources"]["round"]
}
// Call the reusable example from a separate Workflow. A local marker
// stands in for the first publishing action and checks the returned head.
fn caller() -> Value {
    let child = example("repair-loop.workflow.json");
    let inputs: serde_json::Map<_, _> = child["inputs"]["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|name| {
            (
                name.as_str().unwrap().to_owned(),
                json!(format!("{{{{ inputs.{} }}}}", name.as_str().unwrap())),
            )
        })
        .collect();
    json!({
        "version":1, "name":"Local delivery", "inputs":child["inputs"],
        "steps":[{
            "id":"repair",
            "subworkflow":{"scope":"project","file":"repair-loop.workflow.json","inputs":inputs},
            "outputs":child["outputs"],
            "next":[{"to":"deliver","when":{"ref":"steps.repair.outputs.approved","equals":true}}]
        },{
            "id":"deliver","profile":"developer","outputs":child["steps"][1]["outputs"],
            "command":{"argv":["sh","-ec",r#"test "$(git rev-parse HEAD)" = "$AG_HEAD" && echo "$AG_HEAD" >> delivered"#],
                "resolveEnvironment":true,"environment":{"AG_HEAD":"{{ steps.repair.outputs.reviewedHead }}"}}
        }],
        "result":{"approved":"{{ steps.repair.outputs.approved }}","reviewedHead":"{{ steps.repair.outputs.reviewedHead }}"},
        "outputs":child["outputs"]
    })
}
impl Fixture {
    async fn start(limit: u32, test: &str, on_limit: &str) -> Self {
        let state = TempDir::new().unwrap();
        let service = launch_fixture(&state, 1000);
        let repo = TempDir::new().unwrap();
        let p = repo.path();
        git(p, &["init", "-b", "main", "--template="]);
        fs::write(p.join("test.c"), TEST).unwrap();
        fs::write(p.join(".gitignore"), "export-test\n").unwrap();
        git(p, &["add", "."]);
        git(p, &["commit", "-m", "regression harness"]);
        let base = git(p, &["rev-parse", "HEAD"]);
        request(&state, json!({"op":"registerProject","path":p})).await;
        let root = "local-delivery.workflow.json";
        for file in ["repair-loop.workflow.json", root] {
            let mut def = if file == root {
                caller()
            } else {
                example(file)
            };
            if file == "repair-loop.workflow.json" {
                let steps = def["steps"][0]["loop"]["steps"].as_array_mut().unwrap();
                let agent = &mut steps[0]["agent"];
                assert_eq!(agent["provider"], "codex");
                agent["provider"] = json!("scripted");
                agent["model"] = json!("fixture");
                let reviewers = &mut steps.iter_mut().find(|s| s["id"] == "review").unwrap()["review"]
                    ["reviewers"];
                assert_eq!(reviewers[0]["provider"], "codex");
                assert_eq!(reviewers[1]["provider"], "claude");
                for row in reviewers.as_array_mut().unwrap() {
                    row["provider"] = if row["provider"] == "claude" {
                        json!("scripted-claude")
                    } else {
                        json!("scripted")
                    };
                    row["model"] = json!("fixture");
                    row["effort"] = json!("high");
                }
            }
            if file == "repair-loop.workflow.json" {
                def["steps"][0]["loop"]["maxIterations"] = json!(limit);
                def["steps"][0]["loop"]["onLimit"] = json!(on_limit);
                if on_limit == "fallback" {
                    def["steps"][0]["loop"]["fallback"] = json!("stop");
                    def["steps"].as_array_mut().unwrap().push(json!({"id":"stop","result":{},"outputs":{"type":"object","properties":{}}}));
                }
            }
            let source = json!({"file":file,"project":p});
            let save = request(
                &state,
                json!({"op":"saveWorkflow","source":source,"definition":def}),
            )
            .await;
            assert!(save["revision"].is_string(), "{file}: {save}");
            request(
                &state,
                json!({"op":"setTrust","source":source,"trust":"trusted"}),
            )
            .await;
        }
        let started = request(
            &state,
            json!({"op":"startWorkflow","source":{"file":root,"project":p},"inputs":{
            "repository":p,"base":base,"issue":"#482 Prevent duplicate exports",
            "buildCommand":"gcc test.c -o export-test && git rev-parse HEAD",
            "testCommand":test}}),
        )
        .await;
        assert_eq!(started["run"]["status"], "running", "{started}");
        let client = connect(&state, json!({"op":"watch","after":0})).await;
        Self {
            state,
            repo,
            service,
            client,
        }
    }
    async fn until(&mut self, ready: impl Fn(&Value) -> bool) -> Value {
        loop {
            let msg = receive(&mut self.client).await;
            let run = &msg["runs"][0];
            if !last(step(run, "deliver")).is_null() {
                let outputs = &last(step(run, "repair"))["outputs"];
                assert_eq!(outputs["approved"], true);
                assert_eq!(last(step(repair(run), "ready"))["status"], "succeeded");
                let candidate = round(passes(run).last().unwrap());
                assert_eq!(candidate["head"], outputs["reviewedHead"]);
                for i in 0..2 {
                    let report = &candidate["reviewers"][i]["report"];
                    assert_eq!(report["head"], outputs["reviewedHead"]);
                    assert_eq!(report["verdict"], "approve");
                }
            }
            if ready(run) {
                return run.clone();
            }
            assert_eq!(run["status"], "running", "{run}");
        }
    }
    async fn both(&mut self, index: usize) -> Value {
        self.until(|run| {
            passes(run).len() == index
                && (0..2).all(|i| {
                    round(&passes(run)[index - 1])["reviewers"][i]["session"]["request"]
                        == "Verdict?"
                })
        })
        .await
    }
    async fn reply(&self, run: &Value, i: usize, text: &str) {
        let turn = &round(passes(run).last().unwrap())["reviewers"][i]["session"]["turn"];
        let reply = request(
            &self.state,
            json!({"op":"sessionAction","id":run["id"],"turn":turn,"action":"reply","text":text}),
        )
        .await;
        assert!(reply["run"].is_object(), "{reply}");
    }
}
#[tokio::test]
async fn duplicate_exports_require_a_passing_rebuild_and_two_new_approvals() {
    let mut f = Fixture::start(5, "./export-test", "pause").await;
    let both = f.both(2).await;
    let first = &passes(&both)[0];
    let second = &passes(&both)[1];
    let failed = last(step(first, "test"));
    assert_eq!(failed["outputs"]["exitCode"], 1);
    assert_eq!(failed["outputs"]["stderr"], ASSERTION);
    assert!(
        step(first, "review")["attempts"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let repair = last(step(second, "implement"));
    assert!(repair["prompt"].as_str().unwrap().contains(ASSERTION));
    assert_eq!(
        last(step(second, "test"))["outputs"]["stdout"],
        "PASS  tests/export.test.ts:42\nExpected jobs.length to be 1\nReceived 1\n"
    );
    f.reply(&both, 1, "approve repair").await;
    f.until(|run| round(&passes(run)[1])["reviewers"][1]["report"]["verdict"] == "approve")
        .await;
    f.reply(&both, 0, "requestChanges").await;
    let fresh = f.both(3).await;
    let third = &passes(&fresh)[2];
    let prompt = last(step(third, "implement"))["prompt"].as_str().unwrap();
    for text in [
        "isolation",
        "src/export.ts:18",
        "high",
        "The key omits the user ID. Include it and add a two-user test.",
    ] {
        assert!(prompt.contains(text), "{prompt}");
    }
    assert!(!prompt.contains(ASSERTION));
    let workspace = Path::new(fresh["workspace"]["path"].as_str().unwrap());
    let head = git(workspace, &["rev-parse", "HEAD"]);
    assert_eq!(round(third)["head"], head);
    assert_ne!(round(second)["head"], head);
    let mut sessions = std::collections::HashSet::new();
    sessions.insert(&repair["session"]["id"]);
    for pass in passes(&fresh) {
        let agent = last(step(pass, "implement"));
        assert_eq!(agent["session"]["id"], repair["session"]["id"]);
        assert_eq!(
            last(step(pass, "build"))["outputs"]["stdout"]
                .as_str()
                .unwrap()
                .trim(),
            agent["outputs"]["head"]
        );
    }
    for pass in [second, third] {
        assert_eq!(round(pass)["reviewers"][1]["provider"], "scripted-claude");
        assert_eq!(last(step(pass, "test"))["outputs"]["exitCode"], 0);
        for row in round(pass)["reviewers"].as_array().unwrap() {
            assert!(row["report"].is_null());
            assert!(sessions.insert(&row["session"]["id"]));
        }
    }
    f.reply(&fresh, 0, "approve").await;
    let one = f
        .until(|run| round(&passes(run)[2])["reviewers"][0]["report"]["verdict"] == "approve")
        .await;
    assert!(last(step(&one, "deliver")).is_null());
    assert!(!workspace.join("delivered").exists());
    f.reply(&fresh, 1, "approve repair").await;
    let done = f.until(|run| run["status"] == "succeeded").await;
    assert_eq!(done["outputs"]["reviewedHead"], head);
    assert_eq!(
        fs::read_to_string(workspace.join("delivered")).unwrap(),
        format!("{head}\n")
    );
    assert!(!f.repo.path().join("export.h").exists());
    let watch = request(&f.state, json!({"op":"watch","after":0})).await;
    let events = watch["events"].as_array().unwrap();
    let decisions: Vec<_> = events
        .iter()
        .filter(|e| e["kind"] == "loopEvaluated")
        .collect();
    assert_eq!(decisions.len(), 3);
    for (decision, (index, left, outcome)) in
        decisions
            .iter()
            .zip([(1, 4, "repeat"), (2, 3, "repeat"), (3, 2, "exit")])
    {
        assert_eq!(decision["iteration"], index);
        assert_eq!(decision["remaining"], left);
        assert_eq!(decision["outcome"], outcome);
    }
    let routes: Vec<_> = events
        .iter()
        .filter(|e| e["kind"] == "routed" && e["to"] == "repairLoop")
        .collect();
    assert_eq!(routes.len(), 2);
    assert_eq!(routes[0]["callPath"][1]["stepId"], "test");
    assert_eq!(routes[0]["reason"], "Command exited with status 1");
    assert_eq!(
        routes[1]["conditions"][0]["rule"]["ref"],
        "steps.review.outputs.approved"
    );
    assert_eq!(routes[1]["conditions"][0]["value"], false);
}

#[tokio::test]
async fn invalid_report_survives_restart_as_pending_then_exits_on_the_last_pass() {
    let mut f = Fixture::start(3, "./export-test", "pause").await;
    let both = f.both(2).await;
    f.reply(&both, 1, "approve repair").await;
    f.reply(&both, 0, "requestChanges").await;
    let fresh = f.both(3).await;
    let pass = &passes(&fresh)[2];
    let workspace = Path::new(fresh["workspace"]["path"].as_str().unwrap());
    let head = git(workspace, &["rev-parse", "HEAD"]);
    assert_ne!(round(&passes(&both)[1])["head"], head);
    assert_eq!(round(pass)["head"], head);
    assert_eq!(
        last(step(pass, "build"))["outputs"]["stdout"],
        format!("{head}\n")
    );
    assert_eq!(last(step(pass, "test"))["outputs"]["exitCode"], 0);
    assert!(last(step(&fresh, "deliver")).is_null());
    f.reply(&fresh, 1, "approve repair").await;
    f.reply(&fresh, 0, "malformed").await;
    let pending = f.until(|r| passes(r)[2]["retryAt"] == 2000).await;
    let old = round(&passes(&pending)[2]);
    assert!(old["reviewers"][0]["report"].is_null());
    assert_eq!(old["reviewers"][1]["report"]["verdict"], "approve");
    assert!(last(step(&pending, "deliver")).is_null());
    assert!(!workspace.join("delivered").exists());
    drop(f.service);
    f.service = launch_fixture(&f.state, 2000);
    f.client = connect(&f.state, json!({"op":"watch","after":0})).await;
    let correction = f
        .until(|r| {
            last(step(&passes(r)[2], "review"))["number"] == 2
                && round(&passes(r)[2])["reviewers"][0]["session"]["request"] == "Verdict?"
        })
        .await;
    let current = round(&passes(&correction)[2]);
    assert_eq!(current["head"], head);
    assert_eq!(current["reviewers"][1], old["reviewers"][1]);
    assert_ne!(
        current["reviewers"][0]["session"]["id"],
        old["reviewers"][0]["session"]["id"]
    );
    assert_eq!(passes(&pending)[..2], passes(&correction)[..2]);
    assert!(last(step(&correction, "deliver")).is_null());
    assert!(!workspace.join("delivered").exists());
    f.reply(&correction, 0, "approve").await;
    let done = f.until(|r| r["status"] == "succeeded").await;
    assert_eq!(passes(&done).len(), 3);
    assert_eq!(done["outputs"]["approved"], true);
    assert_eq!(done["outputs"]["reviewedHead"], current["head"]);
    assert_eq!(
        fs::read_to_string(workspace.join("delivered")).unwrap(),
        format!("{head}\n")
    );
}

#[tokio::test]
async fn a_test_that_changes_head_cannot_release_a_candidate_for_review_or_delivery() {
    let mut f=Fixture::start(5,"./export-test && git -c user.name=Test -c user.email=test@example.org commit --allow-empty -qm unexpected","pause").await;
    let failed = f.until(|r| r["status"] == "failed").await;
    let pass = &passes(&failed)[1];
    assert_eq!(last(step(pass, "test"))["outputs"]["exitCode"], 0);
    assert_eq!(
        last(step(pass, "verify"))["outputs"]["stderr"],
        "Candidate HEAD changed\n"
    );
    assert!(last(step(pass, "review")).is_null());
    assert!(last(step(&failed, "deliver")).is_null());
}

#[tokio::test]
async fn overrun_never_exports_an_unapproved_head_even_when_the_fallback_succeeds() {
    for (policy, status) in [
        ("pause", "paused"),
        ("fail", "failed"),
        ("fallback", "succeeded"),
    ] {
        let mut f = Fixture::start(1, "./export-test", policy).await;
        let blocked = f.until(|r| r["status"] == status).await;
        assert_eq!(passes(&blocked).len(), 1);
        assert!(last(step(repair(&blocked), "ready")).is_null());
        assert!(last(step(&blocked, "deliver")).is_null());
        if policy == "fallback" {
            assert_eq!(last(step(repair(&blocked), "stop"))["status"], "succeeded");
            // No commit was approved, so none is handed off.
            assert_eq!(blocked["outputs"]["reviewedHead"], "");
            assert_eq!(blocked["outputs"]["approved"], false);
        } else {
            assert!(blocked["outputs"].is_null());
        }
    }
}

#[tokio::test]
async fn a_rejected_commit_is_not_handed_off_when_the_limit_fallback_succeeds() {
    let mut f = Fixture::start(2, "./export-test", "fallback").await;
    let both = f.both(2).await;
    let rejected = round(&passes(&both)[1])["head"].clone();
    assert!(rejected.as_str().is_some_and(|head| head.len() == 40));
    f.reply(&both, 1, "approve repair").await;
    f.reply(&both, 0, "requestChanges").await;
    let done = f.until(|r| r["status"] == "succeeded").await;
    let pass = &passes(&done)[1];
    assert_eq!(
        last(step(pass, "review"))["outputs"]["reviewedHead"],
        rejected
    );
    assert_eq!(last(step(pass, "review"))["outputs"]["approved"], false);
    assert!(last(step(pass, "accepted")).is_null());
    assert_eq!(last(step(repair(&done), "stop"))["status"], "succeeded");
    assert!(last(step(repair(&done), "ready")).is_null());
    assert!(last(step(&done, "deliver")).is_null());
    assert_eq!(done["outputs"]["approved"], false);
    assert_eq!(done["outputs"]["reviewedHead"], "");
}
