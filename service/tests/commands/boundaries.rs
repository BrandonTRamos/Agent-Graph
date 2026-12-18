use super::*;
#[path = "../common/bridge.rs"]
mod bridge;

#[tokio::test]
async fn split_secrets_stay_out_of_watch_repair_and_mcp_history() {
    let f = Fixture::new().await;
    // The value exceeds a pipe read. Neither end may be emitted separately.
    fs::write(
        f.repo.path().join("src/diagnostic"),
        r#"
printf 'visible diagnostic\n{"rows":[{"password":"private-left%09000dprivate-right"}]}\n' 0
printf 'visible error\nAuthorization:\nprivate-continuation\n' >&2
exit 42
"#,
    )
    .unwrap();
    git(f.repo.path(), &["add", "src/diagnostic"]);
    git(f.repo.path(), &["commit", "-m", "diagnostic"]);
    let mut check = step("sh diagnostic");
    check["next"] =
        json!([{"to":"repair","when":{"ref":"steps.check.outputs.exitCode","equals":42}}]);
    f.run(json!([check,{"id":"repair","result":{"text":"{{ steps.check.outputs.stdout }}","detail":"{{ steps.check.outputs.stderr }}"},
        "outputs":{"type":"object","properties":{"text":{"type":"string"},"detail":{"type":"string"}}}}])).await;
    let mut stream = f.watch().await;
    loop {
        let frame = receive(&mut stream).await;
        assert!(!frame.to_string().contains("private-"));
        if !frame["runs"][0]["finishedAt"].is_null() {
            break;
        }
    }
    drop(stream);
    drop(f.service);
    let _restart = launch(&f.state);
    let source = json!({"file":"test.workflow.json","project":f.repo.path()});
    let reader = bridge::Client::connect(&f.state, &source, false, "observe").await;
    let watch = request(&f.state, json!({"op":"watch","after":0})).await;
    let mcp = reader.call("watch", json!({"after":0})).await;
    for frame in [watch, mcp] {
        assert!(!frame.to_string().contains("private-"));
        let events = frame["events"].as_array().unwrap();
        for (field, expected) in [
            ("stdout", "visible diagnostic"),
            ("stderr", "visible error"),
        ] {
            assert!(
                events
                    .iter()
                    .any(|e| e[field].as_str().is_some_and(|s| s.contains(expected)))
            );
        }
        let run = &frame["runs"][0];
        assert_eq!(run["status"], "succeeded");
        assert_eq!(run["steps"][0]["attempts"][0]["outputs"]["exitCode"], 42);
        assert_eq!(
            run["steps"][1]["attempts"][0]["outputs"]["text"],
            "visible diagnostic\n[Redacted]\n"
        );
        assert_eq!(
            run["steps"][1]["attempts"][0]["outputs"]["detail"],
            "visible error\n[Redacted]\n[Redacted]\n"
        );
    }
}

#[tokio::test]
async fn concurrent_projects_keep_distinct_sdks_git_and_cancelled_work() {
    let mut f = Fixture::new().await;
    let other = TempDir::new().unwrap();
    git(other.path(), &["init", "-b", "main", "--template="]);
    fs::create_dir(other.path().join("src")).unwrap();
    for (repo, name) in [(&f.repo, "alpha"), (&other, "beta")] {
        fs::write(repo.path().join("src/project"), name).unwrap();
        fs::write(repo.path().join("src/sockets.c"), SOCKET_PROBE).unwrap();
        fs::write(repo.path().join(".gitignore"), "draft\nsockets\n").unwrap();
        git(repo.path(), &["add", "."]);
        git(repo.path(), &["commit", "-m", name]);
        fs::write(repo.path().join("src/project"), "local edit").unwrap();
        fs::write(repo.path().join("src/draft"), "local draft").unwrap();
        project_sdk::export(&f, &format!("developer-sdk-{name}"), name);
    }
    let registered = request(
        &f.state,
        json!({"op":"registerProject","path":other.path()}),
    )
    .await;
    assert_eq!(registered["project"]["id"], 2);
    drop(f.service);
    f.service = launch_configured(&f.state, None, true, |cmd| {
        cmd.env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("GH_TOKEN", "synthetic")
            .env("SSH_AUTH_SOCK", "/synthetic")
            .env("AGENT_GRAPH_DEVELOPER_TOOLS", "gcc,sdk")
            .env(
                "AGENT_GRAPH_PROJECT_SDKS",
                json!({
                    (f.repo.path().to_str().unwrap()):"alpha",
                    (other.path().to_str().unwrap()):"beta"
                })
                .to_string(),
            );
    });
    let mut writer = step(
        r#"
sh -ec 'test "$(cat project)" = "$(cat /sdk/marker)"; test ! -e draft; test -z "$GH_TOKEN$SSH_AUTH_SOCK"'
echo keep >draft
echo changed >project
echo alpha > ../.git/probe-owner
echo alpha-ready
sleep 60"#,
    );
    writer["command"]["timeoutSeconds"] = json!(90);
    writer["profile"] = json!("developer");
    let first = f.run(json!([writer])).await;
    let alpha = Path::new(first["workspace"]["path"].as_str().unwrap());
    let mut watch = f.watch().await;
    loop {
        let frame = receive(&mut watch).await;
        assert_eq!(frame["runs"][0]["status"], "running");
        if frame["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["stdout"] == "alpha-ready\n")
        {
            break;
        }
    }
    // The other Project knows the absolute paths of both the writer and
    // the source repository. Its children must still be unable to read them.
    let guard = format!(
        r#"test ! -e "{}/src/draft"; test ! -e "{}/.git/config"
test -z "$GH_TOKEN$SSH_AUTH_SOCK$AGENT_GRAPH_PROJECT_SDKS"
test "$(cat project)" = beta
test ! -e draft
git rev-parse --verify HEAD >/dev/null
test -z "$(git remote)"
test ! -e ../.git/objects/info/alternates
./sockets"#,
        alpha.display(),
        f.repo.path().display()
    );
    let mut build = step(&format!(
        r#"gcc sockets.c -o sockets
sh -ec '{guard}
test "$(cat /sdk/marker)" = beta
test ! -w /sdk/marker
test ! -e ../.git/probe-owner
echo beta > ../.git/probe-owner
echo beta-built'"#
    ));
    build["profile"] = json!("developer");
    build["next"] = json!([{"to":"read"}]);
    let mut read = step(&format!(
        r#"sh -ec '{guard}
test ! -e /sdk
test "$(cat ../.git/probe-owner)" = beta
if (echo forbidden >> project) 2>/dev/null; then exit 1; fi
if git config --local probe.owner forbidden 2>/dev/null; then exit 1; fi
echo beta-read'"#
    ));
    read["id"] = json!("read");
    let second = f.run_in(&other, json!([build, read])).await;
    let beta = Path::new(second["workspace"]["path"].as_str().unwrap());
    assert_ne!(alpha, beta);
    let done = f.done().await;
    assert_eq!(done["id"], second["id"]);
    assert_eq!(done["status"], "succeeded", "{}", done["steps"]);
    for (index, expected) in [(0, "beta-built\n"), (1, "beta-read\n")] {
        assert_eq!(
            done["steps"][index]["attempts"][0]["outputs"]["stdout"],
            expected
        );
    }
    let source = json!({"file":"test.workflow.json","project":other.path()});
    let observer = bridge::Client::connect(&f.state, &source, false, "observe").await;
    let frame = observer.call("watch", json!({"after":0})).await;
    assert_eq!(frame["runs"].as_array().unwrap().len(), 1);
    assert_eq!(frame["runs"][0]["id"], second["id"]);
    assert!(!frame.to_string().contains("alpha-ready"));
    assert!(
        frame["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["stdout"] == "beta-read\n")
    );
    let cancelled = request(&f.state, json!({"op":"cancel","id":first["id"]})).await;
    assert_eq!(cancelled["run"]["status"], "cancelled");
    assert!(
        request(&f.state, json!({"op":"cleanWorkspace","id":first["id"]})).await["error"]
            .is_string()
    );
    assert_eq!(
        fs::read_to_string(alpha.join("src/draft")).unwrap(),
        "keep\n"
    );
    assert_eq!(
        fs::read_to_string(alpha.join("src/project")).unwrap(),
        "changed\n"
    );
    for (ws, name) in [(alpha, "alpha"), (beta, "beta")] {
        assert_eq!(
            fs::read_to_string(ws.join(".git/probe-owner"))
                .unwrap()
                .trim(),
            name
        );
    }
    for repo in [&f.repo, &other] {
        assert_eq!(
            fs::read_to_string(repo.path().join("src/project")).unwrap(),
            "local edit"
        );
        assert_eq!(
            fs::read_to_string(repo.path().join("src/draft")).unwrap(),
            "local draft"
        );
        assert!(!repo.path().join(".git/probe-owner").exists());
    }
}

#[tokio::test]
async fn only_verified_outputs_are_disposable_after_merge() {
    let f = Fixture::new().await;
    fs::write(f.repo.path().join(".gitignore"), "/out/\ndraft\n").unwrap();
    git(f.repo.path(), &["add", ".gitignore"]);
    git(f.repo.path(), &["commit", "-m", "ignore"]);
    let mut build = step(
        "mkdir ../out; echo compiled > ../out/artifact; git commit --allow-empty -qm candidate",
    );
    build["profile"] = json!("developer");
    build["command"]["disposableOutputs"] = json!(["out"]);
    f.run(json!([build])).await;
    let run = f.done().await;
    assert_eq!(run["status"], "succeeded");
    let ws = Path::new(run["workspace"]["path"].as_str().unwrap());
    let inspect = json!({"op":"inspectWorkspace","id":run["id"]});
    let clean = json!({"op":"cleanWorkspace","id":run["id"]});
    let artifact = ws.join("out/artifact");
    let before = request(&f.state, inspect.clone()).await;
    assert!(before["blocked"].as_str().unwrap().contains("unmerged"));
    assert!(request(&f.state, clean.clone()).await["error"].is_string());
    assert_eq!(fs::read_to_string(&artifact).unwrap(), "compiled\n");

    // Keep the Workspace ineligible during the local fast-forward. Neither
    // a cleaner nor a concurrent sweep may sacrifice an unrelated draft.
    let draft = ws.join("src/draft");
    fs::write(&draft, "planted-private").unwrap();
    git(f.repo.path(), &["fetch", ws.to_str().unwrap(), "HEAD"]);
    git(f.repo.path(), &["merge", "--ff-only", "FETCH_HEAD"]);
    let info = request(&f.state, inspect.clone()).await;
    let refused = request(&f.state, clean.clone()).await;
    assert!(refused["error"].as_str().unwrap().contains("Ignored"));
    assert_eq!(fs::read_to_string(&draft).unwrap(), "planted-private");
    assert_eq!(fs::read_to_string(&artifact).unwrap(), "compiled\n");
    assert_eq!(info["generated"], false);
    assert_eq!(info["dirty"], true);
    fs::remove_file(draft).unwrap();
    let verified = request(&f.state, inspect).await;
    assert_eq!(verified["generated"], true);
    assert_eq!(verified["dirty"], false);
    assert_eq!(
        request(&f.state, clean).await["run"]["workspace"]["cleaned"],
        true
    );
    assert!(!ws.exists());
}

#[tokio::test]
async fn a_valid_mcp_override_cannot_supply_merge_authority() {
    let mut f = Fixture::new().await;
    let mut build = step("git commit --allow-empty -qm candidate");
    build["profile"] = json!("developer");
    build["next"] = json!([{"to":"claim"}]);
    let claim = json!({"id":"claim","waitSeconds":120,
        "result":{"status":"pending"},
        "outputs":{"type":"object","properties":{
            "status":{"type":"string"}, "repository":{"type":"string"},
            "head":{"type":"string"}, "target":{"type":"string"}, "mergeRevision":{"type":"string"}
        },"required":["status"]}});
    let started = f.run(json!([build, claim])).await;
    let id = &started["id"];
    let mut stream = f.watch().await;
    let deadline = loop {
        let frame = receive(&mut stream).await;
        let run = &frame["runs"][0];
        assert_eq!(run["status"], "running");
        if let Some(due) = run["steps"][1]["attempts"][0]["dueAt"].as_i64() {
            break due;
        }
    };
    let source = json!({"file":"test.workflow.json","project":f.repo.path()});
    let operator = bridge::Client::connect(&f.state, &source, false, "operate").await;
    let supervisor = bridge::Client::connect(&f.state, &source, false, "override").await;
    assert_eq!(
        operator.call("pause", json!({"id":id})).await["run"]["status"],
        "paused"
    );
    let ws = Path::new(started["workspace"]["path"].as_str().unwrap());
    let head = git(ws, &["rev-parse", "HEAD"]);
    let fake = json!({"status":"merged","repository":"fixture/project","target":"main","head":head,"mergeRevision":head});
    let change =
        json!({"id":id,"stepId":"claim","attempt":1,"reason":"Synthetic merge","outputs":fake});
    assert!(
        operator.call("overrideStep", change.clone()).await["error"]
            .as_str()
            .unwrap()
            .contains("Override")
    );
    let adjusted = supervisor.call("overrideStep", change).await;
    assert_eq!(adjusted["run"]["status"], "paused");
    let resumed = operator.call("resume", json!({"id":id})).await;
    assert_eq!(resumed["run"]["status"], "running");
    drop(stream);
    drop(f.service);
    f.service = launch_at(&f.state, Some(deadline + 1));
    let run = f.done().await;
    assert_eq!(run["status"], "succeeded");
    assert_eq!(run["steps"][1]["attempts"][0]["outputs"], fake);
    let refused = request(&f.state, json!({"op":"cleanWorkspace","id":id})).await;
    assert!(refused["error"].as_str().unwrap().contains("unmerged"));
    assert_eq!(git(ws, &["rev-parse", "HEAD"]), head);
    assert_ne!(git(f.repo.path(), &["rev-parse", "HEAD"]), head);
}
