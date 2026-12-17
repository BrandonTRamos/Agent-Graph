use super::*;
use base64::prelude::*;

impl Github {
    pub(super) fn remote_head(&self, branch: &str) -> Result<Option<String>> {
        let mut response = self.send("GET", &format!("/git/ref/heads/{branch}"), None)?;
        if response.status() == 404 {
            return Ok(None);
        }
        ensure!(
            response.status() == 200,
            "Check GitHub branch read permissions"
        );
        let data: Value = serde_json::from_slice(
            &response
                .body_mut()
                .read_to_vec()
                .ok()
                .context("Missing ref")?,
        )
        .ok()
        .context("Invalid ref")?;
        ensure!(
            data["ref"] == format!("refs/heads/{branch}"),
            "Unexpected GitHub ref"
        );
        Ok(Some(
            data["object"]["sha"]
                .as_str()
                .filter(|s| sha(s))
                .context("Missing remote SHA")?
                .into(),
        ))
    }

    // One smart-HTTP receive-pack command, constrained to a fast-forward
    // from the named old object (or zero for create). Confirm by reading
    // the ref even if the status report never arrives.
    fn push(&self, ws: &Workspace, args: &Value, journal: &Journal) -> Result<()> {
        let branch = args["branch"].as_str().unwrap();
        let head = args["head"].as_str().unwrap();
        let base = args["base"].as_str().unwrap();
        ensure!(
            head != base && args["reviewedHead"] == head,
            "Candidate changed. Review the new head."
        );
        ensure!(
            branch.starts_with("agent-graph/") && args["target"] != branch,
            "Publish to a separate agent-graph/ branch"
        );
        let target = args["target"].as_str().unwrap();
        ensure!(
            self.remote_head(target)?.as_deref() == Some(base),
            "Target changed. Rebase, test and review."
        );
        let remote = self.remote_head(branch)?;
        let previous = args["previousHead"].as_str();
        ensure!(
            remote.as_deref() == previous
                || (remote.as_deref() == Some(head) && journal.attempted("push")?),
            "Remote branch changed. Verify previousHead before publishing."
        );
        if remote.as_deref() == Some(head) {
            return Ok(());
        }
        ws.verify()?;
        let pack = crate::execution::candidate_pack(ws, head, base, previous.unwrap_or(base))?;
        let old = previous.unwrap_or("0000000000000000000000000000000000000000");
        let command = format!("{old} {head} refs/heads/{branch}\0report-status\n");
        let mut data = format!("{:04x}{command}0000", command.len() + 4).into_bytes();
        data.extend(pack);
        let origin = if self.api == "https://api.github.com" {
            "https://github.com"
        } else {
            &self.api
        };
        let url = format!("{origin}/{}.git/git-receive-pack", self.grant.repository);
        let basic = BASE64_STANDARD.encode(format!("x-access-token:{}", self.grant.token));
        ensure!(
            journal.begin("push")?,
            "Push uncertain. Inspect GitHub ref before continuing."
        );
        let response = self
            .http
            .post(url)
            .header("Content-Type", "application/x-git-receive-pack-request")
            .header("Authorization", format!("Basic {basic}"))
            .send(&data[..]);
        if let Ok(mut response) = response {
            if let Some(failure) = rate_limit(&response) {
                journal.refused("push", failure)?;
            }
            match response.status().as_u16() {
                status @ (401 | 403 | 404 | 405 | 409 | 422) => {
                    journal.refused("push", Failure::Refused { status })?
                }
                200 if response
                    .headers()
                    .get("content-type")
                    .is_some_and(|t| t == "application/x-git-receive-pack-result") =>
                {
                    if let Ok(body) = response
                        .body_mut()
                        .with_config()
                        .limit(128 * 1024)
                        .read_to_vec()
                        && rejected_ref(&body, branch).is_some()
                    {
                        journal.refused("push", Failure::Refused { status: 200 })?;
                    }
                }
                _ => {}
            }
        }
        ensure!(
            self.remote_head(branch)?.as_deref() == Some(head),
            "Push unconfirmed. Check GitHub ref and permissions."
        );
        Ok(())
    }

    fn find_pull(&self, args: &Value) -> Result<Option<Value>> {
        let owner = self.grant.repository.split_once('/').unwrap().0;
        let branch = args["branch"].as_str().unwrap();
        let target = args["target"].as_str().unwrap();
        let list = self.get(&format!(
            "/pulls?state=open&head={owner}:{branch}&base={target}"
        ))?;
        let rows = list.as_array().context("Missing pull request list")?;
        ensure!(rows.len() <= 1, "Ambiguous pull request identity");
        Ok(rows.first().cloned())
    }
    pub(super) fn publish(&self, ws: &Workspace, args: &Value, journal: &Journal) -> Result<Value> {
        // A fix is allowed to move only the named open PR's candidate branch.
        // Recovery may observe the new head after our push lost its response.
        ensure!(
            args.get("previousHead").is_some() == args.get("pull").is_some(),
            "Supply previousHead and pull together for a fix"
        );
        if let Some(pull) = args.get("pull") {
            let data = self.get(&format!("/pulls/{pull}"))?;
            let mut before = args.clone();
            if !journal.attempted("push")? {
                before["head"] = args["previousHead"].clone();
            }
            self.pull_output(&data, &before)?;
        }
        self.push(ws, args, journal)?;
        let mut body = args["body"].as_str().unwrap_or_default().to_owned();
        if let Some(issue) = args.get("issue") {
            body.push_str(&format!("\n\nCloses #{issue}"));
        }
        let create =
            json!({"title":args["title"],"body":body,"head":args["branch"],"base":args["target"]});
        let data = if let Some(existing) = self.find_pull(args)? {
            existing
        } else {
            ensure!(
                args.get("pull").is_none() && journal.begin("open")?,
                "Pull request not found. Verify before continuing."
            );
            match journal.write(self, "open", "POST", "/pulls", create)? {
                Some(v) => v,
                None => self
                    .find_pull(args)?
                    .context("Pull request creation uncertain. Inspect GitHub.")?,
            }
        };
        self.pull_output(&data, args)
    }
    fn pull_output(&self, data: &Value, args: &Value) -> Result<Value> {
        let pull = data["number"]
            .as_u64()
            .context("Missing pull request number")?;
        ensure!(
            data["state"] == "open"
                && data["head"]["repo"]["full_name"] == self.grant.repository
                && data["head"]["sha"] == args["head"]
                && data["head"]["ref"] == args["branch"]
                && data["base"]["ref"] == args["target"]
                && data["base"]["sha"] == args["base"]
                && args.get("pull").is_none_or(|n| *n == pull),
            "Unexpected pull request or revision"
        );
        Ok(
            json!({"url":format!("https://github.com/{}/pull/{pull}",self.grant.repository),"pull":pull,"issue":args["issue"],"repository":self.grant.repository,"base":args["base"],"head":args["head"],"branch":args["branch"],"target":args["target"]}),
        )
    }
}
impl Github {
    pub(super) fn change_pull(&self, args: &Value, journal: &Journal) -> Result<Value> {
        let path = format!("/pulls/{}", args["pull"]);
        let mut data = self.get(&path)?;
        self.pull_output(&data, args)?;
        let reviews = args["action"] == "requestReviews";
        let (method, endpoint, patch) = if reviews {
            (
                "POST",
                format!("{path}/requested_reviewers"),
                json!({"reviewers":args["reviewers"]}),
            )
        } else {
            let mut patch = json!({"title":args["title"]});
            if let Some(body) = args.get("body") {
                patch["body"] = body.clone()
            }
            ("PATCH", path.clone(), patch)
        };
        let applied = |pr: &Value| {
            if reviews {
                args["reviewers"].as_array().unwrap().iter().all(|login| {
                    pr["requested_reviewers"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .any(|r| r["login"] == *login)
                })
            } else {
                patch.as_object().unwrap().iter().all(|(k, v)| pr[k] == *v)
            }
        };
        if !applied(&data) && journal.begin("edit")? {
            data = match journal.write(self, "edit", method, &endpoint, patch.clone())? {
                Some(v) => v,
                None => self.get(&path)?,
            };
        }
        let mut out = self.pull_output(&data, args)?;
        ensure!(
            applied(&data),
            "Pull request update uncertain. Inspect GitHub."
        );
        if reviews {
            out["reviewers"] = args["reviewers"].clone()
        }
        Ok(out)
    }
}

// We request plain report-status for exactly one ref. Only accept a complete
// pair of pkt-lines and flush. Never show remote hook text to the operator.
fn rejected_ref(mut body: &[u8], branch: &str) -> Option<()> {
    fn line<'a>(body: &mut &'a [u8]) -> Option<&'a str> {
        let header = body.get(..4)?;
        if !header.iter().all(u8::is_ascii_hexdigit) {
            return None;
        }
        let n = usize::from_str_radix(std::str::from_utf8(header).ok()?, 16).ok()?;
        let packet = std::str::from_utf8(body.get(4..n)?)
            .ok()?
            .strip_suffix('\n')?;
        if packet.contains(['\n', '\r', '\0']) {
            return None;
        }
        *body = &body[n..];
        Some(packet)
    }
    let unpack = line(&mut body)?.strip_prefix("unpack ")?;
    let reason = line(&mut body)?.strip_prefix(&format!("ng refs/heads/{branch} "))?;
    (!unpack.is_empty() && !reason.is_empty() && body == b"0000").then_some(())
}
