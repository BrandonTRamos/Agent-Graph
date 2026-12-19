use super::*;

fn batch(left: &str, right: &str, validation: &str) -> Value {
    let branch = |id: &str, script: &str| json!({"id":id,"steps":[agent("edit", &format!("shell: {script}"))]});
    json!({"id":"batch","parallel":{"concurrency":2,
        "branches":[branch("left",left),branch("right",right)],
        "integration":{"validation":{"argv":["sh","-ec",validation]}}},
        "outputs":{"type":"object","properties":{"results":{"type":"array","items":{"type":"object","properties":{"id":{"type":"string"},"outputs":{"type":"object"}}}}},"required":["results"]},
        "next":[{"to":"after"}]})
}
fn after(script: &str) -> Value {
    json!({"id":"after","profile":"readOnly","command":{"argv":["sh","-ec",script]},"outputs":{"type":"object","properties":{}}})
}
fn path(ws: &Value) -> &Path {
    Path::new(ws["path"].as_str().unwrap())
}

#[tokio::test]
async fn writers_commit_in_private_parallel_branches_and_publish_a_tested_merge() {
    let f = Fixture::new(false).await;
    let write = "test -z \"$(git remote)\"; test ! -e left; test ! -e right; git branch --show-current > {{ branch.id }}; git add .; git commit -m {{ branch.id }}";
    f.run(json!([
        batch(write, write, "cat left right; echo tested > scratch"),
        after("test ! -e scratch; cat left right")
    ]))
    .await;
    let run = settled(&f).await;
    assert_eq!(run["status"], "succeeded", "{run}");
    let b = &run["steps"][0]["parallel"];
    let first = &b["branches"][0]["workspace"];
    let second = &b["branches"][1]["workspace"];
    assert_ne!(first["path"], second["path"]);
    assert_ne!(first["branch"], second["branch"]);
    assert_ne!(first["branch"], run["workspace"]["branch"]);
    let lines = format!(
        "{}\n{}\n",
        first["branch"].as_str().unwrap(),
        second["branch"].as_str().unwrap()
    );
    assert_eq!(run["steps"][1]["attempts"][0]["outputs"]["stdout"], lines);
    assert_eq!(b["integration"]["status"], "integrated");
    assert_eq!(b["integration"]["validation"]["stdout"], lines);
    assert_eq!(
        b["integration"]["head"],
        git(path(&run["workspace"]), &["rev-parse", "HEAD"])
    );
    assert_eq!(git(f.repo.path(), &["branch", "--list"]), "* main");
    assert!(!f.repo.path().join("left").exists());
    drop(f._service);
    let _restart = launch(&f.state);
    let mut watch = connect(&f.state, json!({"op":"watch","after":0})).await;
    loop {
        let frame = live_receive(&mut watch).await;
        if frame["runs"][0]["steps"][0]["parallel"]["integration"]["workspace"]["cleaned"] == true {
            break;
        }
    }
    assert!(!path(first).exists() && !path(second).exists());
    assert!(!path(&b["integration"]["workspace"]).exists());
    assert!(path(&run["workspace"]).join("left").exists());
    let sessions = f.state.path().join("agent-graph/sessions");
    assert!(fs::read_dir(&sessions).unwrap().count() >= 2);
    let parent = path(&run["workspace"]);
    git(f.repo.path(), &["fetch", parent.to_str().unwrap(), "HEAD"]);
    git(f.repo.path(), &["merge", "--ff-only", "FETCH_HEAD"]);
    let done = request(&f.state, json!({"op":"cleanWorkspace","id":run["id"]})).await;
    assert_eq!(done["run"]["workspace"]["cleaned"], true, "{done}");
    assert_eq!(fs::read_dir(sessions).unwrap().count(), 0);
}

#[tokio::test]
async fn manual_cleanup_retries_committed_parallel_removal_before_checking_the_parent() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    let f = Fixture::new(false).await;
    let write = "echo done > {{ branch.id }}; git add .; git commit -m {{ branch.id }}";
    f.run(json!([
        batch(write, write, "cat left right"),
        after("cat left right")
    ]))
    .await;
    let run = settled(&f).await;
    assert_eq!(run["status"], "succeeded", "{run}");
    let parent = path(&run["workspace"]);
    let child = path(&run["steps"][0]["parallel"]["branches"][0]["workspace"]);
    let inode = child.metadata().unwrap().ino();

    // Git can still read the tracked source. The service can park and commit
    // the child, but cannot unlink src/test.c until write access is restored.
    let src = child.join("src");
    let permissions = src.metadata().unwrap().permissions();
    fs::set_permissions(&src, fs::Permissions::from_mode(0o500)).unwrap();
    let clean = json!({"op":"cleanWorkspace","id":run["id"]});
    let mut first = connect(&f.state, clean.clone()).await;
    let reply = live_receive(&mut first).await;
    assert!(
        reply["error"].as_str().unwrap().contains("unmerged"),
        "{reply}"
    );
    assert!(!child.exists() && parent.exists());
    let pending = request(&f.state, json!({"op":"inspectWorkspace","id":run["id"]})).await;
    assert_eq!(pending.get("head"), Some(&Value::Null));
    assert!(
        pending["blocked"]
            .as_str()
            .unwrap()
            .contains("Parallel Workspace cleanup pending")
    );
    let parked = fs::read_dir(child.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap())
        .find(|entry| entry.metadata().unwrap().ino() == inode)
        .unwrap()
        .path();
    assert!(parked.join("src/test.c").is_file());
    fs::set_permissions(parked.join("src"), permissions).unwrap();

    // The retry must finish the committed deletion immediately, but the
    // parent still has to pass its own merge check.
    let retry = request(&f.state, clean.clone()).await;
    assert!(
        retry["error"].as_str().unwrap().contains("unmerged"),
        "{retry}"
    );
    assert!(!parked.exists() && parent.join("left").is_file());
    git(f.repo.path(), &["fetch", parent.to_str().unwrap(), "HEAD"]);
    git(f.repo.path(), &["merge", "--ff-only", "FETCH_HEAD"]);
    let done = request(&f.state, clean).await;
    assert_eq!(done["run"]["workspace"]["cleaned"], true, "{done}");
    assert!(!parent.exists());
}

const CONFLICT: &str = "echo {{ branch.id }} > src/test.c; git commit -am {{ branch.id }}";
async fn settled(f: &Fixture) -> Value {
    let mut watch = f.watch().await;
    loop {
        let frame = live_receive(&mut watch).await;
        let run = &frame["runs"][0];
        if run["status"] != "running" {
            return run.clone();
        }
    }
}

#[tokio::test]
async fn conflict_is_resolved_by_a_fresh_agent_before_validation() {
    let f = Fixture::new(false).await;
    f.run(json!([
        batch(CONFLICT, CONFLICT, "grep resolved src/test.c"),
        after("cat src/test.c")
    ]))
    .await;
    let run = settled(&f).await;
    let join = &run["steps"][0]["parallel"]["integration"];
    assert_eq!(run["status"], "succeeded", "{join}");
    assert_eq!(
        run["steps"][1]["attempts"][0]["outputs"]["stdout"],
        "resolved\n"
    );
    assert_eq!(join["attempts"], 1);
    assert_eq!(
        git(path(&run["workspace"]), &["rev-list", "--count", "HEAD"]),
        "4"
    );
}

#[tokio::test]
async fn failed_validation_exhausts_budget_and_resume_checks_the_repair_without_repeating_writers()
{
    let f = Fixture::new(false).await;
    let write = "echo ok > {{ branch.id }}; git add .; git commit -m edit";
    f.run(json!([
        batch(write, write, "cat left right; test -e repaired"),
        after("cat repaired")
    ]))
    .await;
    let paused = settled(&f).await;
    assert_eq!(paused["status"], "paused", "{paused}");
    let join = &paused["steps"][0]["parallel"]["integration"];
    assert_eq!(join["attempts"], 2, "{join}");
    assert_eq!(join["validation"]["exitCode"], 1);
    assert_eq!(paused["steps"][1]["attempts"], json!([]));
    assert!(!path(&paused["workspace"]).join("left").exists());
    let repair = path(&join["workspace"]);
    fs::write(repair.join("repaired"), "ready").unwrap();
    git(repair, &["add", "repaired"]);
    git(repair, &["commit", "-m", "manual fix"]);
    request(&f.state, json!({"op":"resume","id":paused["id"]})).await;
    let run = settled(&f).await;
    assert_eq!(run["status"], "succeeded", "{run}");
    assert_eq!(run["steps"][1]["attempts"][0]["outputs"]["stdout"], "ready");
    let frame = live_receive(&mut f.watch().await).await;
    let count = |kind: &str| {
        frame["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["kind"] == kind)
            .count()
    };
    assert_eq!(count("branchStepStarted"), 2);
    assert_eq!(count("validationFinished"), 4);
    assert_eq!(count("resolutionStarted"), 2);
}

#[tokio::test]
async fn manual_resolution_retains_conflicts_and_rechecks_the_committed_merge() {
    let f = Fixture::new(false).await;
    let mut work = batch(CONFLICT, CONFLICT, "grep manual src/test.c");
    work["parallel"]["integration"]["resolver"] = json!("manual");
    f.run(json!([work, after("cat src/test.c")])).await;
    let paused = settled(&f).await;
    assert_eq!(paused["status"], "paused", "{paused}");
    let join = &paused["steps"][0]["parallel"]["integration"];
    assert_eq!(join["attempts"], 0);
    let repair = path(&join["workspace"]);
    assert!(git(repair, &["ls-files", "-u"]).contains("src/test.c"));
    assert_eq!(
        git(path(&paused["workspace"]), &["rev-parse", "HEAD"]),
        git(f.repo.path(), &["rev-parse", "HEAD"])
    );
    fs::write(repair.join("src/test.c"), "manual").unwrap();
    git(repair, &["commit", "-am", "resolve"]);
    request(&f.state, json!({"op":"resume","id":paused["id"]})).await;
    let run = settled(&f).await;
    assert_eq!(run["status"], "succeeded", "{run}");
    assert_eq!(
        run["steps"][1]["attempts"][0]["outputs"]["stdout"],
        "manual"
    );
}

#[tokio::test]
async fn cancellation_retains_dirty_and_unmerged_work_past_retention() {
    let f = Fixture::new(false).await;
    f.run(json!([
        batch(
            "echo keep > draft; echo ready; sleep 90",
            "echo saved > saved; git add saved; git commit -m saved",
            "false"
        ),
        after("false")
    ]))
    .await;
    wait_for_both(&f).await;
    let reply = request(&f.state, json!({"op":"cancel","id":1})).await;
    let run = &reply["run"];
    assert_eq!(run["status"], "cancelled", "{reply}");
    let branches = &run["steps"][0]["parallel"]["branches"];
    let dirty = path(&branches[0]["workspace"]);
    let committed = path(&branches[1]["workspace"]);
    for ws in [dirty, committed] {
        assert!(
            run["remainingEffects"]
                .to_string()
                .contains(ws.to_str().unwrap()),
            "{run}"
        );
    }
    drop(f._service);
    let _restart = launch_at(
        &f.state,
        Some(run["finishedAt"].as_i64().unwrap() + 8 * 86_400_000),
    );
    let clean = request(&f.state, json!({"op":"cleanWorkspace","id":1})).await;
    assert!(
        clean["error"].as_str().unwrap().contains("Parallel"),
        "{clean}"
    );
    assert_eq!(fs::read_to_string(dirty.join("draft")).unwrap(), "keep\n");
    assert_eq!(git(committed, &["show", "HEAD:saved"]), "saved");
    assert!(path(&run["workspace"]).exists());
    assert!(!f.repo.path().join("draft").exists());
}

#[tokio::test]
async fn retry_after_cancellation_keeps_a_finished_sibling_and_reuses_the_dirty_checkout() {
    let f = Fixture::new(false).await;
    let left = "if test {{ branch.attempt }} = 1; then echo wip > left; echo ready; sleep 90; else grep wip left; git add left; git commit -m left; fi";
    let right = "echo saved > right; git add right; git commit -m right";
    f.run(json!([
        batch(left, right, "cat left right"),
        after("cat left right")
    ]))
    .await;
    wait_for_both(&f).await;
    request(&f.state, json!({"op":"cancel","id":1})).await;
    request(&f.state, json!({"op":"retry","id":1})).await;
    let run = settled(&f).await;
    assert_eq!(run["status"], "succeeded", "{run}");
    let b = &run["steps"][0]["parallel"]["branches"];
    assert_eq!(b[0]["steps"][0]["attempts"].as_array().unwrap().len(), 2);
    assert_eq!(b[1]["steps"][0]["attempts"].as_array().unwrap().len(), 1);
    assert_eq!(
        run["steps"][1]["attempts"][0]["outputs"]["stdout"],
        "wip\nsaved\n"
    );
}

#[tokio::test]
async fn hidden_changes_cannot_enter_a_tested_merge_or_be_deleted() {
    let f = Fixture::new(false).await;
    let left = "git update-index --assume-unchanged src/test.c; echo hidden > src/test.c";
    let right = "echo edit > right; git add right; git commit -m edit";
    f.run(json!([batch(left, right, "true"), after("true")]))
        .await;
    let run = settled(&f).await;
    assert_eq!(run["status"], "paused", "{run}");
    let b = &run["steps"][0]["parallel"];
    assert!(
        b["integration"]["error"]
            .as_str()
            .unwrap()
            .contains("index")
    );
    assert!(!path(&run["workspace"]).join("right").exists());
    request(&f.state, json!({"op":"cancel","id":1})).await;
    let blocked = request(&f.state, json!({"op":"cleanWorkspace","id":1})).await;
    assert!(blocked["error"].is_string());
    assert_eq!(
        fs::read_to_string(path(&b["branches"][0]["workspace"]).join("src/test.c")).unwrap(),
        "hidden\n"
    );
}

async fn wait_for_both(f: &Fixture) {
    let mut watch = f.watch().await;
    let mut ready = false;
    let mut saved = false;
    while !ready || !saved {
        let frame = live_receive(&mut watch).await;
        for e in frame["events"].as_array().unwrap() {
            ready |= e["kind"] == "agentTerminal" && e["data"]["stdout"] == "ready\n";
            saved |= e["kind"] == "agentResult" && e["branchId"] == "right";
        }
        assert_eq!(frame["runs"][0]["status"], "running", "{frame}");
    }
}

#[tokio::test]
async fn unresolved_conflict_uses_the_configured_bound_and_keeps_the_merge_for_inspection() {
    let f = Fixture::new(false).await;
    // The scripted resolver only knows how to fix src/test.c.
    let clash = "echo {{ branch.id }} > other; git add other; git commit -m edit";
    let mut work = batch(clash, clash, "true");
    work["parallel"]["integration"]["maxAttempts"] = json!(1);
    work["parallel"]["integration"]["resolver"] =
        json!({"provider":"scripted","model":"fixture","effort":"high"});
    f.run(json!([work, after("true")])).await;
    let run = settled(&f).await;
    assert_eq!(run["status"], "paused", "{run}");
    let join = &run["steps"][0]["parallel"]["integration"];
    assert_eq!(join["attempts"], 1);
    assert!(join["validation"].is_null());
    assert!(git(path(&join["workspace"]), &["ls-files", "-u"]).contains("other"));
    assert_eq!(run["steps"][1]["attempts"], json!([]));
    assert!(!path(&run["workspace"]).join("other").exists());
}

#[tokio::test]
async fn collection_paths_share_their_own_checkout_across_steps_and_keep_read_only_tools_restricted()
 {
    let f = Fixture::new(false).await;
    let mut work = batch("", "", "cat left right");
    let mut read = agent("inspect", "try write");
    read["profile"] = json!("readOnly");
    work["parallel"] = json!({"collection":"{{ steps.list.outputs.items }}","concurrency":2,
       "steps":[agent("create","shell: echo {{ item.id }} > draft"),
          agent("commit","shell: mv draft {{ item.id }}; git add .; git commit -m {{ item.id }}"),read],
       "integration":{"validation":{"argv":["sh","-ec","test ! -e forbidden; cat left right"]}}});
    let list = json!({"id":"list","result":{"items":[{"id":"left"},{"id":"right"}]},
        "outputs":{"type":"object","required":["items"],"properties":{"items":{"type":"array","items":{"type":"object","properties":{"id":{"type":"string"}},"required":["id"]}}}},
        "next":[{"to":"batch"}]});
    f.run(json!([list, work, after("cat left right")])).await;
    let run = settled(&f).await;
    assert_eq!(run["status"], "succeeded", "{run}");
    let rows = &run["steps"][1]["attempts"][0]["outputs"]["results"];
    assert_eq!(
        rows,
        &json!([{"id":"left","outputs":{"answer":"blocked"}},{"id":"right","outputs":{"answer":"blocked"}}])
    );
    assert_eq!(
        run["steps"][2]["attempts"][0]["outputs"]["stdout"],
        "left\nright\n"
    );
}

#[tokio::test]
async fn pausing_during_validation_holds_publication_until_resume() {
    let f = Fixture::new(false).await;
    let write = "echo ok > {{ branch.id }}; git add .; git commit -m edit";
    f.run(json!([
        batch(write, write, "echo testing; sleep 1; cat left right"),
        after("cat left right")
    ]))
    .await;
    let mut watch = f.watch().await;
    loop {
        let frame = live_receive(&mut watch).await;
        if frame["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "commandOutput" && e["stdout"] == "testing\n")
        {
            request(&f.state, json!({"op":"pause","id":1})).await;
            break;
        }
    }
    loop {
        let frame = live_receive(&mut watch).await;
        let join = &frame["runs"][0]["steps"][0]["parallel"]["integration"];
        if join["status"] == "paused" || join["status"] == "integrated" {
            assert_eq!(join["status"], "paused", "{join}");
            assert!(!path(&frame["runs"][0]["workspace"]).join("left").exists());
            break;
        }
    }
    request(&f.state, json!({"op":"resume","id":1})).await;
    let run = settled(&f).await;
    assert_eq!(run["status"], "succeeded", "{run}");
}

#[tokio::test]
async fn restart_retains_interrupted_writer_and_retries_only_unfinished_work() {
    let mut f = Fixture::new(false).await;
    let left = "if test {{ branch.attempt }} = 1; then echo wip > left; echo ready; sleep 90; else grep wip left; git add left; git commit -m left; fi";
    let right = "echo saved > right; git add right; git commit -m right";
    f.run(json!([
        batch(left, right, "cat left right"),
        after("cat left right")
    ]))
    .await;
    wait_for_both(&f).await;
    drop(f._service);
    f._service = launch_configured(&f.state, None, true, |cmd| {
        cmd.env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("AGENT_GRAPH_TEST_PROVIDER", "1");
    });
    let stopped = settled(&f).await;
    assert_eq!(stopped["status"], "failed", "{stopped}");
    let branches = &stopped["steps"][0]["parallel"]["branches"];
    let dirty = path(&branches[0]["workspace"]);
    let committed = path(&branches[1]["workspace"]);
    assert_eq!(fs::read_to_string(dirty.join("left")).unwrap(), "wip\n");
    assert_eq!(git(committed, &["show", "HEAD:right"]), "saved");
    assert_eq!(branches[1]["status"], "succeeded");
    assert!(!path(&stopped["workspace"]).join("right").exists());
    assert_eq!(stopped["steps"][1]["attempts"], json!([]));
    assert_eq!(
        stopped["steps"][0]["attempts"][0]["recovery"]["category"],
        "interrupted"
    );
    let retry = request(&f.state, json!({"op":"retry","id":stopped["id"]})).await;
    assert!(retry["run"].is_object(), "{retry}");
    let run = settled(&f).await;
    assert_eq!(run["status"], "succeeded", "{run}");
    let batch = &run["steps"][0]["parallel"];
    assert_eq!(path(&batch["branches"][0]["workspace"]), dirty);
    assert_eq!(path(&batch["branches"][1]["workspace"]), committed);
    assert_eq!(batch["integration"]["validation"]["stdout"], "wip\nsaved\n");
    assert_eq!(
        run["steps"][1]["attempts"][0]["outputs"]["stdout"],
        "wip\nsaved\n"
    );
    let frame = live_receive(&mut f.watch().await).await;
    let events = frame["events"].as_array().unwrap();
    for kind in ["branchStepStarted", "agentResult", "agentTool"] {
        assert_eq!(
            events
                .iter()
                .filter(|e| e["kind"] == kind && e["branchId"] == "right")
                .count(),
            1,
            "{kind}"
        );
    }
    let retried = events.iter().position(|e| e["kind"] == "retried").unwrap();
    assert!(!events[retried..].iter().any(|e| e["branchId"] == "right"));
}

#[tokio::test]
async fn parallel_provider_tools_and_events_stay_in_their_assigned_branches() {
    let f = Fixture::new(false).await;
    let mut work = batch("", "", "cat left right");
    for (i, provider) in ["claude", "agy"].iter().enumerate() {
        work["parallel"]["branches"][i]["steps"] = json!([
            fixture_step(provider, "draft", "write"),
            agent(
                "commit",
                "shell: mv answer {{ branch.id }}; git add .; git commit -m {{ branch.id }}"
            )
        ]);
    }
    f.run(json!([work, after("test ! -e answer; cat left right")]))
        .await;
    let run = settled(&f).await;
    assert_eq!(run["status"], "succeeded", "{run}");
    assert_eq!(
        run["steps"][1]["attempts"][0]["outputs"]["stdout"],
        "42\n42\n"
    );
    let history = live_receive(&mut f.watch().await).await;
    for (id, provider) in [("left", "scripted-claude"), ("right", "scripted-agy")] {
        let session = history["events"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| {
                e["kind"] == "sessionStarted" && e["branchId"] == id && e["branchStepId"] == "draft"
            })
            .unwrap();
        assert_eq!(session["data"]["provider"], provider);
        assert!(session["data"].get("actions").is_none());
        assert!(session.get("reviewerIndex").is_none());
    }
}

#[tokio::test]
async fn parallel_agents_preserve_completed_sibling_when_an_agent_is_interrupted() {
    let mut f = Fixture::new(false).await;
    let mut outer = batch("", "", "");
    outer.as_object_mut().unwrap().remove("next");
    outer["parallel"]
        .as_object_mut()
        .unwrap()
        .remove("integration");
    outer["parallel"]["branches"] = json!(["hold", "finish", "third"].map(|id| {
        let mut task = agent("task", id);
        task["profile"] = json!("readOnly");
        json!({"id":id,"steps":[task]})
    }));
    f.run(json!([outer])).await;
    let mut watch = f.watch().await;
    let mut active = false;
    let mut completed = false;
    while !active || !completed {
        let frame = receive(&mut watch).await;
        for e in frame["events"].as_array().unwrap() {
            assert_ne!(e["branchId"], "third", "cap exceeded");
            if e["branchId"] == "hold" && e["kind"] == "sessionStarted" {
                active = true;
            }
            if e["branchId"] == "finish" && e["kind"] == "agentResult" {
                completed = true;
            }
        }
    }
    drop(watch);
    drop(f._service);
    f._service = launch_configured(&f.state, None, true, |c| {
        c.env_clear()
            .env("PATH", "/usr/bin")
            .env("AGENT_GRAPH_TEST_PROVIDER", "1");
    });
    // An interrupted path agent fails its path; the finished sibling keeps its
    // result and is not run again.
    let run = settled(&f).await;
    assert_eq!(run["status"], "failed", "{run}");
    let branches = &run["steps"][0]["parallel"]["branches"];
    assert_eq!(branches[0]["status"], "failed", "{run}");
    let hold = &branches[0]["steps"][0]["attempts"];
    assert_eq!(hold.as_array().unwrap().len(), 1, "{run}");
    assert_eq!(hold[0]["status"], "failed", "{run}");
    assert_eq!(hold[0]["external"]["failure"]["failure"], "interrupted");
    let finish = &branches[1]["steps"][0]["attempts"];
    assert_eq!(finish.as_array().unwrap().len(), 1);
    assert_eq!(finish[0]["outputs"]["answer"], "finish");
    assert_eq!(branches[2]["status"], "succeeded", "{run}");
    let frame = request(&f.state, json!({"op":"watch","after":0})).await;
    let mut started: Vec<_> = frame["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == "sessionStarted")
        .map(|e| e["branchId"].as_str().unwrap())
        .collect();
    started.sort();
    assert_eq!(started, ["finish", "hold", "third"]);
}

#[tokio::test]
async fn ignored_edit_in_integrated_writer_blocks_parallel_cleanup() {
    let f = Fixture::new(false).await;
    fs::write(f.repo.path().join(".gitignore"), "node_modules/\n").unwrap();
    git(f.repo.path(), &["add", ".gitignore"]);
    git(f.repo.path(), &["commit", "-m", "ignore dependencies"]);
    let write = "echo ok > {{ branch.id }}; git add .; git commit -m {{ branch.id }}";
    f.run(json!([batch(write, write, "true"), after("true")]))
        .await;
    let run = settled(&f).await;
    assert_eq!(run["status"], "succeeded", "{run}");
    let batch = &run["steps"][0]["parallel"];
    let writer = path(&batch["branches"][1]["workspace"]);
    fs::create_dir(writer.join("node_modules")).unwrap();
    let draft = writer.join("node_modules/draft");
    fs::write(&draft, "keep").unwrap();
    let blocked = request(&f.state, json!({"op":"cleanWorkspace","id":run["id"]})).await;
    assert!(
        blocked["error"].as_str().unwrap().contains("Parallel"),
        "{blocked}"
    );
    assert!(path(&batch["branches"][0]["workspace"]).is_dir());
    assert!(path(&batch["integration"]["workspace"]).is_dir());
    assert_eq!(fs::read_to_string(draft).unwrap(), "keep");
}

#[tokio::test]
async fn writer_validation_cannot_use_the_reserved_offline_launcher() {
    let f = Fixture::new(false).await;
    for argv in [
        json!(["agent-graph-offline-tests"]),
        json!(["agent-graph-offline-tests", "probe"]),
    ] {
        let mut work = batch("true", "true", "true");
        work["parallel"]["integration"]["validation"] = json!({
            "argv":argv, "environment":{"AG_HEAD":git(&f.repo, &["rev-parse","HEAD"])}
        });
        let reply = request(
            &f.state,
            json!({"op":"saveWorkflow",
            "source":{"file":"writers.workflow.json","project":f.repo.path()},
            "definition":{"version":1,"name":"Writers","inputs":{"type":"object","properties":{}},
                "steps":[work,after("true")]}}),
        )
        .await;
        assert!(
            reply["error"]
                .as_str()
                .is_some_and(|s| s.contains("agent-graph-offline-tests")),
            "{reply}"
        );
    }
}

#[tokio::test]
async fn resumed_writer_validation_rejects_an_old_reserved_command_before_launch() {
    let mut f = Fixture::new(false).await;
    let write = "echo ok > {{ branch.id }}; git add .; git commit -m edit";
    let mut work = batch(write, write, "false");
    work["parallel"]["integration"]["resolver"] = json!("manual");
    f.run(json!([work, after("true")])).await;
    let paused = settled(&f).await;
    assert_eq!(paused["status"], "paused");
    let id = paused["id"].as_i64().unwrap();
    let join = &paused["steps"][0]["parallel"]["integration"];
    assert_eq!(join["validation"]["exitCode"], 1);

    // Model a stopped older service whose frozen definition predates the
    // reservation check. Exercise resume and observe only public Run history.
    drop(f._service);
    let validation = json!({"argv":["agent-graph-offline-tests","probe"],
                            "environment":{"AG_HEAD":join["head"]}});
    let db = rusqlite::Connection::open(f.state.path().join("agent-graph/state.sqlite")).unwrap();
    assert_eq!(
        db.execute(
            "UPDATE runs SET state=json_set(state,
        '$.snapshot.definition.steps[0].parallel.integration.validation',json(?)) WHERE id=?",
            (validation.to_string(), id)
        )
        .unwrap(),
        1
    );
    drop(db);
    f._service = launch(&f.state);
    let resumed = request(&f.state, json!({"op":"resume","id":id})).await;
    assert!(resumed["run"].is_object(), "{resumed}");
    let run = settled(&f).await;
    let join = &run["steps"][0]["parallel"]["integration"];
    assert_eq!(run["status"], "paused");
    assert!(
        join["error"]
            .as_str()
            .is_some_and(|s| s.contains("agent-graph-offline-tests")),
        "{join}"
    );
    assert!(run["steps"][1]["attempts"].as_array().unwrap().is_empty());
    let frame = live_receive(&mut f.watch().await).await;
    assert_eq!(
        frame["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["kind"] == "validationStarted")
            .count(),
        1
    );
}
