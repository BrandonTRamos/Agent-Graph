use super::profile::ExecutionProfile;
#[path = "offline.rs"]
pub(crate) mod offline;
use crate::workspace::Workspace;
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{self, Seek, Write},
    os::{fd::AsRawFd, unix::process::CommandExt},
    path::{Component, Path, PathBuf},
    process::Command,
};

// Classic BPF for seccomp_data. Reject alternate ABIs before matching syscall
// numbers. Ordinary restricted payloads cannot create socket endpoints.
fn filter(children: bool, threads: bool) -> Result<File> {
    syscall_filter(children, threads, Boundary::Restricted)
}
pub(crate) fn controller_filter() -> Result<File> {
    syscall_filter(false, true, Boundary::Controller)
}
#[derive(PartialEq)]
enum Boundary {
    Restricted,
    DeveloperSdk,
    Controller,
    TestLinux,
}

fn syscall_filter(children: bool, threads: bool, boundary: Boundary) -> Result<File> {
    ensure!(
        cfg!(target_arch = "x86_64"),
        "Unsupported sandbox architecture"
    );
    let mut file = tempfile::tempfile()?;
    let mut emit = |op: u16, yes: u8, no: u8, k: u32| -> io::Result<()> {
        file.write_all(&op.to_ne_bytes())?;
        file.write_all(&[yes, no])?;
        file.write_all(&k.to_ne_bytes())
    };
    emit(0x20, 0, 0, 4)?; // load arch
    emit(0x15, 1, 0, 0xc000003e)?; // AUDIT_ARCH_X86_64
    emit(6, 0, 0, libc::SECCOMP_RET_KILL_PROCESS)?;
    emit(0x20, 0, 0, 0)?; // load nr
    emit(0x35, 0, 1, 0x40000000)?; // x32
    emit(6, 0, 0, libc::SECCOMP_RET_KILL_PROCESS)?;
    if boundary == Boundary::DeveloperSdk {
        // Cargo and Node spawn children with anonymous Unix packet and stream
        // pairs respectively. socket(), bind() and connect() stay denied.
        emit(0x15, 0, 7, libc::SYS_socketpair as u32)?;
        emit(0x20, 0, 0, 16)?;
        emit(0x15, 0, 5, libc::AF_UNIX as u32)?;
        emit(0x20, 0, 0, 24)?;
        emit(0x54, 0, 0, 0xf)?;
        emit(0x15, 1, 0, libc::SOCK_STREAM as u32)?;
        emit(0x15, 0, 1, libc::SOCK_SEQPACKET as u32)?;
        emit(6, 0, 0, libc::SECCOMP_RET_ALLOW)?;
        emit(0x20, 0, 0, 0)?;
    }
    if boundary == Boundary::TestLinux {
        // The private Linux environment has only lo. Reject other socket
        // families (especially VSOCK) even inside further user namespaces.
        emit(0x15, 0, 6, libc::SYS_socket as u32)?;
        emit(0x20, 0, 0, 16)?;
        for (i, family) in [
            libc::AF_UNIX,
            libc::AF_INET,
            libc::AF_INET6,
            libc::AF_NETLINK,
        ]
        .into_iter()
        .enumerate()
        {
            emit(0x15, 4 - i as u8, 0, family as u32)?;
        }
        emit(6, 0, 0, libc::SECCOMP_RET_ERRNO | libc::EPERM as u32)?;
        emit(0x20, 0, 0, 0)?;
    }
    for nr in [
        libc::SYS_socket,
        libc::SYS_connect,
        libc::SYS_bind,
        libc::SYS_socketpair,
        libc::SYS_io_uring_setup,
        libc::SYS_ptrace,
        libc::SYS_process_vm_writev,
        libc::SYS_process_vm_readv,
        libc::SYS_pidfd_getfd,
        libc::SYS_keyctl,
        libc::SYS_add_key,
        libc::SYS_request_key,
        libc::SYS_bpf,
        libc::SYS_perf_event_open,
        libc::SYS_setns,
        libc::SYS_unshare,
        libc::SYS_mount,
        libc::SYS_open_by_handle_at,
    ] {
        if boundary == Boundary::TestLinux
            && matches!(nr, libc::SYS_unshare | libc::SYS_mount | libc::SYS_setns)
        {
            continue;
        }
        if matches!(boundary, Boundary::Controller | Boundary::TestLinux)
            && matches!(
                nr,
                libc::SYS_socket | libc::SYS_socketpair | libc::SYS_connect | libc::SYS_bind
            )
        {
            continue;
        }
        emit(0x15, 0, 1, nr as u32)?;
        emit(6, 0, 0, libc::SECCOMP_RET_ERRNO | libc::EPERM as u32)?;
    }
    if !children {
        // glibc falls back to clone on ENOSYS. Permit only threads for V8.
        emit(0x15, 0, 1, libc::SYS_clone3 as u32)?;
        emit(6, 0, 0, libc::SECCOMP_RET_ERRNO | libc::ENOSYS as u32)?;
        if threads {
            emit(0x15, 0, 3, libc::SYS_clone as u32)?;
            emit(0x20, 0, 0, 16)?; // args[0], flags
            emit(0x45, 0, 1, libc::CLONE_THREAD as u32)?;
            emit(6, 0, 0, libc::SECCOMP_RET_ALLOW)?;
            emit(0x20, 0, 0, 0)?;
        }
        for nr in [libc::SYS_clone, libc::SYS_fork, libc::SYS_vfork] {
            emit(0x15, 0, 1, nr as u32)?;
            emit(6, 0, 0, libc::SECCOMP_RET_ERRNO | libc::EPERM as u32)?;
        }
    }
    emit(6, 0, 0, libc::SECCOMP_RET_ALLOW)?;
    file.rewind()?;
    Ok(file)
}

const LOADER: &str = "/lib64/ld-linux-x86-64.so.2";
// Resolve only our fixed distribution binaries, never a repository executable.
fn tools(cmd: &mut Command, names: &[&str]) -> Result<()> {
    let mut libs = BTreeSet::new();
    for name in names {
        let path = if *name == "node" {
            let runtime = std::env::current_exe()?.with_file_name("agent-graph-node");
            ensure!(
                runtime.is_file() && !runtime.is_symlink(),
                "Install Agent Graph Node runtime"
            );
            runtime.to_str().context("Invalid runtime path")?.to_owned()
        } else if name.starts_with('/') {
            name.to_string()
        } else {
            format!("/usr/bin/{name}")
        };
        let out = Command::new(LOADER)
            .env_clear()
            .args(["--list", &path])
            .output()?;
        ensure!(out.status.success(), "Missing tool or library for {name}");
        for line in std::str::from_utf8(&out.stdout)?.lines() {
            if let Some(lib) = line.split_whitespace().find(|s| s.starts_with('/')) {
                libs.insert(lib.to_owned());
            }
        }
        cmd.args([
            "--ro-bind",
            &path,
            if *name == "node" {
                "/usr/bin/node"
            } else {
                &path
            },
        ]);
    }
    for lib in libs {
        cmd.args(["--ro-bind", &lib, &lib]);
    }
    Ok(())
}

pub(super) fn spawn(ws: &Workspace, profile: &Value, config: &Value) -> Result<super::Guard> {
    if offline::reserved(config) {
        return offline::spawn(ws, profile, config);
    }
    spawn_with_pack(ws, profile, config, None)
}

pub(super) fn spawn_with_pack(
    ws: &Workspace,
    profile: &Value,
    config: &Value,
    pack: Option<&File>,
) -> Result<super::Guard> {
    spawn_command(ws, profile, config, pack, None)
}

// Only this fixed verifier can request the extra read-only mounts. Never
// derive an internal inspection capability from a Workflow command field.
pub(super) fn verify_artifacts(ws: &Workspace, config: &Value, sdk: bool) -> Result<super::Guard> {
    spawn_command(ws, &Value::from("readOnly"), config, None, Some(sdk))
}

// Use the registered checkout, never the temporary Workspace or a Step's environment.
// Keep exports as direct children of private Host state so O_NOFOLLOW protects
// the entire configurable part of the path, including during artifact inspection.
fn sdk_directory(source: &Path) -> Result<PathBuf> {
    let root = crate::state_dir()?;
    let Some(setting) = std::env::var_os("AGENT_GRAPH_PROJECT_SDKS") else {
        return Ok(root.join("developer-sdk"));
    };
    let invalid =
        "Invalid AGENT_GRAPH_PROJECT_SDKS. Map absolute project roots to simple SDK names.";
    let projects: BTreeMap<PathBuf, String> =
        serde_json::from_str(setting.to_str().context(invalid)?).context(invalid)?;
    for (project, name) in &projects {
        ensure!(
            project.is_absolute()
                && !project
                    .components()
                    .any(|part| part == Component::ParentDir)
                && (1..=64).contains(&name.len())
                && name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_')),
            "{invalid}"
        );
    }
    Ok(match projects.get(source) {
        Some(name) => root.join(format!("developer-sdk-{name}")),
        None => root.join("developer-sdk"),
    })
}

fn spawn_command(
    ws: &Workspace,
    profile: &Value,
    config: &Value,
    pack: Option<&File>,
    verifier_sdk: Option<bool>,
) -> Result<super::Guard> {
    let workspace = ws.open_for_step(profile == "readOnly")?;
    let info = super::teardown::record()?;
    let cwd = Path::new(config["cwd"].as_str().unwrap_or("."));
    ensure!(
        cwd.components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
            && ws
                .path
                .join(cwd)
                .canonicalize()
                .is_ok_and(|path| path == ws.path.join(cwd)),
        "Expected an existing Workspace-relative directory without symlinks"
    );
    let (reaped, lifetime) = io::pipe()?;
    let mut cmd = Command::new("/usr/bin/bwrap");
    cmd.env_clear().args([
        "--unshare-user",
        "--unshare-pid",
        "--info-fd",
        &info.as_raw_fd().to_string(),
        "--new-session",
        "--die-with-parent",
        "--sync-fd",
        &lifetime.as_raw_fd().to_string(),
    ]);
    let mut fds = vec![lifetime.as_raw_fd(), info.as_raw_fd()];
    // Full access is a separate, human-authorized plan. Keep PID supervision
    // and a clean environment but expose the user's Host files and network.
    let mut mounts = None;
    if ExecutionProfile::from(profile) == ExecutionProfile::FullAccess {
        cmd.args([
            "--dev-bind",
            "/",
            "/",
            "--proc",
            "/proc",
            "--setenv",
            "PATH",
            "/usr/local/bin:/usr/bin:/bin",
        ]);
        if let Some(home) = std::env::var_os("HOME") {
            cmd.args(["--setenv", "HOME"]).arg(home);
        }
        cmd.arg("--chdir").arg(ws.path.join(cwd));
    } else {
        let developer = ExecutionProfile::from(profile) == ExecutionProfile::Developer;
        let policy = super::ensure_enforceable(profile)?;
        let writable = policy["workspace"] == "write";
        let mut selected: Vec<_> = policy["tools"]
            .as_array()
            .context("Host cannot enforce this profile")?
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        if verifier_sdk.is_some() {
            selected.push("python3");
        }
        if verifier_sdk == Some(false) {
            // Birth time is checked only by the fixed output verifier.
            selected.push("stat");
        }
        if verifier_sdk == Some(true) {
            ensure!(
                super::ensure_enforceable(&Value::from("developer"))?["tools"]
                    .as_array()
                    .is_some_and(|tools| tools.iter().any(|tool| tool == "sdk")),
                "Offline SDK unavailable"
            );
        }
        if profile.is_object() {
            ensure!(
                selected.contains(&config["argv"][0].as_str().unwrap()),
                "Tool not allowed by custom profile"
            );
            ensure!(
                config
                    .get("environment")
                    .is_none_or(|v| v.as_object().is_some_and(|m| m
                        .keys()
                        .all(|k| k.starts_with("AG_") || k == "MODE" || k == "CI"))),
                "Custom profile allows only AG_*, CI and MODE environment keys"
            );
        }
        let filter = syscall_filter(
            policy["subprocesses"] == true,
            false,
            if developer && selected.contains(&"sdk") {
                Boundary::DeveloperSdk
            } else {
                Boundary::Restricted
            },
        )?;
        fds.extend([workspace.as_raw_fd(), filter.as_raw_fd()]);
        cmd.args([
            "--unshare-all",
            "--disable-userns",
            "--assert-userns-disabled",
            "--cap-drop",
            "ALL",
            "--proc",
            "/proc",
            "--dev",
            "/dev",
            "--size",
            "67108864",
            "--tmpfs",
            "/tmp",
            "--clearenv",
            "--setenv",
            "PATH",
            "/bin",
            "--setenv",
            "HOME",
            "/tmp",
            if writable {
                "--bind-fd"
            } else {
                "--ro-bind-fd"
            },
            &workspace.as_raw_fd().to_string(),
            "/workspace",
            "--seccomp",
            &filter.as_raw_fd().to_string(),
        ]);
        cmd.args(["--symlink", "usr/bin", "/bin"]);
        // A dedicated Host export only. Never execute SDK binaries (even
        // through the loader) outside the sandbox or mount the parent state.
        let sdk = if verifier_sdk == Some(true) || developer && selected.contains(&"sdk") {
            selected.retain(|name| *name != "sdk");
            let dir = private_directory(&sdk_directory(&ws.source)?).context(
                "Cannot open private Host Developer SDK. Check the project mapping and export.",
            )?;
            fds.push(dir.as_raw_fd());
            cmd.args([
                "--ro-bind-fd",
                &dir.as_raw_fd().to_string(),
                "/sdk",
                "--setenv",
                "PATH",
                "/bin:/sdk/bin",
                "--setenv",
                "CARGO_NET_OFFLINE",
                "true",
                "--setenv",
                "npm_config_offline",
                "true",
                "--setenv",
                "CC",
                "gcc",
            ]);
            for lib in [
                "libstdc++.so.6",
                "libdl.so.2",
                "libpthread.so.0",
                "librt.so.1",
                "libm.so.6",
                "libmvec.so.1",
                "libz.so.1",
            ] {
                let path = format!("/usr/lib/x86_64-linux-gnu/{lib}");
                cmd.args(["--ro-bind", &path, &format!("/lib/x86_64-linux-gnu/{lib}")]);
            }
            Some(dir)
        } else {
            None
        };
        if selected.contains(&"python3") {
            let python = Path::new("/usr/bin/python3").canonicalize()?;
            let version = python
                .file_name()
                .and_then(|n| n.to_str())
                .context("Missing Python runtime")?;
            ensure!(
                version.starts_with("python3.") && python.parent() == Some(Path::new("/usr/bin")),
                "Unsupported Python distribution"
            );
            let lib = format!("/usr/lib/{version}");
            cmd.args(["--ro-bind", &lib, &lib]);
        }
        if developer && selected.contains(&"gcc") {
            cmd.args(["--symlink", "gcc", "/usr/bin/cc"]);
            let version = Command::new("/usr/bin/gcc")
                .env_clear()
                .arg("-dumpversion")
                .output()?;
            let version = std::str::from_utf8(&version.stdout)?.trim();
            ensure!(
                !version.is_empty() && version.bytes().all(|b| b.is_ascii_digit()),
                "Unsupported GCC distribution"
            );
            let helpers = format!("/usr/libexec/gcc/x86_64-linux-gnu/{version}");
            tools(
                &mut cmd,
                &[&format!("{helpers}/cc1"), &format!("{helpers}/collect2")],
            )?;
            for path in [
                "/usr/include",
                &format!("/usr/lib/gcc/x86_64-linux-gnu/{version}"),
                &format!("{helpers}/liblto_plugin.so"),
                &format!("{helpers}/lto-wrapper"),
            ] {
                cmd.args(["--ro-bind", path, path]);
            }
            for name in [
                "Scrt1.o",
                "crt1.o",
                "crti.o",
                "crtn.o",
                "libc.so",
                "libc_nonshared.a",
                "libutil.a",
                "librt.a",
                "libpthread.a",
                "libm.so",
                "libmvec.so.1",
                "libdl.a",
                "libgcc_s.so.1",
            ] {
                let path = format!("/usr/lib/x86_64-linux-gnu/{name}");
                cmd.args(["--ro-bind", &path, &path]);
            }
        }
        if developer {
            for role in ["AUTHOR", "COMMITTER"] {
                cmd.args([
                    "--setenv",
                    &format!("GIT_{role}_NAME"),
                    "Agent Graph",
                    "--setenv",
                    &format!("GIT_{role}_EMAIL"),
                    "agent-graph@localhost",
                ]);
            }
        }
        if let Some(file) = pack {
            fds.push(file.as_raw_fd());
            cmd.args([
                "--ro-bind-data",
                &file.as_raw_fd().to_string(),
                "/candidate.pack",
            ]);
        }
        tools(&mut cmd, &selected)?;
        cmd.args(["--remount-ro", "/", "--chdir"])
            .arg(Path::new("/workspace").join(cwd));
        mounts = Some((workspace, filter, sdk));
    }
    if let Some(env) = config["environment"].as_object() {
        for (key, v) in env {
            ensure!(
                !matches!(key.as_str(), "HOME" | "PATH" | "PWD") && !key.starts_with("LD_"),
                "Reserved environment key"
            );
            cmd.args(["--setenv", key, v.as_str().unwrap()]);
        }
    }
    cmd.arg("--");
    for arg in config["argv"].as_array().unwrap() {
        cmd.arg(arg.as_str().unwrap());
    }
    let sdk = mounts.as_ref().is_some_and(|(_, _, sdk)| sdk.is_some());
    let limits = if sdk && large_builds_enabled() {
        LaunchLimits::LargeBuild
    } else {
        LaunchLimits::Standard
    };
    let child = launch(cmd, fds, limits)?;
    drop(mounts);
    Ok(super::Guard {
        child,
        reaped,
        info: Some(info),
    })
}

fn large_builds_enabled() -> bool {
    std::env::var("AGENT_GRAPH_SDK_LARGE_BUILDS").as_deref() == Ok("1")
}

#[derive(PartialEq)]
enum LaunchLimits {
    Standard,
    LargeBuild,
    TestScope,
}

fn launch(mut cmd: Command, fds: Vec<i32>, limits: LaunchLimits) -> Result<std::process::Child> {
    let large_build = limits != LaunchLimits::Standard;
    let test_scope = limits == LaunchLimits::TestScope;
    let coordinator = std::process::id() as libc::pid_t;
    // Only async-signal-safe system calls between fork and exec. Bubblewrap
    // consumes the explicitly passed descriptors and closes other inherited descriptors.
    unsafe {
        cmd.pre_exec(move || {
            // Cover scope creation and receipt verification before bwrap
            // installs its own parent-death handler and namespace record.
            if test_scope
                && (libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL, 0, 0, 0) < 0
                    || libc::getppid() != coordinator)
            {
                return Err(io::Error::from_raw_os_error(libc::ESRCH));
            }
            for &fd in &fds {
                if libc::fcntl(fd, libc::F_SETFD, 0) < 0 {
                    return Err(io::Error::last_os_error());
                }
            }
            if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) < 0 {
                return Err(io::Error::last_os_error());
            }
            for (resource, limit) in [
                (libc::RLIMIT_NOFILE, if large_build { 4096 } else { 256 }),
                (
                    libc::RLIMIT_AS,
                    if large_build { 16 << 30 } else { 2 << 30 },
                ),
                (
                    libc::RLIMIT_FSIZE,
                    if test_scope { 1 << 30 } else { 256 << 20 },
                ),
                (libc::RLIMIT_CORE, 0),
            ] {
                // WebKit reserves a large sparse address space. The test scope limits resident memory.
                if test_scope && resource == libc::RLIMIT_AS {
                    continue;
                }
                if libc::setrlimit(
                    resource,
                    &libc::rlimit {
                        rlim_cur: limit,
                        rlim_max: limit,
                    },
                ) < 0
                {
                    return Err(io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
    use std::process::Stdio;
    let child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("Cannot start bubblewrap. Check Host isolation support")?;
    Ok(child)
}

// A script gets just the frozen module and its resolved inputs. In particular,
// imports cannot pick up a changed dependency from a checkout or the Host.
pub(super) fn script(
    source: &str,
    inputs: &Value,
) -> Result<(std::process::Child, io::PipeReader)> {
    let runtime = std::env::var_os("AGENT_GRAPH_NODE")
        .map(PathBuf::from)
        .unwrap_or(std::env::current_exe()?.with_file_name("agent-graph-node"));
    ensure!(
        runtime.is_absolute() && runtime.is_file(),
        "Install Agent Graph with Node 22.24.0"
    );
    let (reaped, lifetime) = io::pipe()?;
    let policy = filter(false, true)?;
    let mut cmd = Command::new("/usr/bin/bwrap");
    cmd.env_clear().args([
        "--unshare-user",
        "--unshare-all",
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
        "--clearenv",
        "--sync-fd",
        &lifetime.as_raw_fd().to_string(),
        "--seccomp",
        &policy.as_raw_fd().to_string(),
    ]);
    for lib in [
        "libdl.so.2",
        "libstdc++.so.6",
        "libm.so.6",
        "libgcc_s.so.1",
        "libpthread.so.0",
        "libc.so.6",
    ] {
        let path = format!("/lib/x86_64-linux-gnu/{lib}");
        cmd.args(["--ro-bind", &path, &path]);
    }
    cmd.args(["--ro-bind", LOADER, LOADER, "--ro-bind"])
        .arg(runtime)
        .arg("/node");
    let mut files = vec![policy];
    for (name, data) in [
        ("/script.mts", source),
        ("/inputs.json", &inputs.to_string()),
    ] {
        let mut file = tempfile::tempfile()?;
        file.write_all(data.as_bytes())?;
        file.rewind()?;
        cmd.args(["--ro-bind-data", &file.as_raw_fd().to_string(), name]);
        files.push(file);
    }
    cmd.args([
        "--remount-ro",
        "/",
        "--chdir",
        "/",
        "--",
        "/node",
        "--no-warnings",
        "--disable-wasm-trap-handler",
        "--experimental-strip-types",
        "--input-type=module",
        "-e",
        r#"import {readFileSync} from 'node:fs';
        if(process.version !== 'v22.24.0') process.exit(78);
        const inputs = JSON.parse(readFileSync('/inputs.json','utf8'));
        const module = await import('/script.mts');
        process.stdout.write(JSON.stringify(await module.default(inputs)));"#,
    ]);
    let mut fds = vec![lifetime.as_raw_fd()];
    fds.extend(files.iter().map(AsRawFd::as_raw_fd));
    Ok((launch(cmd, fds, LaunchLimits::Standard)?, reaped))
}

fn private_directory(path: &Path) -> Result<File> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    let dir = File::options()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(path)?;
    let meta = dir.metadata()?;
    ensure!(
        meta.uid() == unsafe { libc::geteuid() } && meta.mode() & 0o077 == 0,
        "Expected private directory"
    );
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    // Evaluate the actual classic BPF emitted by the sandbox without imposing
    // a process-wide filter on the test runner. Fail on any unknown opcode.
    fn verdict(mut file: File, nr: i64, args: [i32; 2], arch: u32) -> u32 {
        let mut code = Vec::new();
        file.read_to_end(&mut code).unwrap();
        let mut pc = 0;
        let mut acc = 0;
        loop {
            let ins = &code[pc..pc + 8];
            let k = u32::from_ne_bytes(ins[4..].try_into().unwrap());
            pc += 8;
            let jump = match u16::from_ne_bytes([ins[0], ins[1]]) {
                0x20 => {
                    acc = match k {
                        0 => nr as u32,
                        4 => arch,
                        16 => args[0] as u32,
                        24 => args[1] as u32,
                        _ => panic!("unexpected load {k}"),
                    };
                    continue;
                }
                0x54 => {
                    acc &= k;
                    continue;
                }
                0x15 => acc == k,
                0x35 => acc >= k,
                0x45 => acc & k != 0,
                6 => return k,
                op => panic!("unexpected instruction {op}"),
            };
            pc += 8 * usize::from(ins[if jump { 2 } else { 3 }]);
        }
    }
    const ARCH: u32 = 0xc000003e;
    const DENY: u32 = libc::SECCOMP_RET_ERRNO | libc::EPERM as u32;
    const ALLOW: u32 = libc::SECCOMP_RET_ALLOW;

    #[test]
    fn restricted_policy_separates_threads_children_and_alternate_abis() {
        let check = |children, threads, nr, flags| {
            verdict(filter(children, threads).unwrap(), nr, [flags, 0], ARCH)
        };
        assert_eq!(
            verdict(filter(true, true).unwrap(), libc::SYS_read, [0, 0], 0),
            libc::SECCOMP_RET_KILL_PROCESS
        );
        assert_eq!(
            check(true, true, 0x40000000, 0),
            libc::SECCOMP_RET_KILL_PROCESS
        );
        for children in [false, true] {
            for threads in [false, true] {
                assert_eq!(check(children, threads, libc::SYS_read, 0), ALLOW);
                for nr in [
                    libc::SYS_ptrace,
                    libc::SYS_socket,
                    libc::SYS_mount,
                    libc::SYS_connect,
                    libc::SYS_io_uring_setup,
                ] {
                    assert_eq!(check(children, threads, nr, 0), DENY, "{nr}");
                }
                assert_eq!(
                    check(children, threads, libc::SYS_clone, libc::CLONE_THREAD),
                    if children || threads { ALLOW } else { DENY }
                );
                assert_eq!(
                    check(children, threads, libc::SYS_clone3, 0),
                    if children {
                        ALLOW
                    } else {
                        libc::SECCOMP_RET_ERRNO | libc::ENOSYS as u32
                    }
                );
                for nr in [libc::SYS_fork, libc::SYS_vfork, libc::SYS_clone] {
                    assert_eq!(
                        check(children, threads, nr, 0),
                        if children { ALLOW } else { DENY }
                    );
                }
            }
        }
    }

    #[test]
    fn sdk_socket_pairs_and_test_network_exceptions_are_narrow() {
        let sdk = |nr, family, kind| {
            verdict(
                syscall_filter(true, false, Boundary::DeveloperSdk).unwrap(),
                nr,
                [family, kind],
                ARCH,
            )
        };
        for kind in [libc::SOCK_STREAM, libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC] {
            assert_eq!(sdk(libc::SYS_socketpair, libc::AF_UNIX, kind), ALLOW);
            assert_eq!(sdk(libc::SYS_socketpair, libc::AF_INET, kind), DENY);
            assert_eq!(sdk(libc::SYS_socket, libc::AF_UNIX, kind), DENY);
        }
        assert_eq!(
            sdk(libc::SYS_socketpair, libc::AF_UNIX, libc::SOCK_DGRAM),
            DENY
        );
        for family in [
            libc::AF_UNIX,
            libc::AF_INET,
            libc::AF_INET6,
            libc::AF_NETLINK,
            libc::AF_VSOCK,
        ] {
            let policy = syscall_filter(true, false, Boundary::TestLinux).unwrap();
            assert_eq!(
                verdict(policy, libc::SYS_socket, [family, 0], ARCH),
                if family == libc::AF_VSOCK {
                    DENY
                } else {
                    ALLOW
                }
            );
        }
    }

    #[test]
    fn private_directory_rejects_shared_permissions_and_symlinks() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("sdk");
        std::fs::create_dir(&path).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o750)).unwrap();
        assert!(private_directory(&path).is_err());
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        private_directory(&path).unwrap();
        let link = root.path().join("link");
        symlink(path, &link).unwrap();
        assert!(private_directory(&link).is_err());
    }
}
