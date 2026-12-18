#!/bin/sh
set -eu
trap 'echo "SETUP Offline build failed"; exit 78' EXIT
export CARGO_TARGET_DIR=/tmp/target CARGO_HOME=/tmp/cargo CARGO_BUILD_JOBS=8
export PKG_CONFIG_LIBDIR=/sdk/pkgconfig CARGO_NET_OFFLINE=true npm_config_offline=true
export AGENT_GRAPH_QUALITY_SDK=/sdk CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
export RAYON_NUM_THREADS=4 GOMAXPROCS=4 MALLOC_ARENA_MAX=2
mkdir "$CARGO_HOME" /tmp/.X11-unix
cp /sdk/config.toml "$CARGO_HOME/"
cp -R /sdk/agent-graph-npm /tmp/npm
npm --prefix desktop ci --ignore-scripts --offline --cache=/tmp/npm --no-fund --no-audit >/dev/null
npm --prefix desktop run bundle >/dev/null
echo "Offline desktop bundled"
cargo build --release --offline --locked --workspace -q
cargo build --release --offline --locked -p agent-graph --features test-automation --bin agent-graph-test -q
echo "Offline release built"
trap - EXIT
if test -z "${AG_TEST_CONTEXT-}"; then
  exec sh scripts/smoke.sh --isolation
fi
exec node scripts/feature-tests.mjs
