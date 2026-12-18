#!/bin/sh
# Smoke test and screenshots for the GPUI app, as CI runs it on Linux
# (under Xvfb) and macOS: open a maths-heavy note in each mode and in the
# dark theme, check the app keeps running, save a screenshot of each and
# record its memory once idle.
#
#   sh desktop/gpui/scripts/smoke.sh path/to/reze out-dir
set -eu
app=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
out=$(mkdir -p "$2" && cd "$2" && pwd)
root=$(cd "$(dirname "$0")/../../.." && pwd)
seconds="${SMOKE_SECONDS:-14}"
note="$root/docs/assets/showcase/fourier-series.md"
folder="$root/docs/assets/showcase"
status=0

shot() {
    if [ "$(uname)" = Darwin ]; then
        screencapture -x "$1" || true
    else
        import -window root "$1" || true
    fi
}

rss_kb() {
    # Resident memory of the app, in KiB.
    ps -o rss= -p "$1" 2>/dev/null | tr -d ' ' || echo 0
}

run() {
    name=$1
    mode=$2
    scheme=$3
    config=$(mktemp -d "${TMPDIR:-/tmp}/reze-config.XXXXXX")
    printf '{"scheme":"%s","accent":"red"}' "$scheme" > "$config/native-gtk-theme.json"
    REZE_CONFIG_DIR="$config" REZE_MODE="$mode" "$app" "$note" "$folder" > "$out/$name.log" 2>&1 &
    pid=$!
    sleep "$seconds"
    if ! kill -0 "$pid" 2>/dev/null; then
        echo "::error::$name: the app exited early"
        cat "$out/$name.log"
        status=1
        return
    fi
    shot "$out/$name.png"
    echo "$name $(rss_kb "$pid")" >> "$out/memory.txt"
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
    if grep -q "panicked" "$out/$name.log"; then
        echo "::error::$name: panic"
        cat "$out/$name.log"
        status=1
    fi
    rm -rf "$config"
}

: > "$out/memory.txt"
run live-light live light
run source-light source light
run read-light read light
run split-light split light
run read-dark read dark
run live-dark live dark
echo "Idle memory (KiB):"
cat "$out/memory.txt"
exit $status
