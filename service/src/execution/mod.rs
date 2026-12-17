mod profile;
pub(crate) use profile::resources;
mod redaction;
pub(crate) use redaction::public_data;
mod sandbox;
use crate::workspace::Workspace;
use anyhow::{Result, ensure};
pub(crate) use sandbox::controller_filter;
use serde_json::{Value, json};
use std::{
    io::{ErrorKind, Read},
    os::fd::AsRawFd,
    process::Child,
    time::{Duration, Instant},
};

struct Guard(Child, std::io::PipeReader);
impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
        let _ = self.1.read(&mut [0]);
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
    if profile == "fullAccess" {
        ensure!(
            authorization.is_some_and(|a| a.allows_full_access()),
            "Full access requires human authorization"
        );
    }
    update(None)?;
    let (child, reaped) = sandbox::spawn(ws, profile, config)?;
    supervise(Guard(child, reaped), config, update)
}

fn supervise(
    mut child: Guard,
    config: &Value,
    mut update: impl FnMut(Option<(&str, &str)>) -> Result<()>,
) -> Result<Value> {
    let start = Instant::now();
    let timeout = Duration::from_secs(config["timeoutSeconds"].as_u64().unwrap_or(300));
    let mut stdout = Stream::new("stdout", child.0.stdout.take().unwrap())?;
    let mut stderr = Stream::new("stderr", child.0.stderr.take().unwrap())?;
    loop {
        update(None)?;
        let status = child.0.try_wait()?;
        let timed_out = status.is_none() && start.elapsed() >= timeout;
        if timed_out {
            child.0.kill()?;
            child.0.wait()?;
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
        &json!({"argv":argv,"timeoutSeconds":10,"environment":{"GIT_NO_REPLACE_OBJECTS":"1","GIT_ALLOW_PROTOCOL":""}}),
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

pub(crate) fn script(
    source: &str,
    inputs: &Value,
    config: &Value,
    mut active: impl FnMut() -> Result<()>,
) -> Result<Value> {
    active()?;
    let (child, reaped) = sandbox::script(source, inputs)?;
    let out = supervise(Guard(child, reaped), config, |_| active())?;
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
