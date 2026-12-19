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
        Self::with_tools("gcc,make,python3,sed").await
    }
    async fn with_tools(tools: &str) -> Self {
        let state = TempDir::new().unwrap();
        let service = launch_configured(&state, None, true, |cmd| {
            cmd.env_clear()
                .env("PATH", "/usr/bin:/bin")
                .env("AGENT_GRAPH_DEVELOPER_TOOLS", tools)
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
        self.run_in(&self.repo, steps).await
    }
    async fn run_in(&self, repo: &TempDir, steps: Value) -> Value {
        let source = json!({"file":"test.workflow.json","project":repo.path()});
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

const SOCKET_PROBE: &str = r#"
 #include <sys/socket.h>
 #include <errno.h>
 int main(){int families[]={AF_INET,AF_INET6,AF_UNIX};
 for(int i=0;i<3;i++) if(socket(families[i],SOCK_STREAM,0)!=-1||errno!=EPERM)return 1;
 return 0;}
 "#;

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
    fs::write(f.repo.path().join("src/sockets.c"), SOCKET_PROBE).unwrap();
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

async fn run_loop(f: &Fixture, steps: Value) -> Value {
    f.run(json!([{"id":"repeat","loop":{"maxIterations":2,"steps":steps}}]))
        .await
}

#[tokio::test]
async fn test_command_can_bind_results_to_the_frozen_run_and_each_iteration() {
    let f = Fixture::new().await;
    let mut check = step(r#"echo "$AG_TEST_CONTEXT""#);
    check["command"]["environment"]["AG_TEST_CONTEXT"] = json!("service-v1");
    let mut literal = check.clone();
    literal["id"] = json!("literal");
    literal["next"] = json!([{"to":"check"}]);
    check["command"]["resolveEnvironment"] = json!(true);
    check["next"] = json!([{"to":"repeat","when":{"ref":"loop.index","equals":1}}]);
    run_loop(&f, json!([literal, check])).await;
    let run = f.done().await;
    assert_eq!(run["status"], "succeeded", "{run}");
    for i in 1..=2 {
        let steps = &run["steps"][0]["iterations"][i - 1]["steps"];
        assert_eq!(steps[0]["attempts"][0]["outputs"]["stdout"], "service-v1\n");
        let attempt = &steps[1]["attempts"][0];
        assert_eq!(
            attempt["resources"]["environment"]["AG_TEST_CONTEXT"],
            attempt["outputs"]["stdout"].as_str().unwrap().trim()
        );
        let context: Value =
            serde_json::from_str(attempt["outputs"]["stdout"].as_str().unwrap()).unwrap();
        assert_eq!(
            context,
            json!({"workflow":run["snapshot"]["revision"], "run":run["id"],
                   "iteration":i, "attempt":1, "step":"check"})
        );
    }
}

#[tokio::test]
async fn loop_commands_share_only_the_private_workspace() {
    let f = Fixture::new().await;
    let mut write = step("echo pass >> log");
    write["id"] = json!("write");
    write["profile"] = json!("developer");
    write["next"] = json!([{"to":"check"}]);
    let mut read =
        step(r#"test -z "$GH_TOKEN"; if (echo bad >>log) 2>/dev/null; then exit 1; fi; cat log"#);
    read["next"] = json!([{"to":"repeat","when":{"ref":"loop.index","equals":1}}]);
    let run = run_loop(&f, json!([write, read])).await;
    let log = Path::new(run["workspace"]["path"].as_str().unwrap()).join("src/log");
    let run = f.done().await;
    assert_eq!(run["status"], "succeeded", "{run}");
    for i in 1..=2 {
        let body = &run["steps"][0]["iterations"][i - 1];
        let check = &body["steps"][1]["attempts"][0];
        assert_eq!(check["outputs"]["stdout"], "pass\n".repeat(i));
        assert_eq!(check["resources"]["workspace"], "readOnly");
    }
    assert_eq!(fs::read_to_string(&log).unwrap(), "pass\n".repeat(2));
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
async fn loop_body_cannot_launch_unapproved_or_unsupported_privileged_commands() {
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
        let run = run_loop(&f, json!([command])).await;
        let done = if profile == "fullAccess" {
            let pending = &run["authorization"]["pending"];
            assert_eq!(pending["kind"], "fullAccess");
            assert_eq!(pending["source"]["file"], "test.workflow.json");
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

#[tokio::test]
async fn only_opted_in_sdk_builds_have_room_for_parallel_module_reads() {
    use std::os::unix::fs::DirBuilderExt;
    for (tools, large, profile, expanded) in [
        ("sdk", "1", "developer", true),
        ("sdk", "0", "developer", false),
        ("gcc", "1", "developer", false),
        ("sdk", "1", "readOnly", false),
    ] {
        let mut f = Fixture::new().await;
        fs::DirBuilder::new()
            .mode(0o700)
            .create(f.state.path().join("agent-graph/developer-sdk"))
            .unwrap();
        drop(f.service);
        f.service = launch_configured(&f.state, None, true, |cmd| {
            cmd.env_clear()
                .env("PATH", "/usr/bin")
                .env("AGENT_GRAPH_DEVELOPER_TOOLS", tools)
                .env("AGENT_GRAPH_SDK_LARGE_BUILDS", large);
        });
        let mut probe = step("ulimit -Sn; ulimit -Hn");
        probe["profile"] = json!(profile);
        f.run(json!([probe])).await;
        let run = f.done().await;
        let a = &run["steps"][0]["attempts"][0];
        assert_eq!(run["status"], "succeeded", "{a}");
        let limits = a["outputs"]["stdout"].as_str().unwrap();
        assert_eq!(
            limits,
            if expanded {
                "4096\n4096\n"
            } else {
                "256\n256\n"
            },
            "{tools} {large} {profile}"
        );
    }
}

#[tokio::test]
async fn sandbox_verifies_large_npm_trees_and_sweeps_only_after_merge() {
    let mut f = Fixture::new().await;
    let mapping = json!({(f.repo.path().to_str().unwrap()): "offline"}).to_string();
    let configure = |cmd: &mut std::process::Command| {
        cmd.env("AGENT_GRAPH_DEVELOPER_TOOLS", "sdk")
            .env("AGENT_GRAPH_PROJECT_SDKS", &mapping);
    };
    drop(f.service);
    f.service = launch_configured(&f.state, None, true, configure);
    let sdk = f.state.path().join("agent-graph/developer-sdk-offline");
    let mut command = step("git commit --allow-empty -m tested");
    command["profile"] = json!("developer");
    // A tracked lock and an offline SDK export, with no network or npm.
    assert!(
        std::process::Command::new("python3")
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/workspace_artifacts.py"
            ))
            .arg(&sdk)
            .current_dir(f.repo.path())
            .status()
            .unwrap()
            .success()
    );
    f.run(json!([command])).await;
    let run = f.done().await;
    assert_eq!(run["status"], "succeeded", "{run}");
    let ws = Path::new(run["workspace"]["path"].as_str().unwrap());
    // Workspaces start with only committed files. Reproduce npm ci output.
    for dir in ["desktop/node_modules", "target"] {
        assert!(
            std::process::Command::new("cp")
                .arg("-R")
                .arg(f.repo.path().join(dir))
                .arg(ws.join(dir))
                .status()
                .unwrap()
                .success()
        );
    }
    let original = git(
        ws,
        &[
            "status",
            "--porcelain",
            "--ignored",
            "-uall",
            "--ignore-submodules=none",
        ],
    );
    assert!(original.len() > 256 * 1024);
    let inspect = json!({"op":"inspectWorkspace","id":run["id"]});
    let info = request(&f.state, inspect.clone()).await;
    assert_eq!(
        info["generated"], false,
        "unmerged copies skip hashing: {info}"
    );
    assert!(info["blocked"].as_str().unwrap().contains("unmerged"));
    git(f.repo.path(), &["fetch", ws.to_str().unwrap(), "HEAD"]);
    git(f.repo.path(), &["merge", "--ff-only", "FETCH_HEAD"]);
    // The read-only SDK verifier has a 45 s budget and produces no
    // intermediate frames. Bound all three verifications together, including
    // the automatic sweep. An arbitrary Watch update cannot renew the budget.
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(90);
    let notes = ws.join("desktop/node_modules/fixture/notes");
    fs::write(&notes, "keep").unwrap();
    let mut clean = connect(&f.state, json!({"op":"cleanWorkspace","id":run["id"]})).await;
    let blocked = receive_until(&mut clean, deadline).await;
    assert!(
        blocked["error"].as_str().unwrap().contains("Ignored"),
        "{blocked}"
    );
    assert_eq!(fs::read_to_string(&notes).unwrap(), "keep");
    fs::remove_file(notes).unwrap();
    let info = receive_until(&mut connect(&f.state, inspect).await, deadline).await;
    assert!(
        info["blocked"].is_null() && info["dirty"] == false,
        "{info}"
    );
    assert_eq!(info["generated"], true, "{info}");
    drop(f.service);
    let _restart = launch_configured(&f.state, None, true, configure);
    let mut watch = connect(&f.state, json!({"op":"watch","after":0})).await;
    loop {
        let frame = receive_until(&mut watch, deadline).await;
        if frame["runs"][0]["workspace"]["cleaned"] == true {
            break;
        }
    }
    assert!(!ws.exists());
    assert!(f.repo.path().join("desktop/node_modules/fixture").exists());
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn failed_run_keeps_ignored_work_even_after_retention_expires() {
    let f = Fixture::new().await;
    fs::write(f.repo.path().join(".gitignore"), "node_modules/\n").unwrap();
    git(f.repo.path(), &["add", ".gitignore"]);
    git(f.repo.path(), &["commit", "-m", "ignore dependencies"]);
    let mut command = step("mkdir node_modules; echo keep > node_modules/draft; exit 1");
    command["profile"] = json!("developer");
    f.run(json!([command])).await;
    let run = f.done().await;
    assert_eq!(run["status"], "failed", "{run}");
    let id = &run["id"];
    let inspect = json!({"op":"inspectWorkspace","id":id});
    let info = request(&f.state, inspect.clone()).await;
    let due = run["finishedAt"].as_i64().unwrap() + 7 * 86_400_000;
    assert_eq!(info["retainUntil"], due, "{info}");
    drop(f.service);
    let _restart = launch_at(&f.state, Some(due + 1));
    let blocked = request(&f.state, inspect).await;
    assert!(
        blocked["blocked"].as_str().unwrap().contains("Ignored"),
        "{blocked}"
    );
    assert!(request(&f.state, json!({"op":"cleanWorkspace","id":id})).await["error"].is_string());
    let ws = Path::new(run["workspace"]["path"].as_str().unwrap());
    assert_eq!(
        fs::read_to_string(ws.join("src/node_modules/draft")).unwrap(),
        "keep\n"
    );
}

#[tokio::test]
async fn declared_outputs_use_host_fingerprints_without_an_sdk() {
    check_declared_outputs(false).await;
    check_declared_outputs(true).await;
}

async fn check_declared_outputs(tamper: bool) {
    let f = Fixture::new().await;
    fs::write(f.repo.path().join(".gitignore"), "/out/\n.env\n").unwrap();
    git(f.repo.path(), &["add", ".gitignore"]);
    git(f.repo.path(), &["commit", "-m", "ignore build"]);
    let mut first = step("mkdir ../out; echo original > ../out/result");
    first["profile"] = json!("developer");
    first["command"]["disposableOutputs"] = json!(["out"]);
    let mut second = first.clone();
    first["next"] = json!([{"to":"again"}]);
    second["id"] = json!("again");
    second["command"]["argv"][2] =
        json!("echo final > ../out/result; git commit --allow-empty -m verified");
    f.run(json!([first, second])).await;
    let run = f.done().await;
    assert_eq!(run["status"], "succeeded", "{run}");
    assert_eq!(
        run["workspace"]["outputManifest"]["out"]
            .as_str()
            .unwrap()
            .len(),
        64
    );
    let ws = Path::new(run["workspace"]["path"].as_str().unwrap());
    git(f.repo.path(), &["fetch", ws.to_str().unwrap(), "HEAD"]);
    git(f.repo.path(), &["merge", "--ff-only", "FETCH_HEAD"]);
    let info = request(&f.state, json!({"op":"inspectWorkspace","id":run["id"]})).await;
    assert_eq!(info["generated"], true, "{info}");
    if tamper {
        fs::write(ws.join("out/result"), "draft\n").unwrap();
    }
    drop(f.service);
    let _restart = launch(&f.state);
    if !tamper {
        let mut watch = connect(&f.state, json!({"op":"watch","after":0})).await;
        while receive(&mut watch).await["runs"][0]["workspace"]["cleaned"] != true {}
        assert!(!ws.exists());
        return;
    }
    let blocked = request(&f.state, json!({"op":"cleanWorkspace","id":run["id"]})).await;
    assert!(
        blocked["error"].as_str().unwrap().contains("Ignored"),
        "{blocked}"
    );
    assert_eq!(
        fs::read_to_string(ws.join("out/result")).unwrap(),
        "draft\n"
    );
}

#[tokio::test]
async fn declared_output_does_not_adopt_a_preexisting_ignored_directory() {
    let f = Fixture::new().await;
    let mut first = step(
        "echo out/ > .gitignore; git add .gitignore; git commit -m ignore; mkdir out; echo keep > out/draft",
    );
    first["profile"] = json!("developer");
    let mut second = first.clone();
    first["next"] = json!([{"to":"build"}]);
    second["id"] = json!("build");
    second["command"]["argv"][2] = json!("echo generated > out/result");
    second["command"]["disposableOutputs"] = json!(["src/out"]);
    f.run(json!([first, second])).await;
    let run = f.done().await;
    assert_eq!(run["status"], "succeeded", "{run}");
    let ws = Path::new(run["workspace"]["path"].as_str().unwrap());
    git(f.repo.path(), &["fetch", ws.to_str().unwrap(), "HEAD"]);
    git(f.repo.path(), &["merge", "--ff-only", "FETCH_HEAD"]);
    let blocked = request(&f.state, json!({"op":"cleanWorkspace","id":run["id"]})).await;
    assert!(blocked["error"].is_string(), "{blocked}");
    assert_eq!(
        fs::read_to_string(ws.join("src/out/draft")).unwrap(),
        "keep\n"
    );
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn legacy_delivery_uses_recorded_tool_and_build_intervals_and_reclaims_after_merge() {
    delivery_cleanup(DeliveryCache::Legacy).await;
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn delivery_rechecks_cache_logs_after_an_agent_changes_a_declared_tree() {
    delivery_cleanup(DeliveryCache::Declared).await;
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn delivery_builds_and_intervening_agent_use_separate_scratch_caches() {
    delivery_cleanup(DeliveryCache::Scratch).await;
}

#[cfg(debug_assertions)]
#[derive(Clone, Copy, PartialEq)]
enum DeliveryCache {
    Legacy,
    Declared,
    Scratch,
}

#[cfg(debug_assertions)]
async fn delivery_cleanup(mode: DeliveryCache) {
    use std::os::unix::fs::PermissionsExt;
    let mut f = Fixture::new().await;
    drop(f.service);
    let sdk = f.state.path().join("agent-graph/developer-sdk");
    fs::create_dir_all(sdk.join("bin")).unwrap();
    fs::set_permissions(&sdk, fs::Permissions::from_mode(0o700)).unwrap();
    fs::create_dir(sdk.join("agent-graph-npm")).unwrap();
    if mode == DeliveryCache::Scratch {
        fs::write(sdk.join("agent-graph-npm/seed"), "offline").unwrap();
    }
    // Run the frozen shell program and a real scripted agent tool. Only the
    // offline npm executable is a fixture. No test inserts execution evidence.
    let npm = sdk.join("bin/npm");
    fs::write(&npm, r#"#!/usr/bin/python3
from datetime import datetime, timezone
from pathlib import Path
import sys
if 'ci' in sys.argv:
    cache = Path(next(arg.split('=', 1)[1] for arg in sys.argv if arg.startswith('--cache=')))
    logs = cache / '_logs'
    if Path('/sdk/agent-graph-npm/seed').exists():
        assert cache == Path('/tmp/npm-cache') and not logs.exists()
        assert (cache / 'seed').read_text() == 'offline'
    logs.mkdir(parents=True, exist_ok=True)
    stamp = datetime.now(timezone.utc).strftime('%Y-%m-%dT%H_%M_%S_%f')[:-3]
    args = ' '.join('"' + part + '"' for arg in sys.argv[1:] for part in arg.split('=', 1))
    (logs / (stamp + 'Z-debug-0.log')).write_text('0 verbose cli /sdk/bin/npm\n1 info using npm@11\n7 verbose title npm ci\n8 verbose argv ' + args + '\n')
    (cache / '_update-notifier-last-checked').touch()
else:
    dist = Path('desktop/dist')
    (dist / 'assets').mkdir(parents=True, exist_ok=True)
    (dist / 'index.html').write_text('index.html')
    (dist / 'assets/index-01234567.js').write_text('x' * 1000)
    print('dist/index.html 0.01 kB\ndist/assets/index-01234567.js 1.00 kB')
"#).unwrap();
    fs::set_permissions(&npm, fs::Permissions::from_mode(0o755)).unwrap();
    f.service = launch_configured(&f.state, None, true, |cmd| {
        cmd.env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("AGENT_GRAPH_TEST_PROVIDER", "1")
            .env("AGENT_GRAPH_DEVELOPER_TOOLS", "sdk,python3");
    });
    fs::write(
        f.repo.path().join(".gitignore"),
        "/target/\ndesktop/dist/\n",
    )
    .unwrap();
    git(f.repo.path(), &["add", ".gitignore"]);
    git(f.repo.path(), &["commit", "-m", "ignore outputs"]);
    let base = git(f.repo.path(), &["rev-parse", "HEAD"]);
    let mut commit =
        step(r#"git commit --allow-empty -qm tested; printf %s "$(git rev-parse HEAD)""#);
    commit["profile"] = json!("developer");
    commit["next"] = json!([{"to":"install"}]);
    let mut install = json!({"id":"install","profile":"developer",
        "agent":{"provider":"scripted","model":"fixture","effort":"high"},
        "prompt":r#"shell: npm --prefix desktop ci --offline --ignore-scripts --cache="$PWD/target/npm-cache" --no-fund --no-audit"#,
        "outputs":{"type":"object","properties":{"answer":{"type":"string"}},"required":["answer"],"additionalProperties":false},
        "next":[{"to":"build"}]});
    // Before quality and bundling became separate Steps, this frozen build
    // installed dependencies in its own scratch cache on every pass.
    let mut build = step("");
    build["id"] = json!("build");
    build["profile"] = json!("developer");
    build["command"] = json!({
        "argv":["sh","-ec",include_str!("fixtures/scratch-offline-build.sh")],
        "disposableOutputs":["desktop/node_modules","desktop/dist"],
        "timeoutSeconds":1200,
        "resolveEnvironment":true,
        "environment":{"AG_BASE":base,"AG_PREVIOUS":"0000000000000000000000000000000000000000",
            "AG_HEAD":"{{ steps.check.outputs.stdout }}"}
    });
    if mode == DeliveryCache::Scratch {
        // Use the actual delivery script on both sides of an agent install
        // with different argument order. The second build checks the new HEAD.
        commit["next"] = json!([{"to":"first"}]);
        let mut first = build.clone();
        first["id"] = json!("first");
        first["next"] = json!([{"to":"install"}]);
        install["prompt"] = json!(
            "shell: cp -R /sdk/agent-graph-npm/. /tmp/npm-cache/ && npm ci --cache=/tmp/npm-cache --offline --prefix desktop && git commit --allow-empty -qm revised"
        );
        install["next"] = json!([{"to":"revision"}]);
        let mut revision = step(r#"printf %s "$(git rev-parse HEAD)""#);
        revision["id"] = json!("revision");
        revision["next"] = json!([{"to":"build"}]);
        build["command"]["environment"]["AG_PREVIOUS"] = json!("{{ steps.check.outputs.stdout }}");
        build["command"]["environment"]["AG_HEAD"] = json!("{{ steps.revision.outputs.stdout }}");
        f.run(json!([commit, first, install, revision, build]))
            .await;
    } else {
        build["command"]["argv"][2] = json!(include_str!("fixtures/legacy-offline-build.sh"));
        if mode == DeliveryCache::Declared {
            // A legacy agent log survives the older declaring build.
            build["command"]["disposableOutputs"] =
                json!(["desktop/node_modules", "desktop/dist", "target/npm-cache"]);
            commit["command"]["disposableOutputs"] = json!(["target/npm-cache"]);
            commit["command"]["argv"][2] = json!(format!(
                "mkdir -p ../target/npm-cache; {}",
                commit["command"]["argv"][2].as_str().unwrap()
            ));
        } else {
            build["command"]
                .as_object_mut()
                .unwrap()
                .remove("disposableOutputs");
        }
        f.run(json!([commit, install, build])).await;
    }
    let run = f.done().await;
    assert_eq!(run["status"], "succeeded", "{run}");
    let ws = Path::new(run["workspace"]["path"].as_str().unwrap());
    if mode == DeliveryCache::Scratch {
        assert!(!ws.join("target/npm-cache").exists());
        let manifest = &run["workspace"]["outputManifest"];
        assert!(manifest.get("target/npm-cache").is_none());
        assert_eq!(manifest["desktop/dist"].as_str().unwrap().len(), 64);
    } else {
        assert_eq!(
            fs::read_dir(ws.join("target/npm-cache/_logs"))
                .unwrap()
                .count(),
            2
        );
        assert!(
            ws.join("target/npm-cache/_update-notifier-last-checked")
                .is_file()
        );
    }
    git(f.repo.path(), &["fetch", ws.to_str().unwrap(), "HEAD"]);
    git(f.repo.path(), &["merge", "--ff-only", "FETCH_HEAD"]);
    let inspect = json!({"op":"inspectWorkspace","id":run["id"]});
    if mode == DeliveryCache::Declared {
        let cache = &run["workspace"]["outputManifest"]["target/npm-cache"];
        assert!(
            cache.as_str().unwrap().starts_with("unverified:"),
            "{cache}"
        );
    } else {
        let extra = if mode == DeliveryCache::Scratch {
            fs::create_dir_all(ws.join("target/npm-cache")).unwrap();
            ws.join("target/npm-cache/notes")
        } else {
            ws.join("desktop/dist/notes")
        };
        fs::write(&extra, "keep").unwrap();
        let info = request(&f.state, inspect.clone()).await;
        assert!(
            info["blocked"].as_str().unwrap().contains("Ignored"),
            "{info}"
        );
        fs::remove_file(extra).unwrap();
    }
    let info = request(&f.state, inspect).await;
    assert_eq!(info["generated"], true, "{info}");
    drop(f.service);
    let _restart = launch_configured(&f.state, None, true, |cmd| {
        if mode != DeliveryCache::Scratch {
            cmd.env("AGENT_GRAPH_DEVELOPER_TOOLS", "sdk");
        }
    });
    let mut watch = connect(&f.state, json!({"op":"watch","after":0})).await;
    while receive(&mut watch).await["runs"][0]["workspace"]["cleaned"] != true {}
    assert!(!ws.exists());
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn sdk_matches_cannot_override_failed_cancelled_or_recovered_retention() {
    for case in ["failed", "cancelled", "recovered", "succeeded"] {
        let f = Fixture::with_tools("sdk").await;
        let sdk = f.state.path().join("agent-graph/developer-sdk");
        assert!(
            std::process::Command::new("python3")
                .arg(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/tests/workspace_artifacts.py"
                ))
                .arg(&sdk)
                .arg("10")
                .current_dir(f.repo.path())
                .status()
                .unwrap()
                .success()
        );
        let mut command = step(match case {
            "cancelled" => "sleep 5",
            "failed" => "exit 1",
            _ => "true",
        });
        command["profile"] = json!("developer");
        let started = f.run(json!([command])).await;
        let id = &started["id"];
        if case == "cancelled" {
            request(&f.state, json!({"op":"cancel","id":id})).await;
        }
        let run = f.done().await;
        if case == "recovered" {
            assert_eq!(run["status"], "succeeded");
            let recovered = request(&f.state, json!({"op":"recoverWorkspace","id":id})).await;
            assert_eq!(recovered["run"]["workspace"]["recovered"], true);
        } else {
            assert_eq!(run["status"], case, "{run}");
        }
        let ws = Path::new(run["workspace"]["path"].as_str().unwrap());
        for dir in ["desktop/node_modules", "target"] {
            assert!(
                std::process::Command::new("cp")
                    .arg("-R")
                    .arg(f.repo.path().join(dir))
                    .arg(ws.join(dir))
                    .status()
                    .unwrap()
                    .success()
            );
        }
        let expired = run["finishedAt"].as_i64().unwrap() + 8 * 86_400_000;
        drop(f.service);
        let _restart = launch_configured(&f.state, Some(expired), true, |cmd| {
            cmd.env("AGENT_GRAPH_DEVELOPER_TOOLS", "sdk");
        });
        let info = request(&f.state, json!({"op":"inspectWorkspace","id":id})).await;
        assert_eq!(info["generated"], case == "succeeded", "{case} {info}");
        if matches!(case, "failed" | "cancelled") {
            let reason = info["blocked"].as_str().unwrap();
            assert!(
                reason.contains("remove only disposable files"),
                "{case} {info}"
            );
        }
        let result = request(&f.state, json!({"op":"cleanWorkspace","id":id})).await;
        if case == "succeeded" {
            assert_eq!(result["run"]["workspace"]["cleaned"], true, "{result}");
        } else {
            assert!(
                result["error"].as_str().unwrap().contains("Ignored"),
                "{case} {result}"
            );
            assert!(ws.join("desktop/node_modules/fixture").is_dir());
        }
    }
}

#[tokio::test]
async fn declaring_build_after_an_intervening_writer_requires_full_replacement() {
    for keep_draft in [false, true] {
        let f = Fixture::new().await;
        fs::write(f.repo.path().join(".gitignore"), "/out/\n").unwrap();
        git(f.repo.path(), &["add", ".gitignore"]);
        git(f.repo.path(), &["commit", "-m", "ignore build"]);
        let mut first = step("mkdir ../out; echo original > ../out/result");
        first["profile"] = json!("developer");
        first["command"]["disposableOutputs"] = json!(["out"]);
        let mut last = first.clone();
        first["next"] = json!([{"to":"writer"}]);
        let mut writer = step("echo draft > ../out/notes");
        writer["id"] = json!("writer");
        writer["profile"] = json!("developer");
        writer["next"] = json!([{"to":"rebuild"}]);
        last["id"] = json!("rebuild");
        // Touching a surviving note gives it a new ctime, but it still
        // predates this build. Only a genuinely new tree can be enrolled.
        let prepare = if keep_draft {
            "touch ../out/notes"
        } else {
            "rm ../out/notes"
        };
        last["command"]["argv"][2] = json!(format!(
            "{prepare}; rm ../out/result; echo rebuilt > ../out/result; git commit --allow-empty -m tested"
        ));
        f.run(json!([first, writer, last])).await;
        let run = f.done().await;
        assert_eq!(run["status"], "succeeded", "{run}");
        let ws = Path::new(run["workspace"]["path"].as_str().unwrap());
        git(f.repo.path(), &["fetch", ws.to_str().unwrap(), "HEAD"]);
        git(f.repo.path(), &["merge", "--ff-only", "FETCH_HEAD"]);
        let info = request(&f.state, json!({"op":"inspectWorkspace","id":run["id"]})).await;
        assert_eq!(info["generated"], !keep_draft, "{info}");
        if keep_draft {
            let reply = request(&f.state, json!({"op":"cleanWorkspace","id":run["id"]})).await;
            assert!(reply["error"].is_string(), "{reply}");
            assert_eq!(fs::read_to_string(ws.join("out/notes")).unwrap(), "draft\n");
        } else {
            drop(f.service);
            let _restart = launch(&f.state);
            let mut watch = connect(&f.state, json!({"op":"watch","after":0})).await;
            while receive(&mut watch).await["runs"][0]["workspace"]["cleaned"] != true {}
            assert!(!ws.exists());
        }
    }
}

#[path = "commands/quality_sdk.rs"]
mod quality_sdk;

#[path = "commands/boundaries.rs"]
mod boundaries;
#[path = "commands/project_sdk.rs"]
mod project_sdk;

#[tokio::test]
async fn full_verification_needs_human_approval_and_fails_without_the_image() {
    let f = Fixture::new().await;
    let dir = f.repo.path().join(".agent-graph/workflows");
    fs::create_dir_all(&dir).unwrap();
    for name in [
        "implement-feature.workflow.json",
        "full-verification.workflow.json",
    ] {
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../.agent-graph/workflows")
                .join(name),
            dir.join(name),
        )
        .unwrap();
    }
    git(&f.repo, &["add", "."]);
    git(&f.repo, &["commit", "-m", "Workflow definitions"]);
    let head = git(&f.repo, &["rev-parse", "HEAD"]);
    let draft = f.repo.path().join("src/test.c");
    fs::write(&draft, "uncommitted").unwrap();
    let definition: Value =
        serde_json::from_slice(&fs::read(dir.join("full-verification.workflow.json")).unwrap())
            .unwrap();
    for (path, value) in [
        ("/profile", json!("fullAccess")),
        ("/profile", json!("readOnly")),
        (
            "/command/argv",
            json!(["agent-graph-offline-tests", "extra"]),
        ),
        ("/command/cwd", json!("src")),
        ("/command/resolveEnvironment", json!(false)),
        ("/command/environment/AG_TEST_CONTEXT", json!("forged")),
        (
            "/command/environment/AG_TEST_INVENTORY",
            json!("A".repeat(64)),
        ),
        ("/command/environment/AG_TEST_GROUPS", json!("api,api")),
        ("/command/environment", json!({})),
        ("/command/disposableOutputs", json!(["target/quality"])),
    ] {
        let mut invalid = definition.clone();
        if path == "/command/disposableOutputs" {
            invalid["steps"][1]["command"]["disposableOutputs"] = value;
        } else {
            *invalid["steps"][1].pointer_mut(path).unwrap() = value;
        }
        let reply = request(
            &f.state,
            json!({"op":"saveWorkflow",
            "source":{"file":"invalid.workflow.json","project":f.repo.path()},
            "definition":invalid}),
        )
        .await;
        assert!(reply["error"].is_string(), "{path}: {reply}");
    }
    let library = request(&f.state, json!({"op":"listWorkflows"})).await;
    let files = library["workflows"].as_array().unwrap();
    assert_eq!(files.len(), 2);
    let manual = files
        .iter()
        .find(|w| w["name"] == "Full verification")
        .unwrap();
    assert_eq!(manual["inputCount"], 0);
    assert_eq!(manual["scope"], "project");
    let start = request(
        &f.state,
        json!({"op":"startWorkflow","source":manual["source"],"inputs":{}}),
    )
    .await;
    assert_eq!(
        start["run"]["authorization"]["pending"]["kind"], "start",
        "{start}"
    );
    approve(&f.state, &start["run"]).await;
    let mut watch = f.watch().await;
    loop {
        let frame = receive(&mut watch).await;
        let run = &frame["runs"][0];
        if run["status"] == "running" {
            continue;
        }
        assert_eq!(
            run["steps"][0]["attempts"][0]["outputs"]["stdout"], head,
            "{run}"
        );
        assert_eq!(run["authorization"]["pending"]["kind"], "gate", "{run}");
        assert_eq!(run["steps"][1]["attempts"], json!([]));
        approve(&f.state, run).await;
        break;
    }
    let failed = f.done().await;
    assert_eq!(failed["status"], "failed", "{failed}");
    assert!(
        failed["steps"][1]["attempts"][0]["error"]
            .as_str()
            .unwrap_or_default()
            .contains("offline test image and SDK"),
        "{failed}"
    );
    let resources = &failed["steps"][1]["attempts"][0]["resources"];
    assert_eq!(resources["workspace"], "readOnly");
    assert_eq!(resources["network"], "loopback");
    assert_eq!(resources["limits"]["tasks"], 2048);
    assert_eq!(git(&f.repo, &["rev-parse", "HEAD"]), head);
    assert_eq!(fs::read_to_string(draft).unwrap(), "uncommitted");
}
