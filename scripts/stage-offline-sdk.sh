#!/bin/sh
# Opt-in starter SDK. Copy only runtime files, never user config or caches.
set -eu
umask 077
sdk=${XDG_STATE_HOME:-$HOME/.local/state}/agent-graph/developer-sdk
mkdir -p "$(dirname "$sdk")"
mkdir "$sdk"
rust=$(rustc --print sysroot)
npm=$(dirname "$(dirname "$(realpath "$(command -v npm)")")")
# The public SDK wraps npm in /sdk/bin and keeps the CLI in /sdk/npm.
if [ "$npm" = /sdk ]; then npm=/sdk/npm; fi
test -f "$npm/bin/npm-cli.js"
mkdir -p "$sdk/bin" "$sdk/lib/rustlib"
cp "$rust/bin/cargo" "$rust/bin/rustc" "$sdk/bin/"
cp "$rust"/lib/*.so* "$sdk/lib/"
cp -R "$rust/lib/rustlib/x86_64-unknown-linux-gnu" "$sdk/lib/rustlib/"
cp -R "$npm" "$sdk/npm"
cp "$(command -v node)" "$sdk/bin/node"
printf '%s\n' '#!/bin/sh' 'exec /sdk/bin/node /sdk/npm/bin/npm-cli.js "$@"' >"$sdk/bin/npm"
chmod 700 "$sdk/bin/npm"
