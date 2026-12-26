# Reze vs Obsidian: how the numbers are measured

## Linux, 27 December 2026

The website's Linux figures: Reze at `659766e0` (1.0.1 plus the font and text
layout memory fix) against Obsidian 1.16.2 (official tarball), same laptop,
notes and method as below. Raw runs: `results/2026-12-27-linux.json`.

## Run of 24 December 2026

Linux, macOS and Windows (ARM64 virtual machine) are measured in full.
**Android was not measured in this run**, and neither was the released x64
Windows build. Do not read the 23 December files as final: they are shortened passes.

### Linux

- Reze 0.9.0-beta.1 (GPUI), commit `6a5ca0de`, built with the release
  pipeline's Linux builder image and script (`packaging/linux/gpui/build.sh`),
  cross-compiled from arm64; the binary from the release tarball.
- Obsidian 1.15.1 (Arch package, system Electron 43), and in the same
  alternation the official 1.16.2 tarball, the latest release that day.
- Intel i3-1315U, 16 GB, Intel UHD graphics, on mains, `performance` profile,
  headless Sway at 1920x1080. A game-streaming client and the desktop stayed
  open; a run started only once the machine was under 10 % busy.
- One warm-up, then five runs per app and note, order rotated. Medians. Raw
  runs: `results/2026-12-24-linux.json`; for the website:
  `results/summary-2026-12-24.json` (`python3 benchmarks/summary.py 2026-12-24`).
  Put a new summary on the website and in the main README with
  `python3 website/build-benchmarks.py benchmarks/results/summary-DATE.json`.
- Reze had a fresh settings folder in Read mode; Obsidian a fresh vault in
  Reading view with updates off.

Memory is PSS **without GPU memory**, then the GPU buffers (DRM fdinfo,
resident) as "+ GPU". The difference column compares main memory.

| Note | Measurement | Reze | Obsidian 1.15.1 | Obsidian 1.16.2 | Reze vs 1.15.1 |
|---|---|---:|---:|---:|---:|
| small | Memory (+ GPU) | 80 MB (+88) | 370 MB (+149) | 337 MB (+139) | -78 % |
| small | Window shown | 0.16 s | 0.57 s | 0.52 s | -72 % |
| small | Note fully drawn | 0.24 s | 1.08 s | 0.99 s | -78 % |
| small | CPU while idle | 0.0 % | 0.8 % | 0.6 % | -100 % |
| small | Idle wakeups | 0.0 /s | 22.2 /s | 23.3 /s | -100 % |
| medium | Memory (+ GPU) | 86 MB (+90) | 408 MB (+140) | 373 MB (+140) | -79 % |
| medium | Window shown | 0.20 s | 0.53 s | 0.51 s | -62 % |
| medium | Note fully drawn | 0.26 s | 1.22 s | 1.65 s | -79 % |
| medium | CPU while scrolling | 3.2 % | 49.3 % | 44.1 % | -94 % |
| medium | CPU while idle | 0.0 % | 0.9 % | 0.9 % | -100 % |
| medium | Idle wakeups | 0.0 /s | 26.4 /s | 29.6 /s | -100 % |
| large | Memory (+ GPU) | 116 MB (+90) | 458 MB (+136) | 421 MB (+140) | -75 % |
| large | Window shown | 0.22 s | 0.57 s | 0.53 s | -61 % |
| large | Note fully drawn | 0.32 s | 1.37 s | 4.01 s | -77 % |
| large | CPU while scrolling | 4.1 % | 59.9 % | 48.1 % | -93 % |
| large | CPU while idle | 0.0 % | 1.5 % | 1.3 % | -100 % |
| large | Idle wakeups | 0.0 /s | 29.7 /s | 29.1 /s | -100 % |

CPU is a percentage of one core. Read with care:

- **Scrolling is CPU only**, not frame rate. Obsidian animates each wheel step
  over several frames, so part of its higher CPU buys smoother motion. The
  small note fits on one screen and has no scroll figure.
- **Obsidian 1.16.2's late "fully drawn" on the large note** (4.0 s) is real:
  its text appears at about 1.2 s with the maths not yet typeset.
- GPU buffers shared between processes may be counted once per DRM client.
- The notes' front matter has an unquoted colon, which Obsidian shows as
  "Invalid properties". The notes were left unchanged to stay comparable.

### Against the old GTK app (7 and 8 December)

Same notes and laptop, PSS without GPU memory (the GTK run did not record it).

| Note | GTK | GPUI | Change |
|---|---:|---:|---:|
| small | 50 MB | 80 MB | +59 % (worse) |
| medium | 56 MB | 86 MB | +54 % (worse) |
| large | 73 MB | 116 MB | +58 % (worse) |

**Reze now holds more memory than the GTK app did**, on every note. RSS is
higher too (104/111/141 MB against 88/98/115 MB). Opening is faster (note fully
drawn in 0.24/0.26/0.32 s against 0.37/0.52/0.65 s), scrolling takes less CPU
(3.2 and 4.1 % on the medium and large notes against 7.4 and 8.7 %) and idle
wakeups fell from about 0.5 a second to none measured.

## macOS, 24 December

Reze commit `a1bb3b4d`, release profile, arm64, built on the Mac with
`gpui_platform/runtime_shaders` (it has no Xcode Metal compiler; releases are
built with precompiled shaders) and a benchmark-only patch that opens the
window on a second display. Obsidian 1.16.2. Mac mini, Apple M6, 24 GB, macOS
27.3, 1920x1080 virtual monitor at 1x, on mains. One warm-up, five runs per app
and note, alternating. Raw: `results/2026-12-24-macos.json`.

- Memory is `phys_footprint`; GPU memory is its IOSurface, IOAccelerator and
  "(graphics)" categories from `footprint(1)`, shown apart.
- "CPU settled" is when the app stopped using more than 5 % of a core for 2 s.
  "Note fully drawn" and scrolling need screen-recording and accessibility
  grants and were **not measured**.
- One Reze run on the medium note was left out: the app had exited before the
  end of the 30 s idle window. There was no crash report and the cause is
  unknown, so Reze has four runs there.
- The desktop and ordinary background services stayed on; other builds were
  held off by a lock.

#### Small note

| Measurement | Reze | Obsidian | Difference |
|---|---:|---:|---:|
| Window shown | 0.28 s | 0.41 s | -32 % |
| CPU settled after launch | 1.2 s | 1.32 s | -9 % |
| Memory (footprint, without GPU) | 30.5 MB | 169.9 MB | -82 % |
| GPU memory | 19.5 MB | 9.4 MB | +107 % |
| Idle CPU | 0.03 % | 1.05 % | -97 % |
| Idle wakeups | 1.2 /s | 3.5 /s | -66 % |

#### Medium note

| Measurement | Reze | Obsidian | Difference |
|---|---:|---:|---:|
| Window shown | 0.29 s | 0.44 s | -34 % |
| CPU settled after launch | 1.21 s | 1.33 s | -9 % |
| Memory (footprint, without GPU) | 38.25 MB | 220.8 MB | -83 % |
| GPU memory | 15.5 MB | 14.4 MB | +8 % |
| Idle CPU | 0.03 % | 1.22 % | -98 % |
| Idle wakeups | 1.3 /s | 3.7 /s | -65 % |

#### Large note

| Measurement | Reze | Obsidian | Difference |
|---|---:|---:|---:|
| Window shown | 0.27 s | 0.4 s | -32 % |
| CPU settled after launch | 1.19 s | 1.88 s | -37 % |
| Memory (footprint, without GPU) | 75.1 MB | 287.6 MB | -74 % |
| GPU memory | 15.8 MB | 15.1 MB | +5 % |
| Idle CPU | 0.03 % | 1.46 % | -98 % |
| Idle wakeups | 1.2 /s | 4.1 /s | -71 % |

## Windows, 24 December (virtual machine, ARM64)

Windows 11 Pro 26100 on the Mac mini in UTM: 6 cores, 6 GB, a virtual GPU
passed through to the host (`viogpu3d`, "Red Hat VirtIO GPU 3D controller"),
1920x1080 at 125 % scaling, 60 Hz, both apps maximized. Figures from a VM should
not be compared with a real PC.

- Reze 1.0.0, commit `4e6ae936`, `cargo build --locked --release` for ARM64.
  It was built in the same disk image booted without a GPU and with 12 GB,
  because fat LTO ran out of memory at 6 GB. **Releases of Reze for Windows are
  x64 only**; that build has not been measured.
- Obsidian 1.16.2 from the official installer.
- One warm-up, five runs per app and note, alternating. Raw:
  `results/2026-12-24-windows-arm64.json`.
- Memory is private working set summed over the app's processes. GPU memory is
  Windows' "GPU Process Memory" counters (dedicated plus shared), listed apart.
- This replaces an earlier run of the same day without a GPU at 800x600 (in the
  git history), where Reze's scrolling CPU was far higher than here.

#### Small note

| Measurement | Reze | Obsidian | Difference |
|---|---:|---:|---:|
| Window shown | 0.22 s | 0.37 s | -40 % |
| Note fully drawn | 1.1 s | 1.28 s | -14 % |
| Memory (private working set) | 16.9 MB | 142.3 MB | -88 % |
| GPU memory | 23.7 MB | 34.8 MB | -32 % |
| Committed memory | 42.8 MB | 261.7 MB | -84 % |
| Idle CPU | 0.16 % | 1.35 % | -88 % |
| Idle wakeups | 9.5 /s | 74.3 /s | -87 % |

#### Medium note

| Measurement | Reze | Obsidian | Difference |
|---|---:|---:|---:|
| Window shown | 0.21 s | 0.37 s | -43 % |
| Note fully drawn | 1.1 s | 1.28 s | -14 % |
| Memory (private working set) | 23.7 MB | 192.6 MB | -88 % |
| GPU memory | 23.7 MB | 34.8 MB | -32 % |
| GPU busy while scrolling | 1 % | 1.6 % | -38 % |
| Committed memory | 49.7 MB | 314.5 MB | -84 % |
| Idle CPU | 0.1 % | 1.55 % | -94 % |
| Idle wakeups | 9.7 /s | 51.2 /s | -81 % |
| CPU while scrolling | 10.9 % | 41.5 % | -74 % |
| Memory after scrolling | 34.8 MB | 209.5 MB | -83 % |

#### Large note

| Measurement | Reze | Obsidian | Difference |
|---|---:|---:|---:|
| Window shown | 0.22 s | 0.37 s | -40 % |
| Note fully drawn | 1.14 s | 2.42 s | -53 % |
| Memory (private working set) | 52.2 MB | 281.2 MB | -81 % |
| GPU memory | 23.7 MB | 15.8 MB | +50 % |
| GPU busy while scrolling | 0.9 % | 1.7 % | -47 % |
| Committed memory | 79.4 MB | 403.5 MB | -80 % |
| Idle CPU | 0.1 % | 1.61 % | -94 % |
| Idle wakeups | 9.7 /s | 102.9 /s | -91 % |
| CPU while scrolling | 11.7 % | 43.8 % | -73 % |
| Memory after scrolling | 64.5 MB | 305.8 MB | -79 % |

**Where Reze is worse here:** on the large note Reze used more graphics memory
(23.7 MB against 15.8 MB). The two apps do not scroll the same distance per
wheel step (see `scroll_changed_frac` in the raw file).

## Earlier run: the GTK app (7 and 8 December)

> **Published run: 7–8 December 2026** (the app was then named Super MD). Reze for Linux built from commit
> `adf2b986` against Obsidian 1.15.1. Medians of five runs per app and note;
> every run is in [`results/`](results/).

The comparison answers four questions about a note-taking app you keep open all
day: how much memory it holds, how long a large note takes to become readable,
how hard it works while you scroll, and how quiet it is while you read.

## What is compared

| | Reze | Obsidian |
|---|---|---|
| Build | Linux GTK4 app, commit `adf2b986` (`--version` prints `0.7.0-beta.3+fcd8ab0b`, the last release stamp) | 1.15.1, Arch `obsidian` 1.15.1-1 on system Electron 43.8.9 |
| Profile | empty, isolated `XDG_*` directories | empty, isolated `XDG_*` directories, a fresh vault, updates off |
| Note view | Read mode (set in its settings file before each start) | Reading view (`--obsidian-mode source` measures the editor instead) |
| Plugins | none exist | none (a fresh vault has no community plugins) |

Both apps open the **same files**. The notes are generated, not personal:

```sh
python3 benchmarks/make_notes.py notes/
```

| Note | Size | Contents |
|---|---|---|
| `small.md` | 0.1 KB | a heading, inline and display maths, a list |
| `medium.md` | 35 KB | 16 display equations, tables, code, SVG figures |
| `large.md` | 241 KB | 120 display equations, 80 tables, about 60 code blocks, 20 SVG diagrams, a Mermaid flowchart |

The generator is deterministic (fixed seed) and prints a SHA-256 for each note,
so you can check you are measuring the same text.

## Method

`run_bench.py` runs every measurement on a **headless Wayland compositor**
(Sway with `WLR_BACKENDS=headless`), never on a real display. That keeps other
windows, notifications and the person at the keyboard out of the numbers. It
refuses to start unless every output is headless.

For each app, note and run:

1. Delete the app's session and recent-files state, so it cannot restore the
   previous run's tabs.
2. Start the app with the note under a fresh `dbus-run-session`, on an empty
   workspace, and capture the screen with `grim` as fast as it allows.
3. Record:
   - **window_ms**: spawn until the compositor maps the app's first window.
   - **first_paint_ms**: spawn until the first frame that differs from the empty
     workspace in at least 1 % of pixels.
   - **ready_ms** ("open a large note"): spawn until the last frame that still
     changed (0.2 % of pixels) before the screen stayed still for 3 s. This is
     "visually complete": the note is laid out and its maths and images are drawn.
4. Wait 10 s, then measure for 30 s with nothing happening:
   - **idle_cpu_pct**: CPU time (user + system) of every app process, as a
     percentage of one core.
   - **idle_wakeups_s**: voluntary plus involuntary context switches per second,
     summed per thread over every app process. Threads that exit mid-window are
     counted up to their exit.
   - **rss_mb** and **pss_mb**: summed from `/proc/PID/smaps_rollup` over every
     app process. For Obsidian that includes the Electron main, renderer, GPU,
     network and utility processes. **PSS** (proportional set size) splits shared
     pages between the processes that share them, so it is the fairer memory
     figure; RSS counts shared libraries in full for each process.
5. Move the pointer over the note and scroll down one wheel notch ten times a
   second for 10 s:
   - **scroll_cpu_pct**: CPU of every app process while scrolling.
   - **rss_after_scroll_mb**, **pss_after_scroll_mb**.
6. Close the app and its session.

**Which processes count.** A process belongs to the app when it descends from
the launched process, or carries the run's environment tag. Chromium rewrites
its own `/proc/PID/environ`, so the process tree is what finds Electron's
helpers. Session plumbing started by `dbus-run-session` (D-Bus, AT-SPI,
`xdg-desktop-portal`, gvfs, dconf) is identical for both apps; it is reported
separately as `helper_*` and left out of both apps' totals.

**Invalid runs are repeated, not kept.** A run is thrown away and repeated (up
to three times) if the workspace stops being visible, a window that does not
belong to the app appears on it, or a note longer than one screen did not move
when scrolled.

**Order and repetitions.** One warm-up run per app is discarded, so both apps
start with a warm disk cache. Then five runs per note, alternating which app
goes first. The tables report the **median**; `results.json` keeps every run.

## Hardware and software of the published run

| | |
|---|---|
| CPU | Intel Core i3-1315U (2 performance + 4 efficient cores, 8 threads) |
| Memory | 16 GB (15.6 GiB usable) |
| Graphics | Intel UHD Graphics (Raptor Lake-P, Xe), Sway's GLES2 renderer |
| System | Arch Linux, kernel 7.4 |
| Reze | commit `adf2b986` (0.7.0 beta) |
| Obsidian | 1.15.1 (Electron 43.8.9) |

Both apps run full-screen on the same 1920×1080 headless output at scale 1.
The laptop was on mains power with the `performance` power profile. Other
desktop apps were open but idle (1-minute load about 0.5–1.0 before each pass).

## Results

Medians of five runs. "Note fully drawn" and "first paint" are measured from
launching the app with the note.

<!-- bench:md -->
#### Small note (0.1 KB)

| Measurement | Reze | Obsidian | |
|---|---:|---:|---|
| Memory (PSS) | 50 MB | 402 MB | Reze 8.1× lower |
| Note fully drawn | 0.37 s | 1.07 s | Reze 2.9× faster |
| First paint | 0.37 s | 0.72 s | Reze 1.9× faster |
| CPU while scrolling | 2.1 % | 1.7 % | Obsidian 1.2× lower |
| CPU while idle | 0.0 % | 0.6 % | Reze lower |
| Idle wakeups | 0.4 /s | 21.0 /s | Reze 52.5× lower |
| Memory (RSS) | 88 MB | 887 MB | Reze 10.1× lower |

#### Medium note (35 KB)

| Measurement | Reze | Obsidian | |
|---|---:|---:|---|
| Memory (PSS) | 56 MB | 413 MB | Reze 7.4× lower |
| Note fully drawn | 0.52 s | 1.30 s | Reze 2.5× faster |
| First paint | 0.46 s | 0.70 s | Reze 1.5× faster |
| CPU while scrolling | 7.4 % | 52.3 % | Reze 7.1× lower |
| CPU while idle | 0.0 % | 0.9 % | Reze lower |
| Idle wakeups | 0.5 /s | 26.8 /s | Reze 53.6× lower |
| Memory (RSS) | 98 MB | 923 MB | Reze 9.4× lower |

#### Large note (241 KB)

| Measurement | Reze | Obsidian | |
|---|---:|---:|---|
| Memory (PSS) | 73 MB | 462 MB | Reze 6.3× lower |
| Note fully drawn | 0.65 s | 1.38 s | Reze 2.1× faster |
| First paint | 0.58 s | 0.80 s | Reze 1.4× faster |
| CPU while scrolling | 8.7 % | 50.6 % | Reze 5.8× lower |
| CPU while idle | 0.0 % | 1.2 % | Reze lower |
| Idle wakeups | 0.5 /s | 25.7 /s | Reze 51.4× lower |
| Memory (RSS) | 115 MB | 973 MB | Reze 8.4× lower |
<!-- /bench:md -->

**What this shows.** With the same note open, Reze uses about a sixth to an
eighth of Obsidian's memory (PSS), draws the note in about half the time, and
uses five to seven times less CPU while scrolling. Idle, it wakes up about once
every two seconds; Obsidian wakes about 25 times a second.

**Where Obsidian wins or ties.** On the small note, Obsidian used slightly less
CPU while scrolling (1.7 % against 2.1 %). That note fits on one screen, so
neither app had anything to scroll and the figure is noise. Everywhere else
Reze is ahead. Reze's memory grows faster with note size in relative
terms (50 → 73 MB from the small to the large note, Obsidian 402 → 462 MB),
though less in absolute terms.

**How the published numbers were assembled.** The first pass ran all three
notes on 7 December. A compile job from another process started while that
pass was on the large note, so its medium and large runs were discarded to be safe. Both
notes were rerun on 8 December with every run timestamped and the load average
recorded (`started_at`, `load1_end`). During that rerun the 1-minute load stayed
under 1.0 most of the time and briefly reached 1.9. That gave one slower run for
each app, which the median ignores. The small-note figures come from the first
pass, which finished before the compile started. Both raw files are in
[`results/`](results/), and `summarise.py` builds every table on the website and
in the READMEs from them:

```sh
python3 benchmarks/summarise.py benchmarks/results/2026-12-07-pass1.json \
    --merge benchmarks/results/2026-12-08-pass2-medium-large.json --commit adf2b986
```

## Run it yourself

You need: Sway, `grim`, Python 3.11+ with NumPy, `dbus-run-session`, and the two
apps installed. Nothing touches your own Obsidian vault or settings.

```sh
# 1. Generate the notes
python3 benchmarks/make_notes.py notes/

# 2. Start a headless Sway in the background (one virtual 1920x1080 output)
export WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1
sway -c /dev/null -d 2> sway.log &
sleep 2
export SWAYSOCK=$(ls -t "$XDG_RUNTIME_DIR"/sway-ipc.*.sock | head -1)
export WAYLAND_DISPLAY=$(ls -t "$XDG_RUNTIME_DIR" | grep -m1 '^wayland-[0-9]*$')
swaymsg output HEADLESS-1 resolution 1920x1080

# 3. Run (about 25 minutes for three notes, five runs each)
REZE_BENCH_HEADLESS_SWAY=1 python3 benchmarks/run_bench.py \
    --note small=notes/small.md --note medium=notes/medium.md \
    --note large=notes/large.md --runs 5 \
    --reze /usr/bin/reze --obsidian /usr/bin/obsidian \
    --out results.json
```

Useful options: `--apps reze` to measure one app, `--obsidian-mode source`
for Obsidian's editor, `--shots DIR` to save one screenshot per app and note so
you can check what was on screen, and `BENCH_IDLE_S` / `BENCH_SCROLL_S` to
change the windows. In plain-Sway mode the wheel is sent with
`swaymsg seat - cursor press button5`.

### Reading `results.json`

```text
{
  "system":   { CPU, memory, kernel, compositor },
  "versions": { "reze": "...", "obsidian": "..." },
  "settings": { runs, idle_s, scroll_s, settle_s, scroll_hz, change_frac, paint_frac, obsidian_mode },
  "started", "finished",
  "results": {
    "large": {
      "reze":  { "median": { ready_ms, pss_mb, ... }, "runs": [ every run, with its process list ] },
      "obsidian": { ... }
    }
  }
}
```

## Known limits

- **One laptop, one GPU and one compositor.** Absolute numbers will differ on
  your machine; the ratio between the apps is the more useful figure.
- **Scrolling is measured as CPU, not frame rate.** The script checks that the
  note moved but does not count dropped frames.
- **Coarse timing.** Screen capture runs about every 150 ms, so first paint and
  "fully drawn" times are accurate to roughly that interval. "Fully drawn" is
  measured from pixels, so a blinking caret or an animation can delay it. Both
  apps open the note in a read-only view to avoid the caret.
- **Fresh profiles.** Each app starts with an empty profile and a one-note
  folder. A large vault or many plugins will make Obsidian start slower.
- **Features are not compared.** Obsidian can do things Reze cannot
  (plugins, graph view, sync). This compares the cost of reading and scrolling
  a note.
- **Who wrote it.** The benchmark is written by the Reze author. The
  script, the notes and every raw run are public so that anyone can check or
  rerun it.

## Scripts for each platform

The published figures above are from the old GTK app on Linux. The scripts below
measure the current apps.

- **Linux**: `run_bench.py` (above). Build the scroll helper once with
  `sh benchmarks/linux/build-wheel.sh`, and pass the GPUI binary as `--reze`.
  It also prints `BENCH_GPU` lines with graphics memory, which PSS leaves out.
- **macOS**: `macos/bench_mac.py`, with `vdisplay.m` (a temporary virtual
  monitor, so your screen stays free) and `wins.m`. Put them in `~/reze-bench/`
  with `notes/`, `Obsidian.app` and `Reze Bench.app`, a copy of Reze that opens
  on the second monitor when `REZE_BENCH_DISPLAY` is set. Compile each helper with
  `clang -fobjc-arc -framework Cocoa NAME.m -o NAME`, start `./vdisplay`, then run
  `python3 bench_mac.py <x of that display>`. Memory is `phys_footprint`, which
  includes graphics memory, so do not compare it with Linux PSS.
- **Android**: `android/bench_android.py` (Reze against Obsidian: cold start,
  memory, scroll CPU and frames) and `android/measure.sh` (Reze in each mode).
- **Windows**: `windows/bench_windows.ps1`, run inside the signed-in session.
  Run in a QEMU VM for the 24 December figures.

The 24 December changes to `bench_android.py` (graphics memory, wakeups,
warm-up) are untested.

## Saved results

`results/` holds one file per run: date, platform, machine and build inside.
The macOS, Android and Linux scripts write their own; add new files, never
overwrite old ones. Windows will follow with its first run.
