mod common;
use common::*;
use serde_json::{Value, json};
use std::fs;
use tempfile::TempDir;

// Keep concurrently booting service runtimes and V8 isolates bounded when
// running on a busy build Host. Timeouts below still exercise real deadlines.
static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(3);

fn launch_scripts(state: &TempDir) -> Service {
    let node = std::process::Command::new("node")
        .args(["-p", "process.execPath"])
        .output()
        .unwrap();
    launch_configured(state, None, true, |cmd| {
        cmd.env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("TOKIO_WORKER_THREADS", "2")
            .env(
                "AGENT_GRAPH_NODE",
                String::from_utf8(node.stdout).unwrap().trim(),
            )
            .env("AWS_SECRET_ACCESS_KEY", "ambient-canary");
    })
}
fn definition() -> Value {
    let schema = json!({"type":"object","properties":{"n":{"type":"integer"}},"required":["n"]});
    json!({"version":1,"name":"Compute","inputs":schema,"steps":[
        {"id":"double","profile":"readOnly","scriptFile":"compute.ts",
         "typescript":{"inputSchema":schema,"inputs":{"n":"{{ inputs.n }}"},"timeoutSeconds":3},
         "outputs":schema,"next":[{"to":"pass","when":{"ref":"steps.double.outputs.n","equals":42}}]},
        {"id":"pass","result":{},"outputs":{"type":"object","properties":{}}}
    ]})
}
fn source() -> Value {
    json!({"file":"compute.workflow.json"})
}
fn write(state: &TempDir, script: &str) {
    let dir = state.path().join("agent-graph/workflows");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("compute.ts"), script).unwrap();
}
async fn start(state: &TempDir) -> Value {
    let msg = request(
        state,
        json!({"op":"startWorkflow","source":source(),"inputs":{"n":21}}),
    )
    .await;
    assert!(msg["run"].is_object(), "{msg}");
    msg["run"].clone()
}

async fn save(state: &TempDir, def: Value) {
    let msg = request(
        state,
        json!({"op":"saveWorkflow","source":source(),"definition":def}),
    )
    .await;
    assert!(msg["revision"].is_string(), "{msg}");
}
async fn settled(state: &TempDir) -> Value {
    let mut c = connect(state, json!({"op":"watch","after":0})).await;
    loop {
        let msg = receive(&mut c).await;
        if msg["runs"][0]["status"] != "running" {
            return request(state, json!({"op":"watch","after":0})).await;
        }
    }
}

#[tokio::test]
async fn frozen_typescript_transforms_typed_inputs_before_a_visible_route() {
    let _slot = SLOTS.acquire().await.unwrap();
    let state = TempDir::new().unwrap();
    let _service = launch_scripts(&state);
    write(&state, "export default ({n}: {n:number}) => ({n:n+n})");
    save(&state, definition()).await;
    let run = start(&state).await;
    write(&state, "export default () => ({n:0})");
    approve(&state, &run).await;
    let msg = settled(&state).await;
    let run = &msg["runs"][0];
    assert_eq!(run["status"], "succeeded", "{msg}");
    assert_eq!(run["steps"][0]["attempts"][0]["outputs"]["n"], 42);
    assert!(
        msg["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "routed"
                && e["to"] == "pass"
                && e["conditions"][0]["matched"] == true)
    );
    let next = start(&state).await;
    assert_eq!(
        next["authorization"]["pending"]["changes"][0]["path"],
        "/files/compute.ts"
    );
}

// A script written in the Workflow file is frozen with the definition, and an
// edit to it shows in the next approval like any other change.
#[tokio::test]
async fn inline_script_is_frozen_in_the_snapshot_and_edits_need_approval() {
    let _slot = SLOTS.acquire().await.unwrap();
    let state = TempDir::new().unwrap();
    let _service = launch_scripts(&state);
    let doubled = "export default ({n}) => ({n:n+n})";
    let mut def = definition();
    let step = def["steps"][0].as_object_mut().unwrap();
    step.remove("scriptFile");
    step.insert("script".into(), json!(doubled));
    for (field, value) in [("scriptFile", json!("compute.ts")), ("script", json!(" "))] {
        let mut bad = def.clone();
        bad["steps"][0][field] = value;
        let reply = request(
            &state,
            json!({"op":"validateWorkflow","source":source(),"definition":bad}),
        )
        .await;
        assert!(reply["error"].is_string(), "{field} {reply}");
    }
    let mut data = def.clone();
    data["steps"][1]["script"] = json!(doubled);
    let reply = request(
        &state,
        json!({"op":"validateWorkflow","source":source(),"definition":data}),
    )
    .await;
    assert!(reply["error"].is_string(), "{reply}");
    // A Step does one kind of work. A script beside other work is refused,
    // never run as one and shown as the other.
    let pull = json!({"action":"inspectPull","repository":"o/r","pull":1,"base":"b","branch":"c","target":"main","head":"h"});
    let reviewers = json!([{"id":"a","area":"x","provider":"codex","model":"m","effort":"high"},
        {"id":"b","area":"y","provider":"codex","model":"m","effort":"high"}]);
    for (field, value) in [
        ("command", json!({"argv":["true"]})),
        ("github", pull),
        ("result", json!({"n":1})),
        (
            "parallel",
            json!({"concurrency":1,"branches":[{"id":"a","steps":[{"id":"b","result":{},"outputs":{"type":"object"}}]}]}),
        ),
        (
            "review",
            json!({"repository":"o/r","base":"b","head":"h","strategy":"specialized","reviewers":reviewers}),
        ),
        (
            "agent",
            json!({"provider":"codex","model":"m","effort":"high"}),
        ),
    ] {
        let mut mixed = def.clone();
        mixed["steps"][0][field] = value;
        let reply = request(
            &state,
            json!({"op":"validateWorkflow","source":source(),"definition":mixed}),
        )
        .await;
        let error = reply["error"].as_str().unwrap_or_default();
        assert!(error.contains("one kind of work"), "{field} {reply}");
    }
    save(&state, def.clone()).await;
    let run = start(&state).await;
    assert_eq!(run["snapshot"]["definition"]["steps"][0]["script"], doubled);
    assert_eq!(run["snapshot"]["files"], json!({}));
    // Editing the file after launch cannot change what this Run executes.
    let zero = "export default () => ({n:0})";
    def["steps"][0]["script"] = json!(zero);
    let file = state
        .path()
        .join("agent-graph/workflows/compute.workflow.json");
    fs::write(&file, def.to_string()).unwrap();
    approve(&state, &run).await;
    let msg = settled(&state).await;
    assert_eq!(msg["runs"][0]["status"], "succeeded", "{msg}");
    assert_eq!(
        msg["runs"][0]["steps"][0]["attempts"][0]["outputs"]["n"],
        42
    );
    let next = start(&state).await;
    assert_eq!(
        next["authorization"]["pending"]["changes"],
        json!([{"path":"/definition/steps/0/script","before":doubled,"after":zero}])
    );
}

#[tokio::test]
async fn invalid_result_never_reaches_history_or_the_route() {
    let _slot = SLOTS.acquire().await.unwrap();
    let state = TempDir::new().unwrap();
    let _service = launch_scripts(&state);
    write(
        &state,
        "export default () => ({n:['invalid','private'].join('-')})",
    );
    save(&state, definition()).await;
    approve(&state, &start(&state).await).await;
    let msg = settled(&state).await;
    assert_eq!(msg["runs"][0]["status"], "failed");
    assert!(!msg.to_string().contains("invalid-private"));
    let attempt = &msg["runs"][0]["steps"][0]["attempts"][0];
    assert!(attempt["outputs"].is_null());
    assert!(
        attempt["error"]
            .as_str()
            .unwrap()
            .contains("Invalid TypeScript result")
    );
    assert!(
        !msg["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "routed")
    );
}

#[tokio::test]
async fn isolated_script_cannot_read_host_state_connect_or_fork() {
    let _slot = SLOTS.acquire().await.unwrap();
    let state = TempDir::new().unwrap();
    let _service = launch_scripts(&state);
    fs::write(state.path().join("private"), "private").unwrap();
    write(&state,&r#"
        import fs from 'node:fs';
        import net from 'node:net';
        import cp from 'node:child_process';
        export default async () => {
          if (process.env.AWS_SECRET_ACCESS_KEY || fs.existsSync('HOST_FILE') || fs.existsSync('/workspace')) throw Error('read');
          if (!cp.spawnSync('/node', ['--version']).error) throw Error('fork');
          const denied = await new Promise(resolve => net.connect(1,'127.0.0.1').on('error',e=>resolve(e.code==='EPERM')));
          try {fs.writeFileSync('/script.mts','changed');throw Error('write');}catch(e){if(e.code!=='EROFS')throw e;}
          return {n:denied ? 42 : 0};
        }"#.replace("HOST_FILE",state.path().join("private").to_str().unwrap()));
    save(&state, definition()).await;
    approve(&state, &start(&state).await).await;
    let msg = settled(&state).await;
    assert_eq!(
        msg["runs"][0]["steps"][0]["attempts"][0]["outputs"]["n"], 42,
        "{msg}"
    );
    assert!(!msg.to_string().contains("ambient-canary"));
}

#[tokio::test]
async fn script_failure_is_redacted_and_timeout_stops_the_attempt() {
    for (script, reason) in [
        (
            "export default () => {throw Error(['raw','diagnostic'].join('-'))}",
            "exit 1",
        ),
        ("export default () => {for(;;){}}", "timed out"),
    ] {
        let _slot = SLOTS.acquire().await.unwrap();
        let state = TempDir::new().unwrap();
        let _service = launch_scripts(&state);
        write(&state, script);
        let mut def = definition();
        if reason == "timed out" {
            def["steps"][0]["typescript"]["timeoutSeconds"] = json!(1);
        }
        save(&state, def).await;
        approve(&state, &start(&state).await).await;
        let msg = settled(&state).await;
        assert!(!msg.to_string().contains("raw-diagnostic"));
        let a = &msg["runs"][0]["steps"][0]["attempts"][0];
        assert_eq!(a["status"], "failed");
        assert!(a["error"].as_str().unwrap().contains(reason));
    }
}

use std::{
    io::{BufRead, BufReader, Write},
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
};
fn deployment() -> Value {
    let mut def = definition();
    def["steps"][0]["profile"] = json!("deployment");
    let script = &mut def["steps"][0]["typescript"];
    script["target"] = json!("stage");
    script["inputs"]["revision"] = json!("abcd1234");
    script["inputSchema"]["properties"]["revision"] = json!({"type":"string"});
    def
}

fn target(state: &TempDir) -> UnixListener {
    let dir = state.path().join("agent-graph/deployments");
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("stage.json");
    fs::write(
        &file,
        json!({"source":source(),"stepId":"double","credential":"scope-canary"}).to_string(),
    )
    .unwrap();
    fs::set_permissions(file, fs::Permissions::from_mode(0o600)).unwrap();
    UnixListener::bind(dir.join("stage.sock")).unwrap()
}
fn incoming(target: &UnixListener) -> (UnixStream, Value) {
    use std::os::fd::AsRawFd;
    let mut listener = libc::pollfd {
        fd: target.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    assert_eq!(
        unsafe { libc::poll(&mut listener, 1, 10000) },
        1,
        "No deployment request"
    );
    let (stream, _) = target.accept().unwrap();
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(5)))
        .unwrap();
    let mut line = String::new();
    BufReader::new(&stream).read_line(&mut line).unwrap();
    let req: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(req["credential"], "scope-canary");
    assert_eq!(req["operation"]["target"], "stage");
    assert_eq!(req["operation"]["revision"], "abcd1234");
    (stream, req)
}
async fn prepare(state: &TempDir) -> Value {
    write(
        state,
        "export default ({n}: {n:number}) => ({n:JSON.stringify(process.env).includes('canary')?0:n+n})",
    );
    save(state, deployment()).await;
    let gate = approve(state, &start(state).await).await;
    assert_eq!(gate["authorization"]["pending"]["kind"], "gate", "{gate}");
    assert!(
        gate["authorization"]["pending"]["detail"]
            .as_str()
            .unwrap()
            .contains("abcd1234")
    );
    approve(state, &gate).await
}
#[tokio::test]
async fn authorized_deployment_verifies_lost_response_without_repeating_write() {
    let _slot = SLOTS.acquire().await.unwrap();
    let state = TempDir::new().unwrap();
    let _service = launch_scripts(&state);
    let target = target(&state);
    prepare(&state).await;
    let server = std::thread::spawn(move || {
        let (stream, write) = incoming(&target);
        assert_eq!(write["action"], "deploy");
        assert_eq!(write["payload"], json!({"n":42}));
        drop(stream);
        let (mut stream, verify) = incoming(&target);
        assert_eq!(verify["action"], "status");
        assert_eq!(verify["operation"], write["operation"]);
        writeln!(
            stream,
            "{}",
            json!({"operation":write["operation"],"status":"succeeded","notes":"scope-canary"})
        )
        .unwrap();
        write["operation"].clone()
    });
    let msg = settled(&state).await;
    assert_eq!(msg["runs"][0]["status"], "succeeded", "{msg}");
    let op = server.join().unwrap();
    assert!(
        msg["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["kind"] == "deploymentChecking" && event["operation"] == op)
    );
    assert!(op["key"].as_str().unwrap().len() >= 32);
    assert!(!msg.to_string().contains("scope-canary"));
    assert_eq!(
        msg["runs"][0]["steps"][0]["attempts"][0]["deployment"]["operation"],
        op
    );
    assert!(
        msg["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "deploymentVerified" && e["operation"] == op)
    );
}

#[tokio::test]
async fn restart_after_accepted_write_only_checks_status_and_pauses_on_wrong_revision() {
    let _slot = SLOTS.acquire().await.unwrap();
    let state = TempDir::new().unwrap();
    let service = launch_scripts(&state);
    let target = target(&state);
    prepare(&state).await;
    let (stream, write) = incoming(&target);
    assert_eq!(write["action"], "deploy");
    drop(service);
    drop(stream);
    let _service = launch_scripts(&state);
    let server = std::thread::spawn(move || {
        let (mut stream, verify) = incoming(&target);
        assert_eq!(verify["action"], "status");
        assert_eq!(verify["operation"], write["operation"]);
        let mut wrong = verify["operation"].clone();
        wrong["revision"] = json!("wrong");
        writeln!(
            stream,
            "{}",
            json!({"operation":wrong,"status":"succeeded"})
        )
        .unwrap();
        drop(stream);
        let (mut stream, verify) = incoming(&target);
        assert_eq!(verify["action"], "status");
        assert_eq!(verify["operation"], write["operation"]);
        writeln!(
            stream,
            "{}",
            json!({"operation":verify["operation"],"status":"succeeded"})
        )
        .unwrap();
    });
    let msg = settled(&state).await;
    let run = &msg["runs"][0];
    assert_eq!(run["status"], "paused", "{msg}");
    assert_eq!(
        run["steps"][0]["attempts"][0]["deployment"]["status"],
        "unknown"
    );
    assert!(request(&state, json!({"op":"retry","id":1})).await["error"].is_string());
    assert_eq!(
        request(&state, json!({"op":"resume","id":1})).await["run"]["status"],
        "running"
    );
    let msg = settled(&state).await;
    assert_eq!(msg["runs"][0]["status"], "succeeded", "{msg}");
    assert_eq!(
        msg["runs"][0]["steps"][0]["attempts"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    server.join().unwrap();
}

#[tokio::test]
async fn broker_refuses_redirected_target_before_running_a_deployment() {
    let _slot = SLOTS.acquire().await.unwrap();
    let state = TempDir::new().unwrap();
    let _service = launch_scripts(&state);
    let target = target(&state);
    let dir = state.path().join("agent-graph/deployments");
    fs::rename(dir.join("stage.sock"), dir.join("other.sock")).unwrap();
    std::os::unix::fs::symlink("other.sock", dir.join("stage.sock")).unwrap();
    target.set_nonblocking(true).unwrap();
    prepare(&state).await;
    let mut watch = connect(&state, json!({"op":"watch","after":0})).await;
    loop {
        let msg = receive(&mut watch).await;
        assert!(
            !msg["events"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["kind"] == "deploymentRequested")
        );
        if msg["runs"][0]["status"] != "running" {
            assert_eq!(msg["runs"][0]["status"], "failed");
            assert!(!msg.to_string().contains("scope-canary"));
            break;
        }
    }
    assert!(target.accept().is_err());
}

#[tokio::test]
async fn script_settings_cannot_grant_a_command_or_read_only_step_deployment_access() {
    let _slot = SLOTS.acquire().await.unwrap();
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    write(&state, "export default () => ({n:42})");
    for profile in ["readOnly", "developer", "deployment"] {
        let mut def = deployment();
        let step = &mut def["steps"][0];
        step["profile"] = json!(profile);
        if profile == "deployment" {
            step.as_object_mut().unwrap().remove("scriptFile");
            step["command"] = json!({"argv":["sh"]});
        }
        let reply = request(
            &state,
            json!({"op":"validateWorkflow","source":source(),"definition":def}),
        )
        .await;
        assert!(reply["error"].is_string(), "{reply}");
    }
}

#[tokio::test]
async fn timed_out_write_is_verified_once_and_cancellation_cannot_redispatch_it() {
    let _slot = SLOTS.acquire().await.unwrap();
    let state = TempDir::new().unwrap();
    let _service = launch_scripts(&state);
    let target = target(&state);
    write(&state, "export default () => ({n:42})");
    let mut def = deployment();
    def["steps"][0]["typescript"]["timeoutSeconds"] = json!(2);
    save(&state, def).await;
    let gate = approve(&state, &start(&state).await).await;
    approve(&state, &gate).await;
    let server = std::thread::spawn(move || {
        let (held, write) = incoming(&target);
        assert_eq!(write["action"], "deploy");
        let (status, check) = incoming(&target);
        assert_eq!(check["action"], "status");
        assert_eq!(write["operation"], check["operation"]);
        drop((held, status));
        target
    });
    let msg = settled(&state).await;
    assert_eq!(msg["runs"][0]["status"], "paused", "{msg}");
    assert!(msg["runs"][0]["steps"][0]["attempts"][0]["outputs"].is_null());
    let target = server.join().unwrap();
    let cancelled = request(&state, json!({"op":"cancel","id":1})).await;
    assert!(
        cancelled["run"]["remainingEffects"]
            .to_string()
            .contains("abcd1234")
    );
    assert!(request(&state, json!({"op":"retry","id":1})).await["error"].is_string());
    target.set_nonblocking(true).unwrap();
    assert!(target.accept().is_err());
}

#[tokio::test]
async fn denial_and_a_wrong_step_grant_never_contact_the_target() {
    let _slot = SLOTS.acquire().await.unwrap();
    let state = TempDir::new().unwrap();
    let _service = launch_scripts(&state);
    let target = target(&state);
    target.set_nonblocking(true).unwrap();
    write(&state, "export default () => ({n:42})");
    save(&state, deployment()).await;
    let gate = approve(&state, &start(&state).await).await;
    let rejected=request(&state,json!({"op":"decide","id":1,"decision":gate["authorization"]["pending"]["id"],"approve":false,"reason":"Wrong revision"})).await;
    assert_eq!(rejected["run"]["status"], "failed");
    let gate = start(&state).await;
    assert_eq!(gate["authorization"]["pending"]["kind"], "gate");
    fs::write(
        state.path().join("agent-graph/deployments/stage.json"),
        json!({"source":source(),"stepId":"different","credential":"scope-canary"}).to_string(),
    )
    .unwrap();
    approve(&state, &gate).await;
    let msg = settled(&state).await;
    assert_eq!(msg["runs"][0]["status"], "failed");
    assert!(
        msg["runs"][0]["steps"][0]["attempts"][0]["error"]
            .as_str()
            .unwrap()
            .contains("Deployment denied")
    );
    assert!(!msg.to_string().contains("scope-canary"));
    assert!(target.accept().is_err());
}

#[tokio::test]
async fn confirmed_failed_deployment_requires_fresh_gate_on_retry() {
    let _slot = SLOTS.acquire().await.unwrap();
    let state = TempDir::new().unwrap();
    let _service = launch_scripts(&state);
    let target = target(&state);
    prepare(&state).await;
    let (mut stream, write) = incoming(&target);
    writeln!(
        stream,
        "{}",
        json!({"operation":write["operation"],"status":"failed","error":"scope-canary"})
    )
    .unwrap();
    let msg = settled(&state).await;
    assert_eq!(msg["runs"][0]["status"], "failed");
    assert!(!msg.to_string().contains("scope-canary"));
    let retry = request(&state, json!({"op":"retry","id":1})).await;
    assert_eq!(retry["run"]["authorization"]["pending"]["kind"], "gate");
    target.set_nonblocking(true).unwrap();
    assert!(target.accept().is_err());
}

#[tokio::test]
async fn a_workflow_output_error_cannot_repeat_a_verified_deployment() {
    let _slot = SLOTS.acquire().await.unwrap();
    let state = TempDir::new().unwrap();
    let _service = launch_scripts(&state);
    let target = target(&state);
    write(&state, "export default () => ({n:42})");
    let mut def = deployment();
    def["steps"].as_array_mut().unwrap().pop();
    def["steps"][0].as_object_mut().unwrap().remove("next");
    def["outputs"] = json!({"type":"object","properties":{"number":{"type":"integer","maximum":1}},"required":["number"]});
    def["result"] = json!({"number":"{{ steps.double.outputs.n }}"});
    save(&state, def).await;
    let gate = approve(&state, &start(&state).await).await;
    approve(&state, &gate).await;
    let (mut stream, write) = incoming(&target);
    writeln!(
        stream,
        "{}",
        json!({"operation":write["operation"],"status":"succeeded"})
    )
    .unwrap();
    let msg = settled(&state).await;
    assert_eq!(msg["runs"][0]["status"], "failed");
    assert_eq!(
        msg["runs"][0]["steps"][0]["attempts"][0]["status"],
        "succeeded"
    );
    let retry = request(&state, json!({"op":"retry","id":1})).await;
    assert!(retry["error"].is_string());
}

#[tokio::test]
async fn verified_absence_schedules_a_retry_behind_a_fresh_deployment_gate() {
    let _slot = SLOTS.acquire().await.unwrap();
    let state = TempDir::new().unwrap();
    let service = launch_scripts(&state);
    let target = target(&state);
    write(&state, "export default () => ({n:42})");
    let mut def = deployment();
    def["steps"][0]["recovery"] = json!({"network":{"maxRetries":1,"delaySeconds":60}});
    save(&state, def).await;
    let gate = approve(&state, &start(&state).await).await;
    approve(&state, &gate).await;
    let (stream, write) = incoming(&target);
    assert_eq!(write["action"], "deploy");
    drop(stream);
    let (mut stream, check) = incoming(&target);
    assert_eq!(check["action"], "status");
    assert_eq!(check["operation"], write["operation"]);
    writeln!(
        stream,
        "{}",
        json!({"operation":check["operation"],"status":"absent"})
    )
    .unwrap();
    let mut watch = connect(&state, json!({"op":"watch","after":0})).await;
    let at = loop {
        let msg = receive(&mut watch).await;
        let run = &msg["runs"][0];
        assert_eq!(run["status"], "running", "{run}");
        if let Some(at) = run["retryAt"].as_i64() {
            let a = &run["steps"][0]["attempts"][0];
            assert_eq!(a["deployment"]["status"], "absent");
            assert_eq!(at, a["finishedAt"].as_i64().unwrap() + 60000);
            break at;
        }
    };
    drop(service);
    let _service = launch_at(&state, Some(at));
    let msg = settled(&state).await;
    let decision = &msg["runs"][0]["authorization"]["pending"];
    assert_eq!(decision["kind"], "gate");
    assert_ne!(decision["id"], gate["authorization"]["pending"]["id"]);
    target.set_nonblocking(true).unwrap();
    assert!(target.accept().is_err());
}
