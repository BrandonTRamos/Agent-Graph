mod profile;
pub(crate) use profile::resources;
mod redaction;
pub(crate) use redaction::public_data;
mod sandbox;
use crate::workspace::Workspace;
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{
    io::{ErrorKind, Read},
    os::fd::AsRawFd,
    process::Child,
    time::{Duration, Instant},
};

struct Guard(Child);
impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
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
    mut update: impl FnMut(Option<(&str, &str)>) -> Result<()>,
) -> Result<Value> {
    update(None)?;
    let mut child = Guard(sandbox::spawn(ws, profile, config)?);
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
