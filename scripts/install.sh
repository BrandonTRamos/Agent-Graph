#!/bin/sh
# --stage installs the same files without contacting a running user manager.
set -eu
cd "$(dirname "$0")/.."
case "${1:-}" in
  ""|--stage|--ubuntu) ;;
  *) echo "Usage: scripts/install.sh [--stage|--ubuntu]" >&2; exit 2 ;;
esac
build="${CARGO_TARGET_DIR:-target}/release"
bin="$HOME/.local/bin"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
units="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
install -d "$bin" "$units" "$data/applications" "$data/icons/hicolor/128x128/apps"
if [ "${1:-}" = --ubuntu ]; then
  for name in agent-graph agent-graph-service agent-graph-mcp agent-graph-node; do
    path="/opt/agent-graph/$name"
    [ -x "$path" ] && [ ! -L "$path" ] && [ "$(stat -c %u:%a "$path")" = 0:755 ] || {
      echo "Missing verified Ubuntu runtime at $path" >&2
      exit 1
    }
  done
  for name in agent-graph agent-graph-service agent-graph-mcp agent-graph-node; do
    ln -sfnT "/opt/agent-graph/$name" "$bin/$name"
  done
  sed 's|%h/.local/bin/|/opt/agent-graph/|' packaging/agent-graph.service > "$units/agent-graph.service"
else
  runtime=$(command -v node)
  if [ "$("$runtime" --version)" != "v22.24.0" ]; then
    echo "Use Node 22.24.0 for the isolated TypeScript runtime." >&2
    exit 1
  fi
  install -m 755 "$runtime" "$bin/agent-graph-node"
  install -m 755 "$build/agent-graph" "$build/agent-graph-service" "$build/agent-graph-mcp" "$bin/"
  install -m 644 packaging/agent-graph.service "$units/"
fi
install -m 644 desktop/src-tauri/icons/icon.png "$data/icons/hicolor/128x128/apps/agent-graph.png"
launcher="$data/applications/agent-graph.desktop"
install -m 644 packaging/agent-graph.desktop "$launcher"
printf 'Exec="%s/agent-graph"\n' "$bin" >> "$launcher"
if [ "${1:-}" != "--stage" ]; then
  systemctl --user daemon-reload
  systemctl --user enable agent-graph.service
  systemctl --user restart agent-graph.service
fi
