#!/bin/sh
# Re-shoot the website and README pictures on the private agent desktop:
#   capture.sh PATH/TO/AppRun WORKDIR
# Raw 3840x2160 PNGs (a 1920x1080 window at scale 2) land in WORKDIR/raw; then run export.sh.
set -eu
app=$1 work=$2 here=$(cd "$(dirname "$0")" && pwd)
d=caelestia-agent-desktop
notes="$work/Study notes"
rm -rf "$notes" "$work/raw"; mkdir -p "$work/raw" "$notes/Signals"
cp -r "$here/android/." "$notes/"; rm -rf "$notes/Maths"; mkdir "$notes/Linear algebra"
cp "$here/android/Maths/Eigenvalues.md" "$notes/Linear algebra/"
cp -r "$here/figures" "$notes/Signals/"
cp "$here/fourier-series.md" "$notes/Signals/Fourier series.md"
cp "$here/diagram-theming.md" "$notes/Signals/Sampling.md"
cp "$here/signals-showcase.md" "$notes/Signals/Signals in one page.md"

msg() { $d exec -- swaymsg "$@" >/dev/null; }
quit() { msg '[app_id="dev.agichaos.Reze"] kill' || true; sleep 1; }
start() { # scheme accent notes...
  quit; rm -rf "$work/home"; mkdir -p "$work/home/reze"
  printf '{"scheme":"%s","accent":"%s","fullscreen":"system","textSize":70,"readingWidth":78%s}' "$1" "$2" "${extra:-}" >"$work/home/reze/native-gtk-theme.json"; shift 2
  $d key shift >/dev/null
  $d launch -- env REZE_CONFIG_DIR="$work/home/reze" XDG_CONFIG_HOME="$work/home/c" XDG_DATA_HOME="$work/home/d" XDG_STATE_HOME="$work/home/s" XDG_CACHE_HOME="$work/home/k" "$app" "$notes" "$@" >/dev/null
  sleep 4
  msg '[app_id="dev.agichaos.Reze"] border none; gaps outer current set 0; gaps inner current set 0'
  sleep 1; [ -n "${bar-yes}" ] && $d click 32 29 >/dev/null; sleep 1; park; sleep 1.5
}
park() { $d move "${right:-1870}" 600 >/dev/null; }
click() { $d click "$1" "$2" >/dev/null; sleep "${3:-1.2}"; }
shot() { $d screenshot "$work/raw/$1.png" >/dev/null; }

msg 'output HEADLESS-1 mode --custom 3840x2160'; msg 'output HEADLESS-1 scale 2'
trap 'quit; msg "output HEADLESS-1 scale 1"; msg "output HEADLESS-1 mode --custom 1920x1080"' EXIT
fourier="$notes/Signals/Fourier series.md" damped="$notes/Physics/Damped oscillations.md"
for scheme in light dark; do
  start $scheme red "$damped" "$fourier"; shot read-$scheme
  $d move 1100 700 >/dev/null; $d scroll "${AGENT_SCROLL:-3}" >/dev/null; sleep 1.5; park; sleep 1; shot agent-$scheme
  $d move 1100 700 >/dev/null; $d scroll 30 >/dev/null; sleep 1.5; park; sleep 1; shot end-$scheme
  $d move 1100 700 >/dev/null; $d scroll -40 >/dev/null; sleep 1.5
  click 1806 83 2; shot export-$scheme; $d key escape >/dev/null; sleep 1
  click 276 83; park; sleep 2; shot split-$scheme
  click 117 83; park; sleep 1.5; shot source-$scheme
  click 41 83; park; sleep 1.5; click 1146 520 2; park; sleep 1.5; shot live-$scheme
  start $scheme red "$notes/Signals/Sampling.md"; shot sampling-$scheme
  for accent in red fuchsia marigold; do
    start $scheme $accent "$fourier" "$damped"; shot theme-$accent-$scheme
    click 1840 29 1.8; shot settings-$accent-$scheme
  done
done

# An agent's edit, made live in the open note through the app's own agent interface.
extra=',"agentAccess":true'; start light red "$damped" "$fourier"
agent() { "$app" agent live --sessions-dir "$work/home/d/SuperMD/super-md/qt-studio/agent-sessions" "$@"; }
tab=$(agent list | python3 -c 'import json,sys; t=[t for t in json.load(sys.stdin)["result"]["tabs"] if t["active"]][0]; print(t["id"], t["revision"])')
python3 - >"$work/edit.json" <<'P'
import json
old = "> [!note] Exam shortcut"
new = "> [!tip] Why every $a_k$ is zero for the square wave\n> The square wave is odd and $\\cos k\\omega_0 t$ is even, so their product is odd and integrates to zero over a period.\n\n"
print(json.dumps([{"type": "replace", "old": old, "new": new + old}]))
P
$d move 1100 700 >/dev/null; $d scroll "${AGENT_SCROLL:-3}" >/dev/null; sleep 1.5
agent patch "${tab% *}" --revision "${tab#* }" --operations-file "$work/edit.json"
park; sleep 2.5; shot edit-light
cp "$here/fourier-series.md" "$fourier"

# The same note in a narrow window, for phones: the whole window stays readable at 360 px.
extra=
msg 'output HEADLESS-1 mode --custom 1520x1720'; right=740 bar=
for scheme in light dark; do
  for mode in read live source split; do
    extra=",\"gpuiMode\":\"$mode\""; start $scheme red "$fourier"
    [ $mode = live ] && { click 380 "${LIVE_Y:-500}" 2; park; sleep 1.5; }
    shot narrow-$mode-$scheme
  done
done
