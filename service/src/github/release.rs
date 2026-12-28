// The host binds the release workflow and Amplify app to this repository.
// Workflow text can select a revision but never an AWS account or executable.
use super::*;

mod podcasts;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Release {
    region: String,
    app_id: String,
    branch: String,
    workflow: String,
}

impl Release {
    fn aws(&self, op: &str, query: &str, extra: &[&str]) -> Result<Value> {
        let mut cmd = std::process::Command::new("/usr/local/bin/aws");
        cmd.current_dir("/").args([
            "amplify",
            op,
            "--app-id",
            &self.app_id,
            "--region",
            &self.region,
            "--output",
            "json",
            "--no-cli-pager",
            "--cli-connect-timeout",
            "5",
            "--cli-read-timeout",
            "15",
            "--query",
            query,
        ]);
        if op != "get-app" {
            cmd.args(["--branch-name", &self.branch]);
        }
        let output = cmd
            .args(extra)
            .env("AWS_MAX_ATTEMPTS", "1")
            .output()
            .context("Install AWS CLI")?;
        ensure!(
            output.status.success(),
            "Amplify read failed. Check AWS sign-in and app access."
        );
        serde_json::from_slice(&output.stdout)
            .ok()
            .context("Invalid Amplify response")
    }
    fn jobs(&self) -> Result<Vec<Value>> {
        let jobs = self.aws(
            "list-jobs",
            "jobSummaries[].{id:jobId,sha:commitId,status:status}",
            &["--max-items", "50"],
        )?;
        jobs.as_array().cloned().context("Missing Amplify jobs")
    }
}

impl Github {
    fn release(&self) -> Result<&Release> {
        let r = self
            .grant
            .release
            .as_ref()
            .context("Configure a release in github.json")?;
        for (value, pattern) in [
            (&r.region, r"^[a-z]{2}(-[a-z]+)+-[0-9]+$"),
            (&r.app_id, r"^d[a-z0-9]+$"),
            (&r.branch, r"^[A-Za-z0-9_][A-Za-z0-9_./-]*$"),
            (&r.workflow, r"^[A-Za-z0-9_-][A-Za-z0-9_.-]*\.ya?ml$"),
        ] {
            ensure!(
                regex::Regex::new(pattern)?.is_match(value),
                "Invalid release configuration"
            );
        }
        Ok(r)
    }
    pub(super) fn release_ready(&self, id: i64) -> Result<Value> {
        let r = self.release()?;
        let repo = &self.grant.repository;
        let info = self.get("")?;
        ensure!(
            self.grant.maintainer
                && info["permissions"]["push"] == true
                && info["full_name"] == *repo
                && info["default_branch"] == r.branch
                && info["allow_squash_merge"] == true,
            "Check repository, push access, squash and default branch"
        );
        for workflow in self.release_workflows(r) {
            let file = self.get(&format!("/actions/workflows/{workflow}"))?;
            ensure!(
                file["state"] == "active"
                    && file["path"] == format!(".github/workflows/{workflow}"),
                "Expected active release workflow"
            );
        }
        let app = r.aws("get-app", "app.repository", &[])?;
        ensure!(
            app.as_str().is_some_and(|url| url
                .trim_end_matches(".git")
                .eq_ignore_ascii_case(&format!("https://github.com/{repo}"))),
            "Amplify repository mismatch"
        );
        ensure!(
            r.aws("get-branch", "branch.enableAutoBuild", &[])? == true,
            "Amplify auto-build disabled"
        );
        let base = self
            .remote_head(&r.branch)?
            .context("Missing default branch")?;
        Ok(
            json!({"repository":repo,"url":format!("https://github.com/{repo}"),"base":base,"target":r.branch,"branch":format!("agent-graph/feature-{id}")}),
        )
    }
    // Import only the advertised GitHub revision into a clean, private checkout.
    // The remote never receives local refs or configuration, even for a stale base.
    pub(super) fn prepare_release(&self, ws: &Workspace, id: i64) -> Result<Value> {
        let ready = self.release_ready(id)?;
        let base = ready["base"].as_str().context("Missing base")?;
        let head = crate::execution::inspect_git(ws, &["rev-parse", "HEAD"])?;
        if head == base {
            return Ok(ready);
        }
        ensure!(
            head == ws.base,
            "Workspace has commits. Start a fresh isolated Run."
        );
        self.fetch_base(ws, base)?;
        Ok(ready)
    }

    fn fetch_base(&self, ws: &Workspace, base: &str) -> Result<()> {
        use base64::prelude::*;
        ensure!(sha(base), "Invalid base revision");
        let want = format!("want {base} no-progress ofs-delta\n");
        let request = format!("{:04x}{want}00000009done\n", want.len() + 4);
        let repo = &self.grant.repository;
        let basic = BASE64_STANDARD.encode(format!("x-access-token:{}", self.grant.token));
        let origin = if self.api == "https://api.github.com" {
            "https://github.com"
        } else {
            &self.api
        };
        let mut response = self
            .http
            .post(format!("{origin}/{repo}.git/git-upload-pack"))
            .header("Authorization", format!("Basic {basic}"))
            .header("Content-Type", "application/x-git-upload-pack-request")
            .send(request.as_bytes())
            .map_err(|_| Failure::Network)?;
        ensure!(response.status() == 200, "Could not fetch the release base");
        let bytes = response
            .body_mut()
            .with_config()
            .limit((64 << 20) + 8)
            .read_to_vec()
            .ok()
            .context("Missing or oversized Git pack")?;
        ensure!(
            bytes.starts_with(b"0008NAK\nPACK"),
            "Unexpected Git pack response"
        );
        crate::execution::import_pack(ws, &bytes[8..])?;
        let script = r#"test -z "$(git status --porcelain)"
            git -c core.hooksPath=/dev/null merge --ff-only --no-edit "$1"
            test "$(git rev-parse HEAD)" = "$1""#;
        let out = crate::execution::run(
            ws,
            &json!("developer"),
            &json!({"argv":["sh","-ec",script,"prepare",base],"environment":crate::execution::git_env(),"timeoutSeconds":60}),
            None,
            |_| Ok(()),
        )?;
        ensure!(
            out["exitCode"] == 0,
            "Expected a clean checkout that fast-forwards to the release base"
        );
        Ok(())
    }
    fn runs(&self, workflow: &str, query: &str) -> Result<Vec<Value>> {
        let r = self.release()?;
        let data = self.get(&format!(
            "/actions/workflows/{}/runs?branch={}&per_page=100{query}",
            workflow, r.branch
        ))?;
        data["workflow_runs"]
            .as_array()
            .cloned()
            .context("Missing Actions runs")
    }
    pub(super) fn wait_for_slot(&self, args: &Value, journal: &Journal) -> Result<()> {
        let r = self.release()?;
        ensure!(args["target"] == r.branch, "Wrong release branch");
        loop {
            let mut busy = false;
            for workflow in self.release_workflows(r) {
                busy |= self.runs(workflow, "")?.iter().any(|x| {
                    x["head_branch"] == r.branch
                        && !matches!(
                            x["event"].as_str(),
                            Some("pull_request" | "pull_request_target")
                        )
                        && x["status"] != "completed"
                });
            }
            busy |= r.jobs()?.iter().any(|j| {
                !matches!(
                    j["status"].as_str(),
                    Some("SUCCEED" | "FAILED" | "CANCELLED")
                )
            });
            if !busy {
                return Ok(());
            }
            ensure!(
                crate::now() - journal.started
                    < if self.podcasts(r) {
                        18_000_000
                    } else {
                        3_600_000
                    },
                "Earlier deployment still active. Recheck before retrying."
            );
            for _ in 0..30 {
                std::thread::sleep(Duration::from_secs(1));
                ensure!(
                    journal
                        .service
                        .store
                        .lock()
                        .unwrap()
                        .load_run(journal.id)?
                        .status
                        != crate::run::Status::Cancelled,
                    "Wait cancelled"
                );
            }
        }
    }
    pub(super) fn release_status(&self, sha: &str) -> Result<Value> {
        let r = self.release()?;
        let repo = &self.grant.repository;
        let (url, actions, upload) = if self.podcasts(r) {
            self.podcast_status(r, sha)?
        } else {
            let runs = self.runs(&r.workflow, &format!("&head_sha={sha}&event=push"))?;
            let run = matching_run(&runs, &r.branch, sha, "push");
            let mut url = format!("https://github.com/{repo}/actions");
            let mut actions = "pending";
            let mut upload = "unconfirmed";
            if let Some(run) = run {
                let id = run["id"].as_u64().context("Missing Actions run ID")?;
                url.push_str(&format!("/runs/{id}"));
                if run["status"] == "completed" {
                    if r.workflow == "iphone-release.yml" {
                        let page = self.get(&format!(
                            "/actions/runs/{id}/jobs?filter=latest&per_page=100"
                        ))?;
                        upload = testflight(
                            page["jobs"].as_array().context("Missing release jobs")?,
                            sha,
                            id,
                        );
                    }
                    actions = if run["conclusion"] == "success" {
                        "succeeded"
                    } else {
                        "failed"
                    };
                }
            }
            (url, actions, upload)
        };
        let jobs = r.jobs()?;
        let mut job_id = None;
        let mut amplify = "pending";
        if let Some(job) = jobs.iter().find(|j| j["sha"] == sha) {
            let id = job["id"]
                .as_str()
                .filter(|s| s.parse::<u64>().is_ok())
                .context("Missing job ID")?;
            let detail = r.aws(
                "get-job",
                "job.{id:summary.jobId,sha:summary.commitId,status:summary.status,steps:steps[].status}",
                &["--job-id",id],
            )?;
            amplify = amplify_status(&detail, sha, id)?;
            job_id = Some(id);
        }
        let status = match (actions, amplify) {
            ("failed", _) | (_, "failed") => "failed",
            ("succeeded", "succeeded") => "succeeded",
            _ => "pending",
        };
        Ok(
            json!({"repository":repo,"url":url,"mergeRevision":sha,"actions":actions,"testFlight":upload,"amplify":amplify,"appId":r.app_id,"jobId":job_id,"status":status,"timedOut":false}),
        )
    }
}
fn matching_run<'a>(runs: &'a [Value], branch: &str, sha: &str, event: &str) -> Option<&'a Value> {
    runs.iter()
        .filter(|x| x["head_branch"] == branch && x["event"] == event && x["head_sha"] == sha)
        .max_by_key(|x| x["id"].as_u64())
}
fn amplify_status(job: &Value, sha: &str, id: &str) -> Result<&'static str> {
    ensure!(
        job["sha"] == sha && job["id"] == id,
        "Amplify revision or job changed"
    );
    let steps = job["steps"].as_array().context("Missing Amplify steps")?;
    if steps
        .iter()
        .chain([&job["status"]])
        .any(|s| matches!(s.as_str(), Some("FAILED" | "CANCELLED")))
    {
        return Ok("failed");
    }
    Ok(
        if job["status"] == "SUCCEED" && !steps.is_empty() && steps.iter().all(|s| s == "SUCCEED") {
            "succeeded"
        } else {
            "pending"
        },
    )
}

fn testflight(jobs: &[Value], sha: &str, id: u64) -> &'static str {
    let current: Vec<_> = jobs
        .iter()
        .filter(|j| j["head_sha"] == sha && j["run_id"] == id)
        .collect();
    let uploads: Vec<_> = current
        .iter()
        .filter(|j| j["name"] == "Sign and upload")
        .collect();
    let step_ok = |job: &Value, name: &str| {
        job["conclusion"] == "success"
            && job["steps"].as_array().is_some_and(|steps| {
                steps
                    .iter()
                    .any(|s| s["name"] == name && s["conclusion"] == "success")
            })
    };
    if uploads.iter().any(|j| step_ok(j, "Upload to TestFlight")) {
        return "uploaded";
    }
    if !uploads.is_empty()
        && uploads.iter().all(|j| j["conclusion"] == "skipped")
        && current.iter().any(|j| {
            j["name"] == "Check iPhone build inputs"
                && step_ok(j, "Skip TestFlight for tooling or documentation only")
        })
    {
        return "skipped";
    }
    "unconfirmed"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_actions_enforce_permissions_and_required_fields() {
        let ready = json!({"action":"prepareRelease","repository":"test/demo"});
        assert!(validate(&ready, &json!("readOnly"), |_, _| Ok(())).is_err());
        assert!(validate(&ready, &json!("maintainer"), |_, _| Ok(())).is_ok());
        let mut check =
            json!({"action":"verifyRelease","repository":"test/demo","timeoutSeconds":120});
        assert!(validate(&check, &json!("readOnly"), |_, _| Ok(())).is_err());
        check["mergeRevision"] = json!("a".repeat(40));
        assert!(validate(&check, &json!("readOnly"), |_, _| Ok(())).is_ok());
    }
    #[test]
    fn newest_matching_push_only() {
        let mut runs = vec![json!({"id":1,"head_sha":"a","event":"push","head_branch":"main"})];
        for (field, value) in [
            ("head_sha", "b"),
            ("event", "workflow_dispatch"),
            ("head_branch", "other"),
        ] {
            let mut row = runs[0].clone();
            row["id"] = json!(99);
            row[field] = json!(value);
            runs.push(row);
        }
        let mut latest = runs[0].clone();
        latest["id"] = json!(3);
        runs.push(latest);
        assert_eq!(matching_run(&runs, "main", "a", "push").unwrap()["id"], 3);
        assert!(matching_run(&runs, "main", "c", "push").is_none());
        assert_eq!(
            matching_run(&runs, "main", "a", "workflow_dispatch").unwrap()["id"],
            99
        );
        assert!(matching_run(&runs, "main", "b", "workflow_dispatch").is_none());
    }
    #[test]
    fn exact_amplify_job_and_every_step_must_succeed() {
        let mut job = json!({"id":"7","sha":"a","status":"SUCCEED","steps":["SUCCEED"]});
        assert_eq!(amplify_status(&job, "a", "7").unwrap(), "succeeded");
        assert!(amplify_status(&job, "b", "7").is_err());
        assert!(amplify_status(&job, "a", "8").is_err());
        for (steps, status) in [
            (json!([]), "pending"),
            (json!(["RUNNING"]), "pending"),
            (json!(["SUCCEED", "CANCELLED"]), "failed"),
            (json!(["FAILED"]), "failed"),
        ] {
            job["steps"] = steps;
            assert_eq!(amplify_status(&job, "a", "7").unwrap(), status);
        }
    }
    #[test]
    fn skip_requires_explicit_evidence() {
        let mut jobs = vec![
            json!({"head_sha":"a","run_id":7,"name":"Sign and upload","conclusion":"skipped"}),
        ];
        assert_eq!(testflight(&jobs, "a", 7), "unconfirmed");
        jobs.push(json!({"head_sha":"a","run_id":7,"name":"Check iPhone build inputs","conclusion":"success","steps":[{"name":"Skip TestFlight for tooling or documentation only","conclusion":"success"}]}));
        assert_eq!(testflight(&jobs, "a", 7), "skipped");
        jobs[1]["head_sha"] = json!("b");
        assert_eq!(testflight(&jobs, "a", 7), "unconfirmed");
        jobs[0]["conclusion"] = json!("success");
        jobs[0]["steps"] = json!([{"name":"Upload to TestFlight","conclusion":"success"}]);
        assert_eq!(testflight(&jobs, "a", 7), "uploaded");
    }

    #[test]
    fn release_binding_rejects_invalid_region_app_branch_and_workflow_before_io() {
        let valid = json!({"region":"us-east-1","appId":"d123","branch":"release/main","workflow":"build.yml"});
        for (field, value) in [
            ("region", "US East"),
            ("appId", "--other"),
            ("branch", "-main"),
            ("workflow", "../build.yml"),
        ] {
            let mut config = valid.clone();
            config[field] = json!(value);
            let mut github = Github {
                grant: serde_json::from_value(
                    json!({"project":"/repo","repository":"test/demo","release":config}),
                )
                .unwrap(),
                api: String::new(),
                http: ureq::Agent::new_with_defaults(),
            };
            assert!(github.release().is_err(), "{field}");
            github.grant.release = Some(serde_json::from_value(valid.clone()).unwrap());
            assert_eq!(github.release().unwrap().branch, "release/main");
            github.grant.release = None;
            assert!(github.release().is_err());
        }
    }

    #[test]
    fn testflight_needs_successful_upload_evidence_for_the_exact_run_and_revision() {
        let job = json!({"name":"Sign and upload","head_sha":"abc","run_id":7,"conclusion":"success",
            "steps":[{"name":"Upload to TestFlight","conclusion":"success"}]});
        assert_eq!(testflight(std::slice::from_ref(&job), "abc", 7), "uploaded");
        for (pointer, value) in [
            ("/head_sha", json!("other")),
            ("/run_id", json!(8)),
            ("/conclusion", json!("failure")),
            ("/steps/0/conclusion", json!("skipped")),
            ("/steps/0/name", json!("Archive")),
        ] {
            let mut other = job.clone();
            *other.pointer_mut(pointer).unwrap() = value;
            assert_eq!(testflight(&[other], "abc", 7), "unconfirmed", "{pointer}");
        }
    }
}
