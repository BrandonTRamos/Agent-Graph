use super::*;

impl Github {
    pub(super) fn deployment(&self, args: &Value) -> Result<Value> {
        let repo = &self.grant.repository;
        let sha = args["mergeRevision"].as_str().unwrap();
        let environment = args["environment"].as_str().unwrap();
        let mut out = json!({"repository":repo, "mergeRevision":sha, "environment":environment,
            "status":"unknown","timedOut":false, "url":format!("https://github.com/{repo}/deployments")});
        let encoded: String = environment
            .bytes()
            .map(|b| {
                if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                    char::from(b).to_string()
                } else {
                    format!("%{b:02X}")
                }
            })
            .collect();
        let list = self.get(&format!(
            "/deployments?sha={sha}&environment={encoded}&per_page=100"
        ))?;
        let Some(rows) = list.as_array() else {
            return Ok(out);
        };
        // Never search older deployments for a green status after a newer attempt.
        let Some(deployment) = rows
            .iter()
            .find(|row| row["sha"] == sha && row["environment"] == environment)
        else {
            out["status"] = json!("pending");
            return Ok(out);
        };
        let Some(id) = deployment["id"].as_u64() else {
            return Ok(out);
        };
        out["deploymentId"] = json!(id);
        let statuses = self.get(&format!("/deployments/{id}/statuses?per_page=1"))?;
        let latest = &statuses[0];
        if statuses.as_array().is_some_and(Vec::is_empty) {
            out["status"] = json!("pending");
            return Ok(out);
        }
        if latest["environment"] != environment {
            return Ok(out);
        }
        let prefix = format!("https://github.com/{repo}/actions/runs/");
        let Some(run_id) = latest["log_url"]
            .as_str()
            .and_then(|url| url.strip_prefix(&prefix))
            .and_then(|path| path.split('/').next()?.parse::<u64>().ok())
        else {
            return Ok(out);
        };
        // For push deployments GitHub can attribute the status to the actor
        // and the deployment to Actions. A pasted log link is insufficient.
        if latest["creator"]["login"] != "github-actions[bot]"
            && latest["performed_via_github_app"]["slug"] != "github-actions"
        {
            if !latest["performed_via_github_app"].is_null()
                || deployment["performed_via_github_app"]["slug"] != "github-actions"
                || !latest["creator"]["login"].is_string()
                || latest["creator"]["login"] != deployment["creator"]["login"]
            {
                return Ok(out);
            }
            let Some(check_id) = latest["log_url"]
                .as_str()
                .and_then(|url| url.strip_prefix(&format!("{prefix}{run_id}/job/")))
                .and_then(|job| job.parse::<u64>().ok())
            else {
                return Ok(out);
            };
            let check = self.get(&format!("/check-runs/{check_id}"))?;
            if check["id"] != check_id
                || check["app"]["slug"] != "github-actions"
                || check["head_sha"] != sha
                || check["details_url"] != latest["log_url"]
                || check["deployment"]["id"] != id
                || check["deployment"]["environment"] != environment
                || (latest["state"] == "success"
                    && (check["status"] != "completed" || check["conclusion"] != "success"))
            {
                return Ok(out);
            }
        }
        let run = self.get(&format!("/actions/runs/{run_id}"))?;
        if run["id"] != run_id || run["repository"]["full_name"] != *repo || run["head_sha"] != sha
        {
            return Ok(out);
        }
        out["url"] = json!(format!("{prefix}{run_id}"));
        out["state"] = latest["state"]
            .as_str()
            .map(|v| json!(self.clean(v)))
            .unwrap_or_default();
        out["conclusion"] = run["conclusion"]
            .as_str()
            .map(|v| json!(self.clean(v)))
            .unwrap_or_default();
        out["status"] = json!(match latest["state"].as_str() {
            Some("failure" | "error") => "failed",
            _ if run["status"] == "completed"
                && matches!(
                    run["conclusion"].as_str(),
                    Some(
                        "failure"
                            | "cancelled"
                            | "timed_out"
                            | "action_required"
                            | "startup_failure"
                    )
                ) =>
                "failed",
            Some("pending" | "queued" | "in_progress") => "pending",
            Some("success")
                if matches!(
                    run["status"].as_str(),
                    Some("in_progress" | "queued" | "waiting" | "pending")
                ) =>
                "pending",
            Some("success") if run["status"] == "completed" && run["conclusion"] == "success" =>
                "succeeded",
            _ => "unknown",
        });
        Ok(out)
    }
}
