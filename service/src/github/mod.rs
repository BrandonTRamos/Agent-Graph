mod deployment;
mod publish;
mod pull;
mod release;
use crate::{run::external::Failure, workspace::Workspace};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::PathBuf,
    time::Duration,
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Grant {
    project: PathBuf,
    repository: String,
    #[serde(default)]
    token: String,
    #[serde(default)]
    use_gh_cli: bool,
    release: Option<release::Release>,
    #[serde(default)]
    maintainer: bool,
    #[cfg(debug_assertions)]
    test_endpoint: Option<std::net::SocketAddr>,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum GithubAction {
    Readiness,
    ReadIssue,
    CreateIssue,
    UpdateIssue,
    InspectPull,
    VerifyDeployment,
    PrepareRelease,
    VerifyRelease,
    Merge,
    Publish,
    UpdatePull,
    RequestReviews,
}
impl GithubAction {
    pub(crate) fn parse(args: &Value) -> Result<Self> {
        serde_json::from_value(args["action"].clone()).context("Unsupported GitHub action")
    }
    pub(crate) fn read_only(self) -> bool {
        matches!(
            self,
            Self::Readiness
                | Self::ReadIssue
                | Self::InspectPull
                | Self::VerifyDeployment
                | Self::VerifyRelease
        )
    }
}
struct Github {
    grant: Grant,
    api: String,
    http: ureq::Agent,
}
pub struct Journal<'a> {
    pub service: &'a crate::Service,
    pub id: i64,
    pub identity: String,
    pub progress: Value,
    pub started: i64,
}
impl Journal<'_> {
    // Commit intent before network I/O. Even an explicit Retry can only
    // observe the outcome of an uncertain write, never blindly repeat it.
    fn attempted(&self, operation: &str) -> Result<bool> {
        self.service
            .store
            .lock()
            .unwrap()
            .has_intent(&format!("{}-{operation}", self.identity))
    }
    // Only a direct refusal of this exact mutation can release its intent.
    // Transport errors, invalid replies and negative observations leave it intact.
    fn refused(&self, operation: &str, failure: Failure) -> Result<()> {
        self.service
            .store
            .lock()
            .unwrap()
            .release_refused(&format!("{}-{operation}", self.identity))?;
        Err(failure.into())
    }
    fn write(
        &self,
        gh: &Github,
        operation: &str,
        method: &str,
        path: &str,
        body: Value,
    ) -> Result<Option<Value>> {
        let result = gh.request(method, path, Some(body));
        if let Err(error) = &result
            && let Some(failure @ (Failure::Refused { .. } | Failure::RateLimit { .. })) =
                error.downcast_ref()
        {
            self.refused(operation, *failure)?;
        }
        Ok(result.ok())
    }
    fn begin(&self, operation: &str) -> Result<bool> {
        self.service
            .store
            .lock()
            .unwrap()
            .begin_intent(self.id, &format!("{}-{operation}", self.identity))
    }
}
// Display only the scoped repository, PR number and pinned SHA. Issue text
// and other externally supplied descriptions must not enter a gate.
pub(crate) fn gate(args: &Value, approval: &str) -> Option<String> {
    if !matches!(
        GithubAction::parse(args).ok()?,
        GithubAction::Publish | GithubAction::Merge
    ) {
        return None;
    }
    let repo = args["repository"].as_str()?;
    let head = args["head"].as_str().filter(|v| sha(v))?;
    let pull = args["pull"]
        .as_u64()
        .map(|n| format!("#{n}"))
        .unwrap_or_default();
    Some(format!("{repo}{pull} · {head} · {approval}"))
}

// The file is checked with references unresolved; a Step checks its resolved
// inputs again with the same rules before it runs.
pub fn validate(
    args: &Value,
    profile: &Value,
    check: impl Fn(&str, &str) -> Result<()>,
) -> Result<()> {
    use GithubAction::*;
    let action = GithubAction::parse(args)?;
    let required: &[&str] = match action {
        Readiness | PrepareRelease => &[],
        VerifyRelease => &["mergeRevision", "timeoutSeconds"],
        ReadIssue => &["issue"],
        CreateIssue => &["title"],
        UpdateIssue => &["issue", "title"],
        Publish => &["base", "target", "head", "branch", "reviewedHead", "title"],
        UpdatePull => &["pull", "base", "target", "head", "branch", "title"],
        RequestReviews => &["pull", "base", "target", "head", "branch", "reviewers"],
        Merge => &["pull", "base", "target", "head", "branch", "reviewedHead"],
        VerifyDeployment => &["mergeRevision", "environment", "timeoutSeconds"],
        InspectPull => &["pull", "base", "target", "head", "branch"],
    };
    use crate::execution::ExecutionProfile;
    ensure!(
        match ExecutionProfile::from(profile) {
            ExecutionProfile::Maintainer => true,
            ExecutionProfile::ReadOnly => action.read_only(),
            _ => false,
        },
        "GitHub writes require Maintainer"
    );
    for field in required {
        ensure!(args.get(field).is_some(), "Missing {field}")
    }
    // publish takes pull and previousHead together: 0 and "" open a PR, and a
    // PR number with its last published commit moves that PR forward.
    if action == Publish {
        ensure!(
            args.get("pull").is_some() == args.get("previousHead").is_some(),
            "Supply pull and previousHead together: a PR number and its last published commit to update it, or 0 and \"\" to open one"
        );
    }
    for (field, value) in args.as_object().context("Expected GitHub settings")? {
        if opens_pull(args) && matches!(field.as_str(), "pull" | "previousHead") {
            continue;
        }
        if field == "waitForReview" {
            ensure!(action == InspectPull, "waitForReview requires inspectPull");
            continue;
        }
        if field == "requiredChecks" {
            ensure!(
                matches!(action, InspectPull | Merge),
                "requiredChecks requires inspectPull or merge"
            );
            continue;
        }
        if field == "reviewers" || field == "timeoutSeconds" {
            continue;
        }
        let kind = match field.as_str() {
            "issue" | "pull" => "integer",
            _ => "string",
        };
        if let Some(text) = value.as_str().filter(|t| t.contains("{{")) {
            check(text, kind)?
        } else if kind == "integer" {
            ensure!(
                value.as_u64().unwrap_or_default() > 0,
                "Expected {field} number"
            )
        } else {
            let s = value.as_str().context("Expected text")?;
            if field == "repository" {
                ensure!(
                    s.split_once('/')
                        .is_some_and(|(owner, repo)| !owner.is_empty()
                            && !repo.is_empty()
                            && !repo.starts_with('.')
                            && owner
                                .bytes()
                                .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
                            && repo
                                .bytes()
                                .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))),
                    "Invalid GitHub repository"
                );
            }
            if field == "environment" {
                ensure!(
                    !s.trim().is_empty()
                        && s.chars().count() <= 255
                        && !s.contains(char::is_control),
                    "Expected a GitHub environment name"
                );
            }
            if matches!(field.as_str(), "target" | "branch") {
                ensure!(
                    !s.is_empty()
                        && s.len() <= 200
                        && s.split('/').all(|part| !part.is_empty()
                            && !part.starts_with('.')
                            && !part.ends_with('.')
                            && !part.ends_with(".lock"))
                        && !s.contains("..")
                        && s.bytes()
                            .all(|c| c.is_ascii_alphanumeric() || b"-_/.".contains(&c)),
                    "Expected a safe branch name"
                );
            }
            if matches!(
                field.as_str(),
                "head" | "base" | "reviewedHead" | "previousHead" | "mergeRevision"
            ) {
                ensure!(sha(s), "Expected full lowercase Git SHA for {field}")
            }
        }
    }
    Ok(())
}
pub(crate) fn matches_project(ws: &Workspace, repository: &Value) -> Result<()> {
    project_grant(&ws.source, repository).map(|_| ())
}
fn grants() -> Result<Vec<Grant>> {
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(agent_graph_api::state_dir()?.join("github.json"))
        .context("Configure private github.json for this Project")?;
    ensure!(
        file.metadata()?.permissions().mode() & 0o077 == 0,
        "Make github.json private (0600)"
    );
    let grants: Vec<Grant> =
        serde_json::from_reader(file).map_err(|_| anyhow::anyhow!("Invalid github.json"))?;
    Ok(grants)
}
pub(crate) fn readiness(project: &std::path::Path) -> Result<Value> {
    let mut repositories = vec![];
    for grant in grants()?.into_iter().filter(|g| g.project == project) {
        let args = json!({"repository":grant.repository});
        let response = Github::open(project, &args, &json!("readOnly")).and_then(|gh| gh.get(""));
        let verified = response.ok().filter(|r| r["full_name"] == grant.repository);
        repositories.push(json!({"repository":grant.repository,"ready":verified.is_some(),"canPush":grant.maintainer && verified.is_some_and(|r|r["permissions"]["push"]==true)}));
    }
    Ok(json!({"repositories":repositories}))
}

pub(crate) fn check_release(
    project: &std::path::Path,
    repository: &str,
    revision: &str,
) -> Result<Value> {
    ensure!(sha(revision), "Supply a full commit SHA");
    let gh = Github::open(
        project,
        &json!({"repository":repository}),
        &json!("readOnly"),
    )?;
    let ready = gh.release_ready(0)?;
    Ok(json!({"base":ready["base"],"release":gh.release_status(revision)?}))
}

fn project_grant(project: &std::path::Path, repository: &Value) -> Result<Grant> {
    grants()?
        .into_iter()
        .find(|g| g.project == project && *repository == g.repository)
        .context("GitHub repository not granted for this Project")
}
impl Github {
    fn open(project: &std::path::Path, args: &Value, profile: &Value) -> Result<Self> {
        let mut grant = project_grant(project, &args["repository"])?;
        ensure!(
            profile == "readOnly" || (profile == "maintainer" && grant.maintainer),
            "Maintainer access not granted"
        );
        if grant.use_gh_cli {
            ensure!(
                grant.token.is_empty(),
                "Choose one GitHub credential source"
            );
            #[cfg(debug_assertions)]
            ensure!(
                grant.test_endpoint.is_none(),
                "No live credentials in simulation"
            );
            let output = std::process::Command::new("/usr/bin/gh")
                .current_dir("/")
                .args(["auth", "token", "--hostname", "github.com"])
                .output()
                .context("GitHub CLI unavailable")?;
            ensure!(output.status.success(), "Check GitHub CLI sign-in");
            grant.token = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        }
        ensure!(
            !grant.token.is_empty() && grant.token.bytes().all(|b| b.is_ascii_graphic()),
            "Check GitHub sign-in"
        );
        let api = String::from("https://api.github.com");
        #[cfg(debug_assertions)]
        let api = if let Some(addr) = grant.test_endpoint {
            ensure!(addr.ip().is_loopback(), "Expected loopback simulator");
            format!("http://{addr}")
        } else {
            api
        };
        let http = ureq::Agent::config_builder()
            .proxy(None)
            .timeout_global(Some(Duration::from_secs(15)))
            .max_redirects(0)
            .http_status_as_error(false)
            .build()
            .into();
        Ok(Self { grant, api, http })
    }
    fn clean(&self, s: &str) -> String {
        crate::execution::clean(&s.replace(&self.grant.token, "[Redacted]"))
    }
    fn send(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Result<ureq::http::Response<ureq::Body>> {
        let url = if path == "/graphql" {
            format!("{}{path}", self.api)
        } else {
            format!("{}/repos/{}{}", self.api, self.grant.repository, path)
        };
        let request = ureq::http::Request::builder()
            .method(method)
            .uri(url)
            .header("User-Agent", "agent-graph")
            .header("Content-Type", "application/json")
            .header("Authorization", format!("Bearer {}", self.grant.token))
            .body(body.map(|v| v.to_string()).unwrap_or_default())
            .map_err(|_| anyhow::anyhow!("Invalid GitHub request"))?;
        self.http.run(request).map_err(|_| {
            if method == "GET" || path == "/graphql" {
                Failure::Network.into()
            } else {
                Failure::Unknown.into()
            }
        })
    }
    fn request(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value> {
        let mut response = self.send(method, path, body)?;
        if let Some(failure) = rate_limit(&response) {
            return Err(failure.into());
        }
        match response.status().as_u16() {
            200..=299 => (),
            status @ (401 | 403 | 404 | 405 | 409 | 422)
                if method != "GET" && path != "/graphql" =>
            {
                return Err(Failure::Refused { status }.into());
            }
            401 | 403 => return Err(Failure::Authentication.into()),
            502..=504 if method == "GET" || path == "/graphql" => {
                return Err(Failure::Network.into());
            }
            n => bail!("GitHub HTTP {n}. Inspect repository and permissions."),
        };
        let bytes = response
            .body_mut()
            .with_config()
            .limit(4 << 20)
            .read_to_vec()
            .ok()
            .context("Incomplete GitHub response")?;
        serde_json::from_slice(&bytes)
            .ok()
            .context("Invalid GitHub response")
    }
    fn get(&self, path: &str) -> Result<Value> {
        self.request("GET", path, None)
    }
}
pub fn execute(ws: &Workspace, args: &Value, profile: &Value, journal: Journal) -> Result<Value> {
    let service = journal.service;
    let prefix = format!("{}-*", journal.identity);
    let result = execute_inner(ws, args, profile, journal);
    if let Err(err) = &result
        && let Some(Failure::Refused { status }) = err.downcast_ref()
    {
        if *status == 401 {
            return Err(Failure::Authentication.into());
        }
        return result;
    }
    if result.as_ref().is_ok_and(|v| v["status"] != "uncertain") {
        return result;
    }
    // Once a mutation was dispatched, a failed status lookup cannot prove
    // absence. Keep its journal and the same Attempt for human rechecking.
    let attempted = service.store.lock().unwrap().has_intent(&prefix)?;
    if attempted {
        return Err(Failure::Unknown)
            .context("GitHub write uncertain. Inspect GitHub and resume to check again.");
    }
    result
}

fn opens_pull(args: &Value) -> bool {
    args["action"] == "publish" && args["pull"] == 0 && args["previousHead"] == ""
}

fn execute_inner(ws: &Workspace, args: &Value, profile: &Value, journal: Journal) -> Result<Value> {
    validate(args, profile, |_, _| bail!("Invalid resolved GitHub input"))?;
    // Publication opens a PR when it is given neither pull nor previousHead.
    let mut args = args.clone();
    if opens_pull(&args) {
        let fields = args.as_object_mut().context("Expected GitHub settings")?;
        fields.remove("pull");
        fields.remove("previousHead");
    }
    let args = &args;
    let gh = Github::open(&ws.source, args, profile)?;
    let repo = &gh.grant.repository;
    let url = format!("https://github.com/{repo}");
    use GithubAction::*;
    let action = GithubAction::parse(args)?;
    match action {
        UpdatePull | RequestReviews => gh.change_pull(args, &journal),
        Publish => gh.publish(ws, args, &journal),
        Merge => gh.merge(args, &journal),
        VerifyDeployment | VerifyRelease | InspectPull => gh.monitor(args, journal),
        PrepareRelease => gh.prepare_release(ws, journal.id),
        Readiness => {
            let info = gh.get("")?;
            ensure!(info["full_name"] == *repo, "Unexpected repository");
            Ok(
                json!({"ready":true,"repository":repo,"url":url,"canPush":gh.grant.maintainer && info["permissions"]["push"]==true}),
            )
        }
        ReadIssue | CreateIssue | UpdateIssue => {
            let mut patch = json!({"title":args["title"]});
            if let Some(body) = args.get("body") {
                patch["body"] = body.clone()
            }
            let data = match action {
                CreateIssue => {
                    let marker = format!("<!-- agent-graph:{} -->", journal.identity);
                    patch["body"] = json!(format!(
                        "{}\n\n{marker}",
                        args["body"].as_str().unwrap_or_default()
                    ));
                    if journal.begin("create")?
                        && let Some(data) =
                            journal.write(&gh, "create", "POST", "/issues", patch.clone())?
                    {
                        data
                    } else {
                        let page =
                            gh.get("/issues?state=all&sort=created&direction=desc&per_page=100")?;
                        let mut found = page
                            .as_array()
                            .context("Invalid issue list")?
                            .iter()
                            .filter(|v| {
                                v.get("pull_request").is_none()
                                    && v["body"] == patch["body"]
                                    && v["title"] == patch["title"]
                            });
                        let item = found.next().context(
                            "Issue creation uncertain. Inspect GitHub before continuing.",
                        )?;
                        ensure!(found.next().is_none(), "Ambiguous issue identity");
                        item.clone()
                    }
                }
                _ => {
                    let path = format!("/issues/{}", args["issue"]);
                    let mut data = gh.get(&path)?;
                    ensure!(
                        data.get("pull_request").is_none() && data["number"] == args["issue"],
                        "Expected GitHub issue"
                    );
                    if action == UpdateIssue {
                        let matches =
                            |v: &Value| patch.as_object().unwrap().iter().all(|(k, x)| v[k] == *x);
                        if !matches(&data) && journal.begin("edit")? {
                            data =
                                match journal.write(&gh, "edit", "PATCH", &path, patch.clone())? {
                                    Some(v) => v,
                                    None => gh.get(&path)?,
                                };
                        }
                        ensure!(
                            matches(&data) && data["number"] == args["issue"],
                            "Issue update uncertain. Inspect GitHub."
                        );
                    }
                    data
                }
            };
            let issue = data["number"].as_u64().context("Missing issue number")?;
            Ok(
                json!({"issue":issue,"repository":repo,"url":format!("{url}/issues/{issue}"),"title":gh.clean(data["title"].as_str().context("Missing title")?),"body":gh.clean(data["body"].as_str().unwrap_or_default()),"state":gh.clean(data["state"].as_str().context("Missing state")?)}),
            )
        }
    }
}

fn sha(s: &str) -> bool {
    s.len() == 40
        && s.bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

// Reuse the repository-scoped read-only client. Never return a raw response
// or credential in diagnostics, even if the remote echoes an authorization header.
pub(crate) fn events(project: &std::path::Path, rule: &Value) -> Result<Vec<Value>> {
    let gh = Github::open(project, rule, &json!("readOnly"))?;
    let ci = rule["filter"]["type"] == "WorkflowRunEvent";
    let path = if ci {
        "/actions/runs?per_page=100"
    } else {
        "/events?per_page=100"
    };
    let data = gh.request("GET", path, None)?;
    ensure!(
        !data.to_string().contains(&gh.grant.token),
        "Unsafe GitHub response"
    );
    let rows = if ci { &data["workflow_runs"] } else { &data };
    let mut events = vec![];
    for row in rows
        .as_array()
        .context("Invalid GitHub event page")?
        .iter()
        .rev()
    {
        if ci {
            let id = row["id"].as_u64().context("Missing Actions run ID")?;
            events.push(json!({"id":format!("{id}-{}-{}-{}",row["run_attempt"],row["status"],row["conclusion"]),"type":"WorkflowRunEvent","repo":{"name":gh.grant.repository},"payload":{"workflow_run":row}}));
        } else {
            ensure!(
                row["repo"]["name"] == gh.grant.repository
                    && row["id"].as_str().is_some_and(|v| !v.is_empty())
                    && row["type"].is_string(),
                "Invalid GitHub repository event"
            );
            events.push(row.clone());
        }
    }
    Ok(events)
}

fn rate_limit(response: &ureq::http::Response<ureq::Body>) -> Option<Failure> {
    let seconds = |name: &str| {
        response
            .headers()
            .get(name)?
            .to_str()
            .ok()?
            .parse::<i64>()
            .ok()?
            .checked_mul(1000)
    };
    let limited = seconds("x-ratelimit-remaining") == Some(0)
        || response.headers().contains_key("retry-after");
    if response.status() == 429 || (response.status() == 403 && limited) {
        let now = crate::now();
        let reset_at = seconds("x-ratelimit-reset")
            .into_iter()
            .chain(seconds("retry-after").and_then(|ms| now.checked_add(ms)))
            .filter(|t| crate::valid_reset(*t, now))
            .max()
            .unwrap_or(now + 60_000);
        Some(Failure::RateLimit { reset_at })
    } else {
        None
    }
}
