#[allow(dead_code)]
mod common;
#[path = "github/delivery.rs"]
mod delivery;
#[path = "github/implement.rs"]
mod implement;
use common::*;
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    os::unix::fs::PermissionsExt,
    process::Command,
};
use tempfile::TempDir;

struct Simulator {
    addr: std::net::SocketAddr,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Simulator {
    fn drop(&mut self) {
        // Wake accept, release the listener and propagate endpoint assertions.
        let _ = std::net::TcpStream::connect(self.addr);
        if !std::thread::panicking() {
            self.thread.take().unwrap().join().unwrap();
        }
    }
}

struct Fixture {
    state: TempDir,
    repo: TempDir,
    _service: Service,
    _endpoint: Simulator,
}

fn launch_test(state: &TempDir) -> Service {
    launch_configured(state, None, true, |c| {
        c.env_clear()
            .env("PATH", "/usr/bin")
            .env("AGENT_GRAPH_TEST_PROVIDER", "1");
    })
}
const SECRET: &str = "synthetic-private-value";
type Response = Option<(u16, Value)>;
fn ok(v: Value) -> Response {
    Some((200, v))
}
impl Fixture {
    async fn new(mut api: impl FnMut(&str, Value) -> Response + Send + 'static) -> Self {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = server.local_addr().unwrap();
        let thread = std::thread::spawn(move || {
            for conn in server.incoming() {
                let mut socket = conn.unwrap();
                let mut reader = BufReader::new(&socket);
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 {
                    break;
                }
                let route = line.split(" HTTP").next().unwrap();
                let mut length = 0;
                let mut auth = false;
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).unwrap() == 0 || header == "\r\n" {
                        break;
                    }
                    let h = header.trim().to_lowercase();
                    if let Some(n) = h.strip_prefix("content-length: ") {
                        length = n.parse().unwrap()
                    }
                    auth |= h == format!("authorization: bearer {SECRET}")
                        || (route.ends_with("git-receive-pack")
                            && h.starts_with("authorization: basic "));
                }
                assert!(auth);
                let mut buf = vec![0; length];
                reader.read_exact(&mut buf).unwrap();
                let data = if route.ends_with("git-receive-pack") {
                    json!(buf)
                } else {
                    serde_json::from_slice(&buf).unwrap_or_default()
                };
                if let Some((code, data)) = api(route, data) {
                    let (mime, data) = if route.ends_with("git-receive-pack") && data.is_string() {
                        (
                            "application/x-git-receive-pack-result",
                            data.as_str().unwrap().to_owned(),
                        )
                    } else {
                        ("application/json", data.to_string())
                    };
                    let _ = write!(
                        socket,
                        "HTTP/1.1 {code} Test\r\nX-RateLimit-Reset: 2000000000\r\nContent-Length: {}\r\nContent-Type: {mime}\r\nConnection: close\r\n\r\n{data}",
                        data.len()
                    );
                }
            }
        });
        let state = TempDir::new().unwrap();
        let repo = TempDir::new().unwrap();
        git(&repo, &["init", "-b", "main", "--template="]);
        git(&repo, &["commit", "--allow-empty", "-m", "base"]);
        let service = launch_test(&state);
        let file = state.path().join("agent-graph/github.json");
        fs::write(&file,json!([{ "project":repo.path(),"repository":"test/demo","maintainer":true,"token":SECRET,"testEndpoint":addr }]).to_string()).unwrap();
        fs::set_permissions(file, fs::Permissions::from_mode(0o600)).unwrap();
        let r = request(&state, json!({"op":"registerProject","path":repo.path()})).await;
        assert_eq!(r["project"]["id"], 1, "{r}");
        Self {
            state,
            repo,
            _service: service,
            _endpoint: Simulator {
                addr,
                thread: Some(thread),
            },
        }
    }
    async fn start(&self, steps: Vec<Value>) {
        let source = json!({"file":"github.workflow.json","project":self.repo.path()});
        let def = json!({"version":1,"name":"Delivery","inputs":{"type":"object","properties":{}},"steps":steps});
        let r = request(
            &self.state,
            json!({"op":"saveWorkflow","source":source,"definition":def}),
        )
        .await;
        assert!(r["revision"].is_string(), "{r}");
        let r = request(
            &self.state,
            json!({"op":"startWorkflow","source":source,"inputs":{}}),
        )
        .await;
        let run = &r["run"];
        assert_eq!(run["authorization"]["pending"]["kind"], "start", "{r}");
        let r=request(&self.state,json!({"op":"decide","id":run["id"],"decision":run["authorization"]["pending"]["id"],"approve":true,"reason":"Disposable project"})).await;
        assert!(r["run"].is_object(), "{r}");
    }
    async fn done(&self) -> Value {
        let mut c = connect(&self.state, json!({"op":"watch","after":0})).await;
        loop {
            let msg = receive(&mut c).await;
            assert!(!msg.to_string().contains(SECRET));
            let run = &msg["runs"][0];
            if run["status"] != "running" {
                return run.clone();
            }
        }
    }
}
fn step(id: &str, profile: &str, mut config: Value) -> Value {
    config["repository"] = json!("test/demo");
    json!({"id":id,"profile":profile,"github":config,"outputs":{"type":"object","properties":{}}})
}
#[tokio::test]
async fn scoped_readiness_and_issue_data_are_available_without_credentials() {
    let f=Fixture::new(|route,_|match route{
        "GET /repos/test/demo"=>ok(json!({"full_name":"test/demo","permissions":{"push":true}})),
        "GET /repos/test/demo/issues/9"=>ok(json!({"number":9,"title":"Fix export","body":format!("details\n{SECRET}\npassword=example"),"state":"open"})),
        _=>panic!("{route}")
    }).await;
    let mut ready = step("ready", "readOnly", json!({"action":"readiness"}));
    ready["next"] = json!([{"to":"issue"}]);
    let mut issue = step("issue", "readOnly", json!({"action":"readIssue","issue":9}));
    issue["outputs"] =
        json!({"type":"object","properties":{"issue":{"type":"integer"}},"required":["issue"]});
    f.start(vec![ready, issue]).await;
    let run = f.done().await;
    assert_eq!(run["status"], "succeeded", "{run}");
    assert_eq!(run["steps"][0]["attempts"][0]["outputs"]["ready"], true);
    let out = &run["steps"][1]["attempts"][0]["outputs"];
    assert_eq!(out["url"], "https://github.com/test/demo/issues/9");
    assert_eq!(out["body"], "details\n[Redacted]\n[Redacted]");
}
#[tokio::test]
async fn interrupted_create_reconciles_after_restart_and_updates_same_issue() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    };
    let writes = Arc::new(AtomicUsize::new(0));
    let count = writes.clone();
    let (tx, rx) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    let mut issue = json!({"number":9,"state":"open"});
    let mut f = Fixture::new(move |route, data| match route {
        "POST /repos/test/demo/issues" => {
            // Only the first POST is held for the crash. A repeated POST
            // must fail the write count, not hang waiting for another release.
            if count.fetch_add(1, Ordering::SeqCst) == 0 {
                issue["title"] = data["title"].clone();
                issue["body"] = data["body"].clone();
                tx.send(()).unwrap();
                wait.recv().unwrap();
            }
            None
        }
        s if s.starts_with("GET /repos/test/demo/issues?") => ok(json!([issue])),
        "GET /repos/test/demo/issues/9" => ok(issue.clone()),
        "PATCH /repos/test/demo/issues/9" => {
            issue["title"] = data["title"].clone();
            ok(issue.clone())
        }
        _ => panic!("{route}"),
    })
    .await;
    let mut create = step(
        "create",
        "maintainer",
        json!({"action":"createIssue","title":"Bug","body":"broken export"}),
    );
    create["next"] = json!([{"to":"edit"}]);
    create["outputs"] =
        json!({"type":"object","properties":{"issue":{"type":"integer"}},"required":["issue"]});
    f.start(vec![create,step("edit","maintainer",json!({"action":"updateIssue","issue":"{{steps.create.outputs.issue}}","title":"Fixed"}))]).await;
    rx.recv_timeout(std::time::Duration::from_secs(4)).unwrap();
    drop(f._service);
    release.send(()).unwrap();
    f._service = launch_test(&f.state);
    let run = f.done().await;
    assert_eq!(run["status"], "succeeded", "{run}");
    assert_eq!(run["steps"][0]["attempts"].as_array().unwrap().len(), 1);
    assert_eq!(run["steps"][0]["attempts"][0]["outputs"]["issue"], 9);
    assert_eq!(run["steps"][1]["attempts"][0]["outputs"]["title"], "Fixed");
    drop(f._service);
    f._service = launch_test(&f.state);
    assert_eq!(f.done().await, run);
    assert_eq!(writes.load(Ordering::SeqCst), 1);
}
const HEAD: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const BASE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const MERGED: &str = "cccccccccccccccccccccccccccccccccccccccc";
fn pull(action: &str) -> Value {
    step(
        "deliver",
        if action == "inspectPull" {
            "readOnly"
        } else {
            "maintainer"
        },
        json!({"action":action,"pull":7,"issue":9,"base":BASE,"target":"main","branch":"agent-graph/test","head":HEAD,"reviewedHead":HEAD}),
    )
}
fn evidence() -> Value {
    json!({"number":7,"headRefOid":HEAD,"headRefName":"agent-graph/test","baseRefOid":BASE,"baseRefName":"main","isCrossRepository":false,"isDraft":false,"state":"OPEN","mergeStateStatus":"CLEAN","mergeable":"MERGEABLE","reviewDecision":"APPROVED",
    "baseRef":{"branchProtectionRule":{"requiresApprovingReviews":true,"requiredApprovingReviewCount":1,"requiredStatusCheckContexts":["ci"]}},
    "latestOpinionatedReviews":{"pageInfo":{"hasNextPage":false},"nodes":[{"author":{"login":"qa"},"authorCanPushToRepository":true,"commit":{"oid":HEAD},"state":"APPROVED","url":"https://github.com/test/demo/pull/7#pullrequestreview-1"}]},
    "statusCheckRollup":{"commit":{"oid":HEAD},"contexts":{"pageInfo":{"hasNextPage":false},"nodes":[{"name":"ci","status":"COMPLETED","conclusion":"SUCCESS","isRequired":true,"detailsUrl":"https://github.com/test/demo/actions/runs/2/job/3"}]}}})
}
fn graphql(pr: &Value) -> Response {
    ok(json!({"data":{"repository":{"pullRequest":pr}}}))
}
#[tokio::test]
async fn ci_failure_exposes_current_github_evidence_and_redacted_job_log() {
    let mut pr = evidence();
    pr["statusCheckRollup"]["contexts"]["nodes"][0]["conclusion"] = json!("FAILURE");
    let f = Fixture::new(move |route, data| match route {
        "POST /graphql" => {
            assert_eq!(data["variables"]["number"], 7);
            graphql(&pr)
        }
        "GET /repos/test/demo/actions/jobs/3/logs" => {
            ok(json!(format!("assertion failed {SECRET}")))
        }
        _ => panic!("{route}"),
    })
    .await;
    f.start(vec![pull("inspectPull")]).await;
    let run = f.done().await;
    let out = &run["steps"][0]["attempts"][0]["outputs"];
    assert_eq!(out["status"], "failed", "{run}");
    assert_eq!(out["checks"][0]["isRequired"], true);
    assert!(
        out["checks"][0]["log"]
            .as_str()
            .unwrap()
            .contains("assertion failed")
    );
    assert_eq!(out["reviews"][0]["author"]["login"], "qa");
}
#[tokio::test]
async fn merge_refuses_stale_unknown_pending_failed_and_unreviewed_revisions() {
    for (path, value, status) in [
        ("/headRefOid", json!(MERGED), "stale"),
        ("/statusCheckRollup/commit/oid", json!(BASE), "stale"),
        (
            "/latestOpinionatedReviews/nodes/0/commit/oid",
            json!(BASE),
            "pending",
        ),
        ("/reviewDecision", json!("REVIEW_REQUIRED"), "pending"),
        (
            "/statusCheckRollup/contexts/nodes/0/conclusion",
            json!(null),
            "pending",
        ),
        (
            "/statusCheckRollup/contexts/nodes/0/conclusion",
            json!("FAILURE"),
            "failed",
        ),
        ("/mergeStateStatus", json!("UNKNOWN"), "unknown"),
        (
            "/statusCheckRollup/contexts/pageInfo/hasNextPage",
            json!(true),
            "unknown",
        ),
        ("/statusCheckRollup/contexts/nodes", json!([]), "pending"),
    ] {
        let mut pr = evidence();
        *pr.pointer_mut(path).unwrap() = value;
        let f = Fixture::new(move |route, _| match route {
            "POST /graphql" => graphql(&pr),
            "GET /repos/test/demo/actions/jobs/3/logs" => ok(json!("failure")),
            _ => panic!("unsafe operation {route}"),
        })
        .await;
        f.start(vec![pull("merge")]).await;
        let run = f.done().await;
        assert_eq!(run["status"], "failed", "{path} {run}");
        assert_eq!(
            run["steps"][0]["attempts"][0]["outputs"]["status"], status,
            "{path} {run}"
        );
    }
}
#[tokio::test]
async fn confirmed_merge_reports_the_merged_pull_state() {
    let f = Fixture::new(|path, _| match path {
        "POST /graphql" => graphql(&evidence()),
        "PUT /repos/test/demo/pulls/7/merge" => ok(json!({"merged":true,"sha":MERGED})),
        _ => panic!("{path}"),
    })
    .await;
    f.start(vec![pull("merge")]).await;
    let run = f.done().await;
    let out = &run["steps"][0]["attempts"][0]["outputs"];
    assert_eq!(out["status"], "merged");
    assert_eq!(out["state"], "MERGED");
    assert_eq!(out["mergeRevision"], MERGED);
}

#[tokio::test]
async fn human_gate_rejection_blocks_merge_and_retry_rechecks_then_reconciles_lost_response() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let writes = Arc::new(AtomicUsize::new(0));
    let count = writes.clone();
    let mut pr = evidence();
    let f = Fixture::new(move |route, data| match route {
        "POST /graphql" => graphql(&pr),
        "PUT /repos/test/demo/pulls/7/merge" => {
            assert_eq!(data["sha"], HEAD);
            count.fetch_add(1, Ordering::SeqCst);
            pr["state"] = json!("MERGED");
            pr["mergeCommit"] = json!({"oid":MERGED});
            pr["baseRefOid"] = json!(MERGED);
            None
        }
        _ => panic!("{route}"),
    })
    .await;
    let mut merge = pull("merge");
    merge["approval"] = json!("Merge approved change?");
    f.start(vec![merge]).await;
    let run = f.done().await;
    let detail = run["authorization"]["pending"]["detail"].as_str().unwrap();
    assert!(
        detail.contains(HEAD) && detail.contains("test/demo") && detail.contains("#7"),
        "{detail}"
    );
    let decide = |run: &Value, approve: bool| json!({"op":"decide","id":run["id"],"decision":run["authorization"]["pending"]["id"],"approve":approve,"reason":"Test"});
    let reply = request(&f.state, decide(&run, false)).await;
    assert_eq!(reply["run"]["status"], "failed", "{reply}");
    let reply = request(&f.state, json!({"op":"retry","id":run["id"]})).await;
    assert_eq!(
        reply["run"]["authorization"]["pending"]["kind"], "gate",
        "{reply}"
    );
    assert_eq!(writes.load(Ordering::SeqCst), 0);
    request(&f.state, decide(&reply["run"], true)).await;
    let run = f.done().await;
    assert_eq!(run["status"], "succeeded", "{run}");
    assert_eq!(
        run["steps"][0]["attempts"][0]["outputs"]["mergeRevision"],
        MERGED
    );
    assert_eq!(writes.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn publishes_exact_private_commit_and_recovers_one_pull_after_lost_reply() {
    publish_after_refusal(false).await;
}

#[tokio::test]
async fn first_publication_observes_a_matching_pull_another_actor_opened() {
    // #66 characterization only. The simulated actor creates PR 8 after the
    // push. No open request from this Run and no merge are permitted here.
    publish_after_refusal(true).await;
}

async fn publish_after_refusal(foreign: bool) {
    let remote = TempDir::new().unwrap();
    let server = remote.path().to_owned();
    let mut pr = None;
    let f=Fixture::new(move|route,data|match route{
        "POST /test/demo.git/git-receive-pack"=>{
            let report=receive_pack(&server,data);
            if report.contains("ng refs/heads/agent-graph/test ") { return ok(json!(report)); }
            if foreign {
                let read=|name:&str|git(&server, &["rev-parse", name]);
                pr=Some(json!({"number":8,"state":"open","title":"Another actor","head":{"sha":read("agent-graph/test"),"ref":"agent-graph/test","repo":{"full_name":"test/demo"}},"base":{"sha":read("main"),"ref":"main"}}));
            }
            None
        }
        s if s.starts_with("GET /repos/test/demo/git/ref/heads/")=>{
            let branch=s.strip_prefix("GET /repos/test/demo/git/ref/heads/").unwrap();
            let head=fs::read_to_string(server.join("refs/heads").join(branch));
            match head{
                Ok(h)=>ok(json!({"ref":format!("refs/heads/{branch}"),"object":{"sha":h.trim()}})),
                Err(_)=>Some((404,json!({})))
            }
        }
        s if s.starts_with("GET /repos/test/demo/pulls?")=>ok(json!(pr.iter().collect::<Vec<_>>())),
        "POST /repos/test/demo/pulls"=>{
            assert!(pr.is_none());
            assert_eq!(data["head"],"agent-graph/test");
            let read=|name:&str|fs::read_to_string(server.join("refs/heads").join(name)).unwrap().trim().to_owned();
            pr=Some(json!({"number":7,"state":"open","title":data["title"],"body":data["body"],"head":{"sha":read("agent-graph/test"),"ref":data["head"],"repo":{"full_name":"test/demo"}},"base":{"sha":read("main"),"ref":"main"}}));
            None
        }
        _=>panic!("{route}")
    }).await;
    let base = git(&f.repo, &["rev-parse", "HEAD"]);
    git(&remote, &["init", "--bare", "--template="]);
    git(&f.repo, &["push", remote.path().to_str().unwrap(), "main"]);
    fs::write(f.repo.path().join("fix"), "reviewed").unwrap();
    git(&f.repo, &["add", "fix"]);
    git(&f.repo, &["commit", "-m", "tested"]);
    let head = git(&f.repo, &["rev-parse", "HEAD"]);
    let mut publish = pull("publish");
    let args = &mut publish["github"];
    args.as_object_mut().unwrap().remove("pull");
    args["base"] = json!(base);
    args["head"] = json!(head);
    args["reviewedHead"] = json!(head);
    args["title"] = json!("Fix export");
    let hook = remote.path().join("hooks/pre-receive");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    f.start(vec![publish]).await;
    let rejected = f.done().await;
    assert_eq!(rejected["status"], "failed", "{rejected}");
    assert_eq!(
        rejected["steps"][0]["attempts"][0]["recovery"]["category"],
        "refused"
    );
    fs::remove_file(hook).unwrap();
    request(&f.state, json!({"op":"retry","id":rejected["id"]})).await;
    let run = f.done().await;
    assert_eq!(run["status"], "succeeded", "{run}");
    let published = &run["steps"][0]["attempts"][1]["outputs"];
    // Today a matching pull is adopted. #66 owns changing this assertion
    // to a refusal without breaking the lost-response path for PR 7.
    assert_eq!(published["pull"], if foreign { 8 } else { 7 });
    assert_eq!(published["head"], head);
    assert_eq!(
        git(&remote, &["rev-parse", "refs/heads/agent-graph/test"]),
        head
    );
    assert_eq!(git(&remote, &["show", "agent-graph/test:fix"]), "reviewed");
}
#[tokio::test]
async fn updates_pinned_pull_and_reconciles_accepted_review_request() {
    let mut pr = json!({"number":7,"title":"old","state":"open","head":{"repo":{"full_name":"test/demo"},"ref":"agent-graph/test","sha":HEAD},"base":{"sha":BASE,"ref":"main"},"requested_reviewers":[]});
    let f = Fixture::new(move |route, data| match route {
        "GET /repos/test/demo/pulls/7" => ok(pr.clone()),
        "PATCH /repos/test/demo/pulls/7" => {
            pr["title"] = data["title"].clone();
            ok(pr.clone())
        }
        "POST /repos/test/demo/pulls/7/requested_reviewers" => {
            assert_eq!(pr["title"], "Fix export");
            assert_eq!(data, json!({"reviewers":["qa"]}));
            assert_eq!(pr["requested_reviewers"], json!([]));
            pr["requested_reviewers"] = json!([{"login":"qa"}]);
            None
        }
        _ => panic!("{route}"),
    })
    .await;
    let mut update = pull("updatePull");
    update["id"] = json!("edit");
    update["github"]["title"] = json!("Fix export");
    update["next"] = json!([{"to":"deliver"}]);
    let mut review = pull("requestReviews");
    review["github"]["reviewers"] = json!(["qa"]);
    f.start(vec![update, review]).await;
    let run = f.done().await;
    assert_eq!(run["status"], "succeeded", "{run}");
    assert_eq!(
        run["steps"][1]["attempts"][0]["outputs"]["reviewers"],
        json!(["qa"])
    );
}
#[tokio::test]
async fn monitoring_keeps_pending_evidence_then_stops_on_head_change() {
    let mut pr = evidence();
    pr["mergeStateStatus"] = json!("BLOCKED");
    let f = Fixture::new(move |route, _| {
        assert_eq!(route, "POST /graphql");
        let response = graphql(&pr);
        pr["headRefOid"] = json!(MERGED);
        response
    })
    .await;
    let mut inspect = pull("inspectPull");
    inspect["github"]["timeoutSeconds"] = json!(20);
    f.start(vec![inspect]).await;
    let mut client = connect(&f.state, json!({"op":"watch","after":0})).await;
    let mut pending = false;
    loop {
        let msg = receive(&mut client).await;
        pending |= msg["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "githubProgress" && e["github"]["status"] == "pending");
        let run = &msg["runs"][0];
        if run["status"] != "running" {
            assert!(pending);
            assert_eq!(
                run["steps"][0]["attempts"][0]["outputs"]["status"], "stale",
                "{run}"
            );
            break;
        }
    }
}
#[tokio::test]
async fn maintainer_is_scoped_to_the_project_repository_and_never_granted_to_commands() {
    let f = Fixture::new(|_, _| panic!("outside grant")).await;
    let source = json!({"file":"no.workflow.json","project":f.repo.path()});
    for profile in ["readOnly", "developer", "deployment", "fullAccess"] {
        let edit = step(
            "edit",
            profile,
            json!({"action":"createIssue","title":"Bug"}),
        );
        let r=request(&f.state,json!({"op":"validateWorkflow","source":source,"definition":{"version":1,"name":"Denied","inputs":{"type":"object","properties":{}},"steps":[edit]}})).await;
        assert!(
            r["error"]
                .as_str()
                .is_some_and(|e| e.contains("Maintainer")),
            "{r}"
        );
    }
    let mut edit = step(
        "edit",
        "maintainer",
        json!({"action":"createIssue","title":"Bug"}),
    );
    edit["github"]["repository"] = json!("test/unrelated");
    f.start(vec![edit]).await;
    let run = f.done().await;
    assert!(
        run["steps"][0]["attempts"][0]["error"]
            .as_str()
            .unwrap()
            .contains("not granted")
    );
    let f = Fixture::new(|_, _| panic!("unexpected")).await;
    f.start(vec![json!({"id":"check","profile":"readOnly","command":{"argv":["sh","-ec","test ! -e /home && env"]},"outputs":{"type":"object","properties":{}}})]).await;
    let run = f.done().await;
    assert_eq!(run["status"], "succeeded", "{run}");
}
#[tokio::test]
async fn dedicated_repository_contract_loads_without_touching_github() {
    let f = Fixture::new(|_, _| panic!("unexpected")).await;
    let definition: Value = serde_json::from_str(
        &fs::read_to_string("../examples/github-delivery.workflow.json").unwrap(),
    )
    .unwrap();
    let reply=request(&f.state,json!({"op":"saveWorkflow","source":{"project":f.repo.path(),"file":"dedicated.workflow.json"},"definition":definition})).await;
    assert_eq!(reply["definition"], definition, "{reply}");
}
#[tokio::test]
async fn uncertain_write_never_repeats_on_operator_retry() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let writes = Arc::new(AtomicUsize::new(0));
    let count = writes.clone();
    let f = Fixture::new(move |route, _| match route {
        "POST /repos/test/demo/issues" => {
            count.fetch_add(1, Ordering::SeqCst);
            None
        }
        s if s.starts_with("GET /repos/test/demo/issues?") => ok(json!([])),
        _ => panic!("{route}"),
    })
    .await;
    f.start(vec![step(
        "create",
        "maintainer",
        json!({"action":"createIssue","title":"Bug"}),
    )])
    .await;
    let run = f.done().await;
    assert_eq!(run["status"], "paused", "{run}");
    let retry = request(&f.state, json!({"op":"retry","id":run["id"]})).await;
    assert!(retry["error"].is_string());
    // An edited overlap policy cannot discard the original write journal.
    let source = json!({"file":"github.workflow.json","project":f.repo.path()});
    let mut saved = request(&f.state, json!({"op":"loadWorkflow","source":source})).await;
    saved["definition"]["overlap"] = json!({"policy":"replace"});
    let edited = request(
        &f.state,
        json!({"op":"saveWorkflow","source":source,
        "revision":saved["revision"],"definition":saved["definition"]}),
    )
    .await;
    assert!(edited["revision"].is_string(), "{edited}");
    let replacement = request(
        &f.state,
        json!({"op":"startWorkflow","source":source,"inputs":{}}),
    )
    .await;
    assert_eq!(replacement["request"]["status"], "queued", "{replacement}");
    assert!(
        replacement["request"]["reason"]
            .as_str()
            .unwrap()
            .contains("Verify")
    );
    let resumed = request(&f.state, json!({"op":"resume","id":run["id"]})).await;
    assert_eq!(resumed["run"]["status"], "running");
    let run = f.done().await;
    assert_eq!(run["status"], "paused", "{run}");
    let attempts = &run["steps"][0]["attempts"];
    assert_eq!(attempts.as_array().unwrap().len(), 1);
    assert_eq!(attempts[0]["recovery"]["category"], "unknown");
    assert!(attempts[0]["error"].as_str().unwrap().contains("uncertain"));
    assert_eq!(writes.load(Ordering::SeqCst), 1);
}
#[tokio::test]
async fn unknown_check_conclusion_and_missing_review_decision_cannot_pass() {
    for path in [
        "/statusCheckRollup/contexts/nodes/0/conclusion",
        "/reviewDecision",
    ] {
        let mut pr = evidence();
        *pr.pointer_mut(path).unwrap() = Value::Null;
        if path == "/reviewDecision" {
            pr["baseRef"]["branchProtectionRule"] = Value::Null;
            pr["latestOpinionatedReviews"]["nodes"] = json!([]);
            pr.as_object_mut().unwrap().remove("reviewDecision");
        }
        let f = Fixture::new(move |_, _| graphql(&pr)).await;
        f.start(vec![pull("inspectPull")]).await;
        let run = f.done().await;
        assert_eq!(run["status"], "succeeded", "{run}");
        assert_eq!(
            run["steps"][0]["attempts"][0]["outputs"]["status"],
            if path == "/reviewDecision" {
                "unknown"
            } else {
                "pending"
            }
        );
    }
}
// The Project Workflow names this job even when GitHub has no branch rule.
// A clean PR and an unrelated green job must never be enough.
#[tokio::test]
async fn delivery_requires_current_linux_success_without_branch_protection() {
    for (revision, conclusion, expected) in [
        (HEAD, Some("SUCCESS"), "passed"),
        (HEAD, Some("SKIPPED"), "failed"),
        (HEAD, Some("FAILURE"), "failed"),
        (HEAD, Some("CANCELLED"), "failed"),
        (HEAD, None, "pending"),
        (BASE, Some("SUCCESS"), "stale"),
    ] {
        let mut pr = evidence();
        pr["baseRef"]["branchProtectionRule"] = Value::Null;
        pr["reviewDecision"] = Value::Null;
        let rollup = &mut pr["statusCheckRollup"];
        rollup["commit"]["oid"] = json!(revision);
        let checks = rollup["contexts"]["nodes"].as_array_mut().unwrap();
        checks[0]["isRequired"] = json!(false);
        if let Some(result) = conclusion {
            checks.push(json!({
                "name":"Agent Graph Linux", "status":"COMPLETED", "conclusion":result,
                "isRequired":false, "detailsUrl":"https://github.com/test/demo/actions/runs/10/job/20"
            }));
        }
        let f = Fixture::new(move |route, _| match route {
            "POST /graphql" => graphql(&pr),
            "GET /repos/test/demo/actions/jobs/20/logs" => ok(json!("Linux CI failed")),
            _ => panic!("unexpected request {route}"),
        })
        .await;
        let mut inspect = pull("inspectPull");
        inspect["github"]["requiredChecks"] = json!(["Agent Graph Linux"]);
        f.start(vec![inspect]).await;
        let run = f.done().await;
        assert_eq!(run["status"], "succeeded");
        let out = &run["steps"][0]["attempts"][0]["outputs"];
        assert_eq!(out["checkHead"], revision);
        assert_eq!(
            out["status"], expected,
            "Linux {conclusion:?} on {revision}"
        );
    }
}

// An inspection that names required checks passes only when each completed
// successfully as a GitHub Actions run of this repository on the inspected
// revision. One still running or not yet reported keeps it pending, and one
// that finished any other way fails it.
#[tokio::test]
async fn inspection_requires_named_checks_from_this_repositorys_actions() {
    let linux = json!({"name":"Agent Graph Linux","status":"COMPLETED","conclusion":"SUCCESS","isRequired":false,
        "detailsUrl":"https://github.com/test/demo/actions/runs/10/job/20"});
    let with = |change: Value| {
        let mut check = linux.clone();
        check
            .as_object_mut()
            .unwrap()
            .extend(change.as_object().unwrap().clone());
        Some(check)
    };
    for (check, status) in [
        (Some(linux.clone()), "passed"),
        (with(json!({"conclusion":"SKIPPED"})), "failed"),
        (with(json!({"conclusion":"NEUTRAL"})), "failed"),
        (
            with(json!({"detailsUrl":"https://example.org/actions/runs/10/job/20"})),
            "failed",
        ),
        (
            with(json!({"detailsUrl":"https://github.com/other/demo/actions/runs/10/job/20"})),
            "failed",
        ),
        (with(json!({"name":"Agent Graph Linux (old)"})), "pending"),
        (
            with(json!({"status":"IN_PROGRESS","conclusion":null})),
            "pending",
        ),
        (
            Some(
                json!({"name":"Agent Graph Linux","state":"SUCCESS","isRequired":false,
            "detailsUrl":"https://github.com/test/demo/actions/runs/10/job/20"}),
            ),
            "failed",
        ),
        (None, "pending"),
    ] {
        let mut pr = evidence();
        if let Some(check) = &check {
            pr["statusCheckRollup"]["contexts"]["nodes"]
                .as_array_mut()
                .unwrap()
                .push(check.clone());
        }
        let f = Fixture::new(move |_, _| graphql(&pr)).await;
        let mut inspect = pull("inspectPull");
        inspect["github"]["requiredChecks"] = json!(["Agent Graph Linux"]);
        f.start(vec![inspect]).await;
        let run = f.done().await;
        assert_eq!(run["status"], "succeeded", "{run}");
        let out = &run["steps"][0]["attempts"][0]["outputs"];
        assert_eq!(out["status"], status, "{check:?}");
    }
    // Only inspection and merge can name checks. Empty lists are invalid.
    let f = Fixture::new(|_, _| None).await;
    let source = json!({"file":"github.workflow.json","project":f.repo.path()});
    for (action, checks) in [
        ("merge", json!([])),
        ("readiness", json!(["ci"])),
        ("inspectPull", json!([])),
        ("inspectPull", json!([""])),
    ] {
        let mut s = pull(action);
        s["github"]["requiredChecks"] = checks;
        let reply = request(
            &f.state,
            json!({"op":"validateWorkflow","source":source,"definition":{"version":1,
            "name":"Checks","inputs":{"type":"object","properties":{}},"steps":[s]}}),
        )
        .await;
        assert!(reply["error"].is_string(), "{action} {reply}");
    }
}

#[tokio::test]
async fn publish_fix_requires_matching_open_pull_before_touching_its_branch() {
    let f = Fixture::new(|route, _| match route {
        "GET /repos/test/demo/pulls/7" => ok(json!({"number":7,"state":"closed"})),
        _ => Some((403, json!({}))),
    })
    .await;
    let mut publish = pull("publish");
    publish["github"]["title"] = json!("Retested fix");
    publish["github"]["previousHead"] = json!(MERGED);
    f.start(vec![publish]).await;
    let run = f.done().await;
    assert!(
        run["steps"][0]["attempts"][0]["error"]
            .as_str()
            .unwrap()
            .contains("Unexpected pull request"),
        "{run}"
    );
}

// A publish takes pull and previousHead together. 0 and "" open a PR, written
// in the file or resolved from references, and a PR number with its last
// published commit updates that PR. The file is checked by the same rule
// the Step applies when it runs.
#[tokio::test]
async fn publish_takes_pull_and_previous_head_together() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let f = Fixture::new(move |_, _| {
        count.fetch_add(1, Ordering::SeqCst);
        Some((403, json!({})))
    })
    .await;
    let source = json!({"file":"github.workflow.json","project":f.repo.path()});
    let check = |pull: Option<Value>, previous: Option<Value>| {
        let mut publish = pull_step("publish", pull, previous);
        publish["github"]["title"] = json!("Fix");
        json!({"op":"validateWorkflow","source":source,"definition":{"version":1,"name":"Delivery",
            "inputs":{"type":"object","properties":{}},"steps":[publish]}})
    };
    for (pull, previous, valid) in [
        (Some(json!(0)), Some(json!("")), true),
        (None, None, true),
        (Some(json!(7)), Some(json!(MERGED)), true),
        (Some(json!(7)), None, false),
        (None, Some(json!(MERGED)), false),
        (Some(json!(0)), Some(json!(MERGED)), false),
        (Some(json!(7)), Some(json!("")), false),
        (Some(json!(-1)), Some(json!("")), false),
    ] {
        let reply = request(&f.state, check(pull.clone(), previous.clone())).await;
        assert_eq!(
            reply["error"].is_null(),
            valid,
            "{pull:?} {previous:?}: {reply}"
        );
    }
    // References that resolve to a PR number without its last commit stop the
    // Step before it touches GitHub.
    let record = json!({"type":"object","properties":{"pull":{"type":"integer"},
        "head":{"type":"string"}},"required":["pull","head"]});
    let carried =
        json!({"id":"pr","result":{"pull":7,"head":""},"outputs":record,"next":[{"to":"deliver"}]});
    let mut publish = pull_step(
        "publish",
        Some(json!("{{ steps.pr.outputs.pull }}")),
        Some(json!("{{ steps.pr.outputs.head }}")),
    );
    publish["github"]["title"] = json!("Fix");
    f.start(vec![carried, publish]).await;
    let run = f.done().await;
    assert_eq!(run["status"], "failed", "{run}");
    let error = run["steps"][1]["attempts"][0]["error"].as_str().unwrap();
    assert!(
        error.contains("Expected full lowercase Git SHA for previousHead"),
        "{error}"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}
fn pull_step(action: &str, number: Option<Value>, previous: Option<Value>) -> Value {
    let mut step = pull(action);
    let github = step["github"].as_object_mut().unwrap();
    github.remove("pull");
    github.remove("previousHead");
    if let Some(number) = number {
        github.insert("pull".into(), number);
    }
    if let Some(head) = previous {
        github.insert("previousHead".into(), head);
    }
    step
}

#[tokio::test]
async fn github_read_pauses_for_sign_in_then_observes_server_reset() {
    let mut login = false;
    let f = Fixture::new(move |_, _| {
        if login {
            Some((429, json!({})))
        } else {
            login = true;
            Some((401, json!({})))
        }
    })
    .await;
    f.start(vec![step(
        "read",
        "readOnly",
        json!({"action":"readIssue","issue":9}),
    )])
    .await;
    let paused = f.done().await;
    assert_eq!(paused["status"], "paused");
    assert_eq!(
        paused["steps"][0]["attempts"][0]["recovery"]["category"],
        "authentication"
    );
    request(&f.state, json!({"op":"resume","id":1})).await;
    let mut client = connect(&f.state, json!({"op":"watch","after":0})).await;
    loop {
        let msg = receive(&mut client).await;
        let run = &msg["runs"][0];
        assert_eq!(run["status"], "running");
        if run["retryAt"].is_number() {
            assert_eq!(run["retryAt"], 2000000000000_i64);
            assert_eq!(
                run["steps"][0]["attempts"][1]["recovery"]["category"],
                "rateLimit"
            );
            break;
        }
    }
}

#[tokio::test]
async fn unanimous_internal_review_does_not_count_toward_required_github_reviews() {
    let sha = std::sync::Arc::new(std::sync::OnceLock::<(String, String)>::new());
    let remote = sha.clone();
    let f = Fixture::new(move |route, _| {
        assert_eq!(route, "POST /graphql", "No merge is allowed");
        let (base, head) = remote.get().unwrap();
        let mut pr = evidence();
        pr["baseRefOid"] = json!(base);
        pr["headRefOid"] = json!(head);
        pr["statusCheckRollup"]["commit"]["oid"] = json!(head);
        pr["latestOpinionatedReviews"]["nodes"] = json!([]);
        pr["reviewDecision"] = json!("REVIEW_REQUIRED");
        graphql(&pr)
    })
    .await;
    let base = git(&f.repo, &["rev-parse", "HEAD"]);
    git(&f.repo, &["commit", "--allow-empty", "-m", "candidate"]);
    let head = git(&f.repo, &["rev-parse", "HEAD"]);
    sha.set((base.clone(), head.clone())).unwrap();
    let workflow: Value = serde_json::from_str(include_str!(
        "../../examples/multi-agent-review.workflow.json"
    ))
    .unwrap();
    let reviewers=["autoA","autoB"].map(|id|json!({"id":id,"provider":"scripted","model":"fixture","effort":"high","area":"correctness"}));
    let mut review = workflow["steps"][0].clone();
    review["review"] = json!({"repository":"test/demo","base":base,"head":head,"strategy":"unanimous","reviewers":reviewers});
    review["next"] =
        json!([{"to":"deliver","when":{"ref":"steps.evaluate.outputs.approved","equals":true}}]);
    let mut merge = pull("merge");
    merge["github"]["base"] = json!(base);
    merge["github"]["head"] = json!(head);
    merge["github"]["reviewedHead"] = json!("{{ steps.evaluate.outputs.reviewedHead }}");
    f.start(vec![review, merge]).await;
    let run = f.done().await;
    assert_eq!(
        run["steps"][0]["attempts"][0]["outputs"]["approved"], true,
        "{run}"
    );
    assert_eq!(
        run["steps"][1]["attempts"][0]["outputs"]["status"],
        "pending"
    );
    assert_eq!(run["status"], "failed");
}

#[tokio::test]
async fn repository_poll_ignores_history_filters_events_and_deduplicates_deliveries() {
    let (mut fixture, _) = polling_fixture(None).await;
    let state = &fixture.state;
    for (at, count) in [(1000, 0), (61000, 1), (121000, 1)] {
        if at > 1000 {
            drop(fixture._service);
            fixture._service = launch_at(state, Some(at))
        }
        let mut stream = connect(state, json!({"op":"watch","after":0})).await;
        loop {
            let frame = receive(&mut stream).await;
            assert!(!frame.to_string().contains(SECRET));
            if frame["events"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["kind"] == "githubPolled" && e["at"] == at)
            {
                break;
            }
        }
        let mut stream = connect(state, json!({"op":"watch","after":0})).await;
        loop {
            let frame = receive(&mut stream).await;
            if frame["runs"].as_array().unwrap().len() < count {
                continue;
            }
            assert_eq!(frame["runs"].as_array().unwrap().len(), count, "{frame}");
            if count == 1 {
                assert_eq!(frame["runs"][0]["snapshot"]["inputs"]["issue"], 2);
                assert_eq!(frame["runs"][0]["status"], "paused");
                assert!(frame["runs"][0]["workspace"]["path"].is_string());
            }
            break;
        }
    }
}

#[tokio::test]
async fn replace_waits_for_claimed_request_and_only_starts_latest() {
    use std::sync::mpsc;
    let (started, checkpoint) = mpsc::channel();
    let (release, waiting) = mpsc::channel();
    let mut first = true;
    let f = Fixture::new(move |path, _| {
        assert_eq!(path, "GET /repos/test/demo");
        if first {
            first = false;
            started.send(()).unwrap();
            waiting
                .recv_timeout(std::time::Duration::from_secs(12))
                .unwrap();
        }
        ok(json!({"full_name":"test/demo","permissions":{"push":true}}))
    })
    .await;
    let source = json!({"project":f.repo.path(),"file":"replace.workflow.json"});
    let def = json!({"name":"Replace","version":1,"inputs":{"type":"object","properties":{"number":{"type":"integer"}}},"overlap":{"policy":"replace"},
      "steps":[step("check","readOnly",json!({"action":"readiness"}))]});
    let saved = request(
        &f.state,
        json!({"op":"saveWorkflow","source":source,"definition":def}),
    )
    .await;
    assert!(saved["revision"].is_string(), "{saved}");
    request(
        &f.state,
        json!({"op":"setTrust","source":source,"trust":"trusted"}),
    )
    .await;
    let start = |n| json!({"op":"startWorkflow","source":source,"inputs":{"number":n}});
    request(&f.state, start(1)).await;
    checkpoint
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    for n in [2, 3] {
        let reply = request(&f.state, start(n)).await;
        assert_eq!(reply["request"]["status"], "queued", "{reply}");
    }
    let frame = request(&f.state, json!({"op":"watch","after":0})).await;
    assert_eq!(frame["runs"].as_array().unwrap().len(), 1);
    assert_eq!(frame["runs"][0]["status"], "cancelled");
    release.send(()).unwrap();
    let mut c = connect(&f.state, json!({"op":"watch","after":0})).await;
    loop {
        let frame = receive(&mut c).await;
        if frame["runs"][0]["id"] == 1 {
            continue;
        }
        assert_eq!(frame["runs"][0]["id"], 2);
        assert_eq!(frame["runs"][0]["snapshot"]["inputs"]["number"], 3);
        break;
    }
}

fn deployment(timeout: u32) -> Value {
    step(
        "verify",
        "readOnly",
        json!({"action":"verifyDeployment","mergeRevision":MERGED,"environment":"Test East","timeoutSeconds":timeout}),
    )
}
fn deployments(sha: &str) -> Response {
    ok(json!([
        {"id":90,"sha":HEAD,"environment":"Test East"},
        {"id":89,"sha":sha,"environment":"production"},
        {"id":88,"sha":sha,"environment":"Test East"}
    ]))
}
fn deployed(state: &str) -> Response {
    ok(
        json!([{"id":13,"state":state,"environment":"Test East","creator":{"login":"github-actions[bot]"},"log_url":"https://github.com/test/demo/actions/runs/42/job/123"}]),
    )
}
fn actions_run(sha: &str) -> Response {
    ok(
        json!({"id":42,"repository":{"full_name":"test/demo"},"head_sha":sha,"status":"completed","conclusion":"success"}),
    )
}
#[tokio::test]
async fn deployment_evidence_belongs_to_the_merge_and_selected_environment() {
    let f = Fixture::new(move |path, _| match path {
        p if p
            == format!(
                "GET /repos/test/demo/deployments?sha={MERGED}&environment=Test%20East&per_page=100"
            ) =>
        {
            deployments(MERGED)
        }
        "GET /repos/test/demo/deployments/88/statuses?per_page=1" => deployed("success"),
        "GET /repos/test/demo/actions/runs/42" => actions_run(MERGED),
        _ => panic!("{path}"),
    })
    .await;
    f.start(vec![deployment(10)]).await;
    let run = f.done().await;
    assert_eq!(run["status"], "succeeded", "{run}");
    let out = &run["steps"][0]["attempts"][0]["outputs"];
    assert_eq!(out["status"], "succeeded");
    assert_eq!(out["mergeRevision"], MERGED);
    assert_eq!(out["environment"], "Test East");
    assert_eq!(out["deploymentId"], 88);
    assert_eq!(out["url"], "https://github.com/test/demo/actions/runs/42");
}

#[tokio::test]
async fn actor_attributed_status_requires_the_actions_check_for_this_deployment() {
    for (id, conclusion, expected) in [
        (88, "success", "succeeded"),
        (89, "success", "unknown"),
        (88, "failure", "unknown"),
    ] {
        let f = Fixture::new(move |path, _| match path {
            p if p.starts_with("GET /repos/test/demo/deployments?") => ok(json!([{
                "id":88,"sha":MERGED,"environment":"Test East","creator":{"login":"owner"},
                "performed_via_github_app":{"slug":"github-actions"}
            }])),
            "GET /repos/test/demo/deployments/88/statuses?per_page=1" => ok(json!([{
                "state":"success","environment":"Test East","creator":{"login":"owner"},
                "performed_via_github_app":null,"log_url":"https://github.com/test/demo/actions/runs/42/job/123"
            }])),
            "GET /repos/test/demo/check-runs/123" => ok(json!({
                "id":123,"app":{"slug":"github-actions"},"head_sha":MERGED,
                "deployment":{"id":id,"environment":"Test East"},
                "status":"completed","conclusion":conclusion,
                "details_url":"https://github.com/test/demo/actions/runs/42/job/123"
            })),
            "GET /repos/test/demo/actions/runs/42" => actions_run(MERGED),
            _ => panic!("{path}"),
        }).await;
        f.start(vec![deployment(1)]).await;
        let run = f.done().await;
        let out = &run["steps"][0]["attempts"][0]["outputs"];
        assert_eq!(out["status"], expected, "{out}");
        assert_eq!(out["deploymentId"], 88);
        if expected == "succeeded" {
            assert_eq!(out["url"], "https://github.com/test/demo/actions/runs/42");
        } else {
            assert_eq!(out["timedOut"], true);
            assert_eq!(run["status"], "failed");
        }
    }
}

#[tokio::test]
async fn deployment_failure_unknown_and_timeout_never_complete_delivery() {
    for (state, expected) in [
        ("failure", "failed"),
        ("unrelated", "unknown"),
        ("missing", "timedOut"),
    ] {
        let mut f = Fixture::new(move |path, _| match path {
            p if p.starts_with("GET /repos/test/demo/deployments?") => {
                if state == "missing" {
                    ok(json!([
                        {"id":88,"sha":HEAD,"environment":"Test East"},
                        {"id":99,"sha":MERGED,"environment":"test east"}
                    ]))
                } else {
                    deployments(MERGED)
                }
            }
            "GET /repos/test/demo/deployments/88/statuses?per_page=1" => {
                deployed(if state == "failure" {
                    "failure"
                } else {
                    "success"
                })
            }
            "GET /repos/test/demo/actions/runs/42" => {
                actions_run(if state == "unrelated" { HEAD } else { MERGED })
            }
            _ => panic!("{path}"),
        })
        .await;
        drop(f._service);
        f._service = launch_at(&f.state, Some(1000));
        f.start(vec![deployment(1)]).await;
        if state != "failure" {
            let mut stream = connect(&f.state, json!({"op":"watch","after":0})).await;
            loop {
                let msg = receive(&mut stream).await;
                if let Some(progress) = msg["events"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|e| e["kind"] == "githubProgress")
                {
                    assert_eq!(
                        progress["github"]["status"],
                        if state == "missing" {
                            "pending"
                        } else {
                            "unknown"
                        }
                    );
                    break;
                }
                assert_eq!(msg["runs"][0]["status"], "running");
            }
            // Recover the interrupted read at its original deadline.
            drop(f._service);
            f._service = launch_at(&f.state, Some(2000));
        }
        let run = f.done().await;
        let attempt = &run["steps"][0]["attempts"][0];
        assert_eq!(run["status"], "failed", "{attempt}");
        assert_eq!(attempt["outputs"]["status"], expected);
        if state == "failure" {
            assert_eq!(
                attempt["outputs"]["url"],
                "https://github.com/test/demo/actions/runs/42"
            );
        } else {
            assert_eq!(attempt["outputs"]["timedOut"], true);
        }
    }
}

fn receive_pack(server: &std::path::Path, data: Value) -> String {
    use std::process::Stdio;
    let mut git = Command::new("/usr/bin/git")
        .env_clear()
        .env("PATH", "/usr/bin")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .current_dir(server)
        .args(["receive-pack", "--stateless-rpc", "."])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    git.stdin
        .take()
        .unwrap()
        .write_all(&serde_json::from_value::<Vec<u8>>(data).unwrap())
        .unwrap();
    let result = git.wait_with_output().unwrap();
    assert!(result.status.success(), "{result:?}");
    String::from_utf8(result.stdout).unwrap()
}

#[tokio::test]
async fn definitive_refusal_allows_a_guarded_new_attempt() {
    for status in [401, 403, 404, 405, 409, 422] {
        let mut first = true;
        let f = Fixture::new(move |route, _| {
            assert_eq!(route, "POST /repos/test/demo/issues");
            if std::mem::take(&mut first) {
                Some((status, json!({"message":"Validation Failed"})))
            } else {
                ok(json!({"number":32,"title":"Bug","body":"","state":"open"}))
            }
        })
        .await;
        f.start(vec![step(
            "create",
            "maintainer",
            json!({"action":"createIssue","title":"Bug"}),
        )])
        .await;
        let run = f.done().await;
        let login = status == 401;
        assert_eq!(
            run["status"],
            if login { "paused" } else { "failed" },
            "{run}"
        );
        assert_eq!(
            run["steps"][0]["attempts"][0]["recovery"]["category"],
            if login { "authentication" } else { "refused" }
        );
        let retry = request(
            &f.state,
            json!({"op":if login {"resume"} else {"retry"},"id":run["id"]}),
        )
        .await;
        assert!(retry["run"].is_object(), "{retry}");
        let run = f.done().await;
        assert_eq!(
            run["steps"][0]["attempts"][1]["outputs"]["issue"], 32,
            "{run}"
        );
    }
}

#[tokio::test]
async fn owner_checks_project_readiness_before_starting_a_run() {
    let f = Fixture::new(|path, _| {
        assert_eq!(path, "GET /repos/test/demo");
        ok(json!({"full_name":"test/demo","permissions":{"push":true}}))
    })
    .await;
    let ready = request(&f.state, json!({"op":"githubReadiness","project":1})).await;
    assert_eq!(ready["repositories"][0]["canPush"], true, "{ready}");
    assert!(!ready.to_string().contains(SECRET));
}

#[path = "common/overlap.rs"]
mod overlap;
#[tokio::test]
async fn repository_trigger_obeys_every_policy_while_a_matching_run_awaits_approval() {
    for policy in ["skip", "queue", "replace", "parallel"] {
        let (mut fixture, source) = polling_fixture(Some(policy)).await;
        let state = &fixture.state;
        let mut stream = connect(state, json!({"op":"watch","after":0})).await;
        loop {
            let frame = receive(&mut stream).await;
            if frame["events"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["kind"] == "githubPolled")
            {
                break;
            }
        }
        let first = request(
            state,
            json!({"op":"startWorkflow","source":source,"inputs":{"issue":2}}),
        )
        .await;
        assert_eq!(first["run"]["status"], "paused", "{first}");
        drop(fixture._service);
        fixture._service = launch_at(state, Some(61000));
        overlap::verify(state, "github", policy).await;
        drop(fixture._service);
    }
}

async fn polling_fixture(policy: Option<&str>) -> (Fixture, Value) {
    let mut polls = 0;
    let mut fixture=Fixture::new(move |path,_|{
        assert_eq!(path,"GET /repos/test/demo/events?per_page=100");
        polls+=1;
        let event=|id:&str,action:&str,n:u32|json!({"id":id,"type":"IssuesEvent","repo":{"name":"test/demo"},"payload":{"action":action,"issue":{"number":n}}});
        if polls==1{ok(json!([event("1","opened",1)]))}
        else{ok(json!([event("3","closed",3),event("2","opened",2),event("1","opened",1)]))}
    }).await;
    let state = &fixture.state;
    drop(fixture._service);
    fixture._service = launch_at(state, Some(1000));
    let source = json!({"project":fixture.repo.path(),"file":"triage.workflow.json"});
    let mut def = json!({"name":"Issue","version":1,"inputs":{"type":"object","properties":{"issue":{"type":"integer"}},"required":["issue"]},
    "triggers":[{"kind":"github","id":"triage","repository":"test/demo","filter":{"type":"IssuesEvent","payload.action":"opened"},"inputs":{"issue":"{{event.payload.issue.number}}"}}],
    "steps":[{"id":"work","result":{},"outputs":{"type":"object","properties":{}}}]});
    if let Some(policy) = policy {
        def["overlap"] = json!({"policy":policy,"groupBy":["issue"]});
    }
    let save = request(
        state,
        json!({"op":"saveWorkflow","source":source,"definition":def}),
    )
    .await;
    request(
        state,
        json!({"op":"grant","source":source,"label":"poll","author":false,"level":"operate"}),
    )
    .await;
    let reply = request(
        state,
        json!({"op":"setTriggers","source":source,"label":"poll","revision":save["revision"]}),
    )
    .await;
    assert_eq!(reply["enabled"], true, "{reply}");
    (fixture, source)
}

#[tokio::test]
async fn a_rate_limited_write_waits_for_reset_and_renews_the_gate() {
    let mut limited = true;
    let mut f = Fixture::new(move |route, _| {
        assert_eq!(route, "POST /repos/test/demo/issues");
        if std::mem::take(&mut limited) {
            Some((429, json!({})))
        } else {
            ok(json!({"number":33,"title":"Bug","body":"","state":"open"}))
        }
    })
    .await;
    let mut create = step(
        "create",
        "maintainer",
        json!({"action":"createIssue","title":"Bug"}),
    );
    create["approval"] = json!("Request permission");
    f.start(vec![create]).await;
    let first = f.done().await;
    approve(&f.state, &first).await;
    let mut watch = connect(&f.state, json!({"op":"watch","after":0})).await;
    loop {
        let frame = receive(&mut watch).await;
        let run = &frame["runs"][0];
        assert_eq!(run["status"], "running", "{run}");
        if run["retryAt"].is_number() {
            assert_eq!(run["retryAt"], 2000000000000_i64);
            break;
        }
    }
    drop(f._service);
    f._service = launch_at(&f.state, Some(2000000000000));
    let second = f.done().await;
    assert_eq!(second["authorization"]["pending"]["kind"], "gate");
    assert_ne!(
        first["authorization"]["pending"]["id"],
        second["authorization"]["pending"]["id"]
    );
    approve(&f.state, &second).await;
    let run = f.done().await;
    assert_eq!(
        run["steps"][0]["attempts"][1]["outputs"]["issue"], 33,
        "{run}"
    );
}

#[tokio::test]
async fn merge_rechecks_named_checks_before_writing() {
    let f = Fixture::new(|route, _| match route {
        "POST /graphql" => graphql(&evidence()),
        _ => panic!("unexpected request {route}"),
    })
    .await;
    let mut merge = pull("merge");
    merge["github"]["requiredChecks"] = json!(["missing"]);
    f.start(vec![merge]).await;
    let run = f.done().await;
    assert_eq!(
        run["steps"][0]["attempts"][0]["outputs"]["status"],
        "pending"
    );
}
