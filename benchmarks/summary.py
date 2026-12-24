#!/usr/bin/env python3
"""results/DATE-<platform>.json -> results/summary-DATE.json and Markdown tables.

    python3 benchmarks/summary.py 2026-12-24

Every value is a median of the recorded runs. diff_pct is Reze against
Obsidian, (reze - obsidian) / obsidian * 100: negative means Reze is lower."""
import json
import statistics
import sys
from pathlib import Path

RESULTS = Path(__file__).resolve().parent / "results"
NOTES = ("small", "medium", "large")

# key in the raw runs -> (metric id, label, unit, scale)
LINUX = [("window_ms", "window_s", "Window shown", "s", 0.001), ("ready_ms", "ready_s", "Note fully drawn", "s", 0.001),
         ("pss_mb", "memory_mb", "Memory (PSS, without GPU)", "MB", 1), ("gpu_mb", "gpu_mb", "GPU memory", "MB", 1),
         ("idle_cpu_pct", "idle_cpu_pct", "Idle CPU", "%", 1), ("idle_wakeups_s", "idle_wakeups_s", "Idle wakeups", "/s", 1),
         ("scroll_cpu_pct", "scroll_cpu_pct", "CPU while scrolling", "%", 1),
         ("pss_after_scroll_mb", "memory_after_scroll_mb", "Memory after scrolling", "MB", 1),
         ("gpu_after_scroll_mb", "gpu_after_scroll_mb", "GPU memory after scrolling", "MB", 1)]
MAC = [("window_s", "window_s", "Window shown", "s", 1), ("cpu_settled_s", "cpu_settled_s", "CPU settled after launch", "s", 1),
       ("main_mb", "memory_mb", "Memory (footprint, without GPU)", "MB", 1), ("gpu_mb", "gpu_mb", "GPU memory", "MB", 1),
       ("idle_cpu_pct", "idle_cpu_pct", "Idle CPU", "%", 1), ("wakeups_s", "idle_wakeups_s", "Idle wakeups", "/s", 1)]
WINDOWS = [("window_ms", "window_s", "Window shown", "s", 0.001), ("ready_ms", "ready_s", "Note fully drawn", "s", 0.001),
           ("private_ws_mb", "memory_mb", "Memory (private working set)", "MB", 1),
           ("gpu_mb", "gpu_mb", "GPU memory", "MB", 1),
           ("scroll_gpu_pct", "scroll_gpu_pct", "GPU busy while scrolling", "%", 1),
           ("commit_mb", "commit_mb", "Committed memory", "MB", 1),
           ("idle_cpu_pct", "idle_cpu_pct", "Idle CPU", "%", 1), ("idle_wakeups_s", "idle_wakeups_s", "Idle wakeups", "/s", 1),
           ("scroll_cpu_pct", "scroll_cpu_pct", "CPU while scrolling", "%", 1),
           ("private_ws_after_scroll_mb", "memory_after_scroll_mb", "Memory after scrolling", "MB", 1)]
ANDROID = [("first_frame_ms", "first_frame_s", "First frame (cold start)", "s", 0.001),
           ("content_s", "ready_s", "Note on screen", "s", 1),
           ("pss_without_graphics_mb", "memory_mb", "Memory (PSS, without graphics)", "MB", 1),
           ("graphics_mb", "gpu_mb", "Graphics memory", "MB", 1),
           ("idle_cpu_pct", "idle_cpu_pct", "Idle CPU", "%", 1), ("idle_wakeups_s", "idle_wakeups_s", "Idle wakeups", "/s", 1),
           ("scroll_cpu_pct", "scroll_cpu_pct", "CPU while scrolling", "%", 1),
           ("janky_pct", "janky_pct", "Janky frames", "%", 1), ("frame_p90_ms", "frame_p90_ms", "Frame time, 90th percentile", "ms", 1),
           ("frame_p99_ms", "frame_p99_ms", "Frame time, 99th percentile", "ms", 1),
           ("pss_after_scroll_mb", "memory_after_scroll_total_mb", "Memory after scrolling (all)", "MB", 1)]


def median(rows, key, scale):
    values = [r[key] for r in rows if r.get(key) is not None]
    return round(statistics.median(values) * scale, 2) if values else None


def compare(reze_rows, obsidian_rows, table, scrolls=True):
    out = {}
    for key, metric, label, unit, scale in table:
        if not scrolls and "scroll" in metric:
            continue  # the small note fits on one screen: nothing to scroll
        a, b = median(reze_rows, key, scale), median(obsidian_rows, key, scale)
        if a is None and b is None:
            continue
        diff = round((a - b) / b * 100, 1) if a is not None and b else None
        out[metric] = {"label": label, "unit": unit, "reze": a, "obsidian": b, "diff_pct": diff,
                       "runs": [len(reze_rows), len(obsidian_rows)]}
    return out


def load(date, name):
    path = RESULTS / f"{date}-{name}.json"
    return json.loads(path.read_text()) if path.exists() else None


def main(date):
    platforms = {}
    if data := load(date, "linux"):
        rows = lambda note, app: data["results"][note][app]["runs"]
        for name, other in (("linux", "obsidian"), ("linux-obsidian-1.16.2", "obsidian_latest")):
            if other in data["results"]["small"]:
                platforms[name] = {"commit": data["commit"], "versions": {"reze": data["versions"]["supermd"],
                                   "obsidian": data["versions"][other]},
                                   "notes": {n: compare(rows(n, "supermd"), rows(n, other), LINUX, n != "small") for n in NOTES}}
    if data := load(date, "macos"):
        rows = lambda note, app: [r for r in data["runs"] if r["note"] == note + ".md" and r["app"] == app and not r.get("invalid")]
        platforms["macos"] = {"commit": data["commit"], "versions": data["versions"],
                              "notes": {n: compare(rows(n, "reze"), rows(n, "obsidian"), MAC, n != "small") for n in NOTES}}
    # ARM64 builds of both apps is the like-for-like pair. Releases of Reze are x64
    # only; that build, emulated, is reported apart ("x64_windows" is not a site id).
    for file, name in (("windows-arm64", "windows"), ("windows-x64", "x64_windows")):
        if data := load(date, file):
            rows = lambda note, app: data["results"][note][app]["runs"]
            platforms[name] = {"commit": data["commit"], "versions": data["versions"],
                               "notes": {n: compare(rows(n, "reze"), rows(n, "obsidian"), WINDOWS, n != "small") for n in data["results"]}}
    if data := load(date, "android"):
        platforms["android"] = {"commit": data["commit"], "versions": data["versions"],
                                "notes": {"large": compare(data["runs"]["reze"], data["runs"]["obsidian"], ANDROID)}}
    (RESULTS / f"summary-{date}.json").write_text(json.dumps(
        {"date": date, "diff_pct": "(reze - obsidian) / obsidian * 100; negative means Reze is lower",
         "platforms": platforms}, indent=1) + "\n")
    for name, platform in platforms.items():
        print(f"\n#### {name} (commit {platform['commit'][:8]})")
        for note, metrics in platform["notes"].items():
            print(f"\n**{note} note**\n\n| Measurement | Reze | Obsidian | Difference |\n|---|---:|---:|---:|")
            for m in metrics.values():
                show = lambda v: "n/a" if v is None else f"{v:g} {m['unit']}"
                diff = "" if m["diff_pct"] is None else f"{m['diff_pct']:+.0f} %"
                print(f"| {m['label']} | {show(m['reze'])} | {show(m['obsidian'])} | {diff} |")


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else "2026-12-24")
