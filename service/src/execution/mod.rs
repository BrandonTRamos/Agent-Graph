mod profile;
pub(crate) use profile::{ExecutionProfile, resources as ensure_enforceable};
mod redaction;
pub(crate) fn clean(text: &str) -> String {
    redaction::Filter::default().clean(text.as_bytes())
}
pub(crate) use redaction::reject_credentials;
mod sandbox;
pub(crate) mod teardown;
use crate::workspace::Workspace;
use anyhow::{Result, ensure};
pub(crate) use sandbox::{controller_filter, offline};
use serde_json::{Value, json};
use std::{
    io::{ErrorKind, Read},
    os::fd::AsRawFd,
    process::Child,
    time::{Duration, Instant},
};

struct Guard {
    child: Child,
    reaped: std::io::PipeReader,
    info: Option<tempfile::NamedTempFile>,
}
impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = self.reaped.read(&mut [0]);
        if let Some(info) = &self.info
            && teardown::wait(info.path()).is_err()
        {
            eprintln!("Unable to verify command teardown. Check Host pidfd support.");
        }
    }
}

struct Stream {
    name: &'static str,
    pipe: Box<dyn Read>,
    pending: Vec<u8>,
    text: String,
    filter: redaction::Filter,
}
impl Stream {
    fn new(name: &'static str, pipe: impl Read + AsRawFd + 'static) -> Result<Self> {
        if unsafe { libc::fcntl(pipe.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) } < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(Self {
            filter: Default::default(),
            name,
            pipe: Box::new(pipe),
            pending: vec![],
            text: String::new(),
        })
    }
    fn drain(&mut self, done: bool) -> Result<Option<String>> {
        let mut buf = [0; 8192];
        loop {
            match self.pipe.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    self.pending.extend_from_slice(&buf[..n]);
                    ensure!(
                        self.pending.len() + self.text.len() <= 256 * 1024,
                        "Command output limit exceeded"
                    )
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) => return Err(e.into()),
            }
        }
        let len = if done {
            self.pending.len()
        } else {
            self.pending
                .iter()
                .rposition(|b| *b == b'\n')
                .map_or(0, |i| i + 1)
        };
        if len == 0 {
            return Ok(None);
        }
        let text = self.filter.clean(&self.pending[..len]);
        self.pending.drain(..len);
        self.text.push_str(&text);
        Ok(Some(text))
    }
}

pub(crate) fn run(
    ws: &Workspace,
    profile: &Value,
    config: &Value,
    authorization: Option<&crate::approval::Authorization>,
    mut update: impl FnMut(Option<(&str, &str)>) -> Result<()>,
) -> Result<Value> {
    if ExecutionProfile::from(profile) == ExecutionProfile::FullAccess {
        ensure!(
            authorization.is_some_and(|a| a.allows_full_access()),
            "Full access requires human authorization"
        );
    }
    update(None)?;
    let guard = sandbox::spawn(ws, profile, config)?;
    supervise(guard, config, update)
}

fn supervise(
    mut child: Guard,
    config: &Value,
    mut update: impl FnMut(Option<(&str, &str)>) -> Result<()>,
) -> Result<Value> {
    let start = Instant::now();
    let timeout = Duration::from_secs(config["timeoutSeconds"].as_u64().unwrap_or(300));
    let mut stdout = Stream::new("stdout", child.child.stdout.take().unwrap())?;
    let mut stderr = Stream::new("stderr", child.child.stderr.take().unwrap())?;
    loop {
        update(None)?;
        let status = child.child.try_wait()?;
        let timed_out = status.is_none() && start.elapsed() >= timeout;
        if timed_out {
            child.child.kill()?;
            child.child.wait()?;
        }
        let done = status.is_some() || timed_out;
        for stream in [&mut stdout, &mut stderr] {
            if let Some(data) = stream.drain(done)? {
                update(Some((stream.name, &data)))?
            }
        }
        if done {
            return Ok(
                json!({"stdout":stdout.text,"stderr":stderr.text,"exitCode":status.and_then(|s|s.code()),"durationMs":start.elapsed().as_millis(),"timedOut":timed_out}),
            );
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

// A writer controls its private .git, including attributes, hooks, symlinks,
// filters, alternates and submodules. Subsequent inspection must never execute
// Git over that metadata in the service's own filesystem namespace.
pub(crate) fn inspect_git(ws: &Workspace, args: &[&str]) -> Result<String> {
    let mut argv = vec![
        "git",
        "--no-optional-locks",
        "-c",
        "core.hooksPath=/dev/null",
        "-c",
        "core.fsmonitor=false",
    ];
    argv.extend_from_slice(args);
    let result = run(
        ws,
        &json!("readOnly"),
        &json!({"argv":argv,"timeoutSeconds":10,"environment":crate::execution::git_env()}),
        None,
        |_| Ok(()),
    )?;
    ensure!(
        result["exitCode"] == 0,
        "Sandbox Git inspection failed. Check Host isolation and private Git metadata."
    );
    Ok(result["stdout"]
        .as_str()
        .unwrap()
        .trim_end_matches('\n')
        .to_owned())
}

// Reduce unbounded status, index and fsck output inside the namespace.
pub(crate) fn inspect_tree(ws: &Workspace, finished: bool) -> Result<String> {
    let phase = if finished { "finished" } else { "active" };
    let script = include_str!("../workspace/check.sh");
    if !ws.sandbox_git {
        let tmp = tempfile::tempdir()?;
        let out = crate::projects::host_command(&ws.path, "/usr/bin/sh")
            .args(["-ec", script, "check", phase])
            .arg(tmp.path())
            .output()?;
        ensure!(
            out.status.success() && out.stderr.is_empty(),
            "Cannot verify Git state"
        );
        return Ok(String::from_utf8(out.stdout)?.trim().to_owned());
    }
    let out = run(
        ws,
        &json!("readOnly"),
        &json!({"argv":["sh", "-ec", script, "check", phase, "/tmp"],
            "timeoutSeconds":60, "environment":git_env()}),
        None,
        |_| Ok(()),
    )?;
    if out["timedOut"] == true {
        return Ok("timeout".into());
    }
    ensure!(
        out["exitCode"] == 0 && out["stderr"] == "",
        "Cannot verify Workspace files, index or Git objects"
    );
    Ok(out["stdout"].as_str().unwrap().trim().to_owned())
}

#[derive(Debug)]
pub(crate) struct ArtifactTimeout;

impl std::fmt::Display for ArtifactTimeout {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Ignored file verification timed out")
    }
}

impl std::error::Error for ArtifactTimeout {}

fn artifact_probe(ws: &Workspace, config: &Value, sdk: bool) -> Result<Value> {
    let guard = sandbox::verify_artifacts(ws, config, sdk)?;
    let out = supervise(guard, config, |_| Ok(()))?;
    if out["timedOut"] == true {
        return Err(ArtifactTimeout.into());
    }
    Ok(out)
}

// A digest per declared directory keeps output independent of file count.
// Only the internal read-only probe reports digests. Never use command stdout.
pub(crate) fn output_fingerprints(
    ws: &Workspace,
    roots: &[String],
    complete: bool,
    refresh: Option<(&[String], i64, i64)>,
) -> Result<Vec<String>> {
    let config = json!({
        "argv":["python3", "-I", "-S", "-B", "-c", include_str!("../workspace/outputs.py"),
            json!([roots, complete, refresh]).to_string()],
        "timeoutSeconds":60, "environment":git_env()
    });
    let out = artifact_probe(ws, &config, false)?;
    ensure!(
        out["exitCode"] == 0 && out["stderr"] == "",
        "Cannot verify declared outputs"
    );
    let values: Vec<String> = serde_json::from_str(out["stdout"].as_str().unwrap())?;
    ensure!(
        values.len() == roots.len()
            && values.iter().zip(roots).all(|(v, root)| {
                let digest = match v.strip_prefix("unverified:") {
                    Some(raw) if refresh.is_some_and(|(changed, _, _)| changed.contains(root)) => {
                        raw
                    }
                    _ => v.as_str(),
                };
                v == "absent" || digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit())
            }),
        "Invalid output fingerprint"
    );
    Ok(values)
}

pub(crate) fn verify_artifacts(ws: &Workspace, evidence: &Value) -> Result<bool> {
    let config = json!({
        "argv":["python3", "-I", "-S", "-B", "-c", include_str!("../workspace/artifacts.py"),
            evidence.to_string()],
        "timeoutSeconds":45, "environment":git_env()
    });
    let out = artifact_probe(ws, &config, true)?;
    ensure!(out["exitCode"] != 2, "Offline SDK export does not match");
    Ok(out["exitCode"] == 0 && out["stdout"] == "verified\n" && out["stderr"] == "")
}

// Only a binary pack crosses this boundary. Git sees no authorization,
// remote, Host repository, or writable mount. Never interpret pack bytes as
// commands or use the Workspace's Git configuration in the network client.
pub(crate) fn candidate_pack(
    ws: &Workspace,
    head: &str,
    base: &str,
    previous: &str,
) -> Result<Vec<u8>> {
    let script = r#"
        test "$(git rev-parse HEAD)" = "$1"
        git merge-base --is-ancestor "$2" "$1"
        git merge-base --is-ancestor "$3" "$1"
        printf '%s\n^%s\n' "$1" "$2" | git pack-objects --stdout --revs
    "#;
    let config = json!({"argv":["sh","-ec",script,"pack",head,base,previous],
        "environment":crate::execution::git_env()});
    export_pack(ws, &config)
}

pub(crate) fn history(ws: &Workspace, head: &str) -> Result<Vec<u8>> {
    export_pack(
        ws,
        &json!({"argv":["sh","-ec",r#"printf '%s\n' "$1" | git pack-objects --stdout --revs"#,"export",head],
        "environment":crate::execution::git_env()}),
    )
}

pub(crate) fn import_pack(ws: &Workspace, bytes: &[u8]) -> Result<()> {
    use std::io::{Seek, Write};
    let mut pack = tempfile::tempfile()?;
    pack.write_all(bytes)?;
    pack.rewind()?;
    let config = json!({"argv":["sh","-ec","git index-pack --strict --stdin < /candidate.pack"],
        "environment":crate::execution::git_env(),"timeoutSeconds":45});
    let guard = sandbox::spawn_with_pack(ws, &json!("developer"), &config, Some(&pack))?;
    let out = supervise(guard, &config, |_| Ok(()))?;
    ensure!(
        out["exitCode"] == 0,
        "Cannot import Git history. Check candidate integrity."
    );
    Ok(())
}

pub(crate) fn review_pack(ws: &Workspace, head: &str) -> Result<Vec<u8>> {
    let config = json!({"argv":["sh","-ec",r#"test "$(git rev-parse HEAD)" = "$1"
        printf '%s\n' "$1" | git pack-objects --stdout --revs"#,"review",head],
        "environment":crate::execution::git_env()});
    export_pack(ws, &config)
}
fn export_pack(ws: &Workspace, config: &Value) -> Result<Vec<u8>> {
    let mut guard = sandbox::spawn(ws, &json!("readOnly"), config)?;
    let mut stream = Stream::new("pack", guard.child.stdout.take().unwrap())?;
    drop(guard.child.stderr.take());
    let start = Instant::now();
    let mut data = vec![];
    let mut buf = [0; 65536];
    loop {
        ensure!(
            start.elapsed() < Duration::from_secs(45),
            "Candidate export timed out"
        );
        match stream.pipe.read(&mut buf) {
            Ok(0) if guard.child.try_wait()?.is_some() => break,
            Ok(n) if n > 0 => {
                ensure!(data.len() + n <= 64 << 20, "Candidate pack exceeds 64 MiB");
                data.extend_from_slice(&buf[..n]);
                continue;
            }
            Ok(_) => (),
            Err(e) if e.kind() == ErrorKind::WouldBlock => (),
            Err(e) => return Err(e.into()),
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    ensure!(
        guard.child.wait()?.success() && data.starts_with(b"PACK"),
        "Cannot export candidate. Verify Workspace HEAD, base and ancestry."
    );
    Ok(data)
}

pub(crate) fn script(
    source: &str,
    inputs: &Value,
    config: &Value,
    mut active: impl FnMut() -> Result<()>,
) -> Result<Value> {
    active()?;
    let (child, reaped) = sandbox::script(source, inputs)?;
    let out = supervise(
        Guard {
            child,
            reaped,
            info: None,
        },
        config,
        |_| active(),
    )?;
    ensure!(
        out["timedOut"] != true,
        "TypeScript timed out. Check the script or increase its timeout."
    );
    ensure!(
        out["exitCode"] == 0,
        "TypeScript failed (exit {}). Check Node 22.24.0, isolation and the default export. Diagnostics redacted.",
        out["exitCode"]
    );
    serde_json::from_str(out["stdout"].as_str().unwrap())
        .map_err(|_| anyhow::anyhow!("Invalid TypeScript result. Return one JSON object."))
}

pub(crate) fn git_env() -> Value {
    json!({"GIT_NO_REPLACE_OBJECTS":"1","GIT_ALLOW_PROTOCOL":""})
}
