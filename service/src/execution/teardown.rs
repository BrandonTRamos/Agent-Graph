//! Bubblewrap's sync fd closes when the PID namespace init closes its files.
//! Linux can still be killing descendants at that point. A pidfd becomes
//! readable after the init has reaped them. Keep bwrap's own identity record
//! across coordinator death so startup observes the same barrier.
use anyhow::Result;
use serde_json::Value;
use std::{
    fs, io,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::fs::MetadataExt,
    },
    path::Path,
};
use tempfile::NamedTempFile;

pub(super) fn record() -> Result<NamedTempFile> {
    let folder = agent_graph_api::state_dir()?.join("sandboxes");
    fs::create_dir_all(&folder)?;
    Ok(tempfile::Builder::new()
        .prefix("command-")
        .tempfile_in(folder)?)
}

pub(super) fn wait(path: &Path) -> Result<()> {
    let bytes = fs::read(path)?;
    // bwrap writes the object before allowing payload execution. Setup may
    // fail or be interrupted before that checkpoint.
    let Ok(info) = serde_json::from_slice::<Value>(&bytes) else {
        return Ok(());
    };
    let (Some(pid), Some(namespace)) = (info["child-pid"].as_i64(), info["pid-namespace"].as_u64())
    else {
        return Ok(());
    };
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid as libc::pid_t, 0) as i32 };
    if fd < 0 {
        let e = io::Error::last_os_error();
        if e.raw_os_error() == Some(libc::ESRCH) {
            return Ok(());
        }
        return Err(e.into());
    }
    // Never signal a stored numeric PID. Check the namespace after pinning
    // the process, since a reboot or PID reuse can invalidate a record.
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    if !fs::metadata(format!("/proc/{pid}/ns/pid")).is_ok_and(|m| m.ino() == namespace) {
        return Ok(());
    }
    let mut poll = libc::pollfd {
        fd: fd.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    while unsafe { libc::poll(&mut poll, 1, -1) } < 0 {
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error.into());
        }
    }
    Ok(())
}

pub(crate) fn recover(dir: &Path) -> Result<()> {
    let folder = dir.join("sandboxes");
    if !folder.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if entry.file_type()?.is_file()
            && entry
                .file_name()
                .as_encoded_bytes()
                .starts_with(b"command-")
        {
            wait(&entry.path())?;
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}
