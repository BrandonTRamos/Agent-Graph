mod common;
use common::*;
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};
use tempfile::TempDir;

fn git(path: &Path, args: &[&str]) -> String {
    let out = Command::new("/usr/bin/git")
        .env_clear()
        .env("PATH", "/usr/bin")
        .env("GIT_CONFIG_NOSYSTEM", "1")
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
    service: Service,
}
impl Fixture {
    async fn new() -> Self {
        let state = TempDir::new().unwrap();
        let service = launch(&state);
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
    let f = Fixture::new().await;
    let mut check = step("echo broken >&2; exit 17");
    check["next"] =
        json!([{"to":"repair","when":{"ref":"steps.check.outputs.exitCode","equals":17}}]);
    f.run(json!([check,{"id":"repair","result":{"details":"{{steps.check.outputs.stderr}}"},"outputs":{"type":"object","properties":{"details":{"type":"string"}}}}])).await;
    let run = f.done().await;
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
   git add test.c
   git commit --allow-empty -m tested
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
    assert_eq!(git(f.repo.path(), &["log", "-1", "--format=%s"]), "probe");
    assert!(!f.repo.path().join("src/test").exists());
}

#[tokio::test]
async fn synthetic_credentials_are_filtered_before_events_storage_and_reconnection() {
    let f = Fixture::new().await;
    let marker = "planted-opaque-credential";
    fs::write(f.repo.path().join("src/fixture"),format!("Authorization: Bearer {marker}\nGH_TOKEN={marker}\n{{\"password\":\"{marker}\"}}\nghp_abcdefghijklmnopqrstuvwxyzABCDEF1234\n")).unwrap();
    git(f.repo.path(), &["add", "."]);
    git(f.repo.path(), &["commit", "-m", "fixture"]);
    f.run(json!([step(
        "printf 'token='; sleep 0.1; cat fixture; cat fixture >&2"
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
    let data = fs::read(f.state.path().join("agent-graph/state.sqlite")).unwrap();
    assert!(!data.windows(marker.len()).any(|w| w == marker.as_bytes()));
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
