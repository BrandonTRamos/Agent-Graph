use super::*;
use std::{
    path::Path,
    sync::{Arc, Mutex},
};

#[derive(Default)]
struct Remote {
    heads: Vec<String>,
    opened: usize,
    merges: usize,
    deployed: usize,
    changed_head: bool,
    stale_check: bool,
}

fn endpoint(dir: &Path, state: &mut Remote, path: &str, data: Value) -> Response {
    let read = |name: &str| {
        fs::read_to_string(dir.join("refs/heads").join(name))
            .unwrap()
            .trim()
            .to_owned()
    };
    let branch = "agent-graph/test";
    let pull = || json!({"number":7,"state":"open","head":{"sha":read(branch),"ref":branch,"repo":{"full_name":"test/demo"}},"base":{"sha":read("main"),"ref":"main"}});
    match path {
        "GET /repos/test/demo" => ok(json!({"full_name":"test/demo","permissions":{"push":true}})),
        "GET /repos/test/demo/issues/482" => ok(
            json!({"number":482,"title":"#482 Prevent duplicate exports","body":"One job per user","state":"open"}),
        ),
        p if p.starts_with("GET /repos/test/demo/git/ref/heads/") => {
            let name = p
                .strip_prefix("GET /repos/test/demo/git/ref/heads/")
                .unwrap();
            if name == branch && state.heads.is_empty() {
                return Some((404, json!({})));
            }
            ok(json!({"ref":format!("refs/heads/{name}"),"object":{"sha":read(name)}}))
        }
        "POST /test/demo.git/git-receive-pack" => {
            receive_pack(dir, data);
            state.heads.push(read(branch));
            None // lost response, observable ref
        }
        p if p.starts_with("GET /repos/test/demo/pulls?") => ok(if state.opened == 0 {
            json!([])
        } else {
            json!([pull()])
        }),
        "POST /repos/test/demo/pulls" => {
            assert_eq!(data["head"], branch);
            assert!(data["body"].as_str().unwrap().contains("Closes #482"));
            state.opened += 1;
            None // lost response, observable PR
        }
        "GET /repos/test/demo/pulls/7" => ok(pull()),
        "POST /repos/test/demo/pulls/7/requested_reviewers" => {
            assert_eq!(data["reviewers"], json!(["qa"]));
            let mut pr = pull();
            pr["requested_reviewers"] = json!([{"login":"qa"}]);
            ok(pr)
        }
        "POST /graphql" => {
            assert_eq!(data["variables"]["number"], 7);
            let mut pr = evidence();
            pr["baseRefOid"] = json!(read("main"));
            for path in [
                "/headRefOid",
                "/statusCheckRollup/commit/oid",
                "/latestOpinionatedReviews/nodes/0/commit/oid",
            ] {
                *pr.pointer_mut(path).unwrap() = json!(read(branch));
            }
            if state.heads.len() == 1 {
                pr["statusCheckRollup"]["contexts"]["nodes"][0]["conclusion"] = json!("FAILURE");
            }
            if state.changed_head {
                pr["headRefOid"] = json!(HEAD);
            }
            if state.stale_check {
                pr["statusCheckRollup"]["commit"]["oid"] = json!(state.heads[0]);
            }
            if state.merges == 1 {
                pr["state"] = json!("MERGED");
                pr["mergeCommit"] = json!({"oid":MERGED});
            }
            graphql(&pr)
        }
        "GET /repos/test/demo/actions/jobs/3/logs" => ok(json!("CI requires an audit marker")),
        "PUT /repos/test/demo/pulls/7/merge" => {
            assert_eq!(data["sha"], read(branch));
            state.merges += 1;
            None // reconcile via the merged PR
        }
        p if p
            == format!(
                "GET /repos/test/demo/deployments?sha={MERGED}&environment=Test%20East&per_page=100"
            ) =>
        {
            state.deployed += 1;
            if state.deployed == 1 {
                deployments(HEAD)
            } else {
                deployments(MERGED)
            }
        }
        "GET /repos/test/demo/deployments/88/statuses?per_page=1" => {
            deployed(if state.deployed == 2 {
                "failure"
            } else {
                "success"
            })
        }
        "GET /repos/test/demo/actions/runs/42" => actions_run(MERGED),
        _ => panic!("unexpected request {path}"),
    }
}

async fn example(mut f: Fixture, bare: &TempDir) -> Fixture {
    let project = f.repo.path();
    fs::write(project.join("test.c"), include_str!("../common/export.c")).unwrap();
    fs::write(project.join(".gitignore"), "export-test\n").unwrap();
    git(&f.repo, &["add", "."]);
    git(&f.repo, &["commit", "--amend", "-m", "harness"]);
    let base = git(&f.repo, &["rev-parse", "HEAD"]);
    git(
        &f.repo,
        &["clone", "--bare", ".", bare.path().to_str().unwrap()],
    );
    fs::write(bare.path().join("refs/heads/main"), format!("{base}\n")).unwrap();
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples");
    let dir = project.join(".agent-graph/workflows");
    fs::create_dir_all(&dir).unwrap();
    let node = Command::new("node")
        .args(["-p", "process.execPath"])
        .output()
        .unwrap();
    drop(f._service);
    f._service = launch_configured(&f.state, None, true, |cmd| {
        cmd.env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("AGENT_GRAPH_TEST_PROVIDER", "1")
            .env(
                "AGENT_GRAPH_NODE",
                String::from_utf8(node.stdout).unwrap().trim(),
            );
    });
    let root = "issue-to-pr.workflow.json";
    for file in [
        "multi-agent-review.workflow.json",
        "repair-loop.workflow.json",
        "delivery-pass.workflow.json",
        root,
    ] {
        let mut def: Value = serde_json::from_str(
            &fs::read_to_string(assets.join(file))
                .unwrap()
                .replace("EXAMPLE-REVIEWER", "qa"),
        )
        .unwrap();
        scripted(&mut def["steps"], &assets, &dir);
        let source = json!({"project":project,"file":file});
        let saved = request(
            &f.state,
            json!({"op":"saveWorkflow","source":source,"definition":def}),
        )
        .await;
        assert!(saved["revision"].is_string(), "{file} {saved}");
        request(
            &f.state,
            json!({"op":"setTrust","source":source,"trust":"trusted"}),
        )
        .await;
    }
    let started=request(&f.state,json!({"op":"startWorkflow","source":{"project":project,"file":root},"inputs":{
        "repository":"test/demo","target":"main","issue":482,"base":base,"branch":"agent-graph/test","environment":"Test East",
        "buildCommand":"gcc test.c -o export-test","testCommand":"./export-test"}})).await;
    assert_eq!(started["run"]["status"], "running", "{started}");
    assert_ne!(started["run"]["workspace"]["path"], json!(project));
    f
}

fn step<'a>(run: &'a Value, id: &str) -> &'a Value {
    run["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == id)
        .unwrap()
}
#[tokio::test]
async fn issue_to_pr_retests_and_reviews_a_ci_fix_then_verifies_only_the_merge() {
    let bare = TempDir::new().unwrap();
    let server = bare.path().to_owned();
    let remote = Arc::new(Mutex::new(Remote::default()));
    let seen = remote.clone();
    let f =
        Fixture::new(move |path, data| endpoint(&server, &mut seen.lock().unwrap(), path, data))
            .await;
    let f = example(f, &bare).await;
    let mut stream = connect(&f.state, json!({"op":"watch","after":0})).await;
    let mut replies = 0;
    let mut retries = 0;
    let mut gates = vec![];
    let mut pending = false;
    let mut answered = std::collections::HashSet::new();
    loop {
        let msg = receive(&mut stream).await;
        let run = &msg["runs"][0];
        assert!(!msg.to_string().contains(SECRET));
        pending |= msg["events"].as_array().unwrap().iter().any(|e| {
            e["kind"] == "githubProgress"
                && e["github"]["mergeRevision"] == MERGED
                && e["github"]["status"] == "pending"
        });
        let passes = step(run, "delivery")["iterations"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        if run["status"] == "succeeded" {
            assert_eq!(replies, 3);
            assert_eq!(gates, ["publish", "update", "merge", "merge", "merge"]);
            assert_eq!(retries, 3);
            assert_eq!(passes.len(), 2);
            assert!(pending);
            let s = remote.lock().unwrap();
            assert_eq!((s.opened, s.merges, s.heads.len()), (1, 1, 2));
            assert_ne!(s.heads[0], s.heads[1]);
            for (pass, head) in passes.iter().zip(&s.heads) {
                assert_eq!(pass["outputs"]["reviewedHead"], *head);
                assert_eq!(pass["outputs"]["pull"], 7);
            }
            assert_eq!(run["outputs"]["mergeRevision"], MERGED);
            assert_eq!(
                run["outputs"]["deploymentUrl"],
                "https://github.com/test/demo/actions/runs/42"
            );
            assert_eq!(git(&bare, &["show", "agent-graph/test:audit"]), "fixed");
            assert!(!f.repo.path().join("audit").exists());
            break;
        }
        if run["status"] == "failed" {
            // The first two gates race a changed ref, then an outdated rollup.
            // Restore the reviewed ref and fresh evidence before retrying.
            if retries < 2 {
                let out = &step(run, "merge")["attempts"][retries]["outputs"];
                assert_eq!(out["status"], "stale", "{}", msg["events"]);
                assert_eq!(remote.lock().unwrap().merges, 0);
                if retries == 0 {
                    assert_eq!(out["head"], HEAD);
                } else {
                    assert_eq!(out["checkHead"], remote.lock().unwrap().heads[0]);
                }
            } else {
                assert_eq!(retries, 2);
                let out = &step(run, "verify")["attempts"][0]["outputs"];
                assert_eq!(out["status"], "failed", "{}", msg["events"]);
                assert_eq!(out["deploymentId"], 88);
                assert_eq!(remote.lock().unwrap().merges, 1);
            }
            retries += 1;
            let reply = request(&f.state, json!({"op":"retry","id":run["id"]})).await;
            assert!(reply["run"].is_object(), "{reply}");
            continue;
        }
        let gate = &run["authorization"]["pending"];
        if gate.is_object() {
            if !answered.insert(gate["id"].to_string()) {
                continue;
            }
            assert_eq!(gate["kind"], "gate");
            let name = if gate["stepId"] == "merge" {
                "merge"
            } else if passes.len() == 1 {
                "publish"
            } else {
                "update"
            };
            gates.push(name);
            assert_eq!(remote.lock().unwrap().heads.len(), (gates.len() - 1).min(2));
            let pass = passes.last().unwrap();
            let head = step(pass, "repair")["attempts"][0]["outputs"]["reviewedHead"]
                .as_str()
                .unwrap();
            assert!(gate["detail"].as_str().unwrap().contains(head));
            if name == "merge" {
                let mut remote = remote.lock().unwrap();
                remote.changed_head = retries == 0;
                remote.stale_check = retries == 1;
            }
            assert_eq!(remote.lock().unwrap().merges, 0);
            let r=request(&f.state,json!({"op":"decide","id":run["id"],"decision":gate["id"],"approve":true,"reason":"Simulated test only"})).await;
            assert!(r["run"].is_object(), "{r}");
            continue;
        }
        let Some(pass) = passes.last() else { continue };
        let repair = &step(pass, "repair")["iterations"][0];
        if repair.is_null() {
            continue;
        }
        let Some(local) = step(repair, "repairLoop")["iterations"]
            .as_array()
            .and_then(|p| p.last())
        else {
            continue;
        };
        let round = &step(local, "review")["iterations"][0]["steps"][0]["attempts"][0]["resources"]
            ["round"];
        let reviewers = &round["reviewers"];
        if !(0..2).all(|i| reviewers[i]["session"]["request"] == "Verdict?") {
            continue;
        }
        if !answered.insert(round["head"].to_string()) {
            continue;
        }
        assert_eq!(step(local, "test")["attempts"][0]["outputs"]["exitCode"], 0);
        let prompt = step(local, "implement")["attempts"][0]["prompt"]
            .as_str()
            .unwrap();
        assert!(prompt.contains("One job per user"));
        assert!(prompt.contains(
            [
                "Expected jobs.length to be 1",
                "The key omits the user ID",
                "CI requires an audit marker"
            ][replies]
        ));
        for i in [1, 0] {
            let text = if i == 1 {
                "approve repair"
            } else if replies == 0 {
                "requestChanges"
            } else {
                "approve"
            };
            let r=request(&f.state,json!({"op":"sessionAction","id":run["id"],"turn":reviewers[i]["session"]["turn"],"action":"reply","text":text})).await;
            assert!(r["run"].is_object(), "{r}");
        }
        replies += 1;
    }
}

// Copy scripts and replace providers in every Step, including Loop bodies.
fn scripted(steps: &mut Value, assets: &Path, dir: &Path) {
    for step in steps.as_array_mut().unwrap() {
        if let Some(body) = step.pointer_mut("/loop/steps") {
            scripted(body, assets, dir);
        }
        if let Some(script) = step["scriptFile"].as_str() {
            fs::copy(assets.join(script), dir.join(script)).unwrap();
        }
        if step["id"] == "implement" {
            step["agent"]["provider"] = json!("scripted");
            step["agent"]["model"] = json!("fixture");
        }
        if step["id"] == "review" {
            for row in step["subworkflow"]["inputs"]["reviewers"]
                .as_array_mut()
                .unwrap()
            {
                row["provider"] = match row["provider"].as_str().unwrap() {
                    "codex" => json!("scripted"),
                    "claude" => json!("scripted-claude"),
                    _ => panic!(),
                };
                row["model"] = json!("fixture");
                row["effort"] = json!("high");
            }
        }
    }
}
