mod common;
use common::*;
use serde_json::{Value, json};
use std::{fs, path::Path};
use tempfile::TempDir;

struct Fixture {
    state: TempDir,
    repo: TempDir,
    service: Service,
}
impl Fixture {
    async fn new() -> Self {
        let state = TempDir::new().unwrap();
        let service = launch_configured(&state, None, true, |cmd| {
            cmd.env_clear()
                .env("PATH", "/usr/bin:/bin")
                .env("AGENT_GRAPH_DEVELOPER_TOOLS", "gcc,make,python3,sed")
                .env("GH_TOKEN", "synthetic-delivery-token")
                .env("AWS_SECRET_ACCESS_KEY", "synthetic-deploy-credential")
                .env("SSH_AUTH_SOCK", "/run/user/synthetic");
        });
        let repo = TempDir::new().unwrap();
        git(repo.path(), &["init", "-b", "main", "--template="]);
        fs::create_dir(repo.path().join("src")).unwrap();
        fs::write(
            repo.path().join("src/test.c"),
            "#include <stdio.h>\nint main(){puts(\"PASS\");}",
        )
        .unwrap();
        git(repo.path(), &["add", "."]);
        git(repo.path(), &["commit", "-m", "base"]);
        let r = request(&state, json!({"op":"registerProject","path":repo.path()})).await;
        assert_eq!(r["project"]["id"], 1, "{r}");
        Self {
            state,
            repo,
            service,
        }
    }
    async fn run(&self, steps: Value) -> Value {
        let source = json!({"file":"test.workflow.json","project":self.repo.path()});
        let def = json!({"version":1,"name":"Build","inputs":{"type":"object","properties":{}},"steps":steps});
        let reply = request(
            &self.state,
            json!({"op":"saveWorkflow","source":source,"definition":def}),
        )
        .await;
        assert!(reply["revision"].is_string(), "{reply}");
        let start = request(
            &self.state,
            json!({"op":"startWorkflow","source":source,"inputs":{}}),
        )
        .await;
        let run = &start["run"];
        assert_eq!(run["authorization"]["pending"]["kind"], "start", "{start}");
        let reply=request(&self.state,json!({"op":"decide","id":run["id"],"decision":run["authorization"]["pending"]["id"],"approve":true,"reason":"Disposable project"})).await;
        assert!(reply["run"].is_object(), "{reply}");
        reply["run"].clone()
    }
    async fn watch(&self) -> Client {
        connect(&self.state, json!({"op":"watch","after":0})).await
    }
    async fn done(&self) -> Value {
        let mut client = self.watch().await;
        loop {
            let msg = receive(&mut client).await;
            let run = &msg["runs"][0];
            if !run["finishedAt"].is_null() {
                return run.clone();
            }
        }
    }
}
fn step(script: &str) -> Value {
    json!({"id":"check","profile":"readOnly","command":{"argv":["sh","-ec",script],"cwd":"src","environment":{"MODE":"unit"},"timeoutSeconds":5},
 "outputs":{"type":"object","properties":{"stdout":{"type":"string"},"stderr":{"type":"string"},"exitCode":{"type":"integer"},"durationMs":{"type":"integer"},"timedOut":{"type":"boolean"}},"required":["stdout","stderr","exitCode","durationMs","timedOut"]}})
}

#[tokio::test]
async fn command_streams_before_exit_and_retains_separate_typed_results() {
    let f = Fixture::new().await;
    f.run(json!([step(
        "echo $MODE; echo diagnostic >&2; sleep 1; pwd"
    )]))
    .await;
    let mut c = f.watch().await;
    let msg = receive(&mut c).await;
    let mut early = false;
    let mut msg = msg;
    loop {
        let run = &msg["runs"][0];
        if run["status"] != "running" {
            assert_eq!(run["status"], "succeeded", "{run}");
            break;
        }
        early |= msg["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["stdout"] == "unit\n");
        msg = receive(&mut c).await;
    }
    assert!(early, "{msg}");
    let run = f.done().await;
    let out = &run["steps"][0]["attempts"][0]["outputs"];
    assert_eq!(out["stdout"], "unit\n/workspace/src\n");
    assert_eq!(out["stderr"], "diagnostic\n");
    assert_eq!(out["exitCode"], 0);
    assert_eq!(out["timedOut"], false);
    assert!(out["durationMs"].as_u64().unwrap() >= 1000);
}

#[tokio::test]
async fn exit_failure_and_timeout_are_distinct_and_only_explicit_failures_route_to_repair() {
    let f = Fixture::new().await;
    f.run(json!([step("echo broken >&2; exit 124")])).await;
    let run = f.done().await;
    assert_eq!(run["status"], "failed", "{run}");
    let a = &run["steps"][0]["attempts"][0];
    assert_eq!(a["outputs"]["exitCode"], 124);
    assert_eq!(a["outputs"]["timedOut"], false);
    assert!(a["error"].as_str().unwrap().contains("124"));
    assert_eq!(a["recovery"]["category"], "testFailure");
    let f = Fixture::new().await;
    let mut check = step("echo broken >&2; exit 17");
    check["next"] =
        json!([{"to":"repair","when":{"ref":"steps.check.outputs.exitCode","equals":17}}]);
    f.run(json!([check,{"id":"repair","result":{"details":"{{steps.check.outputs.stderr}}"},"outputs":{"type":"object","properties":{"details":{"type":"string"}}}}])).await;
    let run = f.done().await;
    assert_eq!(run["steps"][0]["attempts"][0]["status"], "failed", "{run}");
    assert_eq!(
        run["steps"][1]["attempts"][0]["outputs"]["details"], "broken\n",
        "{run}"
    );
    let f = Fixture::new().await;
    let mut check = step("echo started; sleep 10");
    check["command"]["timeoutSeconds"] = json!(1);
    f.run(json!([check])).await;
    let run = f.done().await;
    assert_eq!(run["status"], "failed");
    let a = &run["steps"][0]["attempts"][0];
    assert_eq!(a["outputs"]["timedOut"], true);
    assert_eq!(a["outputs"]["exitCode"], Value::Null);
    assert!(a["error"].as_str().unwrap().contains("timed out"));
}

#[tokio::test]
async fn developer_compiles_tests_and_commits_privately_with_no_network_or_delivery_secrets() {
    let f = Fixture::new().await;
    let mut command = step(
        r#"
   sh -ec 'test -z "$GH_TOKEN$AWS_SECRET_ACCESS_KEY$SSH_AUTH_SOCK"; test ! -e /run/user; test ! -e /home'
   gcc test.c -o test
   ./test
   gcc sockets.c -o sockets
   sh -ec ./sockets
   echo passed > result
   git add result
   git commit -m tested
 "#,
    );
    command["profile"] = json!("developer");
    fs::write(
        f.repo.path().join("src/sockets.c"),
        r#"
 #include <sys/socket.h>
 #include <errno.h>
 int main(){int families[]={AF_INET,AF_INET6,AF_UNIX};
 for(int i=0;i<3;i++) if(socket(families[i],SOCK_STREAM,0)!=-1||errno!=EPERM)return 1;
 return 0;}
 "#,
    )
    .unwrap();
    git(f.repo.path(), &["add", "."]);
    git(f.repo.path(), &["commit", "-m", "probe"]);
    f.run(json!([command])).await;
    let run = f.done().await;
    assert_eq!(run["status"], "succeeded", "{run}");
    let ws = Path::new(run["workspace"]["path"].as_str().unwrap());
    assert!(
        run["steps"][0]["attempts"][0]["outputs"]["stdout"]
            .as_str()
            .unwrap()
            .contains("PASS")
    );
    assert_eq!(git(ws, &["log", "-1", "--format=%s"]), "tested");
    assert_eq!(git(ws, &["show", "HEAD:src/result"]), "passed");
    let attempt = &run["steps"][0]["attempts"][0];
    assert!(
        attempt["diff"]
            .as_str()
            .is_some_and(|d| d.contains("src/result"))
    );
    assert!(
        attempt["artifacts"]
            .as_str()
            .is_some_and(|s| s.contains("src/test"))
    );
    assert!(!f.repo.path().join("src/result").exists());
    assert_eq!(git(f.repo.path(), &["log", "-1", "--format=%s"]), "probe");
    assert!(!f.repo.path().join("src/test").exists());
}

#[tokio::test]
async fn synthetic_credentials_are_filtered_before_events_storage_and_reconnection() {
    let f = Fixture::new().await;
    let marker = "planted-opaque-credential";
    // Assemble the marker only inside the sandbox. The retained Git files
    // can then be included in the scan without a planted false positive.
    fs::write(f.repo.path().join("src/fixture"),r#"marker=planted-opaque-
marker=${marker}credential
printf 'Authorization: Bearer %s\nGH_TOKEN=%s\n{"password":"%s"}\nghp_abcdefghijklmnopqrstuvwxyzABCDEF1234\n' "$marker" "$marker" "$marker""#).unwrap();
    git(f.repo.path(), &["add", "."]);
    git(f.repo.path(), &["commit", "-m", "fixture"]);
    f.run(json!([step(
        "printf 'token='; sleep 0.1; . ./fixture; . ./fixture >&2"
    )]))
    .await;
    let mut c = f.watch().await;
    loop {
        let msg = receive(&mut c).await;
        assert!(!msg.to_string().contains(marker) && !msg.to_string().contains("ghp_abc"));
        if msg["runs"][0]["status"] == "succeeded" {
            break;
        }
    }
    drop(c);
    drop(f.service);
    let _s = launch(&f.state);
    let msg = request(&f.state, json!({"op":"watch","after":0})).await;
    assert!(!msg.to_string().contains(marker));
    assert!(msg.to_string().contains("[Redacted]"));
    fn scan(path: &Path, marker: &str) {
        for item in fs::read_dir(path).unwrap() {
            let item = item.unwrap();
            let kind = item.file_type().unwrap();
            if kind.is_dir() {
                scan(&item.path(), marker);
            } else if kind.is_file() {
                let data = fs::read(item.path()).unwrap();
                assert!(!data.windows(marker.len()).any(|w| w == marker.as_bytes()));
            }
        }
    }
    scan(f.state.path(), marker);
    let mut unsafe_step = step("env");
    unsafe_step["command"]["environment"]["GH_TOKEN"] = json!(marker);
    let reply=request(&f.state,json!({"op":"saveWorkflow","source":{"file":"unsafe.workflow.json"},"definition":{"version":1,"name":"Unsafe","inputs":{"type":"object","properties":{}},"steps":[unsafe_step]}})).await;
    assert!(reply["error"].is_string() && !reply.to_string().contains(marker));
}

#[tokio::test]
async fn custom_profile_exposes_only_selected_tools_and_no_children() {
    let f = Fixture::new().await;
    let mut command = step("");
    command["profile"] = json!({"workspace":"readOnly","tools":["ls"],"subprocesses":false,"network":false,"credentials":[]});
    command["command"]["argv"] = json!(["ls", "/bin"]);
    f.run(json!([command])).await;
    let run = f.done().await;
    assert_eq!(
        run["steps"][0]["attempts"][0]["outputs"]["stdout"], "ls\n",
        "{run}"
    );
}

#[tokio::test]
async fn unsupported_profiles_and_lost_enforcement_block_before_payload() {
    for profile in [
        json!("maintainer"),
        json!("deployment"),
        json!({"workspace":"write","tools":["touch"],"subprocesses":false,"network":true,"credentials":[]}),
    ] {
        let f = Fixture::new().await;
        let mut command = step("");
        command["profile"] = profile;
        command["command"]["argv"] = json!(["touch", "launched"]);
        f.run(json!([command])).await;
        let run = f.done().await;
        let a = &run["steps"][0]["attempts"][0];
        assert_eq!(run["status"], "failed", "{run}");
        assert!(
            a["error"].as_str().unwrap().contains("cannot enforce"),
            "{a}"
        );
        assert!(a.get("outputs").is_none());
        assert!(
            !Path::new(run["workspace"]["path"].as_str().unwrap())
                .join("src/launched")
                .exists()
        );
    }
}

#[tokio::test]
async fn reviewer_and_descendants_cannot_write_or_read_outside_workspace() {
    let f = Fixture::new().await;
    let marker = f.state.path().join("hidden");
    fs::write(&marker, "planted").unwrap();
    std::os::unix::fs::symlink(&marker, f.repo.path().join("src/link")).unwrap();
    git(f.repo.path(), &["add", "."]);
    git(f.repo.path(), &["commit", "-m", "link"]);
    f.run(json!([step(
        "sh -c 'cat link || echo denied; echo change >test.c'"
    )]))
    .await;
    let run = f.done().await;
    assert_eq!(run["status"], "failed");
    let a = &run["steps"][0]["attempts"][0];
    assert_eq!(a["outputs"]["stdout"], "denied\n");
    assert!(
        a["outputs"]["stderr"]
            .as_str()
            .unwrap()
            .contains("Read-only")
    );
    assert_eq!(a["resources"]["network"], false);
    assert_eq!(a["profile"], "readOnly");
    assert_eq!(
        fs::read(f.repo.path().join("src/test.c")).unwrap(),
        fs::read(Path::new(run["workspace"]["path"].as_str().unwrap()).join("src/test.c")).unwrap()
    );
}

#[tokio::test]
async fn full_access_command_never_launches_before_a_separate_human_decision() {
    let f = Fixture::new().await;
    let mut command = step("echo protected");
    command["profile"] = json!("fullAccess");
    let run = f.run(json!([command])).await;
    assert_eq!(run["status"], "paused");
    assert_eq!(run["authorization"]["pending"]["kind"], "fullAccess");
    assert_eq!(run["steps"][0]["attempts"], json!([]));
    let denied=request(&f.state,json!({"op":"decide","id":run["id"],"decision":run["authorization"]["pending"]["id"],"approve":false,"reason":"No unrestricted access"})).await;
    assert_eq!(denied["run"]["status"], "failed");
    assert_eq!(denied["run"]["steps"][0]["attempts"], json!([]));
}

#[tokio::test]
async fn cancellation_reaps_detached_descendants_before_retry_and_restart_never_repeats_work() {
    for restart in [false, true] {
        let f = Fixture::new().await;
        let mut command =
            step("echo start >> launches; setsid flock child sh -c 'echo ready; sleep 60' & wait");
        command["profile"] = json!("developer");
        let run = f.run(json!([command])).await;
        let ws = Path::new(run["workspace"]["path"].as_str().unwrap()).join("src");
        let mut c = f.watch().await;
        loop {
            let frame = receive(&mut c).await;
            if frame["events"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["stdout"] == "ready\n")
            {
                break;
            }
        }
        let lock = fs::File::open(ws.join("child")).unwrap();
        assert!(lock.try_lock().is_err());
        if restart {
            drop(f.service);
            let _s = launch(&f.state);
            let snapshot = request(&f.state, json!({"op":"watch","after":0})).await;
            assert_eq!(snapshot["runs"][0]["status"], "failed");
            assert!(snapshot.to_string().contains("interrupted"));
            let attempt = &snapshot["runs"][0]["steps"][0]["attempts"][0];
            assert_eq!(attempt["recovery"]["category"], "interrupted");
            assert!(
                attempt["recovery"]["nextAction"]
                    .as_str()
                    .unwrap()
                    .contains("Workspace")
            );
        } else {
            let cancelled = request(&f.state, json!({"op":"cancel","id":run["id"]})).await;
            assert_eq!(cancelled["run"]["status"], "cancelled");
        }
        lock.try_lock().unwrap_or_else(|error| {
            panic!("detached command still running after restart={restart}: {error:?}")
        });
        assert_eq!(fs::read_to_string(ws.join("launches")).unwrap(), "start\n");
    }
}

#[tokio::test]
async fn kernel_denial_of_sandbox_setup_never_executes_or_routes_the_payload() {
    use std::os::unix::process::CommandExt;
    let mut f = Fixture::new().await;
    drop(f.service);
    f.service = launch_configured(&f.state, None, true, |cmd| {
        // Deny installing a filter in this disposable service's descendants.
        // Bubblewrap has to fail before exec. No service test switch is involved.
        unsafe {
            cmd.pre_exec(|| {
                let mut insns = [
                    libc::sock_filter {
                        code: 0x20,
                        jt: 0,
                        jf: 0,
                        k: 0,
                    },
                    libc::sock_filter {
                        code: 0x15,
                        jt: 0,
                        jf: 1,
                        k: libc::SYS_seccomp as u32,
                    },
                    libc::sock_filter {
                        code: 6,
                        jt: 0,
                        jf: 0,
                        k: libc::SECCOMP_RET_ERRNO | libc::EPERM as u32,
                    },
                    libc::sock_filter {
                        code: 0x15,
                        jt: 0,
                        jf: 3,
                        k: libc::SYS_prctl as u32,
                    },
                    libc::sock_filter {
                        code: 0x20,
                        jt: 0,
                        jf: 0,
                        k: 16,
                    },
                    libc::sock_filter {
                        code: 0x15,
                        jt: 0,
                        jf: 1,
                        k: libc::PR_SET_SECCOMP as u32,
                    },
                    libc::sock_filter {
                        code: 6,
                        jt: 0,
                        jf: 0,
                        k: libc::SECCOMP_RET_ERRNO | libc::EPERM as u32,
                    },
                    libc::sock_filter {
                        code: 6,
                        jt: 0,
                        jf: 0,
                        k: libc::SECCOMP_RET_ALLOW,
                    },
                ];
                let prog = libc::sock_fprog {
                    len: insns.len() as _,
                    filter: insns.as_mut_ptr(),
                };
                if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) < 0
                    || libc::prctl(libc::PR_SET_SECCOMP, libc::SECCOMP_MODE_FILTER, &prog) < 0
                {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
    });
    let mut command = step("echo launched > launched");
    command["profile"] = json!("developer");
    command["next"] =
        json!([{"to":"repair","when":{"ref":"steps.check.outputs.exitCode","equals":1}}]);
    f.run(json!([command,{"id":"repair","result":{},"outputs":{"type":"object","properties":{}}}]))
        .await;
    let run = f.done().await;
    assert_eq!(run["status"], "failed", "{run}");
    assert!(
        run["steps"][0]["attempts"][0]["error"]
            .as_str()
            .unwrap()
            .contains("Sandbox"),
        "{run}"
    );
    assert_eq!(run["steps"][1]["attempts"], json!([]));
    assert!(
        !Path::new(run["workspace"]["path"].as_str().unwrap())
            .join("src/launched")
            .exists()
    );
}

#[tokio::test]
async fn writer_supplied_git_metadata_cannot_redirect_later_inspection_to_the_host() {
    let f = Fixture::new().await;
    let mut command = step("git status --porcelain");
    command["profile"] = json!("developer");
    f.run(json!([command])).await;
    let run = f.done().await;
    let op = json!({"op":"inspectWorkspace","id":run["id"]});
    assert!(request(&f.state, op.clone()).await["head"].is_string());
    let ws = Path::new(run["workspace"]["path"].as_str().unwrap());
    fs::remove_file(ws.join(".git/config")).unwrap();
    std::os::unix::fs::symlink(f.repo.path().join(".git/config"), ws.join(".git/config")).unwrap();
    let reply = request(&f.state, op).await;
    assert!(reply["error"].is_string(), "{reply}");
}

async fn run_loop(f: &Fixture, steps: Value, trust: &str) -> Value {
    let source = json!({"file":"body.workflow.json","project":f.repo.path()});
    let outputs =
        json!({"type":"object","properties":{"log":{"type":"string"}},"required":["log"]});
    let body = json!({"name":"Body","version":1,"inputs":{"type":"object","properties":{}},
        "steps":steps,"outputs":outputs,"result":{"log":"{{ steps.check.outputs.stdout }}"}});
    let saved = request(
        &f.state,
        json!({"op":"saveWorkflow","source":source,"definition":body}),
    )
    .await;
    assert!(saved["revision"].is_string(), "{saved}");
    let policy = request(
        &f.state,
        json!({"op":"setTrust","source":source,"trust":trust}),
    )
    .await;
    assert_eq!(policy["trust"], trust);
    f.run(json!([{"id":"repeat","outputs":outputs,
        "subworkflow":{"scope":"project","file":"body.workflow.json","inputs":{}},
        "loop":{"until":{"ref":"loop.index","equals":2}}}]))
        .await
}

#[tokio::test]
async fn loop_commands_wait_for_each_child_approval_and_share_only_the_private_workspace() {
    let f = Fixture::new().await;
    let mut write = step("echo pass >> log");
    write["id"] = json!("write");
    write["profile"] = json!("developer");
    write["next"] = json!([{"to":"check"}]);
    let read =
        step(r#"test -z "$GH_TOKEN"; if (echo bad >>log) 2>/dev/null; then exit 1; fi; cat log"#);
    let mut run = run_loop(&f, json!([write, read]), "everyRun").await;
    let log = Path::new(run["workspace"]["path"].as_str().unwrap()).join("src/log");
    assert!(!log.exists());
    for i in 1..=2 {
        let decision = &run["authorization"]["pending"];
        assert_eq!(decision["kind"], "start", "{run}");
        assert_eq!(decision["call"]["iteration"], i);
        assert_eq!(decision["source"]["file"], "body.workflow.json");
        let mut c = f.watch().await;
        assert_eq!(receive(&mut c).await["runs"][0]["status"], "paused");
        let reply = request(
            &f.state,
            json!({"op":"decide","id":run["id"],"decision":decision["id"],
                "approve":true,"reason":"Check private build"}),
        )
        .await;
        assert_eq!(reply["run"]["status"], "running", "{reply}");
        loop {
            run = receive(&mut c).await["runs"][0].clone();
            if run["status"] != "running" {
                break;
            }
        }
        assert_eq!(
            run["status"],
            if i == 1 { "paused" } else { "succeeded" },
            "{run}"
        );
        let body = &run["steps"][0]["iterations"][i - 1];
        assert_eq!(body["outputs"]["log"], "pass\n".repeat(i));
        assert_eq!(
            body["steps"][1]["attempts"][0]["resources"]["workspace"],
            "readOnly"
        );
        assert_eq!(fs::read_to_string(&log).unwrap(), "pass\n".repeat(i));
    }
    assert!(!f.repo.path().join("src/log").exists());
    let frame = receive(&mut f.watch().await).await;
    let events = frame["events"].as_array().unwrap();
    for kind in ["commandFinished", "commandOutput"] {
        assert!(
            events.iter().any(|e| e["kind"] == kind
                && e["stepId"] == "repeat"
                && e["callPath"][0]["stepId"] == "check"
                && e["callPath"][0]["iteration"] == 2),
            "{events:?}"
        );
    }
}

#[tokio::test]
async fn nested_command_inputs_are_checked_before_saving_the_parent_or_requesting_approval() {
    let f = Fixture::new().await;
    let child = json!({"file":"nested.workflow.json","project":f.repo.path()});
    let inputs =
        json!({"type":"object","properties":{"value":{"type":"string"}},"required":["value"]});
    let outputs = json!({"type":"object","properties":{}});
    let body = json!({"name":"Nested","version":1,"inputs":inputs,
        "steps":[step("pwd")],"outputs":outputs,"result":{}});
    let reply = request(
        &f.state,
        json!({"op":"saveWorkflow","source":child,"definition":body}),
    )
    .await;
    assert!(reply["revision"].is_string(), "{reply}");
    let source = json!({"file":"parent.workflow.json","project":f.repo.path()});
    let marker = "Bearer synthetic-nested-canary";
    let mut parent = json!({"name":"Parent","version":1,"inputs":inputs,
        "steps":[{"id":"call","outputs":outputs,"subworkflow":{"scope":"project",
        "file":child["file"],"inputs":{"value":marker}}}]});
    let denied = request(
        &f.state,
        json!({"op":"saveWorkflow","source":source,"definition":parent}),
    )
    .await;
    assert!(
        denied["error"]
            .as_str()
            .is_some_and(|e| e.contains("Credential"))
    );
    assert!(!denied.to_string().contains(marker));
    parent["steps"][0]["subworkflow"]["inputs"]["value"] = json!("{{ inputs.value }}");
    let saved = request(
        &f.state,
        json!({"op":"saveWorkflow","source":source,"definition":parent}),
    )
    .await;
    assert!(saved["revision"].is_string(), "{saved}");
    let denied = request(
        &f.state,
        json!({"op":"startWorkflow","source":source,"inputs":{"value":marker}}),
    )
    .await;
    assert!(
        denied["error"]
            .as_str()
            .is_some_and(|e| e.contains("Credential"))
    );
    assert!(!denied.to_string().contains(marker));
    assert_eq!(receive(&mut f.watch().await).await["runs"], json!([]));
}

#[tokio::test]
async fn trusted_child_cannot_launch_unapproved_or_unsupported_privileged_commands() {
    for profile in [
        json!("fullAccess"),
        json!("maintainer"),
        json!("deployment"),
        json!({"workspace":"write","tools":["touch"],"subprocesses":false,
               "network":false,"credentials":["delivery"]}),
    ] {
        let f = Fixture::new().await;
        let mut command = step("");
        command["command"]["argv"] = json!(["touch", "launched"]);
        command["profile"] = profile.clone();
        let run = run_loop(&f, json!([command]), "trusted").await;
        let done = if profile == "fullAccess" {
            let pending = &run["authorization"]["pending"];
            assert_eq!(pending["kind"], "fullAccess");
            assert_eq!(pending["source"]["file"], "body.workflow.json");
            assert_eq!(pending["call"]["stepId"], "check");
            let denied = request(
                &f.state,
                json!({"op":"decide","id":run["id"],
                "decision":pending["id"],"approve":false,"reason":"No Host access"}),
            )
            .await;
            assert_eq!(
                denied["run"]["steps"][0]["iterations"][0]["steps"][0]["attempts"],
                json!([])
            );
            denied["run"].clone()
        } else {
            let done = f.done().await;
            let attempt = &done["steps"][0]["iterations"][0]["steps"][0]["attempts"][0];
            assert!(
                attempt["error"]
                    .as_str()
                    .unwrap()
                    .contains("cannot enforce"),
                "{attempt}"
            );
            assert!(attempt.get("outputs").is_none());
            done
        };
        assert_eq!(done["status"], "failed");
        assert!(
            !Path::new(done["workspace"]["path"].as_str().unwrap())
                .join("src/launched")
                .exists()
        );
    }
}

#[tokio::test]
async fn test_failure_fallback_receives_diagnostics_without_taking_success_path() {
    let f = Fixture::new().await;
    let mut check = step("echo 'duplicate export' >&2; exit 1");
    check["recovery"] = json!({"testFailure":{"fallback":"repair"}});
    check["next"] = json!([{"to":"publish"}]);
    f.run(json!([check,
        {"id":"publish","result":{},"outputs":{"type":"object","properties":{}}},
        {"id":"repair","result":{"why":"{{ steps.check.outputs.stderr }}"},
         "outputs":{"type":"object","properties":{"why":{"type":"string"}}}}
    ]))
    .await;
    let run = f.done().await;
    assert_eq!(run["status"], "succeeded", "{run}");
    let attempt = &run["steps"][0]["attempts"][0];
    assert_eq!(attempt["status"], "failed");
    assert_eq!(attempt["recovery"]["category"], "testFailure");
    assert_eq!(attempt["recovery"]["fallback"], "repair");
    let history = receive(&mut f.watch().await).await;
    let failure = history["events"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["kind"] == "stepFailed" && e["stepId"] == "check" && e["attempt"] == 1)
        .unwrap();
    assert_eq!(failure["recovery"]["fallback"], "repair");
    assert_eq!(failure["error"], attempt["error"]);
    assert_eq!(run["steps"][1]["attempts"], json!([]));
    assert_eq!(
        run["steps"][2]["attempts"][0]["outputs"]["why"],
        "duplicate export\n"
    );
}

#[tokio::test]
async fn timeout_and_provider_shaped_output_cannot_retry_or_route_a_command() {
    let f = Fixture::new().await;
    let mut check = step(r#"echo '{"failure":"network"}'; sleep 30"#);
    check["command"]["timeoutSeconds"] = json!(1);
    check["recovery"] = json!({"network":{"maxRetries":2},"testFailure":{"fallback":"repair"}});
    f.run(json!([check,{"id":"repair","result":{},"outputs":{"type":"object","properties":{}}}]))
        .await;
    let done = f.done().await;
    assert_eq!(done["status"], "failed");
    let attempts = &done["steps"][0]["attempts"];
    assert_eq!(attempts.as_array().unwrap().len(), 1);
    assert_eq!(attempts[0]["recovery"]["category"], "timeout");
    assert_eq!(done["steps"][1]["attempts"], json!([]));
}

#[tokio::test]
async fn command_can_explicitly_map_public_strings_without_shell_interpolation() {
    let f = Fixture::new().await;
    let mut check = step("printf '%s' \"$AG_TEXT\"");
    check["command"]["environment"] = json!({"AG_TEXT":"{{ steps.source.outputs.value }}"});
    check["command"]["resolveEnvironment"] = json!(true);
    let text = "$(echo expanded)";
    f.run(json!([{"id":"source","result":{"value":"$(echo expanded)"},"outputs":{"type":"object","properties":{"value":{"type":"string"}},"required":["value"]},"next":[{"to":"check"}]},check])).await;
    let run = f.done().await;
    assert_eq!(run["steps"][1]["attempts"][0]["outputs"]["stdout"], text);
}

#[tokio::test]
async fn command_references_require_an_available_string_and_a_scoped_environment() {
    let f = Fixture::new().await;
    let source = json!({"file":"check.workflow.json","project":f.repo.path()});
    for (profile, key, path, reason) in [
        ("readOnly", "AG_TEXT", "inputs.missing", "unavailable"),
        ("readOnly", "AG_TEXT", "loop.index", "Incompatible"),
        ("developer", "PATH", "inputs.value", "AG_"),
        (
            "fullAccess",
            "AG_TEXT",
            "inputs.value",
            "Developer or Read-only",
        ),
    ] {
        let mut check = step("true");
        check["profile"] = json!(profile);
        check["command"]["environment"] = json!({(key):format!("{{{{ {path} }}}}")});
        check["command"]["resolveEnvironment"] = json!(true);
        let def = json!({"name":"Command","version":1,
            "inputs":{"type":"object","properties":{"value":{"type":"string"}},"required":["value"]},
            "steps":[check]});
        let reply = request(
            &f.state,
            json!({"op":"saveWorkflow","source":source,"definition":def}),
        )
        .await;
        assert!(
            reply["error"].as_str().is_some_and(|e| e.contains(reason)),
            "{reply}"
        );
    }
}

#[tokio::test]
async fn developer_runs_host_selected_python_without_host_home() {
    let f = Fixture::new().await;
    let mut command =
        step("python3 -I -c 'import os; assert os.getenv(\"HOME\")==\"/tmp\"; print(42)'");
    command["profile"] = json!("developer");
    f.run(json!([command])).await;
    let run = f.done().await;
    assert_eq!(
        run["steps"][0]["attempts"][0]["outputs"]["stdout"], "42\n",
        "{run}"
    );
}

#[tokio::test]
async fn project_workflow_checkout_choice_survives_trigger_admission() {
    for mode in ["current", "existing"] {
        let f = Fixture::new().await;
        fs::write(f.repo.path().join("src/local"), "uncommitted").unwrap();
        let source = json!({"file":"test.workflow.json","project":f.repo.path()});
        let check = step(if mode == "current" {
            "cat local; test ! -w local"
        } else {
            "test ! -e local"
        });
        let def = json!({"version":1,"name":"Build","overlap":{"policy":"queue"},"inputs":{"type":"object","properties":{}},"steps":[check]});
        let saved = request(
            &f.state,
            json!({"op":"saveWorkflow","source":source,"definition":def}),
        )
        .await;
        assert!(saved["revision"].is_string(), "{saved}");
        let reply=request(&f.state,json!({"op":"startWorkflow","source":source,"inputs":{},"mode":mode,"branch":(mode=="existing").then_some("main"),"retentionDays":17})).await;
        let run = &reply["run"];
        assert_eq!(run["workspace"]["mode"], mode, "{reply}");
        assert_eq!(run["workspace"]["retentionDays"], 17);
        request(&f.state,json!({"op":"decide","id":run["id"],"decision":run["authorization"]["pending"]["id"],"approve":true,"reason":"Disposable project"})).await;
        let done = f.done().await;
        assert_eq!(done["status"], "succeeded", "{done}");
    }
}

#[tokio::test]
async fn parallel_subworkflow_writers_integrate_only_after_validation() {
    let f = Fixture::new().await;
    let source = json!({"file":"write.workflow.json","project":f.repo.path()});
    let mut write = step(
        "echo ready; while test ! -e proceed; do sleep 0.05; done; rm proceed; echo written > $AG_NAME; git add $AG_NAME; git commit -m written",
    );
    write["profile"] = json!("developer");
    write["command"]["resolveEnvironment"] = json!(true);
    write["command"]["environment"] = json!({"AG_NAME":"{{ inputs.name }}"});
    let schema =
        json!({"type":"object","properties":{"name":{"type":"string"}},"required":["name"]});
    let child = json!({"version":1,"name":"Write","inputs":schema,"steps":[write],"outputs":schema,"result":{"name":"{{ inputs.name }}"}});
    let saved = request(
        &f.state,
        json!({"op":"saveWorkflow","source":source,"definition":child}),
    )
    .await;
    assert!(saved["revision"].is_string(), "{saved}");
    request(
        &f.state,
        json!({"op":"setTrust","source":source,"trust":"everyRun"}),
    )
    .await;
    let branches=["a","b"].map(|id| json!({"id":id,"steps":[{"id":"write","subworkflow":{"scope":"project","file":"write.workflow.json","inputs":{"name":"{{ branch.id }}"}},"outputs":schema,"milestone":"tested"}]}));
    let first=f.run(json!([{"id":"batch","parallel":{"concurrency":2,"branches":branches,"integration":{"validation":{"argv":["sh","-ec","test -f src/a && test -f src/b"]}}},"outputs":{"type":"object","properties":{"results":{"type":"array","items":{"type":"object","properties":{"id":{"type":"string"},"outputs":{"type":"object"}}}}},"required":["results"]}}])).await;
    let gate = |r: &Value| r["authorization"]["pending"].clone();
    assert_eq!(gate(&first)["kind"], "start", "{first}");
    let second = approve(&f.state, &first).await;
    assert_eq!(gate(&second)["kind"], "start", "{second}");
    assert_ne!(gate(&first)["id"], gate(&second)["id"]);
    assert_eq!(
        gate(&first)["call"]["inputs"]["name"],
        "a",
        "{}",
        gate(&first)
    );
    assert_eq!(
        gate(&second)["call"]["inputs"]["name"],
        "b",
        "{}",
        gate(&second)
    );
    let running = approve(&f.state, &second).await;
    assert_eq!(running["status"], "running", "{running}");
    let mut watch = f.watch().await;
    let mut ready = std::collections::HashSet::new();
    loop {
        let frame = receive(&mut watch).await;
        for e in frame["events"].as_array().unwrap() {
            if e["kind"] == "commandOutput" && e["stdout"] == "ready\n" {
                assert_eq!(e["callPath"][0]["stepId"], "check");
                ready.insert(e["branchId"].as_str().unwrap().to_owned());
            }
        }
        assert_eq!(
            frame["runs"][0]["status"], "running",
            "both writers must be active before either finishes: {ready:?}"
        );
        if ready.len() == 2 {
            assert!(ready.contains("a") && ready.contains("b"));
            for branch in frame["runs"][0]["steps"][0]["parallel"]["branches"]
                .as_array()
                .unwrap()
            {
                fs::write(
                    Path::new(branch["workspace"]["path"].as_str().unwrap()).join("src/proceed"),
                    "",
                )
                .unwrap();
            }
            break;
        }
    }
    let run = f.done().await;
    assert_eq!(run["status"], "succeeded", "{run}");
    let batch = &run["steps"][0]["parallel"];
    assert_ne!(
        batch["branches"][0]["workspace"]["path"],
        batch["branches"][1]["workspace"]["path"]
    );
    assert_eq!(batch["integration"]["status"], "integrated");
    assert!(!f.repo.path().join("src/a").exists());
}

#[tokio::test]
async fn mixed_workflow_override_preserves_command_evidence_and_only_changes_data() {
    let f = Fixture::new().await;
    let mut check = step("echo real; sleep 1");
    check["next"] = json!([{"to":"show"}]);
    f.run(json!([check,{"id":"show","result":{"s":"{{ steps.check.outputs.stdout }}"},"outputs":{"type":"object","properties":{"s":{"type":"string"}}}}])).await;
    request(&f.state, json!({"op":"pause","id":1})).await;
    let change = json!({"op":"overrideStep","id":1,"stepId":"check","attempt":1,"reason":"alternative display","outputs":{"stdout":"adjusted","stderr":"","exitCode":0,"durationMs":1,"timedOut":false}});
    let reply = request(&f.state, change).await;
    assert!(reply["run"].is_object(), "{reply}");
    request(&f.state, json!({"op":"resume","id":1})).await;
    let run = f.done().await;
    assert_eq!(
        run["steps"][0]["attempts"][0]["outputs"]["stdout"],
        "real\n"
    );
    assert_eq!(
        run["steps"][1]["attempts"][0]["outputs"]["s"], "adjusted",
        "{run}"
    );
}

#[tokio::test]
async fn configured_timeout_routes_to_fallback_without_claiming_success() {
    let f = Fixture::new().await;
    let mut check = step("sleep 10");
    check["command"]["timeoutSeconds"] = json!(1);
    check["recovery"] = json!({"timeout":{"fallback":"report"}});
    f.run(json!([check,{"id":"report","result":{},"outputs":{"type":"object","properties":{}}}]))
        .await;
    let run = f.done().await;
    assert_eq!(
        run["steps"][0]["attempts"][0]["recovery"]["category"],
        "timeout"
    );
    assert_eq!(
        run["steps"][1]["attempts"][0]["status"], "succeeded",
        "{run}"
    );
}

#[tokio::test]
async fn mixed_override_cannot_redirect_around_a_gate_or_hide_a_failed_test() {
    let f = Fixture::new().await;
    let mut check = step("sleep 1; exit 1");
    check["next"] = json!([{"to":"display","when":{"ref":"steps.check.outputs.exitCode","equals":0}},{"to":"gate"}]);
    let empty = json!({"type":"object","properties":{}});
    f.run(json!([check,{"id":"display","result":{},"outputs":empty},{"id":"gate","approval":"Stop here","result":{},"outputs":empty}])).await;
    request(&f.state, json!({"op":"pause","id":1})).await;
    let reply=request(&f.state,json!({"op":"overrideStep","id":1,"stepId":"check","attempt":1,"reason":"skip","branch":"display","outputs":{"stdout":"","stderr":"","exitCode":0,"durationMs":1,"timedOut":false}})).await;
    assert!(
        reply["error"]
            .as_str()
            .is_some_and(|s| s.contains("protected")),
        "{reply}"
    );
    request(&f.state, json!({"op":"resume","id":1})).await;
    let run = f.done().await;
    assert_eq!(run["status"], "failed", "{run}");
    assert_eq!(run["steps"][0]["attempts"][0]["outputs"]["exitCode"], 1);
    assert_eq!(run["steps"][1]["attempts"], json!([]));
}

#[tokio::test]
async fn host_sdk_builds_offline_with_dependencies_without_home_or_host_cache() {
    let mut f = Fixture::new().await;
    assert!(
        std::process::Command::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../scripts/stage-offline-sdk.sh"
        ))
        .env("XDG_STATE_HOME", f.state.path())
        .status()
        .unwrap()
        .success()
    );
    drop(f.service);
    f.service = launch_configured(&f.state, None, true, |cmd| {
        cmd.env_clear()
            .env("PATH", "/usr/bin")
            .env("AGENT_GRAPH_DEVELOPER_TOOLS", "gcc,sdk")
            .env("NPM_TOKEN", "fake");
    });
    let mut build = step(
        r#"test "$HOME" = /tmp; test ! -e /home; test -z "$NPM_TOKEN"
if touch /sdk/file; then exit 1; fi
mkdir dep
echo '[package]
name="local-dep"
version="1.0.0"
[lib]
path="lib.rs"' >dep/Cargo.toml
echo 'pub const ANSWER:u8 = 42;' >dep/lib.rs
echo '[package]
name="demo"
edition="2021"
version="1.0.0"
[dependencies]
local-dep={path="dep"}
[[bin]]
name="demo"
path="main.rs"' >Cargo.toml
echo 'fn main(){println!("{}",local_dep::ANSWER);}' >main.rs
cargo run --offline -q
node -e 'const cp = require("node:child_process"); if (cp.execFileSync("node", ["-p", "6 * 7"]).toString().trim() !== "42") process.exit(1)'
echo '{"scripts":{"test":"node -e \"console.log(6*7)\""}}' > package.json
npm test --silent"#,
    );
    build["profile"] = json!("developer");
    build["command"]["timeoutSeconds"] = json!(30);
    f.run(json!([build])).await;
    let run = f.done().await;
    let a = &run["steps"][0]["attempts"][0];
    assert_eq!(a["outputs"]["stdout"], "42\n42\n", "{a}");
    assert_eq!(run["status"], "succeeded", "{a}");
}
