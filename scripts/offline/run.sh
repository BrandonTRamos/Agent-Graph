#!/bin/sh
set -eu
trap 'echo "SETUP Offline build failed"; exit 78' EXIT
if test "${1-}" = release; then
  cargo build --release --offline --locked --workspace -q
  cargo build --release --offline --locked -p agent-graph --features test-automation --bin agent-graph-test -q
  trap - EXIT
  exit 0
fi
export CARGO_TARGET_DIR=/tmp/target CARGO_HOME=/tmp/cargo CARGO_BUILD_JOBS=8
export PKG_CONFIG_LIBDIR=/sdk/pkgconfig CARGO_NET_OFFLINE=true npm_config_offline=true
export AGENT_GRAPH_QUALITY_SDK=/sdk CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
export RAYON_NUM_THREADS=4 GOMAXPROCS=4 MALLOC_ARENA_MAX=2
# All Commands sharing this read-only image see the same inode, even
# across mount and PID namespaces. Release before the final exclusive suite.
exec 9</usr/bin/Xvfb
flock -sn 9
export AG_BENCHMARK_SHARED=1
python3 -IB scripts/offline/preflight.py
mkdir "$CARGO_HOME" /tmp/.X11-unix
cp /sdk/config.toml "$CARGO_HOME/"
# Check the native link before starting a long release build.
echo "fn main(){}" | rustc - -o /tmp/check-link $(pkg-config --libs-only-l webkit2gtk-4.1 dbus-1 x11)
cp -R /sdk/agent-graph-npm /tmp/npm
build() {
  npm --prefix desktop ci --ignore-scripts --offline --cache=/tmp/npm --no-fund --no-audit >/dev/null
  npm --prefix desktop run bundle >/dev/null
  if test "${AG_ISOLATION_PROBE-}" = 1; then sh scripts/offline/run.sh release; fi
}
for pass in cold warm; do
    start=$(date +%s)
    build >/tmp/build.log 2>&1
    if test -z "${AG_ISOLATION_PROBE-}"; then break; fi
    echo "Offline release $pass $(( $(date +%s) - start ))s"
done
trap - EXIT
if test "${AG_ISOLATION_PROBE-}" = 1; then
  # Match the exact public denial regression. libtest also exits zero on zero matches.
  cargo test --offline --locked -p agent-graph-service --test commands -- \
    --exact developer_compiles_tests_and_commits_privately_with_no_network_or_delivery_secrets >/tmp/denial 2>&1 || exit 78
  grep -q 'test result: ok. 1 passed; 0 failed; 0 ignored;' /tmp/denial || exit 78
  echo "PASS nested Developer denial"
  exec sh scripts/smoke.sh --isolation
fi
export AG_BUILD_RELEASE=1
exec node scripts/feature-tests.mjs --isolated
