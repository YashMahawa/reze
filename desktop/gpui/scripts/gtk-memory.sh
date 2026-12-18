#!/bin/sh
# Idle memory of the GTK app with the same note the GPUI smoke test opens,
# in Read and Live, for the comparison in CI.
#
#   xvfb-run -a dbus-run-session -- sh desktop/gpui/scripts/gtk-memory.sh target/release/reze target/release/smd-engine out-dir
set -eu
app=$(readlink -f "$1")
engine=$(readlink -f "$2")
out=$(mkdir -p "$3" && cd "$3" && pwd)
root=$(cd "$(dirname "$0")/../../.." && pwd)
seconds="${SMOKE_SECONDS:-14}"
note="$root/docs/assets/showcase/fourier-series.md"
: > "$out/gtk-memory.txt"
for mode in read live; do
    home=$(mktemp -d)
    mkdir -p "$home/.config/reze"
    printf '[Session]\nMode=%s\n' "$mode" > "$home/.config/reze/native-gtk.ini"
    HOME="$home" XDG_CONFIG_HOME="$home/.config" SUPERMD_ENGINE_PATH="$engine" "$app" "$note" > "$out/gtk-$mode.log" 2>&1 &
    pid=$!
    sleep "$seconds"
    if kill -0 "$pid" 2>/dev/null; then
        import -window root "$out/gtk-$mode.png" || true
        echo "gtk-$mode $(ps -o rss= -p "$pid" | tr -d ' ')" >> "$out/gtk-memory.txt"
        kill "$pid" || true
        wait "$pid" 2>/dev/null || true
    else
        echo "gtk-$mode exited early" >> "$out/gtk-memory.txt"
    fi
    rm -rf "$home"
done
cat "$out/gtk-memory.txt"
