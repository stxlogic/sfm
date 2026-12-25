#!/usr/bin/env bash
# Linux package acceptance. Each invocation has a fresh display, D-Bus, keyring and HOME.
set -euo pipefail
mode=${1:?choose security, prompt, speech, policy, automount or appimage}
base=$(mktemp -d)
cleanup() {
    for _ in {1..50}; do
        mountpoint -q "$base/runtime/gvfs" || break
        sleep .1
    done
    rm -rf --one-file-system "$base"
}
trap cleanup EXIT
if [[ $mode == policy ]]; then
    # Bundle benign policy checks separately. Never write probe assets into the app.
    mkdir "$base/target"
    cp -a --reflink=auto src-tauri/target/release "$base/target/"
    cp -r frontend "$base/"
    cp scripts/test-webkit-policy.js "$base/frontend/renderer/"
    sed -i '/<\/body>/i\        <script src="test-webkit-policy.js"></script>' "$base/frontend/renderer/index.html"
    CARGO_TARGET_DIR="$base/target" npm run build:linux -- --bundles deb --config "{\"build\":{\"frontendDist\":\"$base/frontend\"}}"
    package="$base/target/release/bundle/deb/$(basename "${2:?supply the original DEB path}")"
else
    package=${2:?supply the package path}
fi
if [[ $mode == appimage ]]; then
    package=$(realpath "$package")
    (cd "$base" && "$package" --appimage-extract >/dev/null)
else
    dpkg-deb -x "$package" "$base"
fi
export HOME=$base/home XDG_CONFIG_HOME=$base/config XDG_DATA_HOME=$base/data
export XDG_CACHE_HOME=$base/cache XDG_RUNTIME_DIR=$base/runtime XDG_STATE_HOME=$base/state
mkdir -m700 "$HOME" "$XDG_CONFIG_HOME" "$XDG_DATA_HOME" "$XDG_CACHE_HOME" "$XDG_RUNTIME_DIR" "$XDG_STATE_HOME"
unset DBUS_SESSION_BUS_ADDRESS WAYLAND_DISPLAY WAYLAND_SOCKET GNOME_KEYRING_CONTROL AT_SPI_BUS_ADDRESS
unset WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS WEBKIT_FORCE_SANDBOX PYTHONOPTIMIZE
export GTK_MODULES=gail:atk-bridge GTK_A11Y=atspi LANG=C.UTF-8 LC_ALL=C.UTF-8
script=$(realpath scripts/packaged-desktop.py)
cd "$base"
xvfb-run -a dbus-run-session -- python3 -u "$script" "$mode"
