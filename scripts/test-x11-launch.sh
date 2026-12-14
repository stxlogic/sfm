#!/usr/bin/env bash
# A direct launch must override an inherited native Wayland backend.
set -eu
profile=$(mktemp -d)
trap 'rm -rf "$profile"' EXIT
export HOME="$profile" XDG_CONFIG_HOME="$profile/config" XDG_DATA_HOME="$profile/data"
export XDG_CACHE_HOME="$profile/cache" XDG_RUNTIME_DIR="$profile/runtime" XDG_STATE_HOME="$profile/state"
mkdir -m 700 "$XDG_RUNTIME_DIR"
xvfb-run -a dbus-run-session -- bash -eu -c '
    GDK_BACKEND=wayland WAYLAND_DISPLAY=unavailable "$1" &
    pid=$!
    trap "kill $pid 2>/dev/null || true" EXIT
    timeout 20 xdotool search --sync --onlyvisible --pid "$pid" --name ".+"
' bash "${1:-src-tauri/target/debug/sfm}"
