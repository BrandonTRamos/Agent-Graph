#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
sandbox=$(mktemp -d)
trap 'rm -rf "$sandbox"' EXIT
export HOME="$sandbox" XDG_RUNTIME_DIR="$sandbox" XDG_DATA_HOME="$sandbox/.local/share"
export XDG_STATE_HOME="$sandbox/.local/state" XDG_CONFIG_HOME="$sandbox/.config" XDG_CACHE_HOME="$sandbox/.cache"
export GDK_BACKEND=x11 GIO_USE_VFS=local GSETTINGS_BACKEND=memory
unset WAYLAND_DISPLAY XDG_CURRENT_DESKTOP DESKTOP_SESSION DBUS_SESSION_BUS_ADDRESS
case "${1-}" in --visual|--visual-proposals) export TZ=UTC LANG=C.UTF-8 LC_ALL=C.UTF-8 GDK_SCALE=1 GDK_DPI_SCALE=1 ;; esac
# Xvfb resets when its last client closes and can refuse the next launch.
display="-screen 0 1280x1024x24 -noreset"
if [ "${1-}" = "--benchmark" ]; then
  exec 8</usr/bin/Xvfb
  flock -xn 8 || { echo "Benchmark unavailable lock"; exit 78; }
  display="$display -dpi 96"
  export GDK_SCALE=1 GDK_DPI_SCALE=1
fi
xvfb-run -a -s "$display" dbus-run-session --config-file=scripts/test-bus.conf -- python3 -B scripts/smoke.py "$@"
