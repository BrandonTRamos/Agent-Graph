//! Private stdio transport. The authenticated controller cannot spawn tools.
//! No Workspace, shell, inherited config, agent sockets or host home.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    os::{fd::AsRawFd, unix::process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    time::{Duration, Instant},
};

pub fn binary(name: &str) -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    [
        home.join(".local/bin").join(name),
        PathBuf::from("/usr/local/bin").join(name),
        PathBuf::from("/usr/bin").join(name),
    ]
    .into_iter()
    .find(|p| p.is_absolute() && p.is_file())
}

#[cfg(debug_assertions)]
pub(super) fn fixture(cmd: &mut Command, script: &str) {
    cmd.args([
        "--ro-bind",
        "/usr",
        "/usr",
        "--symlink",
        "usr/lib",
        "/lib",
        "--symlink",
        "usr/lib64",
        "/lib64",
        "--",
        "/usr/bin/python3",
        "-I",
        "-c",
        script,
    ]);
}
pub struct Peer {
    child: Child,
    frames: Receiver<Value>,
    requests: mpsc::SyncSender<Value>,
    next: u64,
}
impl Drop for Peer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Peer {
    pub fn launch(scripted: bool, history: Option<&Path>) -> Result<Self> {
        let (mut cmd, filter) = isolated()?;
        if scripted {
            #[cfg(debug_assertions)]
            fixture(&mut cmd, include_str!("../../tests/provider.py"));
            #[cfg(not(debug_assertions))]
            anyhow::bail!("Provider unavailable");
        } else {
            let cli = binary("codex").context("Install Codex in ~/.local/bin")?;
            let home = std::env::var_os("CODEX_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap()).join(".codex"));
            let auth = home.join("auth.json");
            if auth.is_absolute() && auth.is_file() && !auth.is_symlink() {
                cmd.arg("--ro-bind").arg(auth).arg("/home/auth.json");
            }
            if let Some(dir) = history {
                cmd.arg("--bind").arg(dir).arg("/home/sessions");
            }
            cmd.args(["--share-net", "--ro-bind"])
                .arg(cli)
                .arg("/codex");
            for path in ["/etc/resolv.conf", "/etc/ssl/certs/ca-certificates.crt"] {
                cmd.args(["--ro-bind", path, path]);
            }
            cmd.args([
                "--remount-ro",
                "/",
                "--",
                "/codex",
                "app-server",
                "--stdio",
                "--disable",
                "code_mode_host",
                "--disable",
                "shell_tool",
                "--disable",
                "multi_agent",
                "--disable",
                "plugins",
                "--disable",
                "shell_snapshot",
                "-c",
                "web_search=\"disabled\"",
            ]);
        }
        let mut child = spawn(cmd, &filter, None)?;
        // Never block cancellation on a provider that has stopped reading stdin.
        let (requests, pending) = mpsc::sync_channel::<Value>(4);
        let mut writer = child.stdin.take().unwrap();
        std::thread::spawn(move || {
            for frame in pending {
                if writeln!(writer, "{frame}").is_err() {
                    break;
                }
            }
        });
        let mut reader = BufReader::new(child.stdout.take().unwrap());
        let (tx, frames) = mpsc::sync_channel(32);
        std::thread::spawn(move || {
            loop {
                let mut line = Vec::new();
                if reader
                    .by_ref()
                    .take(4 * 1024 * 1024)
                    .read_until(b'\n', &mut line)
                    .is_err()
                    || !line.ends_with(b"\n")
                {
                    break;
                }
                let Ok(frame) = serde_json::from_slice(&line) else {
                    break;
                };
                if tx.send(frame).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            requests,
            frames,
            next: 0,
        })
    }
    pub fn send(&mut self, frame: Value) -> Result<()> {
        self.requests
            .try_send(frame)
            .map_err(|_| anyhow::anyhow!("Provider disconnected or stalled"))
    }
    pub fn request(&mut self, method: &str, params: Value) -> Result<u64> {
        self.next += 1;
        self.send(json!({"id":self.next,"method":method,"params":params}))?;
        Ok(self.next)
    }
    pub fn read(&self) -> Result<Option<Value>> {
        match self.frames.recv_timeout(Duration::from_millis(60)) {
            Ok(frame) => Ok(Some(frame)),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(_) => {
                anyhow::bail!("Provider disconnected. Check CLI version and isolation support.")
            }
        }
    }
}

pub(super) fn isolated() -> Result<(Command, std::fs::File)> {
    let mut cmd = Command::new("/usr/bin/bwrap");
    let filter = crate::execution::controller_filter()?;
    let fd = filter.as_raw_fd();
    cmd.env_clear().args([
        "--unshare-all",
        "--unshare-user",
        "--disable-userns",
        "--assert-userns-disabled",
        "--new-session",
        "--die-with-parent",
        "--cap-drop",
        "ALL",
        "--proc",
        "/proc",
        "--dev",
        "/dev",
        "--tmpfs",
        "/tmp",
        "--tmpfs",
        "/home",
        "--setenv",
        "HOME",
        "/home",
        "--setenv",
        "CODEX_HOME",
        "/home",
        "--chdir",
        "/tmp",
        "--seccomp",
        &fd.to_string(),
    ]);
    Ok((cmd, filter))
}
pub(super) fn spawn(
    mut cmd: Command,
    filter: &std::fs::File,
    auth: Option<&std::fs::File>,
) -> Result<Child> {
    let fd = filter.as_raw_fd();
    let extra = auth.map(AsRawFd::as_raw_fd);
    unsafe {
        cmd.pre_exec(move || {
            if libc::fcntl(fd, libc::F_SETFD, 0) < 0
                || extra.is_some_and(|f| libc::fcntl(f, libc::F_SETFD, 0) < 0)
                || libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) < 0
                || libc::setrlimit(
                    libc::RLIMIT_CORE,
                    &libc::rlimit {
                        rlim_cur: 0,
                        rlim_max: 0,
                    },
                ) < 0
            {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("Cannot start isolated provider")
}

// The child can stall on either pipe. Poll cancellation even during startup
// and require EOF and a clean exit before accepting a turn.
pub(super) fn stream(
    mut child: Child,
    input: Option<Value>,
    deadline: Instant,
    check: &dyn Fn() -> Result<()>,
    mut consume: impl FnMut(&str) -> Result<()>,
) -> Result<bool> {
    let mut stdin = child.stdin.take().unwrap();
    std::thread::spawn(move || {
        if let Some(input) = input {
            let _ = writeln!(stdin, "{input}");
        }
    });
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let (tx, rx) = mpsc::sync_channel(8);
    std::thread::spawn(move || {
        loop {
            let mut line = String::new();
            match out.by_ref().take(4 * 1024 * 1024).read_line(&mut line) {
                Ok(0) => {
                    let _ = tx.send(None);
                    break;
                }
                Ok(n) if n < 4 * 1024 * 1024 => {
                    if tx.send(Some(line)).is_err() {
                        break;
                    }
                }
                _ => break,
            }
        }
    });
    let result = (|| {
        loop {
            check()?;
            ensure!(
                Instant::now() < deadline,
                "Provider timed out. Check connection and sign-in."
            );
            match rx.recv_timeout(Duration::from_millis(60)) {
                Ok(Some(line)) => consume(&line)?,
                Ok(None) => break,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(_) => anyhow::bail!("Invalid provider stream"),
            }
        }
        loop {
            if let Some(status) = child.try_wait()? {
                return Ok(status.success());
            }
            check()?;
            ensure!(Instant::now() < deadline, "Provider did not exit");
            std::thread::sleep(Duration::from_millis(30));
        }
    })();
    let _ = child.kill();
    let _ = child.wait();
    result
}
