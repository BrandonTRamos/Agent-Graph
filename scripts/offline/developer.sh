#!/bin/sh
# Run only in a disposable Developer Command with the project's quality SDK.
set -eu
trap 'echo "SETUP Developer probe failed"; exit 78' EXIT
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=6
export CARGO_HOME=/tmp/cargo LD_LIBRARY_PATH=/sdk/lib XDG_STATE_HOME=/tmp/state
test "$HOME" = /tmp && test "$CARGO_NET_OFFLINE" = true
test -z "${DISPLAY-}${DBUS_SESSION_BUS_ADDRESS-}${GH_TOKEN-}"
test ! -e /home && test ! -e /run/user && test ! -e /sdk-other
if touch /sdk/probe 2>/dev/null; then exit 1; fi
mkdir "$CARGO_HOME"
cp /sdk/config.toml "$CARGO_HOME/"
git init -q --template= /tmp/project
git -C /tmp/project commit --allow-empty -qm probe
test -z "$(git remote)"
echo "PASS Git fixture and private SDK"
rustc -o /tmp/probe - <<'RS'
use std::{io::Error, net::TcpListener, os::unix::net::UnixListener};
unsafe extern "C" { fn unshare(flags: i32) -> i32; }
fn main() {
    assert_eq!(UnixListener::bind("/tmp/control").unwrap_err().raw_os_error(), Some(1));
    assert_eq!(TcpListener::bind("127.0.0.1:0").unwrap_err().raw_os_error(), Some(1));
    assert_eq!(unsafe { unshare(0x10000000) }, -1);
    assert_eq!(Error::last_os_error().raw_os_error(), Some(1));
    println!("DENIED private IPC, simulated HTTP and nested user namespace (EPERM)");
}
RS
/tmp/probe
for tool in WebKitWebDriver Xvfb dbus-run-session fc-list firefox; do
  if command -v "$tool" >/dev/null; then exit 1; fi
  echo "ABSENT $tool"
done
test ! -d /usr/share/fonts && test ! -d /usr/lib/x86_64-linux-gnu/webkit2gtk-4.1
grep -q VmRSS /proc/self/status
test -r /proc/self/stat
echo "PASS proc CPU and RSS counters"
cargo build --locked --offline -q -p agent-graph-service --bin agent-graph-service
if target/debug/agent-graph-service >/tmp/log 2>&1; then exit 1; fi
grep -q 'Operation not permitted' /tmp/log
echo "DENIED Rust service startup (EPERM)"
export NODE_OPTIONS=--disable-wasm-trap-handler
cp -R /sdk/agent-graph-npm /tmp/npm
npm --prefix desktop ci --ignore-scripts --offline --cache=/tmp/npm --no-fund --no-audit >/tmp/install.log 2>&1
node scripts/feature-tests.mjs --local desktop
trap - EXIT
echo "Developer probe complete"
