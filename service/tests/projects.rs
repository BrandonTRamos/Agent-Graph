mod common;
use common::*;
use serde_json::{Value, json};
use std::{fs, path::Path};
use tempfile::TempDir;

fn repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    git(dir.path(), &["init", "-b", "main"]);
    fs::write(dir.path().join("file"), "committed").unwrap();
    git(dir.path(), &["add", "."]);
    git(dir.path(), &["commit", "-m", "base"]);
    dir
}
async fn register(state: &TempDir, repo: &TempDir) -> Value {
    let reply = request(state, json!({"op":"registerProject","path":repo.path()})).await;
    assert!(reply["project"]["id"].is_number(), "{reply}");
    reply["project"].clone()
}
#[tokio::test]
async fn inspect_multiple_projects_after_restart_without_changing_checkouts() {
    let state = TempDir::new().unwrap();
    let service = launch(&state);
    let a = repo();
    let b = repo();
    git(a.path(), &["branch", "other"]);
    fs::write(a.path().join("file"), "unfinished").unwrap();
    let first = register(&state, &a).await;
    assert_eq!(first["branches"], json!(["main", "other"]));
    assert_eq!(first["branch"], "main");
    assert_eq!(first["dirty"], true);
    assert_eq!(first, register(&state, &a).await);
    let second = register(&state, &b).await;
    assert_ne!(first["id"], second["id"]);
    let invalid = request(&state, json!({"op":"registerProject","path":state.path()})).await;
    assert!(invalid["error"].as_str().unwrap().contains("Git"));
    drop(service);
    let _restart = launch(&state);
    let projects = request(&state, json!({"op":"projects"})).await;
    assert_eq!(projects["projects"], json!([first, second]));
    assert_eq!(
        fs::read_to_string(a.path().join("file")).unwrap(),
        "unfinished"
    );
}

fn start(project: &Value) -> Value {
    json!({"op":"startProject","project":project["id"],"seconds":60})
}
fn path(ws: &Value) -> &Path {
    Path::new(ws["path"].as_str().unwrap())
}

#[tokio::test]
async fn concurrent_runs_share_only_their_own_workspace_across_steps() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let repo = repo();
    fs::write(repo.path().join("file"), "user draft").unwrap();
    let p = register(&state, &repo).await;
    let (a, b) = tokio::join!(request(&state, start(&p)), request(&state, start(&p)));
    let one = &a["run"]["workspace"];
    let two = &b["run"]["workspace"];
    assert_eq!(one["mode"], "isolated", "{a}");
    assert_eq!(one["base"], p["head"]);
    assert_eq!(one["project"], p["id"]);
    assert_ne!(one["branch"], two["branch"]);
    assert_ne!(path(one), path(two));
    for ws in [one, two] {
        assert_eq!(git(path(ws), &["branch", "--show-current"]), ws["branch"]);
        assert_eq!(git(path(ws), &["rev-parse", "HEAD"]), p["head"]);
        assert_eq!(git(path(ws), &["remote"]), "");
        assert!(path(ws).join(".git").is_dir());
        assert!(!path(ws).join(".git/objects/info/alternates").exists());
    }
    fs::write(path(one).join("file"), "writer").unwrap();
    git(path(one), &["commit", "-am", "candidate"]);
    assert_eq!(
        fs::read_to_string(path(two).join("file")).unwrap(),
        "committed"
    );
    assert_eq!(git(repo.path(), &["branch", "--list"]), "* main");
    assert_eq!(
        fs::read_to_string(repo.path().join("file")).unwrap(),
        "user draft"
    );
    let snapshot = request(&state, json!({"op":"watch","after":0})).await;
    assert_eq!(snapshot["runs"].as_array().unwrap().len(), 2);
    for event in snapshot["events"].as_array().unwrap() {
        assert_eq!(event["kind"], "started");
        assert_eq!(event["project"], p["id"]);
    }
}

#[tokio::test]
async fn explicitly_continue_a_branch_or_use_the_current_checkout() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let repo = repo();
    git(repo.path(), &["branch", "topic"]);
    git(repo.path(), &["commit", "--allow-empty", "-m", "ahead"]);
    fs::write(repo.path().join("file"), "user draft").unwrap();
    let p = register(&state, &repo).await;
    let mut op = start(&p);
    op["mode"] = json!("existing");
    for missing in ["absent", "main~1", "--help", "refs/heads/main", ""] {
        op["branch"] = json!(missing);
        let reply = request(&state, op.clone()).await;
        assert!(
            reply["error"].as_str().unwrap().contains("branch"),
            "{reply}"
        );
    }
    op["branch"] = json!("topic");
    let reply = request(&state, op).await;
    let ws = &reply["run"]["workspace"];
    assert_eq!(ws["branch"], "topic");
    assert_eq!(
        git(path(ws), &["rev-parse", "HEAD"]),
        git(repo.path(), &["rev-parse", "topic"])
    );
    assert_ne!(path(ws), repo.path());
    let mut op = start(&p);
    op["mode"] = json!("current");
    let checkout = request(&state, op.clone()).await;
    assert_eq!(path(&checkout["run"]["workspace"]), repo.path());
    assert!(request(&state, op).await["error"].is_string());
    assert_eq!(git(repo.path(), &["branch", "--show-current"]), "main");
    assert_eq!(
        fs::read_to_string(repo.path().join("file")).unwrap(),
        "user draft"
    );
}

#[tokio::test]
async fn aborted_copy_leaves_no_workspace_run_or_checkout_changes() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let repo = repo();
    let p = register(&state, &repo).await;
    // Damage an object in this fixture so Git fails after creating the destination.
    let blob = git(repo.path(), &["rev-parse", "HEAD:file"]);
    fs::remove_file(
        repo.path()
            .join(".git/objects")
            .join(&blob[..2])
            .join(&blob[2..]),
    )
    .unwrap();
    let reply = request(&state, start(&p)).await;
    assert!(reply["error"].is_string(), "{reply}");
    assert_eq!(
        request(&state, json!({"op":"watch","after":0})).await["cursor"],
        0
    );
    assert_eq!(
        fs::read_dir(state.path().join("agent-graph/workspaces"))
            .unwrap()
            .count(),
        0
    );
    assert_eq!(git(repo.path(), &["branch", "--list"]), "* main");
    assert_eq!(
        fs::read_to_string(repo.path().join("file")).unwrap(),
        "committed"
    );
}
async fn action(state: &TempDir, run: &Value, op: &str) -> Value {
    request(state, json!({"op":op,"id":run["id"]})).await
}

#[tokio::test]
async fn dirty_cancellation_reports_retention_and_can_be_recovered_after_restart() {
    let state = TempDir::new().unwrap();
    let service = launch(&state);
    let repo = repo();
    let p = register(&state, &repo).await;
    let run = &request(&state, start(&p)).await["run"];
    let draft = path(&run["workspace"]).join("draft");
    fs::write(&draft, "precious").unwrap();
    let cancelled = action(&state, run, "cancel").await;
    let inspection = action(&state, run, "inspectWorkspace").await;
    assert_eq!(inspection["dirty"], true, "{inspection}");
    assert_eq!(
        inspection["retainUntil"].as_i64().unwrap()
            - cancelled["run"]["finishedAt"].as_i64().unwrap(),
        7 * 86400000
    );
    assert!(inspection["blocked"].as_str().unwrap().contains("changes"));
    assert!(action(&state, run, "cleanWorkspace").await["error"].is_string());
    let result = action(&state, run, "recoverWorkspace").await;
    assert_eq!(result["run"]["workspace"]["recovered"], true, "{result}");
    drop(service);
    let _restart = launch(&state);
    let snapshot = request(&state, json!({"op":"watch","after":0})).await;
    assert_eq!(snapshot["events"][2]["kind"], "workspaceRecovered");
    assert_eq!(snapshot["runs"][0]["workspace"]["recovered"], true);
    assert_eq!(fs::read_to_string(draft).unwrap(), "precious");
}

#[tokio::test]
async fn cleanup_requires_proof_of_ownership_clean_files_and_merged_history() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let repo = repo();
    let p = register(&state, &repo).await;
    let run = &request(&state, start(&p)).await["run"];
    let work = path(&run["workspace"]);
    assert!(action(&state, run, "cleanWorkspace").await["error"].is_string());
    fs::write(work.join("file"), "change").unwrap();
    fs::write(work.join(".gitignore"), "ignored").unwrap();
    git(work, &["add", "."]);
    git(work, &["commit", "-m", "candidate"]);
    action(&state, run, "cancel").await;
    let blocked = action(&state, run, "cleanWorkspace").await;
    assert!(
        blocked["error"].as_str().unwrap().contains("unmerged"),
        "{blocked}"
    );
    git(repo.path(), &["fetch", work.to_str().unwrap(), "HEAD"]);
    git(repo.path(), &["merge", "--ff-only", "FETCH_HEAD"]);
    fs::write(work.join("ignored"), "new").unwrap();
    assert!(action(&state, run, "cleanWorkspace").await["error"].is_string());
    assert_eq!(fs::read_to_string(work.join("ignored")).unwrap(), "new");
    fs::remove_file(work.join("ignored")).unwrap();
    git(work, &["update-index", "--assume-unchanged", "file"]);
    fs::write(work.join("file"), "hidden").unwrap();
    assert!(action(&state, run, "cleanWorkspace").await["error"].is_string());
    git(work, &["update-index", "--no-assume-unchanged", "file"]);
    git(work, &["restore", "file"]);
    let inspection = action(&state, run, "inspectWorkspace").await;
    assert_eq!(inspection["blocked"], Value::Null, "{inspection}");
    let result = action(&state, run, "cleanWorkspace").await;
    assert_eq!(result["run"]["workspace"]["cleaned"], true, "{result}");
    assert!(!work.exists());
    assert_eq!(action(&state, run, "cleanWorkspace").await, result);
    assert!(action(&state, run, "retry").await["error"].is_string());
    assert_eq!(
        fs::read_to_string(repo.path().join("file")).unwrap(),
        "change"
    );
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn elapsed_retention_removes_only_safe_generated_work() {
    const DAY: i64 = 86_400_000;
    let state = TempDir::new().unwrap();
    let service = launch_at(&state, Some(10 * DAY));
    let repo = repo();
    let p = register(&state, &repo).await;
    let mut runs = vec![];
    for case in [
        "dirty",
        "unmerged",
        "recovered",
        "current",
        "existing",
        "default",
        "short",
    ] {
        let mut op = start(&p);
        match case {
            "current" => op["mode"] = json!("current"),
            "existing" => {
                op["mode"] = json!("existing");
                op["branch"] = json!("main");
            }
            "short" => op["retentionDays"] = json!(2),
            _ => {}
        }
        let run = request(&state, op).await["run"].clone();
        let work = path(&run["workspace"]);
        if case == "dirty" {
            fs::write(work.join("draft"), "keep").unwrap();
        }
        if case == "unmerged" {
            git(work, &["commit", "--allow-empty", "-m", "keep"]);
        }
        action(&state, &run, "cancel").await;
        if case == "recovered" {
            action(&state, &run, "recoverWorkspace").await;
        }
        runs.push(run);
    }
    drop(service);
    for (at, removed) in [(12 * DAY, 6), (17 * DAY, 5)] {
        let _restart = launch_at(&state, Some(at));
        let mut live = connect(&state, json!({"op":"watch","after":0})).await;
        loop {
            let frame = receive(&mut live).await;
            if frame["events"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["kind"] == "workspaceCleaned" && e["runId"] == runs[removed]["id"])
            {
                break;
            }
        }
        for (i, run) in runs.iter().enumerate() {
            assert_eq!(path(&run["workspace"]).exists(), i < removed, "Run {run}");
        }
    }
    assert_eq!(git(repo.path(), &["branch", "--list"]), "* main");
    assert_eq!(
        fs::read_to_string(path(&runs[0]["workspace"]).join("draft")).unwrap(),
        "keep"
    );
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn completed_run_is_cleaned_after_merge_into_the_selected_target() {
    let state = TempDir::new().unwrap();
    let service = launch_at(&state, Some(1000));
    let repo = repo();
    let p = register(&state, &repo).await;
    let run = &request(&state, start(&p)).await["run"];
    let work = path(&run["workspace"]);
    git(work, &["commit", "--allow-empty", "-m", "candidate"]);
    git(repo.path(), &["fetch", work.to_str().unwrap(), "HEAD"]);
    git(repo.path(), &["merge", "--ff-only", "FETCH_HEAD"]);
    drop(service);
    let _restart = launch_at(&state, Some(61000));
    let mut live = connect(&state, json!({"op":"watch","after":0})).await;
    loop {
        let frame = receive(&mut live).await;
        let restored = &frame["runs"][0];
        assert_eq!(restored["status"], "succeeded");
        assert_eq!(restored["workspace"]["path"], run["workspace"]["path"]);
        assert_eq!(restored["steps"][1]["attempts"][0]["status"], "succeeded");
        if restored["workspace"]["cleaned"] == true {
            break;
        }
    }
    assert!(!work.exists());
    assert_eq!(git(repo.path(), &["log", "-1", "--format=%s"]), "candidate");
}

#[tokio::test]
async fn managed_workspaces_cannot_be_reused_as_projects_or_replaced() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let repo = repo();
    let p = register(&state, &repo).await;
    let run = &request(&state, start(&p)).await["run"];
    let work = path(&run["workspace"]);
    let reply = request(&state, json!({"op":"registerProject","path":work})).await;
    assert!(reply["error"].is_string(), "{reply}");
    action(&state, run, "cancel").await;
    fs::rename(work, work.with_extension("kept")).unwrap();
    std::os::unix::fs::symlink(repo.path(), work).unwrap();
    assert!(action(&state, run, "cleanWorkspace").await["error"].is_string());
    assert!(action(&state, run, "retry").await["error"].is_string());
    assert_eq!(git(repo.path(), &["branch", "--list"]), "* main");
}

#[tokio::test]
async fn cleanup_rechecks_git_activity_and_preserves_work_after_a_branch_reset() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let repo = repo();
    let p = register(&state, &repo).await;
    let run = &request(&state, start(&p)).await["run"];
    let work = path(&run["workspace"]);
    action(&state, run, "cancel").await;
    assert!(action(&state, run, "inspectWorkspace").await["blocked"].is_null());
    let lock = work.join(".git/index.lock");
    fs::write(&lock, "in progress").unwrap();
    assert!(action(&state, run, "cleanWorkspace").await["error"].is_string());
    fs::remove_file(lock).unwrap();
    git(work, &["commit", "--allow-empty", "-m", "keep"]);
    let candidate = git(work, &["rev-parse", "HEAD"]);
    git(work, &["reset", "--hard", "HEAD~"]);
    assert!(action(&state, run, "cleanWorkspace").await["error"].is_string());
    assert_eq!(git(work, &["log", "-1", "--format=%s", &candidate]), "keep");
}

#[tokio::test]
async fn registered_workflow_keeps_its_private_workspace_and_snapshot_on_retry() {
    let state = TempDir::new().unwrap();
    let service = launch(&state);
    let repo = repo();
    let project = register(&state, &repo).await;
    let source = json!({"project":project["path"],"file":"review.workflow.json"});
    let mut definition: Value =
        serde_json::from_str(include_str!("../../examples/review.workflow.json")).unwrap();
    definition["steps"][0]
        .as_object_mut()
        .unwrap()
        .remove("waitSeconds");
    definition["steps"][2]["waitSeconds"] = json!(60);
    let saved = request(
        &state,
        json!({"op":"saveWorkflow","source":source,"definition":definition}),
    )
    .await;
    assert!(saved["revision"].is_string(), "{saved}");
    let start = json!({"op":"startWorkflow","source":source,"inputs":{"issue":9,"approved":false},"revision":saved["revision"]});
    let pending = request(&state, start).await;
    assert_eq!(pending["run"]["status"], "paused", "{pending}");
    let reply=request(&state,json!({"op":"decide","id":pending["run"]["id"],
        "decision":pending["run"]["authorization"]["pending"]["id"],"approve":true,"reason":"Workspace reviewed"})).await;
    let run = &reply["run"];
    let id = &run["id"];
    let ws = &run["workspace"];
    assert_eq!(ws["project"], project["id"], "{reply}");
    assert_eq!(ws["mode"], "isolated");
    assert_eq!(ws["base"], project["head"]);
    assert!(path(ws).join(".git").is_dir());
    assert_eq!(git(path(ws), &["remote"]), "");
    assert_eq!(run["steps"][2]["attempts"][0]["status"], "running");
    fs::write(path(ws).join("file"), "draft").unwrap();
    let cancelled = request(&state, json!({"op":"cancel","id":id})).await;
    assert_eq!(
        cancelled["run"]["steps"][2]["attempts"][0]["status"],
        "cancelled"
    );
    assert!(
        cancelled["run"]["remainingEffects"][0]
            .as_str()
            .unwrap()
            .contains(path(ws).to_str().unwrap())
    );
    drop(service);
    fs::write(
        repo.path()
            .join(".agent-graph/workflows/review.workflow.json"),
        "edited",
    )
    .unwrap();
    let _restart = launch(&state);
    let retried = request(&state, json!({"op":"retry","id":id})).await;
    assert_eq!(retried["run"]["workspace"], *ws);
    assert_eq!(retried["run"]["snapshot"], run["snapshot"]);
    assert_eq!(
        retried["run"]["steps"][2]["attempts"][1]["status"],
        "running"
    );
    let history = request(&state, json!({"op":"watch","after":0})).await;
    for event in history["events"].as_array().unwrap() {
        assert_eq!(event["project"], project["id"], "{event}");
    }
    assert_eq!(fs::read_to_string(path(ws).join("file")).unwrap(), "draft");
    assert_eq!(
        fs::read_to_string(repo.path().join("file")).unwrap(),
        "committed"
    );
}

#[tokio::test]
async fn workflow_authoring_cannot_write_into_another_runs_private_checkout() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let repo = repo();
    let project = register(&state, &repo).await;
    let started = request(&state, start(&project)).await;
    let workspace = path(&started["run"]["workspace"]);
    let alias = repo.path().join("alias");
    std::os::unix::fs::symlink(workspace, &alias).unwrap();
    let definition: Value =
        serde_json::from_str(include_str!("../../examples/review.workflow.json")).unwrap();
    for root in [workspace, alias.as_path()] {
        let source = json!({"project":root,"file":"review.workflow.json"});
        let reply = request(
            &state,
            json!({"op":"saveWorkflow","source":source,"definition":definition}),
        )
        .await;
        assert!(reply["error"].is_string(), "{reply}");
        assert!(!workspace.join(".agent-graph").exists());
    }
}

#[tokio::test]
async fn desktop_lists_saved_project_workflows_without_following_links() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let repo = repo();
    register(&state, &repo).await;
    let folder = repo.path().join(".agent-graph/workflows");
    fs::create_dir_all(&folder).unwrap();
    for file in ["b.workflow.json", "a.workflow.json", "script.ts"] {
        fs::write(folder.join(file), "{}").unwrap();
    }
    std::os::unix::fs::symlink("a.workflow.json", folder.join("other.workflow.json")).unwrap();
    let reply = request(&state, json!({"op":"projects"})).await;
    assert_eq!(
        reply["projects"][0]["workflows"],
        json!(["a.workflow.json", "b.workflow.json"])
    );
}

#[tokio::test]
async fn catalog_lists_workflows_by_scope_and_summarizes_steps() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let a = repo();
    let b = repo();
    let project = register(&state, &a).await;
    let other = register(&state, &b).await;
    let global = state.path().join("agent-graph/workflows");
    let local = a.path().join(".agent-graph/workflows");
    let unrelated = b.path().join(".agent-graph/workflows");
    for dir in [&global, &local, &unrelated] {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("pass.workflow.json"), r#"{"name":"Pass"}"#).unwrap();
    }
    let parent = json!({
        "name":"Deliver", "description":"Publish a reviewed change.",
        "inputs":{"properties":{"request":{}, "base":{}}}, "triggers":[{}],
        "steps":[
            {"id":"route"},
            {"id":"validate","command":{},"metadata":{"internal":true}},
            {"id":"run","name":"Retry delivery","position":{"editorGroup":"Delivery"},
             "metadata":{"summary":"Retry until approved."},"approval":"Proceed?",
             "loop":{"maxIterations":4,"steps":[{"id":"inner"}]}},
            {"id":"global","waitSeconds":1},
            {"id":"again","agent":{}},
            {"id":"result","metadata":{"internal":false}}
        ]
    });
    fs::write(local.join("z.workflow.json"), parent.to_string()).unwrap();
    fs::write(
        global.join("a.workflow.json"),
        json!({
            "name":"Audit","steps":[{"id":"check"}]
        })
        .to_string(),
    )
    .unwrap();

    let reply = request(&state, json!({"op":"listWorkflows"})).await;
    let entries = reply["workflows"].as_array().unwrap();
    assert_eq!(entries.len(), 5, "{reply}");
    assert!(
        entries[..3]
            .windows(2)
            .all(|pair| pair[0]["projectName"].as_str() <= pair[1]["projectName"].as_str())
    );
    let local: Vec<_> = entries
        .iter()
        .filter(|e| e["projectId"] == project["id"])
        .collect();
    let delivery = local[0];
    assert_eq!(
        delivery["source"],
        json!({"project":project["path"],"file":"z.workflow.json"})
    );
    assert_eq!(delivery["scope"], "project");
    assert_eq!(
        delivery["projectName"],
        a.path().file_name().unwrap().to_str().unwrap()
    );
    assert_eq!(delivery["name"], "Deliver");
    assert_eq!(delivery["description"], parent["description"]);
    assert_eq!(delivery["stepCount"], 6);
    assert_eq!(delivery["keyStepCount"], 4);
    assert_eq!(delivery["inputCount"], 2);
    assert_eq!(delivery["triggerCount"], 1);
    assert_eq!(delivery["hasApprovals"], true);
    assert_eq!(
        delivery["steps"][0],
        json!({"id":"route","kind":"data","internal":true,"approval":false})
    );
    assert_eq!(delivery["steps"][1]["internal"], true);
    assert_eq!(
        delivery["steps"][2],
        json!({
            "id":"run","kind":"loop","name":"Retry delivery","group":"Delivery",
            "summary":"Retry until approved.","internal":false,"approval":true,
            "loopMaxIterations":4
        })
    );
    assert_eq!(delivery["steps"][3]["kind"], "wait");
    assert_eq!(delivery["steps"][5]["internal"], false);
    assert_eq!(local[1]["name"], "Pass");
    let sibling = entries
        .iter()
        .find(|e| e["projectId"] == other["id"])
        .unwrap();
    assert_eq!(sibling["name"], "Pass");
    assert_eq!(entries[3]["name"], "Audit");
    assert_eq!(
        entries[4],
        json!({
            "name":"Pass","source":{"file":"pass.workflow.json"},"scope":"global",
            "steps":[],"stepCount":0,"keyStepCount":0,"inputCount":0,
            "triggerCount":0,"hasApprovals":false
        })
    );
}

#[tokio::test]
async fn catalog_handles_invalid_json_and_skips_links_and_missing_folders() {
    use std::os::unix::fs::symlink;
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let repo = repo();
    register(&state, &repo).await;
    let list = json!({"op":"listWorkflows"});
    assert_eq!(request(&state, list.clone()).await, json!({"workflows":[]}));
    let dir = state.path().join("agent-graph/workflows");
    fs::create_dir_all(&dir).unwrap();
    fs::create_dir_all(repo.path().join(".agent-graph")).unwrap();
    symlink(&dir, repo.path().join(".agent-graph/workflows")).unwrap();
    fs::write(dir.join("broken-file.workflow.json"), "{").unwrap();
    fs::write(dir.join("ignore.json"), "{}").unwrap();
    fs::create_dir(dir.join("dir.workflow.json")).unwrap();
    symlink("broken-file.workflow.json", dir.join("link.workflow.json")).unwrap();
    fs::write(
        dir.join("internal.workflow.json"),
        r#"{"metadata":{"internal":true}}"#,
    )
    .unwrap();
    fs::write(
        dir.join("helper.workflow.json"),
        json!({
            "description":"  ",
            "steps":[{"id":"r","review":{},"agent":{}},{"id":"a","agent":{}},
                {"id":"g","github":{}},{"id":"d","typescript":{},"profile":"deployment"},
                {"id":"t","typescript":{}},{"id":"c","command":{}},
                {"id":"p","parallel":{}},{"id":"w","waitSeconds":0,"approval":""}]
        })
        .to_string(),
    )
    .unwrap();
    let reply = request(&state, list).await;
    let entries = reply["workflows"].as_array().unwrap();
    assert_eq!(entries.len(), 3, "{reply}");
    assert_eq!(entries[0]["name"], "Broken file");
    assert!(entries[0]["error"].is_string());
    assert_eq!(entries[0]["steps"], json!([]));
    assert_eq!(entries[1]["name"], "Helper");
    assert!(entries[1].get("description").is_none());
    assert_eq!(entries[1]["hasApprovals"], false);
    let kinds: Vec<_> = entries[1]["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["kind"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds,
        [
            "review",
            "agent",
            "github",
            "deployment",
            "typescript",
            "command",
            "parallel",
            "wait"
        ]
    );
    assert_eq!(entries[2]["name"], "Internal");
}

#[tokio::test]
async fn catalog_requires_the_desktop_even_with_an_override_grant() {
    use futures_util::SinkExt;
    use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};

    let state = TempDir::new().unwrap();
    let service = launch(&state);
    let grant = request(
        &state,
        json!({"op":"grant","source":{"file":"release.workflow.json"},
        "label":"Supervisor","level":"override","author":true}),
    )
    .await;
    let token = grant["token"].as_str().unwrap();
    drop(service);
    let _service = launch_unprivileged(&state);
    let list = json!({"op":"listWorkflows"});
    assert!(request(&state, list.clone()).await["error"].is_string());
    let socket = tokio::net::UnixStream::connect(state.path().join("agent-graph/control.sock"))
        .await
        .unwrap();
    let mut req = "ws://localhost/".into_client_request().unwrap();
    req.headers_mut()
        .insert("authorization", format!("Bearer {token}").parse().unwrap());
    let (mut client, _) = tokio_tungstenite::client_async(req, socket).await.unwrap();
    client.send(Message::text(list.to_string())).await.unwrap();
    assert_eq!(
        receive(&mut client).await,
        json!({"error":"This operation requires a person using the desktop"})
    );
}

#[tokio::test]
async fn catalog_counts_only_top_level_steps() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let dir = state.path().join("agent-graph/workflows");
    fs::create_dir_all(&dir).unwrap();
    let wait = json!({"id":"check","waitSeconds":1});
    let parent = json!({"name":"Batch","steps":[
        {"id":"each","parallel":{"collection":"{{ inputs.items }}","steps":[wait]}},
        {"id":"spin","loop":{"steps":[wait, {"id":"more"}]}}
    ]});
    fs::write(dir.join("batch.workflow.json"), parent.to_string()).unwrap();
    let reply = request(&state, json!({"op":"listWorkflows"})).await;
    assert_eq!(reply["workflows"][0]["stepCount"], 2, "{reply}");
}

#[tokio::test]
async fn catalog_allows_a_symlinked_config_home_but_not_workflow_directories() {
    use std::os::unix::fs::symlink;
    let root = TempDir::new().unwrap();
    let config = TempDir::new_in(root.path()).unwrap();
    let state = TempDir::new_in(root.path()).unwrap();
    fs::remove_dir(state.path()).unwrap();
    symlink(config.path(), state.path()).unwrap();
    // launch sets both XDG_CONFIG_HOME and XDG_STATE_HOME to state.path().
    let _service = launch(&state);
    let dir = config.path().join("agent-graph/workflows");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("global.workflow.json"), "{}").unwrap();
    let list = json!({"op":"listWorkflows"});
    let reply = request(&state, list.clone()).await;
    assert_eq!(reply["workflows"][0]["name"], "Global", "{reply}");

    let moved = config.path().join("elsewhere");
    fs::rename(&dir, &moved).unwrap();
    symlink(&moved, &dir).unwrap();
    assert_eq!(request(&state, list.clone()).await, json!({"workflows":[]}));

    fs::remove_file(&dir).unwrap();
    fs::rename(&moved, &dir).unwrap();
    let agent = config.path().join("agent-graph");
    fs::rename(&agent, &moved).unwrap();
    symlink(moved, agent).unwrap();
    assert_eq!(request(&state, list).await, json!({"workflows":[]}));
}

#[tokio::test]
async fn catalog_reports_fifos_and_oversize_files_without_blocking() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let dir = state.path().join("agent-graph/workflows");
    fs::create_dir_all(&dir).unwrap();
    // The pinned Linux image has no mkfifo executable.
    use std::os::unix::{ffi::OsStrExt, fs::FileTypeExt};
    let fifo = dir.join("fifo.workflow.json");
    let path = std::ffi::CString::new(fifo.as_os_str().as_bytes()).unwrap();
    // SAFETY: path is a live NUL-terminated string for this call.
    assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
    assert!(fs::symlink_metadata(fifo).unwrap().file_type().is_fifo());
    let exact = String::from("{}") + &" ".repeat(1024 * 1024 - 2);
    fs::write(dir.join("exact.workflow.json"), &exact).unwrap();
    fs::write(dir.join("large.workflow.json"), exact + " ").unwrap();
    let reply = request(&state, json!({"op":"listWorkflows"})).await;
    let entries = &reply["workflows"];
    assert_eq!(entries[0]["name"], "Exact");
    assert!(entries[0].get("error").is_none());
    assert_eq!(entries[1]["error"], "Expected a regular workflow file");
    assert_eq!(entries[2]["error"], "Workflow exceeds 1 MiB");
}

#[test]
fn offline_artifact_proofs_reject_modified_and_unrelated_files() {
    assert!(
        std::process::Command::new("python3")
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/workspace_artifacts.py"
            ))
            .status()
            .unwrap()
            .success()
    );
}

#[tokio::test]
async fn inspect_large_indexes_and_ignored_trees_without_losing_blockers() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let repo = repo();
    fs::write(repo.path().join(".gitignore"), "node_modules/\n.env\n").unwrap();
    for i in 0..3000 {
        fs::write(
            repo.path()
                .join(format!("large-index-file-with-long-name-{i:05}.ts")),
            "",
        )
        .unwrap();
    }
    git(repo.path(), &["add", "."]);
    git(repo.path(), &["commit", "-m", "large"]);
    let p = register(&state, &repo).await;
    let run = &request(&state, start(&p)).await["run"];
    let work = path(&run["workspace"]);
    assert!(git(work, &["ls-files", "-v", "--stage"]).len() > 256 * 1024);
    let modules = work.join("node_modules");
    fs::create_dir(&modules).unwrap();
    for i in 0..5804 {
        fs::write(
            modules.join(format!("unverified-dependency-module-{i:05}.ts")),
            "draft",
        )
        .unwrap();
    }
    assert!(
        git(
            work,
            &[
                "status",
                "--porcelain",
                "--ignored",
                "-uall",
                "--ignore-submodules=none"
            ]
        )
        .len()
            > 256 * 1024
    );
    assert_eq!(
        action(&state, run, "inspectWorkspace").await["blocked"],
        "Run still active"
    );
    action(&state, run, "cancel").await;
    let inspection = action(&state, run, "inspectWorkspace").await;
    assert_eq!(inspection["dirty"], true, "{inspection}");
    assert!(inspection["blocked"].as_str().unwrap().contains("Ignored"));
    assert!(action(&state, run, "cleanWorkspace").await["error"].is_string());
    assert_eq!(fs::read_dir(&modules).unwrap().count(), 5804);
    fs::remove_dir_all(modules).unwrap();
    let done = action(&state, run, "cleanWorkspace").await;
    assert_eq!(done["run"]["workspace"]["cleaned"], true, "{done}");
    assert!(!work.exists());
}

// Construct an interrupted installation in a new test state directory. There
// is no Run snapshot to edit and the only data here belongs to this test.
#[tokio::test]
async fn startup_reconciles_both_sides_of_the_cleanup_commit_before_ready() {
    use std::os::unix::fs::MetadataExt;
    let state = TempDir::new().unwrap();
    let root = state.path().join("agent-graph/workspaces");
    fs::create_dir_all(&root).unwrap();
    let db = rusqlite::Connection::open(state.path().join("agent-graph/state.sqlite")).unwrap();
    db.execute_batch(
        "CREATE TABLE workspace_cleanup(original TEXT PRIMARY KEY,
        parked TEXT UNIQUE NOT NULL, device INTEGER NOT NULL, inode INTEGER NOT NULL,
        committed INTEGER NOT NULL DEFAULT 0);",
    )
    .unwrap();
    for committed in [false, true] {
        let parked = root.join(format!(".cleanup-{committed}"));
        let original = root.join(format!("run-{committed}"));
        fs::create_dir(&parked).unwrap();
        fs::write(parked.join("file"), "original").unwrap();
        let meta = parked.metadata().unwrap();
        db.execute(
            "INSERT INTO workspace_cleanup VALUES(?,?,?,?,?)",
            (
                original.to_str(),
                parked.to_str(),
                meta.dev() as i64,
                meta.ino() as i64,
                committed,
            ),
        )
        .unwrap();
    }
    drop(db);
    fs::create_dir(root.join("run-true")).unwrap();
    fs::write(root.join("run-true/file"), "replacement").unwrap();
    for _ in 0..2 {
        let _service = launch(&state);
        assert_eq!(
            fs::read_to_string(root.join("run-false/file")).unwrap(),
            "original"
        );
        assert_eq!(
            fs::read_to_string(root.join("run-true/file")).unwrap(),
            "replacement"
        );
        assert!(!root.join(".cleanup-false").exists());
        assert!(!root.join(".cleanup-true").exists());
    }
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn legacy_session_expiry_requires_unique_ownership_and_an_old_enough_directory() {
    use std::time::{SystemTime, UNIX_EPOCH};
    for newer in [false, true] {
        let state = TempDir::new().unwrap();
        let sessions = state.path().join("agent-graph/sessions");
        fs::create_dir_all(&sessions).unwrap();
        // Pre-upgrade fixture with only the old event schema. Start and
        // complete the actual Run through the local protocol below.
        let db = rusqlite::Connection::open(state.path().join("agent-graph/state.sqlite")).unwrap();
        db.execute_batch("CREATE TABLE events(seq INTEGER PRIMARY KEY, event TEXT NOT NULL);")
            .unwrap();
        let key = |n| format!("930eae6c-739e-4b64-9e46-44e10ff8a43{n}");
        for n in 1..=4 {
            fs::create_dir(sessions.join(key(n))).unwrap();
        }
        for (n, id) in [(1, 1), (2, 1), (3, 1), (3, 2), (4, 1)] {
            let mut event = json!({"kind":"sessionStarted","runId":id,"data":{"history":key(n)}});
            match n {
                1 => event["reviewerIndex"] = json!(0),
                2 => event["branchId"] = json!("left"),
                4 => event["kind"] = json!("agentResult"),
                _ => (),
            }
            db.execute("INSERT INTO events(event) VALUES(?)", [event.to_string()])
                .unwrap();
        }
        drop(db);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64;
        let finish = now + if newer { -86_400_000 } else { 86_400_000 };
        let service = launch_at(&state, Some(finish - 60_000));
        let repo = repo();
        let p = register(&state, &repo).await;
        let run = &request(&state, start(&p)).await["run"];
        assert_eq!(run["id"], 1);
        drop(service);
        let service = launch_at(&state, Some(finish));
        let frame = request(&state, json!({"op":"watch","after":0})).await;
        assert_eq!(frame["runs"][0]["status"], "succeeded");
        assert!(sessions.join(key(1)).exists());
        drop(service);
        let _restart = launch_at(&state, Some(finish + 7 * 86_400_000));
        if !newer {
            for _ in 0..100 {
                if !sessions.join(key(1)).exists() && !sessions.join(key(2)).exists() {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
            assert!(path(&run["workspace"]).is_dir());
        } else {
            let result = action(&state, run, "cleanWorkspace").await;
            assert_eq!(result["run"]["workspace"]["cleaned"], true, "{result}");
        }
        for n in 1..=4 {
            assert_eq!(sessions.join(key(n)).exists(), newer || n >= 3);
        }
    }
}

#[tokio::test]
async fn committed_parent_cleanup_reports_pending_until_removal_finishes() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let repo = repo();
    let project = register(&state, &repo).await;
    let run = &request(&state, start(&project)).await["run"];
    let original = path(&run["workspace"]);
    let meta = original.metadata().unwrap();
    action(&state, run, "cancel").await;

    // The parent directory allows parking. The tracked file is readable,
    // but the service cannot unlink it after committing the cleanup.
    fs::set_permissions(original, fs::Permissions::from_mode(0o500)).unwrap();
    for _ in 0..2 {
        let reply = action(&state, run, "cleanWorkspace").await;
        assert!(
            reply["error"].as_str().unwrap().contains("Cleanup pending"),
            "{reply}"
        );
        let info = action(&state, run, "inspectWorkspace").await;
        assert_eq!(info["cleanupPending"], true, "{info}");
        assert_eq!(info.get("head"), Some(&Value::Null));
        assert!(!original.exists());
    }
    let parked = fs::read_dir(original.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap())
        .find(|entry| entry.metadata().unwrap().ino() == meta.ino())
        .unwrap()
        .path();
    assert!(parked.join("file").is_file());
    fs::set_permissions(&parked, meta.permissions()).unwrap();
    fs::create_dir(original).unwrap();
    fs::write(original.join("draft"), "keep").unwrap();
    let done = action(&state, run, "cleanWorkspace").await;
    assert_eq!(done["run"]["workspace"]["cleaned"], true, "{done}");
    assert!(!parked.exists());
    assert_eq!(action(&state, run, "cleanWorkspace").await, done);
    assert_eq!(
        action(&state, run, "inspectWorkspace").await["cleanupPending"],
        false
    );
    assert_eq!(fs::read_to_string(original.join("draft")).unwrap(), "keep");
}

#[tokio::test]
async fn pending_restore_reports_unknown_head_and_keeps_both_directories() {
    use std::os::unix::fs::MetadataExt;
    let state = TempDir::new().unwrap();
    let service = launch(&state);
    let repo = repo();
    let project = register(&state, &repo).await;
    let run = &request(&state, start(&project)).await["run"];
    let cancelled = action(&state, run, "cancel").await;
    let original = path(&run["workspace"]);
    drop(service);

    // Offline crash fixture. A replacement occupies the original name, so
    // startup must leave the uncommitted rename pending and report it safely.
    let parked = original.with_file_name(".cleanup-interrupted");
    fs::rename(original, &parked).unwrap();
    fs::create_dir(original).unwrap();
    fs::write(original.join("file"), "replacement").unwrap();
    let meta = parked.metadata().unwrap();
    let db = rusqlite::Connection::open(state.path().join("agent-graph/state.sqlite")).unwrap();
    db.execute(
        "INSERT INTO workspace_cleanup(original,parked,device,inode) VALUES(?,?,?,?)",
        (
            original.to_str(),
            parked.to_str(),
            meta.dev() as i64,
            meta.ino() as i64,
        ),
    )
    .unwrap();
    drop(db);
    let _restart = launch(&state);
    let info = action(&state, run, "inspectWorkspace").await;
    assert_eq!(info.get("head"), Some(&Value::Null), "{info}");
    assert_eq!(info["generated"], false);
    assert_eq!(
        info["retainUntil"],
        cancelled["run"]["finishedAt"].as_i64().unwrap() + 7 * 86_400_000
    );
    assert!(info["blocked"].as_str().unwrap().contains("pending"));
    assert!(
        action(&state, run, "cleanWorkspace").await["error"]
            .as_str()
            .unwrap()
            .contains("pending")
    );
    assert_eq!(
        fs::read_to_string(original.join("file")).unwrap(),
        "replacement"
    );
    assert_eq!(
        fs::read_to_string(parked.join("file")).unwrap(),
        "committed"
    );
}

#[tokio::test]
async fn disposable_outputs_require_separate_safe_roots_on_developer_commands() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let repo = repo();
    register(&state, &repo).await;
    let source = json!({"file":"outputs.workflow.json","project":repo.path()});
    let command = |profile: &str, roots: Value| {
        json!({
            "id":"build","profile":profile,"command":{"argv":["sh","-ec","true"],"disposableOutputs":roots},
            "outputs":{"type":"object","properties":{}}
        })
    };
    let definition = |step: Value| {
        json!({"version":1,"name":"Outputs",
        "inputs":{"type":"object","properties":{}},"steps":[step]})
    };
    let valid = definition(command(
        "developer",
        json!(["out", "out-other", "web/dist"]),
    ));
    let reply = request(
        &state,
        json!({"op":"validateWorkflow","source":source,"definition":valid}),
    )
    .await;
    assert_eq!(reply["valid"], true, "{reply}");
    // Repeated roots refresh a single manifest entry, even in a Loop.
    // A text prefix ending inside a path component is not an ancestor.
    for in_loop in [false, true] {
        for (index, (first, second, allowed)) in [
            ("target", "target/npm-cache", false),
            ("target/npm-cache", "target", false),
            ("target", "target/npm-cache/logs", false),
            ("target/npm-cache", "target/npm-cache", true),
            ("target", "target-other/web", true),
        ]
        .into_iter()
        .enumerate()
        {
            let mut build = command("developer", json!([first]));
            let mut refresh = command("developer", json!([second]));
            refresh["id"] = json!("refresh");
            if in_loop {
                refresh = json!({"id":"passes","loop":{"maxIterations":2,"steps":[refresh]}});
            }
            build["next"] = json!([{"to":refresh["id"]}]);
            let mut def = definition(build);
            def["steps"].as_array_mut().unwrap().push(refresh);
            let mut file = source.clone();
            file["file"] = json!(format!("outputs-{in_loop}-{index}.workflow.json"));
            for op in ["validateWorkflow", "saveWorkflow"] {
                let reply = request(&state, json!({"op":op,"source":file,"definition":def})).await;
                if !allowed {
                    let error = reply["error"].as_str().unwrap_or_default();
                    assert!(
                        error.contains("inside")
                            && error.contains("build")
                            && error.contains("refresh"),
                        "{op} {first} {second} {reply}"
                    );
                } else if op == "validateWorkflow" {
                    assert_eq!(reply["valid"], true, "{reply}");
                } else {
                    assert!(reply["revision"].is_string(), "{reply}");
                }
            }
        }
    }
    let mut invalid = vec![command("readOnly", json!(["out"]))];
    for roots in [
        json!(["."]),
        json!([".."]),
        json!([".git"]),
        json!(["src/../out"]),
        json!(["dir/.git/objects"]),
        json!(["out/sub", "out"]),
        json!(["out", "out/sub"]),
    ] {
        invalid.push(command("developer", roots));
    }
    let parallel = json!({"id":"batch","parallel":{"concurrency":1,
        "branches":[{"id":"left","steps":[{"id":"edit","profile":"developer","prompt":"Edit",
            "agent":{"provider":"codex","model":"m","effort":"high"},
            "outputs":{"type":"object","properties":{}}}]}],
        "integration":{"validation":{"argv":["sh","-ec","true"],"disposableOutputs":["out"]}}},
        "outputs":{"type":"object","properties":{"results":{"type":"array","items":{"type":"object",
            "properties":{"id":{"type":"string"},"outputs":{"type":"object"}}}}},"required":["results"]}});
    invalid.push(parallel);
    for step in invalid {
        for op in ["validateWorkflow", "saveWorkflow"] {
            let reply = request(
                &state,
                json!({"op":op,"source":source,"definition":definition(step.clone())}),
            )
            .await;
            let error = reply["error"].as_str().unwrap_or_default();
            assert!(
                error.contains("output") || error.contains("disposableOutputs"),
                "{op} {step} {reply}"
            );
        }
    }
}

#[tokio::test]
async fn retry_waits_for_concurrent_inspection_of_a_retained_checkout() {
    let state = TempDir::new().unwrap();
    let service = launch(&state);
    let repo = repo();
    let project = register(&state, &repo).await;
    let run = &request(&state, start(&project)).await["run"];
    let work = path(&run["workspace"]);
    fs::write(work.join("draft"), "keep").unwrap();
    let cancelled = action(&state, run, "cancel").await;
    assert_eq!(cancelled["run"]["status"], "cancelled");
    drop(service);

    // Make one retry request while the startup sweep and manual inspections
    // can overlap. Transient lock contention must not become a retry error.
    let _restart = launch(&state);
    let mut first = connect(&state, json!({"op":"inspectWorkspace","id":run["id"]})).await;
    let (one, two, retry) = tokio::join!(
        receive(&mut first),
        action(&state, run, "inspectWorkspace"),
        action(&state, run, "retry"),
    );
    for inspection in [one, two] {
        assert_eq!(inspection["dirty"], true, "{inspection}");
    }
    assert_eq!(retry["run"]["status"], "running", "{retry}");
    assert_eq!(retry["run"]["workspace"], run["workspace"]);
    assert_eq!(fs::read_to_string(work.join("draft")).unwrap(), "keep");
}
