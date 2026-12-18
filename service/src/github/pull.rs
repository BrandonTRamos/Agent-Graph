use super::*;

impl Github {
    fn job_log(&self, details: &str) -> Option<String> {
        let path = details.strip_prefix(&format!(
            "https://github.com/{}/actions/runs/",
            self.grant.repository
        ))?;
        let (_, job) = path.split_once("/job/")?;
        let id = job.split('#').next()?.parse::<u64>().ok()?;
        let mut response = self
            .send("GET", &format!("/actions/jobs/{id}/logs"), None)
            .ok()?;
        if response.status() == 302 {
            // The signed download URL is private. Never forward the API token.
            let location = response.headers().get("location")?.to_str().ok()?;
            if !location.starts_with("https://") {
                return None;
            }
            response = self.http.get(location).call().ok()?;
        }
        if response.status() != 200 {
            return None;
        }
        let data = response
            .body_mut()
            .with_config()
            .limit(4 << 20)
            .read_to_vec()
            .ok()?;
        let text = self.clean(&String::from_utf8_lossy(&data));
        Some(text[text.ceil_char_boundary(text.len().saturating_sub(32 * 1024))..].to_owned())
    }

    pub(super) fn merge(&self, args: &Value, journal: &Journal) -> Result<Value> {
        if self.grant.release.is_some() && !journal.attempted("merge")? {
            self.wait_for_slot(args, journal)?;
        }
        let mut out = self.inspect(args)?;
        if out["status"] == "passed" && journal.begin("merge")? {
            let response = journal.write(
                self,
                "merge",
                "PUT",
                &format!("/pulls/{}/merge", args["pull"]),
                if self.grant.release.is_some() {
                    json!({"sha":args["head"],"merge_method":"squash"})
                } else {
                    json!({"sha":args["head"]})
                },
            )?;
            if let Some(reply) = response
                && reply["merged"] == true
                && reply["sha"].as_str().is_some_and(sha)
            {
                out["mergeRevision"] = reply["sha"].clone();
                out["state"] = json!("MERGED");
                out["status"] = json!("merged");
                return Ok(out);
            }
            out = self.inspect(args)?;
        }
        if journal.attempted("merge")? {
            if out["state"] == "MERGED"
                && out["head"] == args["reviewedHead"]
                && out["head"] == args["head"]
                && out["target"] == args["target"]
                && out["branch"] == args["branch"]
                && out["mergeRevision"].as_str().is_some_and(sha)
            {
                out["status"] = json!("merged");
            } else {
                out["status"] = json!("uncertain");
            }
        }
        Ok(out)
    }
    pub(super) fn inspect(&self, args: &Value) -> Result<Value> {
        let repo = &self.grant.repository;
        let (owner, name) = repo.split_once('/').context("Invalid repository")?;
        let pull = &args["pull"];
        let query = json!({"query":include_str!("pull.graphql"),"variables":{"owner":owner,"name":name,"number":pull}});
        let data = self.request("POST", "/graphql", Some(query))?;
        ensure!(
            data.get("errors").is_none(),
            "GitHub requirements unknown. Check repository access."
        );
        let pr = &data["data"]["repository"]["pullRequest"];
        ensure!(pr["number"] == *pull, "Pull request unavailable");
        let rollup = &pr["statusCheckRollup"];
        let mut checks = rollup["contexts"]["nodes"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let reviews = &pr["latestOpinionatedReviews"];
        let status = if self.grant.release.is_some()
            && (checks.is_empty() || !pr["autoMergeRequest"].is_null())
        {
            "unknown"
        } else {
            match decision(args, pr, &checks) {
                "passed" => required(args, &checks, repo),
                other => other,
            }
        };
        for check in &mut checks {
            let conclusion = check["conclusion"]
                .as_str()
                .or_else(|| check["state"].as_str());
            if failing(conclusion) {
                check["log"] = json!(
                    check["detailsUrl"]
                        .as_str()
                        .and_then(|url| self.job_log(url))
                        .unwrap_or_else(|| "Log unavailable. Inspect check link.".into())
                );
            }
        }
        let mut out = json!({"repository":repo,"issue":args["issue"],"pull":pull,"url":format!("https://github.com/{repo}/pull/{pull}"),
            "base":pr["baseRefOid"],"target":pr["baseRefName"],"branch":pr["headRefName"],"head":pr["headRefOid"],
            "state":pr["state"],"mergeRevision":pr["mergeCommit"]["oid"],"expectedBase":args["base"],"expectedHead":args["head"],"checkHead":rollup["commit"]["oid"],"requirements":pr["baseRef"]["branchProtectionRule"],"checks":checks,"reviews":reviews["nodes"],"reviewDecision":pr["reviewDecision"],"mergeState":pr["mergeStateStatus"],"status":status});
        clean_fields(self, &mut out);
        Ok(out)
    }
}
fn clean_fields(gh: &Github, value: &mut Value) {
    match value {
        Value::String(text) => *text = gh.clean(text),
        Value::Array(items) => items.iter_mut().for_each(|item| clean_fields(gh, item)),
        Value::Object(fields) => fields.values_mut().for_each(|v| clean_fields(gh, v)),
        _ => (),
    }
}

// Each check the Step names must have completed successfully as a GitHub
// Actions run of this repository. The rollup belongs to the inspected head.
fn required(args: &Value, checks: &[Value], repo: &str) -> &'static str {
    let actions = format!("https://github.com/{repo}/actions/runs/");
    let mut status = "passed";
    for name in args["requiredChecks"].as_array().into_iter().flatten() {
        let named: Vec<_> = checks.iter().filter(|c| c["name"] == *name).collect();
        if named.iter().any(|c| {
            c["status"] == "COMPLETED"
                && c["conclusion"] == "SUCCESS"
                && c["detailsUrl"]
                    .as_str()
                    .is_some_and(|url| url.starts_with(&actions))
        }) {
            continue;
        }
        // A commit status has a state instead of a status, and never counts.
        let finished = |c: &&Value| {
            c["status"] == "COMPLETED"
                || c["state"]
                    .as_str()
                    .is_some_and(|s| !matches!(s, "PENDING" | "EXPECTED"))
        };
        if named.is_empty() || !named.iter().all(finished) {
            status = "pending";
        } else {
            return "failed";
        }
    }
    status
}

// GitHub evaluates rulesets and code ownership. Additionally require fresh
// evidence on this exact revision, including where GitHub retains old reviews.
fn decision(args: &Value, pr: &Value, checks: &[Value]) -> &'static str {
    let head = &args["head"];
    let rollup = &pr["statusCheckRollup"];
    let reviews = &pr["latestOpinionatedReviews"];
    let rules = &pr["baseRef"]["branchProtectionRule"];
    if pr["headRefOid"] != *head
        || pr["baseRefOid"] != args["base"]
        || pr["baseRefName"] != args["target"]
        || pr["headRefName"] != args["branch"]
        || pr["isCrossRepository"] != false
        || args.get("reviewedHead").is_some_and(|v| v != head)
        || (!rollup.is_null() && rollup["commit"]["oid"] != *head)
    {
        return "stale";
    }
    if pr["mergeStateStatus"] == "UNKNOWN"
        || pr.get("reviewDecision").is_none()
        || !pr["baseRef"].is_object()
        || reviews["pageInfo"]["hasNextPage"] != false
        || !reviews["nodes"].is_array()
        || rollup["contexts"]["pageInfo"]["hasNextPage"] != false
        || !rollup["contexts"]["nodes"].is_array()
    {
        return "unknown";
    }
    let mut pending = false;
    for check in checks {
        let conclusion = check["conclusion"]
            .as_str()
            .or_else(|| check["state"].as_str());
        if !check["isRequired"].is_boolean() || !check["name"].is_string() {
            return "unknown";
        }
        match conclusion {
            Some("SUCCESS" | "NEUTRAL" | "SKIPPED")
                if check["status"] == "COMPLETED" || check["state"] == "SUCCESS" => {}
            value if failing(value) => return "failed",
            _ => pending = true,
        }
    }
    for required in rules["requiredStatusCheckContexts"]
        .as_array()
        .into_iter()
        .flatten()
    {
        if !checks
            .iter()
            .any(|c| c["name"] == *required && c["isRequired"] == true)
        {
            return "pending";
        }
    }
    let mut approvals = std::collections::HashSet::new();
    for review in reviews["nodes"].as_array().unwrap() {
        if review["commit"]["oid"] != *head {
            continue;
        }
        if review["state"] == "CHANGES_REQUESTED" {
            return "changesRequested";
        }
        if review["state"] == "APPROVED"
            && review["authorCanPushToRepository"] == true
            && let Some(login) = review["author"]["login"].as_str()
        {
            approvals.insert(login);
        }
    }
    if pr["reviewDecision"] == "CHANGES_REQUESTED" {
        return "changesRequested";
    }
    if (rules["requiresApprovingReviews"] == true || !pr["reviewDecision"].is_null())
        && (pr["reviewDecision"] != "APPROVED"
            || approvals.len()
                < rules["requiredApprovingReviewCount"]
                    .as_u64()
                    .unwrap_or(1)
                    .max(1) as usize)
    {
        return "pending";
    }
    if pending
        || pr["state"] != "OPEN"
        || pr["isDraft"] != false
        || pr["mergeStateStatus"] != "CLEAN"
        || pr["mergeable"] != "MERGEABLE"
    {
        return "pending";
    }
    "passed"
}
impl Github {
    pub(super) fn monitor(&self, args: &Value, mut journal: Journal) -> Result<Value> {
        let mut delay = 2;
        let timeout = args["timeoutSeconds"].as_i64().unwrap_or_default() * 1000;
        let release = args["action"] == "verifyRelease";
        let deployment = release || args["action"] == "verifyDeployment";
        loop {
            let mut out = if release {
                self.release_status(args["mergeRevision"].as_str().unwrap())?
            } else if deployment {
                self.deployment(args)?
            } else {
                self.inspect(args)?
            };
            let now = crate::now();
            let waiting =
                !deployment && args["waitForReview"] == true && out["status"] == "pending";
            let remaining = if waiting {
                30_000
            } else {
                journal.started + timeout - now
            };
            if deployment && remaining <= 0 {
                out["timedOut"] = json!(true);
                if out["status"] != "unknown" && out["status"] != "failed" {
                    out["status"] = json!("timedOut");
                }
                return Ok(out);
            }
            if (!waiting && timeout == 0)
                || !matches!(out["status"].as_str(), Some("pending" | "unknown"))
            {
                return Ok(out);
            }
            if remaining <= 0 {
                out["timedOut"] = json!(true);
                return Ok(out);
            }
            if journal.progress["github"] != out {
                journal.progress["at"] = json!(now);
                journal.progress["github"] = out;
                journal
                    .service
                    .store
                    .lock()
                    .unwrap()
                    .publish(&journal.progress)?;
                journal.service.changes.send_replace(());
            }
            for _ in 0..(delay * 4).min((remaining + 249) / 250) {
                std::thread::sleep(Duration::from_millis(250));
                let status = journal
                    .service
                    .store
                    .lock()
                    .unwrap()
                    .load_run(journal.id)?
                    .status;
                ensure!(
                    status != crate::run::Status::Cancelled,
                    "GitHub monitoring cancelled"
                );
            }
            delay = (delay * 2).min(30);
        }
    }
}

fn failing(value: Option<&str>) -> bool {
    matches!(
        value,
        Some(
            "FAILURE"
                | "ERROR"
                | "TIMED_OUT"
                | "CANCELLED"
                | "ACTION_REQUIRED"
                | "STALE"
                | "STARTUP_FAILURE"
        )
    )
}
