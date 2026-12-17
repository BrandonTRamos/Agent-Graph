#[allow(dead_code)]
mod common;
use common::*;
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};
use tempfile::TempDir;

fn git(path: &Path, args: &[&str]) -> String {
    let out = Command::new("/usr/bin/git")
        .env_clear()
        .env("PATH", "/usr/bin")
        .current_dir(path)
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.org"])
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout).unwrap().trim().into()
}
struct Fixture {
    state: TempDir,
    repo: TempDir,
    base: String,
    head: String,
    _service: Service,
}
impl Fixture {
    async fn new() -> Self {
        let state = TempDir::new().unwrap();
        let service = launch_configured(&state, None, true, |cmd| {
            cmd.env_clear()
                .env("PATH", "/usr/bin:/bin")
                .env("AGENT_GRAPH_TEST_PROVIDER", "1");
        });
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
        let def: Value = serde_json::from_str(
            &fs::read_to_string(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../examples/multi-agent-review.workflow.json"
            ))
            .unwrap(),
        )
        .unwrap();
        let save=request(&state,json!({"op":"saveWorkflow","source":{"project":p,"file":"review.workflow.json"},"definition":def})).await;
        assert!(save["revision"].is_string(), "{save}");
        let caller = json!({"version":1,"name":"Delivery","inputs":def["inputs"],"steps":[{"id":"assess","subworkflow":{"file":"review.workflow.json","scope":"project","inputs":def["steps"][0]["review"]},"outputs":def["outputs"]}]});
        let save=request(&state,json!({"op":"saveWorkflow","source":{"project":p,"file":"parent.workflow.json"},"definition":caller})).await;
        assert!(save["revision"].is_string(), "{save}");
        Self {
            state,
            repo,
            base,
            head,
            _service: service,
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
    let out = &done["runs"][0]["steps"][0]["attempts"][0]["outputs"];
    assert_eq!(out["verdict"], "requestChanges", "{done}");
    assert_eq!(out["reviewedHead"], f.head);
    assert_eq!(out["findings"][0]["reviewer"], "one");
    assert_eq!(out["findings"][0]["evidence"], "Missing user ID");
    assert_eq!(out["reports"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn recovery_keeps_only_valid_reports_for_the_same_revision() {
    let f = Fixture::new().await;
    let mut c = f.start("unanimous").await;
    let both = until(&mut c, |m| waiting(m, 0) && waiting(m, 1)).await;
    let original = &round(&both)["reviewers"][0]["session"]["id"];
    f.reply(&both, 0, "approve").await;
    let mut current = both.clone();
    for invalid in [
        "stale",
        "wrongIdentity",
        "emptyEvidence",
        "missing",
        "malformed",
        "quota",
    ] {
        f.reply(&current, 1, invalid).await;
        let failed = until(&mut c, finished).await;
        assert_eq!(failed["runs"][0]["status"], "failed", "{invalid}");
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
    let out = &done["runs"][0]["steps"][0]["attempts"][0]["outputs"];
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
    let out = &done["runs"][0]["steps"][0]["attempts"][0]["outputs"];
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
    assert!(stale["runs"][0]["steps"][0]["attempts"][0]["outputs"].is_null());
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
    assert_eq!(
        done["runs"][0]["steps"][0]["attempts"][0]["outputs"]["approved"],
        true
    );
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
    drop(f._service);
    let _service = launch_configured(&f.state, None, true, |cmd| {
        cmd.env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("AGENT_GRAPH_TEST_PROVIDER", "1");
    });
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
