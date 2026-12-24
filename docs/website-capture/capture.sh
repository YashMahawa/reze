#!/bin/sh
# Re-shoot the website and README pictures on the private agent desktop:
#   capture.sh PATH/TO/AppRun WORKDIR [desktop|readme|contrast|phone ...]   (default: all)
# Raw 3840x2160 PNGs (a 1920x1080 window at scale 2) land in WORKDIR/raw; then run export.sh.
set -eu
app=$1 work=$2 here=$(cd "$(dirname "$0")" && pwd); shift 2; parts=${*:-desktop readme contrast phone}
want() { case " $parts " in *" $1 "*) ;; *) return 1 ;; esac; }
d=caelestia-agent-desktop
notes="$work/Study notes"
rm -rf "$notes"; mkdir -p "$work/raw" "$notes/Signals"
cp -r "$here/android/." "$notes/"; rm -rf "$notes/Maths"; mkdir "$notes/Linear algebra"
cp "$here/android/Maths/Eigenvalues.md" "$notes/Linear algebra/"
cp -r "$here/figures" "$notes/Signals/"
cp "$here/fourier-series.md" "$notes/Signals/Fourier series.md"
cp "$here/diagram-theming.md" "$notes/Signals/Sampling.md"
cp "$here/diffraction.md" "$notes/Physics/Diffraction grating.md"; cp -r "$here/figures" "$notes/Physics/"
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
if want desktop; then
  for scheme in light dark; do
    start $scheme red "$damped" "$fourier"; shot read-$scheme
    $d move 1100 700 >/dev/null; $d scroll "${AGENT_SCROLL:-3}" >/dev/null; sleep 1.5; park; sleep 1; shot agent-$scheme
    $d move 1100 700 >/dev/null; $d scroll 30 >/dev/null; sleep 1.5; park; sleep 1; shot end-$scheme
    $d move 1100 700 >/dev/null; $d scroll -40 >/dev/null; sleep 1.5
    click 1806 83 2; shot export-$scheme; $d key escape >/dev/null; sleep 1
    click 276 83; park; sleep 2; shot split-$scheme
    click 117 83; park; sleep 1.5; shot source-$scheme
    click 41 83; park; sleep 1.5; click 1146 520 2; park; sleep 1.5; shot live-$scheme
    start $scheme red "$notes/Signals/Sampling.md"
    $d move 1100 700 >/dev/null; $d scroll 2 >/dev/null; sleep 1.5; park; sleep 1; shot sampling-$scheme
    for accent in red fuchsia marigold lazy-sunday; do
      start $scheme $accent "$fourier" "$damped"
      $d move 1100 700 >/dev/null; $d scroll "${THEME_SCROLL:-2}" >/dev/null; sleep 1.5; park; sleep 1; shot theme-$accent-$scheme
      click 1840 29 1.8; shot settings-$accent-$scheme
    done
  done
fi

# README: the first three pictures show one note in light, dark and black with the sidebar;
# every later one has the sidebar closed. The agent's edit is made live through the app's own
# agent interface.
if want readme; then
  extra=',"textSize":58'
  for scheme in light dark black; do start $scheme "${README_THEME:-red}" "$notes/Physics/Diffraction grating.md"; shot trio-$scheme; done
  extra= bar=
  start light red "$damped" "$fourier"; shot plain-read
  click 276 83; park; sleep 2; shot plain-split
  click 117 83; park; sleep 1.5; shot plain-source
  click 41 83; park; sleep 1.5; click 960 520 2; park; sleep 1.5; shot plain-live
  start light red "$fourier"; $d move 960 700 >/dev/null; $d scroll 30 >/dev/null; sleep 1.5; park; sleep 1; shot plain-end
  for accent in red fuchsia marigold lazy-sunday; do
    start light $accent "$fourier" "$damped"
    $d move 960 700 >/dev/null; $d scroll "${THEME_SCROLL:-2}" >/dev/null; sleep 1.5; park; sleep 1; shot plain-$accent
  done
  extra=',"agentAccess":true'; start light red "$damped" "$fourier"
  agent() { "$app" agent live --sessions-dir "$work/home/d/reze/agent-sessions" "$@"; }
  tab=$(agent list | python3 -c 'import json,sys; t=[t for t in json.load(sys.stdin)["result"]["tabs"] if t["active"]][0]; print(t["id"], t["revision"])')
  python3 - >"$work/edit.json" <<'P'
import json
old = "> [!note] Exam shortcut"
new = "> [!tip] Why every $a_k$ is zero for the square wave\n> The square wave is odd and $\\cos k\\omega_0 t$ is even, so their product is odd and integrates to zero over a period.\n\n"
print(json.dumps([{"type": "replace", "old": old, "new": new + old}]))
P
  $d move 1100 700 >/dev/null; $d scroll "${AGENT_SCROLL:-3}" >/dev/null; sleep 1.5
  agent patch "${tab% *}" --revision "${tab#* }" --operations-file "$work/edit.json"
  park; sleep 2.5; shot plain-edit
  cp "$here/fourier-series.md" "$fourier"
  bar=yes
fi
extra=

# One note with every kind of content, in the three reading themes.
if want contrast; then
  extra=',"textSize":58'
  for scheme in light dark black; do start $scheme red "$notes/Physics/Diffraction grating.md"; shot contrast-$scheme; done
fi

# Narrow windows, for phones: the whole window stays readable at 360 px.
if want phone; then
  msg 'output HEADLESS-1 mode --custom 1520x1720'; right=740 bar=
  for scheme in light dark black; do
    extra=',"textSize":58'; start $scheme red "$notes/Physics/Diffraction grating.md"; shot narrow-contrast-$scheme
    [ $scheme = black ] && continue
    # A touch wider (822 px): beside the formatting switch, 760 px clips the Split button.
    msg 'output HEADLESS-1 scale 1.85'; right=800
    for mode in read live source split; do
      extra=",\"gpuiMode\":\"$mode\""; start $scheme red "$fourier"
      [ $mode = live ] && { click 380 "${LIVE_Y:-500}" 2; park; sleep 1.5; }
      shot narrow-$mode-$scheme
    done
    msg 'output HEADLESS-1 scale 2'; right=740
    extra=; start $scheme red "$fourier"
    $d move 380 500 >/dev/null; $d scroll "${NARROW_AGENT_SCROLL:-3}" >/dev/null; sleep 1.5; park; sleep 1; shot narrow-agent-$scheme
    $d move 380 500 >/dev/null; $d scroll 30 >/dev/null; sleep 1.5; park; sleep 1; shot narrow-end-$scheme
    for accent in red fuchsia marigold lazy-sunday; do
      start $scheme $accent "$damped"
      $d move 380 500 >/dev/null; $d scroll "${THEME_SCROLL:-2}" >/dev/null; sleep 1.5; park; sleep 1; shot narrow-theme-$accent-$scheme
      click 680 29 1.8; park; sleep 1; shot narrow-settings-$accent-$scheme
    done
  done
fi
