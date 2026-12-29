use super::*;

const PUSH: &str = "iphone-push.yml";
const CI: &str = "ci.yml";
const RELEASE: &str = "iphone-release.yml";
type Evidence = (String, &'static str, &'static str);

impl Github {
    pub(super) fn podcasts(&self, r: &Release) -> bool {
        self.grant.repository == "BrandonTRamos/Podcasts" && r.workflow == RELEASE
    }

    pub(super) fn release_workflows<'a>(&self, r: &'a Release) -> Vec<&'a str> {
        if self.podcasts(r) {
            vec![CI, PUSH, RELEASE]
        } else {
            vec![&r.workflow]
        }
    }

    fn run_jobs(&self, id: u64, sha: &str) -> Result<Vec<Value>> {
        let page = self.get(&format!(
            "/actions/runs/{id}/jobs?filter=latest&per_page=100"
        ))?;
        let jobs = page["jobs"].as_array().context("Missing workflow jobs")?;
        ensure!(
            page["total_count"] == jobs.len()
                && jobs
                    .iter()
                    .all(|j| j["head_sha"] == sha && j["run_id"] == id),
            "Incomplete or mismatched workflow jobs"
        );
        Ok(jobs.clone())
    }

    pub(super) fn podcast_status(&self, r: &Release, sha: &str) -> Result<Evidence> {
        let mut url = format!("https://github.com/{}/actions", self.grant.repository);
        for workflow in [CI, PUSH, RELEASE] {
            let event = if workflow == RELEASE {
                "workflow_dispatch"
            } else {
                "push"
            };
            let runs = self.runs(workflow, &format!("&head_sha={sha}&event={event}"))?;
            let Some(run) = matching_run(&runs, &r.branch, sha, event) else {
                return Ok((url, "pending", "unconfirmed"));
            };
            let id = run["id"].as_u64().context("Missing workflow run ID")?;
            url = format!(
                "https://github.com/{}/actions/runs/{id}",
                self.grant.repository
            );
            if run["status"] != "completed" {
                return Ok((url, "pending", "unconfirmed"));
            }
            if run["conclusion"] != "success" {
                return Ok((url, "failed", "unconfirmed"));
            }
            let jobs = self.run_jobs(id, sha)?;
            match decision(workflow, &jobs) {
                Decision::Continue => (),
                Decision::Distributed => return Ok((url, "succeeded", "distributed")),
                // The dispatch job also skips when a later push takes over.
                Decision::NoDispatch if self.remote_head(&r.branch)?.as_deref() == Some(sha) => {
                    return Ok((url, "succeeded", "skipped"));
                }
                _ => return Ok((url, "failed", "unconfirmed")),
            }
        }
        anyhow::bail!("Missing release decision")
    }
}

#[derive(Debug, PartialEq)]
enum Decision {
    Continue,
    NoDispatch,
    Distributed,
    Failed,
}

fn decision(workflow: &str, jobs: &[Value]) -> Decision {
    let job = |name: &str| {
        let mut matching = jobs.iter().filter(|j| j["name"] == name);
        matching.next().filter(|_| matching.next().is_none())
    };
    let passed = |name: &str, step: &str| {
        job(name).is_some_and(|j| {
            j["conclusion"] == "success"
                && j["steps"].as_array().is_some_and(|steps| {
                    steps
                        .iter()
                        .any(|s| s["name"] == step && s["conclusion"] == "success")
                })
        })
    };
    match workflow {
        CI if passed("Lint, typecheck, test", "Require every Linux suite") => Decision::Continue,
        PUSH if passed(
            "Compare with the last TestFlight upload",
            "Record the decision",
        ) =>
        {
            if passed(
                "Request a main release",
                "Release only the current branch tip",
            ) {
                Decision::Continue
            } else if job("Request a main release").is_some_and(|j| j["conclusion"] == "skipped") {
                Decision::NoDispatch
            } else {
                Decision::Failed
            }
        }
        RELEASE
            if (passed(
                "Xcode Cloud archive and TestFlight",
                "Confirm Apple upload and internal availability",
            ) || passed("Sign and upload", "Upload to TestFlight"))
                && passed(
                    "Verify and distribute to listeners",
                    "Check the uploaded build and confirm listener access",
                ) =>
        {
            Decision::Distributed
        }
        _ => Decision::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn success(job: &str, step: &str) -> Value {
        json!({"name":job,"conclusion":"success","steps":[{"name":step,"conclusion":"success"}]})
    }
    #[test]
    fn follows_only_the_matching_dispatch_and_checks_job_identity() {
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;

        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let gh = Github {
            grant: serde_json::from_value(json!({
                "repository":"BrandonTRamos/Podcasts","project":"/repo","token":"fixture",
                "release":{"region":"us-east-1","appId":"d123","branch":"main","workflow":RELEASE}
            }))
            .unwrap(),
            api: format!("http://{}", server.local_addr().unwrap()),
            http: ureq::Agent::config_builder().proxy(None).build().into(),
        };
        let r = gh.release().unwrap();
        assert_eq!(gh.release_workflows(r), [CI, PUSH, RELEASE]);
        let sha = "a".repeat(40);
        let requests = std::thread::spawn(move || {
            let reply = |path: String, body: Value| {
                let (mut socket, _) = server.accept().unwrap();
                let mut lines = BufReader::new(&socket).lines().map(Result::unwrap);
                assert_eq!(
                    lines.next().unwrap(),
                    format!("GET /repos/BrandonTRamos/Podcasts/actions/{path} HTTP/1.1")
                );
                while !lines.next().unwrap().is_empty() {}
                let body = body.to_string();
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            };
            for (id, workflow, event, mut jobs) in [
                (
                    1,
                    CI,
                    "push",
                    vec![success(
                        "Lint, typecheck, test",
                        "Require every Linux suite",
                    )],
                ),
                (
                    2,
                    PUSH,
                    "push",
                    vec![
                        success(
                            "Compare with the last TestFlight upload",
                            "Record the decision",
                        ),
                        success(
                            "Request a main release",
                            "Release only the current branch tip",
                        ),
                    ],
                ),
                (
                    3,
                    RELEASE,
                    "workflow_dispatch",
                    vec![
                        success("Sign and upload", "Upload to TestFlight"),
                        success(
                            "Verify and distribute to listeners",
                            "Check the uploaded build and confirm listener access",
                        ),
                    ],
                ),
            ] {
                reply(
                    format!(
                        "workflows/{workflow}/runs?branch=main&per_page=100&head_sha={sha}&event={event}"
                    ),
                    json!({"workflow_runs":[
                        {"id":id,"head_sha":sha,"head_branch":"main","event":event,"status":"completed","conclusion":"success"},
                        {"id":99,"head_sha":sha,"head_branch":"main","event":"schedule","status":"in_progress"}
                    ]}),
                );
                for job in &mut jobs {
                    job["head_sha"] = json!(sha);
                    job["run_id"] = json!(id);
                }
                reply(
                    format!("runs/{id}/jobs?filter=latest&per_page=100"),
                    json!({"total_count":jobs.len(),"jobs":jobs}),
                );
            }
            reply(
                "runs/4/jobs?filter=latest&per_page=100".into(),
                json!({"total_count":1,"jobs":[{"head_sha":sha,"run_id":3}]}),
            );
        });
        let sha = "a".repeat(40);
        let (url, actions, flight) = gh.podcast_status(r, &sha).unwrap();
        assert!(url.ends_with("/runs/3"));
        assert_eq!((actions, flight), ("succeeded", "distributed"));
        assert!(gh.run_jobs(4, &sha).is_err());
        requests.join().unwrap();
    }

    #[test]
    fn comparison_cannot_be_skipped_or_mistaken_for_a_release() {
        let mut jobs = vec![
            success(
                "Compare with the last TestFlight upload",
                "Record the decision",
            ),
            success(
                "Request a main release",
                "Release only the current branch tip",
            ),
        ];
        assert_eq!(decision(PUSH, &jobs), Decision::Continue);
        jobs[1]["conclusion"] = json!("skipped");
        assert_eq!(decision(PUSH, &jobs), Decision::NoDispatch);
        jobs[0]["conclusion"] = json!("skipped");
        assert_eq!(decision(PUSH, &jobs), Decision::Failed);
        assert_eq!(decision(CI, &[]), Decision::Failed);
        assert_eq!(
            decision(
                CI,
                &[success(
                    "Lint, typecheck, test",
                    "Require every Linux suite"
                )]
            ),
            Decision::Continue
        );
    }
    #[test]
    fn both_providers_require_listener_evidence() {
        for provider in [
            success(
                "Xcode Cloud archive and TestFlight",
                "Confirm Apple upload and internal availability",
            ),
            success("Sign and upload", "Upload to TestFlight"),
        ] {
            let mut jobs = vec![
                provider,
                success(
                    "Verify and distribute to listeners",
                    "Check the uploaded build and confirm listener access",
                ),
            ];
            assert_eq!(decision(RELEASE, &jobs), Decision::Distributed);
            assert_eq!(decision(RELEASE, &jobs[..1]), Decision::Failed);
            assert_eq!(decision(RELEASE, &jobs[1..]), Decision::Failed);
            jobs[1]["steps"][0]["conclusion"] = json!("skipped");
            assert_eq!(decision(RELEASE, &jobs), Decision::Failed);
        }
    }
}
