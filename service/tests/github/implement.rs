// The shipped delivery Workflow against a simulated GitHub. Only the quick route
// tests stub verification. The opt-in SDK tests run the real Commands.
use super::*;
use futures_util::StreamExt;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tokio::time::{Duration, Instant, timeout_at};

struct Remote {
    bare: PathBuf,
    // CI fails on this many pushes, then reports the Linux check as `linux`.
    failing: usize,
    linux: &'static str,
    branch: String,
    pushes: Vec<String>,
    opened: usize,
    merges: usize,
}

impl Remote {
    fn head(&self, name: &str) -> Option<String> {
        let out = Command::new("/usr/bin/git")
            .env_clear()
            .env("PATH", "/usr/bin")
            .current_dir(&self.bare)
            .args(["rev-parse", "--verify", "-q", &format!("refs/heads/{name}")])
            .output()
            .unwrap();
        out.status
            .success()
            .then(|| String::from_utf8(out.stdout).unwrap().trim().to_owned())
    }
    fn pull(&self) -> Value {
        json!({"number":7,"state":"open","head":{"sha":self.head(&self.branch),"ref":self.branch,"repo":{"full_name":"test/demo"}},"base":{"sha":self.head("main"),"ref":"main"}})
    }
    fn evidence(&self) -> Value {
        let head = json!(self.head(&self.branch).unwrap());
        let mut pr = evidence();
        pr["headRefName"] = json!(self.branch);
        pr["baseRefOid"] = json!(self.head("main"));
        for path in [
            "/headRefOid",
            "/statusCheckRollup/commit/oid",
            "/latestOpinionatedReviews/nodes/0/commit/oid",
        ] {
            *pr.pointer_mut(path).unwrap() = head.clone();
        }
        let check = &mut pr["statusCheckRollup"]["contexts"]["nodes"][0];
        check["name"] = json!("Agent Graph Linux");
        check["conclusion"] = json!(if self.pushes.len() <= self.failing {
            "FAILURE"
        } else {
            self.linux
        });
        if self.linux == "missing" {
            check["name"] = json!("lint");
            check["conclusion"] = json!("SUCCESS");
        }
        let name = check["name"].clone();
        pr["baseRef"]["branchProtectionRule"]["requiredStatusCheckContexts"] = json!([name]);
        if self.merges > 0 {
            pr["state"] = json!("MERGED");
            pr["mergeCommit"] = json!({"oid":MERGED});
        }
        pr
    }
}

fn endpoint(s: &mut Remote, route: &str, data: Value) -> Response {
    match route {
        "GET /repos/test/demo" => ok(json!({"full_name":"test/demo","permissions":{"push":true}})),
        r if r.starts_with("GET /repos/test/demo/git/ref/heads/") => {
            let name = r.split_once("/heads/").unwrap().1;
            if name != "main" {
                s.branch = name.to_owned();
            }
            match s.head(name) {
                Some(sha) => ok(json!({"ref":format!("refs/heads/{name}"),"object":{"sha":sha}})),
                None => Some((404, json!({}))),
            }
        }
        "POST /test/demo.git/git-receive-pack" => {
            let report = receive_pack(&s.bare, data);
            let head = s.head(&s.branch).unwrap();
            s.pushes.push(head);
            ok(json!(report))
        }
        r if r.starts_with("GET /repos/test/demo/pulls?") => ok(if s.opened == 0 {
            json!([])
        } else {
            json!([s.pull()])
        }),
        "POST /repos/test/demo/pulls" => {
            assert_eq!(data["head"], json!(s.branch));
            assert_eq!(data["base"], "main");
            s.opened += 1;
            ok(s.pull())
        }
        "GET /repos/test/demo/pulls/7" => ok(s.pull()),
        "POST /graphql" => {
            assert_eq!(data["variables"]["number"], 7);
            graphql(&s.evidence())
        }
        "GET /repos/test/demo/actions/jobs/3/logs" => ok(json!("Linux CI failed")),
        "PUT /repos/test/demo/pulls/7/merge" => {
            assert_eq!(data["sha"], json!(s.head(&s.branch)));
            s.merges += 1;
            ok(json!({"merged":true,"sha":MERGED}))
        }
        _ => panic!("unexpected request {route}"),
    }
}

fn body<'a>(def: &'a mut Value, id: &str) -> &'a mut Value {
    def["steps"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .filter_map(|s| s.pointer_mut("/loop/steps")?.as_array_mut())
        .flatten()
        .find(|s| s["id"] == id)
        .unwrap()
}

// Redirect every provider before the service sees the definition.
fn simulate_agents(def: &mut Value) {
    let implement = body(def, "implement");
    implement["agent"]["provider"] = json!("scripted");
    implement["agent"]["model"] = json!("fixture");
    let review = body(def, "review");
    for (row, id) in review["review"]["reviewers"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .zip(["deliveryA", "deliveryB"])
    {
        row["id"] = json!(id);
        row["provider"] = json!("scripted");
        row["model"] = json!("fixture");
    }
    assert_eq!(review["review"]["reviewers"].as_array().unwrap().len(), 2);
    for row in review["review"]["reviewers"].as_array().unwrap() {
        assert_eq!(row["provider"], "scripted");
    }
    assert_eq!(body(def, "implement")["agent"]["provider"], "scripted");
}

// Keep the real candidate guard but skip slow tools for route tests.
fn simulate_checks(def: &mut Value, quick: bool) {
    let check = &mut body(def, "quality")["command"]["argv"][2];
    let (guard, _) = check.as_str().unwrap().split_once("# The sandbox").unwrap();
    *check = json!(guard);
    let script = &mut body(def, "build")["command"]["argv"][2];
    *script = json!(script.as_str().unwrap().replace(
        "npm --prefix desktop run bundle",
        r#"case "$(git log -1 --format=%s)" in build*) echo 'build diagnostic' >&2; false;; *) echo 'build passed log';; esac"#
    ));
    if quick {
        body(def, "test")["command"]["argv"] = json!([
            "sh",
            "-ec",
            r#"
case "$(git log -1 --format=%s)" in
  test*|delivery*) echo 'REPAIR delivery assertion=test replay=1234 node scripts/feature-tests.mjs --local delivery 1234'; exit 42;;
  *) echo 'test passed log';;
esac"#
        ]);
    }
    // A missing check stays pending; give up after a second, not an hour.
    body(def, "ci")["github"]["timeoutSeconds"] = json!(1);
}

struct Delivery {
    run: Value,
    remote: Arc<Mutex<Remote>>,
}

impl Delivery {
    fn passes(&self) -> &[Value] {
        self.run["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == "deliver")
            .unwrap()["iterations"]
            .as_array()
            .unwrap()
    }
    fn attempt(&self, pass: usize, id: &str) -> &Value {
        let steps = self.passes()[pass]["steps"].as_array().unwrap();
        let attempts = &steps.iter().find(|s| s["id"] == id).unwrap()["attempts"];
        assert!(
            attempts.as_array().unwrap().len() <= 1,
            "Unexpected retry of {id}"
        );
        &attempts[0]
    }
}

// Run the shipped file with one implementer move per pass until the Run
// ends or pauses at the pass limit.
async fn deliver(plan: &str, failing: usize, linux: &'static str) -> Delivery {
    run_delivery(plan, failing, linux, Checks::Quick).await
}

#[derive(Clone, Copy, PartialEq)]
enum Checks {
    Quick,
    Offline,
    Incomplete,
    Matrix,
    Full,
}

async fn frame(stream: &mut Client, deadline: Instant) -> Value {
    let frame = timeout_at(deadline, stream.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    serde_json::from_str(frame.to_text().unwrap()).unwrap()
}

async fn run_delivery(plan: &str, failing: usize, linux: &'static str, checks: Checks) -> Delivery {
    let bare = TempDir::new().unwrap();
    let remote = Arc::new(Mutex::new(Remote {
        bare: bare.path().to_owned(),
        failing,
        linux,
        branch: String::new(),
        pushes: vec![],
        opened: 0,
        merges: 0,
    }));
    let seen = remote.clone();
    let mut f =
        Fixture::new(move |route, data| endpoint(&mut seen.lock().unwrap(), route, data)).await;
    drop(f._service);
    if checks != Checks::Quick {
        quality_checkout(&f.state, &f.repo, checks == Checks::Incomplete);
    }
    let outer = matches!(checks, Checks::Matrix | Checks::Full);
    if outer {
        let state = f.state.path().join("agent-graph");
        fs::rename(
            state.join("developer-sdk"),
            state.join("developer-sdk-project"),
        )
        .unwrap();
        if checks == Checks::Matrix {
            fs::write(
                f.repo.path().join("scripts/offline/run.sh"),
                "exec node service/tests/fixtures/campaign.mjs\n",
            )
            .unwrap();
            git(&f.repo, &["commit", "-am", "Controlled suite results"]);
        }
    }
    git(
        &f.repo,
        &["clone", "--bare", ".", bare.path().to_str().unwrap()],
    );
    let node = Command::new("node")
        .args(["-p", "process.execPath"])
        .output()
        .unwrap();
    f._service = launch_configured(&f.state, None, true, |cmd| {
        cmd.env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("AGENT_GRAPH_TEST_PROVIDER", "1")
            .env(
                "AGENT_GRAPH_NODE",
                String::from_utf8(node.stdout).unwrap().trim(),
            );
        if checks != Checks::Quick {
            cmd.env("AGENT_GRAPH_DEVELOPER_TOOLS", "gcc,sdk")
                .env("AGENT_GRAPH_SDK_LARGE_BUILDS", "1");
        }
        if outer {
            let root = f.repo.path().to_str().unwrap();
            let image = std::env::var("AGENT_GRAPH_TEST_IMAGE").unwrap();
            let pin = std::env::var("AGENT_GRAPH_TEST_PIN").unwrap();
            cmd.env(
                "AGENT_GRAPH_PROJECT_SDKS",
                json!({(root):"project"}).to_string(),
            )
            .env(
                "AGENT_GRAPH_OFFLINE_TESTS",
                json!({(root):[image,pin]}).to_string(),
            );
        }
    });
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../.agent-graph/workflows/implement-feature.workflow.json");
    let mut def: Value = serde_json::from_str(
        &fs::read_to_string(&file)
            .unwrap()
            .replace("BrandonTRamos/Agent-Graph", "test/demo"),
    )
    .unwrap();
    simulate_agents(&mut def);
    // A nested delivery fixture still exercises the real quality, bundle,
    // desktop and delivery checks. Only the outer Run owns the full campaign.
    let test = &mut body(&mut def, "test")["command"];
    assert_eq!(test["argv"], json!(["agent-graph-offline-tests"]));
    if matches!(checks, Checks::Offline | Checks::Incomplete) {
        test["argv"] = json!([
            "sh",
            "-ec",
            r#"
guard() {
    test "$(git rev-parse HEAD)" = "$AG_HEAD" || exit 2
    status=$(git --no-optional-locks status --porcelain) || exit 2
    test -z "$status" || exit 2
}
guard
export LD_LIBRARY_PATH=/sdk/lib NODE_OPTIONS=--disable-wasm-trap-handler
code=0
node --test scripts/delivery.test.mjs desktop/test/*.test.ts || code=$?
guard
test "$code" = 0 || exit 78
"#
        ]);
    }
    if matches!(checks, Checks::Quick | Checks::Matrix) {
        simulate_checks(&mut def, checks == Checks::Quick);
    }
    if checks != Checks::Quick {
        assert_eq!(
            fs::read_to_string(
                f.repo
                    .path()
                    .join(".agent-graph/workflows/implement-feature.workflow.json")
            )
            .unwrap(),
            fs::read_to_string(file).unwrap(),
            "Commit the Workflow before running SDK tests"
        );
    }
    let source = json!({"project":f.repo.path(),"file":"simulated.workflow.json"});
    let saved = request(
        &f.state,
        json!({"op":"saveWorkflow","source":source,"definition":def}),
    )
    .await;
    assert!(saved["revision"].is_string(), "{saved}");
    assert_eq!(saved["definition"], def);
    let loaded = request(&f.state, json!({"op":"loadWorkflow","source":source})).await;
    assert_eq!(loaded, saved, "saved Workflow changed on reload");
    request(
        &f.state,
        json!({"op":"setTrust","source":source,"trust":"trusted"}),
    )
    .await;
    let started = request(
        &f.state,
        json!({"op":"startWorkflow","source":source,"revision":saved["revision"],"inputs":{"feature":format!("Plan: {plan}")}}),
    )
    .await;
    assert_eq!(started["run"]["status"], "running", "{started}");
    let draft = f.repo.path().join("unrelated-draft");
    fs::write(&draft, "keep this local work").unwrap();
    let mut stream = connect(&f.state, json!({"op":"watch","after":0})).await;
    // Cold checks and fingerprinting the SDK and outputs can be quiet.
    let deadline = Instant::now()
        + Duration::from_secs(if checks == Checks::Full {
            72000
        } else if checks == Checks::Quick {
            90
        } else {
            2400
        });
    loop {
        let msg = frame(&mut stream, deadline).await;
        assert!(!msg.to_string().contains(SECRET));
        let run = &msg["runs"][0];
        // A trusted Run of this file asks for no decisions.
        assert!(run["authorization"]["pending"].is_null(), "{run}");
        if run["status"] == "running" {
            continue;
        }
        if outer {
            let finished = Delivery {
                run: run.clone(),
                remote: remote.clone(),
            };
            for pass in 0..finished.passes().len() {
                eprintln!(
                    "pass {} head {}",
                    pass + 1,
                    finished.attempt(pass, "implement")["outputs"]["head"]
                );
                for id in ["quality", "build", "test"] {
                    let result = &finished.attempt(pass, id)["outputs"];
                    eprintln!(
                        "{id} exit {} {}ms",
                        result["exitCode"], result["durationMs"]
                    );
                    if id == "test" {
                        for line in result["stdout"]
                            .as_str()
                            .unwrap_or_default()
                            .lines()
                            .filter(|l| !l.starts_with("Pixels-v1 "))
                        {
                            eprintln!("{line}");
                        }
                    }
                }
            }
        }
        if run["status"] == "succeeded" {
            // Only the simulated broker saw the merge. The registered local
            // target still points at the old base.
            assert_eq!(
                git(&f.repo, &["rev-parse", "HEAD"]),
                run["workspace"]["base"]
            );
            let mut client =
                connect(&f.state, json!({"op":"inspectWorkspace","id":run["id"]})).await;
            let info = frame(&mut client, deadline).await;
            assert_eq!(info["head"], run["outputs"]["reviewedHead"], "{info}");
            assert!(info["blocked"].is_null(), "{info}");
            let sessions = f.state.path().join("agent-graph/sessions");
            assert!(fs::read_dir(&sessions).unwrap().count() >= 3);
            let mut client = connect(&f.state, json!({"op":"cleanWorkspace","id":run["id"]})).await;
            let cleaned = frame(&mut client, deadline).await;
            assert_eq!(cleaned["run"]["workspace"]["cleaned"], true, "{cleaned}");
            assert_eq!(fs::read_dir(sessions).unwrap().count(), 0);
            assert_eq!(cleaned["run"]["outputs"], run["outputs"]);
        }
        assert_eq!(fs::read_to_string(&draft).unwrap(), "keep this local work");
        return Delivery {
            run: run.clone(),
            remote,
        };
    }
}

#[tokio::test]
async fn delivery_takes_another_pass_after_ci_fails_then_merges_the_reviewed_commit() {
    let d = deliver("commit,commit", 1, "SUCCESS").await;
    assert_eq!(d.run["status"], "succeeded", "{}", d.run);
    assert_eq!(d.passes().len(), 2);
    let s = d.remote.lock().unwrap();
    assert_eq!((s.pushes.len(), s.opened, s.merges), (2, 1, 1));
    assert_eq!(d.attempt(0, "ci")["outputs"]["status"], "failed");
    assert_ne!(s.pushes[0], s.pushes[1]);
    for (pass, head) in s.pushes.iter().enumerate() {
        for step in ["quality", "build", "test"] {
            assert_eq!(d.attempt(pass, step)["outputs"]["exitCode"], 0);
        }
        let review = &d.attempt(pass, "review")["outputs"];
        assert_eq!(review["reviewedHead"], *head);
        let reports = review["reports"].as_array().unwrap();
        assert_eq!(reports.len(), 2);
        for (report, reviewer) in reports.iter().zip(["deliveryA", "deliveryB"]) {
            assert_eq!(report["reviewer"], reviewer);
            assert_eq!(report["head"], *head);
            assert_eq!(report["verdict"], "approve");
        }
    }
    // The second pass carries the PR and its published commit forward, and
    // the implementer sees the CI failure.
    assert_eq!(d.attempt(1, "pr")["outputs"]["pull"], 7);
    assert_eq!(d.attempt(1, "pr")["outputs"]["head"], json!(s.pushes[0]));
    let prompt = d.attempt(1, "implement")["prompt"].as_str().unwrap();
    assert!(prompt.contains("Linux CI failed"), "{prompt}");
    assert_eq!(d.attempt(1, "publish")["outputs"]["pull"], 7);
    assert_eq!(d.attempt(1, "ci")["outputs"]["status"], "passed");
    assert_eq!(d.run["outputs"]["reviewedHead"], json!(s.pushes[1]));
    assert_eq!(d.run["outputs"]["mergeRevision"], MERGED);
}

#[tokio::test]
async fn delivery_fails_a_pass_whose_linux_check_was_skipped() {
    // A skipped check fails the pass. The next candidate repeats the last
    // commit, and the build guard stops the Run.
    let d = deliver("commit,same", 0, "SKIPPED").await;
    assert_eq!(d.run["status"], "failed", "{}", d.run);
    assert_eq!(d.attempt(0, "ci")["outputs"]["status"], "failed");
    assert_eq!(d.attempt(1, "quality")["outputs"]["exitCode"], 2);
    let s = d.remote.lock().unwrap();
    assert_eq!((s.pushes.len(), s.merges), (1, 0));
}

#[tokio::test]
async fn delivery_stops_when_the_linux_check_is_missing() {
    // A missing check stays pending until the inspection times out, and a
    // status the Workflow does not route stops the Run.
    let d = deliver("commit", 0, "missing").await;
    assert_eq!(d.run["status"], "failed", "{}", d.run);
    assert_eq!(d.passes().len(), 1);
    let error = d.attempt(0, "ci")["error"].as_str().unwrap();
    assert!(error.contains("\"pending\" is not one of"), "{error}");
    assert_eq!(d.remote.lock().unwrap().merges, 0);
}

#[tokio::test]
async fn delivery_pauses_after_four_failed_passes_and_publishes_only_approved_commits() {
    let d = deliver("build,test,reject,commit", 1, "SUCCESS").await;
    assert_eq!(d.run["status"], "paused", "{}", d.run);
    assert_eq!(d.run["loopPause"]["stepId"], "deliver");
    assert_eq!(d.run["loopPause"]["limit"], 4);
    assert_eq!(d.passes().len(), 4);
    assert_eq!(d.attempt(0, "build")["outputs"]["exitCode"], 1);
    assert!(d.attempt(0, "test").is_null());
    assert_eq!(d.attempt(1, "test")["outputs"]["exitCode"], 42);
    assert!(d.attempt(1, "review").is_null());
    assert_eq!(d.attempt(2, "review")["outputs"]["approved"], false);
    assert!(d.attempt(2, "publish").is_null());
    assert_eq!(d.attempt(3, "ci")["outputs"]["status"], "failed");
    for (pass, expected) in [
        (1, "build diagnostic"),
        (2, "REPAIR delivery"),
        (3, "The commit asks to be rejected"),
    ] {
        let prompt = d.attempt(pass, "implement")["prompt"].as_str().unwrap();
        assert!(prompt.contains(expected), "{prompt}");
        assert!(!prompt.contains("passed log"), "{prompt}");
    }
    // Only the approved fourth candidate reached GitHub.
    let s = d.remote.lock().unwrap();
    assert_eq!(
        s.pushes,
        [d.attempt(3, "implement")["outputs"]["head"]
            .as_str()
            .unwrap()]
    );
    assert_eq!((s.opened, s.merges), (1, 0));
}

#[tokio::test]
async fn delivery_stops_on_a_candidate_that_is_not_the_reported_commit() {
    // Reviewers reject the first commit, so nothing is published for it. The
    // second pass reports a commit that is not checked out.
    let d = deliver("reject,bogus", 0, "SUCCESS").await;
    assert_eq!(d.run["status"], "failed", "{}", d.run);
    assert_eq!(d.attempt(0, "review")["outputs"]["approved"], false);
    assert!(d.attempt(0, "publish").is_null());
    assert_eq!(d.attempt(1, "quality")["outputs"]["exitCode"], 2);
    let stderr = d.attempt(1, "quality")["outputs"]["stderr"]
        .as_str()
        .unwrap();
    assert!(
        stderr.contains("HEAD is not the reported commit"),
        "{stderr}"
    );
    let s = d.remote.lock().unwrap();
    assert_eq!((s.pushes.len(), s.opened, s.merges), (0, 0, 0));
}

#[tokio::test]
#[ignore = "requires a staged AGENT_GRAPH_QUALITY_SDK on a Linux sandbox Host"]
async fn offline_repair_reviews_and_publishes_only_the_checked_fix() {
    let d = run_delivery("bad,fixed", 0, "SUCCESS", Checks::Offline).await;
    assert_eq!(d.run["status"], "succeeded", "{}", d.run);
    assert_eq!(d.passes().len(), 2);
    let fixture: Value =
        serde_json::from_str(include_str!("../fixtures/delivery-quality.json")).unwrap();
    let bad = &d.attempt(0, "quality")["outputs"];
    assert_eq!(bad["exitCode"], 42);
    let feedback = bad["stdout"].as_str().unwrap();
    assert!(feedback.contains(fixture["finding"].as_str().unwrap()));
    assert!(feedback.contains("1 finding, exit 1)") && feedback.contains("1/5 checks passed"));
    assert!(
        d.attempt(1, "implement")["prompt"]
            .as_str()
            .unwrap()
            .contains(feedback)
    );
    for id in ["build", "test", "review", "publish", "ci"] {
        assert!(d.attempt(0, id).is_null(), "{id}");
    }
    let head = &d.attempt(1, "implement")["outputs"]["head"];
    let fixed = &d.attempt(1, "quality")["outputs"];
    assert_eq!(fixed["exitCode"], 0);
    assert!(
        fixed["stdout"]
            .as_str()
            .unwrap()
            .contains("5/5 checks passed")
    );
    for (pass, command) in [(0, bad), (1, fixed)] {
        let sha = d.attempt(pass, "implement")["outputs"]["head"]
            .as_str()
            .unwrap();
        let summary = command["stdout"].as_str().unwrap();
        assert!(summary.starts_with(&format!("Quality at {sha} (clean)\n")));
        assert!(summary.lines().count() < 20);
        assert_eq!(command["timedOut"], false);
        eprintln!("{command}");
    }
    for id in ["build", "test"] {
        let out = &d.attempt(1, id)["outputs"];
        assert_eq!(out["exitCode"], 0);
        assert_eq!(out["timedOut"], false);
        eprintln!("{id} {} ms", out["durationMs"]);
    }
    let review = &d.attempt(1, "review")["outputs"];
    assert_eq!(review["reviewedHead"], *head);
    let reports = review["reports"].as_array().unwrap();
    assert_eq!(reports.len(), 2);
    for (report, id) in reports.iter().zip(["deliveryA", "deliveryB"]) {
        assert_eq!(report["reviewer"], id);
        assert_eq!(report["head"], *head);
    }
    assert_eq!(d.run["outputs"]["reviewedHead"], *head);
    let s = d.remote.lock().unwrap();
    assert_eq!(s.pushes, [head.as_str().unwrap()]);
    assert_eq!((s.opened, s.merges), (1, 1));
}

#[tokio::test]
#[ignore = "requires a staged AGENT_GRAPH_QUALITY_SDK on a Linux sandbox Host"]
async fn offline_unverifiable_candidate_stops_without_review_or_publication() {
    for (plan, checks, code, remedy) in [
        (
            "commit",
            Checks::Incomplete,
            78,
            "Restage the Developer SDK",
        ),
        (
            "interrupt",
            Checks::Offline,
            78,
            "interrupted quality check (exit 143)",
        ),
        (
            "dirty",
            Checks::Offline,
            2,
            "Commit or remove uncommitted changes",
        ),
        (
            "move",
            Checks::Offline,
            2,
            "HEAD is not the reported commit",
        ),
    ] {
        let d = run_delivery(plan, 0, "SUCCESS", checks).await;
        assert_eq!(d.run["status"], "failed", "{plan}");
        assert_eq!(d.passes().len(), 1, "{plan}");
        let result = &d.attempt(0, "quality")["outputs"];
        eprintln!("{plan} {result}");
        assert!(result["stdout"].as_str().unwrap().lines().count() < 20);
        assert_eq!(result["timedOut"], false);
        assert_eq!(result["exitCode"], code);
        assert!(
            ["stdout", "stderr"]
                .iter()
                .any(|k| result[k].as_str().unwrap().contains(remedy))
        );
        for id in ["build", "test", "review", "publish", "ci"] {
            assert!(d.attempt(0, id).is_null(), "{plan} {id}");
        }
        let s = d.remote.lock().unwrap();
        assert_eq!((s.pushes.len(), s.opened, s.merges), (0, 0, 0));
    }
}

// The ordinary service suite exercises the route with simulated Command
// results. An external caller can also exercise the actual reserved Command
// against controlled suites, or run the real suites from a clean checkout.
// The isolated environment never inherits the outer exercise selector.
#[tokio::test]
async fn candidate_evidence_gates_review_and_repeats_through_ci() {
    let groups = inventory();
    match std::env::var("AGENT_GRAPH_DELIVERY_EXERCISE").as_deref() {
        Ok("matrix") => {
            for batch in groups.chunks(4) {
                let mut moves = batch.to_vec();
                moves.resize(4, "delivery");
                let delivery = run_delivery(&moves.join(","), 0, "SUCCESS", Checks::Matrix).await;
                assert_eq!(delivery.run["status"], "paused", "{moves:?}");
                for (pass, name) in moves.iter().enumerate() {
                    assert_blocked(&delivery, pass, name);
                }
            }
            for fault in [
                "missing",
                "skip",
                "stale",
                "duplicate",
                "malformed",
                "signal",
                "dirty",
                "move",
            ] {
                let d = run_delivery(fault, 0, "SUCCESS", Checks::Matrix).await;
                assert_eq!(d.run["status"], "failed", "{fault}");
                assert_eq!(d.passes().len(), 1);
                assert_blocked(&d, 0, fault);
            }
            corrected(Checks::Matrix).await;
        }
        Ok("full") => corrected(Checks::Full).await,
        Err(_) => corrected(Checks::Quick).await,
        _ => panic!("unknown delivery exercise"),
    }
}

fn inventory() -> Vec<&'static str> {
    let mut def: Value = serde_json::from_str(include_str!(
        "../../../.agent-graph/workflows/implement-feature.workflow.json"
    ))
    .unwrap();
    let names = body(&mut def, "test")["command"]["environment"]["AG_TEST_GROUPS"]
        .as_str()
        .unwrap();
    let expected = "delivery,desktop,python,quality,api,service,decisions,fuzz,stress,sdk,canvas,installed,visual,benchmark";
    assert_eq!(names, expected);
    expected.split(',').collect()
}

fn assert_blocked(d: &Delivery, pass: usize, name: &str) {
    for id in ["review", "publish", "ci"] {
        assert!(d.attempt(pass, id).is_null(), "{name} {id}");
    }
    let s = d.remote.lock().unwrap();
    assert_eq!((s.pushes.len(), s.opened, s.merges), (0, 0, 0));
    let result = &d.attempt(pass, "test")["outputs"];
    let output = result["stdout"].as_str().unwrap();
    if inventory().contains(&name) {
        assert_eq!(result["exitCode"], 42, "{name} {output}");
        assert!(output.contains(&format!("REPAIR {name} ")));
        assert!(output.contains("Verified "));
        if pass + 1 < d.passes().len() {
            let feedback = d.attempt(pass + 1, "pr")["outputs"]["feedback"]
                .as_str()
                .unwrap();
            assert!(feedback.starts_with(&format!("REPAIR {name} ")));
            assert!(feedback.contains("node scripts/"));
            assert!(
                feedback.len() <= 4096
                    && !feedback.contains("Pixels-v1")
                    && !feedback.contains("PASS ")
            );
        }
    } else {
        assert_eq!(result["exitCode"], 78, "{name}");
        assert!(!output.contains("Verified ") && !output.contains("REPAIR "));
    }
    eprintln!("blocked {name} {}ms", result["durationMs"]);
}

async fn corrected(checks: Checks) {
    let d = run_delivery("delivery,reject,commit,commit", 1, "SUCCESS", checks).await;
    assert_eq!(d.run["status"], "succeeded", "{}", d.run["error"]);
    assert_eq!(d.passes().len(), 4);
    assert!(d.attempt(0, "review").is_null());
    assert!(d.attempt(0, "publish").is_null());
    assert_eq!(d.attempt(1, "review")["outputs"]["approved"], false);
    assert!(d.attempt(1, "publish").is_null());
    assert_eq!(d.attempt(2, "ci")["outputs"]["status"], "failed");
    assert_eq!(d.attempt(3, "ci")["outputs"]["status"], "passed");
    let feedback = d.attempt(1, "pr")["outputs"]["feedback"].as_str().unwrap();
    assert!(feedback.starts_with("REPAIR delivery ") && feedback.contains("--local delivery"));
    assert!(feedback.len() <= 4096 && !feedback.contains("PASS") && !feedback.contains("Verified"));
    assert!(
        d.attempt(1, "implement")["prompt"]
            .as_str()
            .unwrap()
            .contains(feedback)
    );
    eprintln!("repair {} bytes", feedback.len());
    let mut heads = std::collections::HashSet::new();
    let mut proofs = std::collections::HashSet::new();
    let s = d.remote.lock().unwrap();
    assert_eq!((s.pushes.len(), s.opened, s.merges), (2, 1, 1));
    for pass in 0..4 {
        let head = &d.attempt(pass, "implement")["outputs"]["head"];
        assert!(heads.insert(head));
        for id in ["quality", "build", "test"] {
            let result = &d.attempt(pass, id)["outputs"];
            assert_eq!(result["timedOut"], false);
            assert_eq!(
                result["exitCode"],
                if pass == 0 && id == "test" { 42 } else { 0 }
            );
        }
        if checks != Checks::Quick {
            let out = d.attempt(pass, "test")["outputs"]["stdout"]
                .as_str()
                .unwrap();
            let context: Value =
                serde_json::from_str(out.lines().find(|l| l.starts_with('{')).unwrap()).unwrap();
            assert_eq!(context["head"], *head);
            assert_eq!(context["iteration"], pass + 1);
            assert_eq!(context["run"], d.run["id"]);
            assert_eq!(context["attempt"], 1);
            assert!(
                proofs.insert(
                    out.lines()
                        .last()
                        .unwrap()
                        .strip_prefix("Verified ")
                        .unwrap()
                )
            );
            if pass > 0 {
                for group in inventory() {
                    assert!(out.contains(&format!("PASS {group} ")), "{group}");
                }
            }
        }
        if pass == 0 {
            continue;
        }
        let review = &d.attempt(pass, "review")["outputs"];
        assert_eq!(review["reviewedHead"], *head);
        let reports = review["reports"].as_array().unwrap();
        assert_eq!(reports.len(), 2);
        assert!(reports.iter().all(|r| r["head"] == *head));
        if pass >= 2 {
            assert_eq!(s.pushes[pass - 2], head.as_str().unwrap());
            assert_eq!(d.attempt(pass, "publish")["outputs"]["head"], *head);
            assert_eq!(d.attempt(pass, "ci")["outputs"]["head"], *head);
        }
    }
}
