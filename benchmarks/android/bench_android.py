#!/usr/bin/env python3
"""Reze vs Obsidian on one phone: cold start, memory, scroll CPU and frames.

Before running, open the same note in both apps, in their reading view, so each
restores it on launch. Usage:
ANDROID_SERIAL=... python3 bench_android.py [runs] [--out FILE] [--commit HASH]
One warm-up run per app is discarded. Obsidian's page lives in a separate WebView process, which is counted here."""
import json, os, re, statistics, subprocess, sys, tempfile, time
from pathlib import Path

SERIAL = os.environ["ANDROID_SERIAL"]
APPS = {"reze": "dev.agichaos.reze", "obsidian": "md.obsidian"}

def adb(*args, **kw):
    return subprocess.run(["adb", "-s", SERIAL, *args], capture_output=True, text=True, **kw).stdout

def sh(command):
    return adb("shell", command)

def processes():
    rows = [l.split(None, 1) for l in sh("ps -A -o PID,NAME").splitlines()[1:]]
    return {int(p): n.strip() for p, n in rows}

def pids(package, others):
    """The app's processes, plus WebView renderers that appeared with it."""
    return [p for p, n in processes().items()
            if n == package or n.startswith(package + ":") or ("sandboxed_process" in n and "webview" in n and p not in others)]

def memory_mb(ids):
    """(total PSS, its graphics part) from meminfo's App Summary, in MB."""
    total = graphics = 0
    for p in ids:
        report = sh(f"dumpsys meminfo {p}")
        found = re.search(r"TOTAL PSS:\s+(\d+)", report)
        total += int(found.group(1)) if found else 0
        found = re.search(r"^\s*Graphics:\s+(\d+)", report, re.M)
        graphics += int(found.group(1)) if found else 0
    return total / 1024, graphics / 1024

def switches(ids):
    out = sh("cat " + " ".join(f"/proc/{p}/task/*/status" for p in ids) + " 2>/dev/null")
    return sum(int(v) for v in re.findall(r"ctxt_switches:\s+(\d+)", out))

def size():
    w, h = map(int, re.findall(r"(\d+)x(\d+)", sh("wm size"))[-1])
    return w, h

def ticks(ids):
    total = 0
    for line in sh("cat " + " ".join(f"/proc/{p}/stat" for p in ids) + " 2>/dev/null").splitlines():
        fields = line.rsplit(")", 1)[1].split()
        total += int(fields[11]) + int(fields[12])
    return total

def focused(package):
    if package not in sh("dumpsys window 2>/dev/null | grep mCurrentFocus"):
        sys.exit(f"{package} is not in front; stopping")

def shown_after(video):
    """Seconds from the first screen change to the last large one, below the status bar."""
    log = subprocess.run(["ffmpeg", "-i", video, "-vf", "crop=iw:ih-140:0:140,scale=270:-1,select='gt(scene,0.004)',showinfo",
                          "-f", "null", "-"], capture_output=True, text=True).stderr
    times = [float(t) for t in re.findall(r"pts_time:([\d.]+)", log)]
    return round(times[-1] - times[0], 2) if times else None

def run(name, work):
    package = APPS[name]
    for other in APPS.values():
        sh(f"am force-stop {other}")
    sh("input keyevent HOME")
    time.sleep(4)
    others = {p for p, n in processes().items() if "sandboxed_process" in n}
    activity = sh(f"cmd package resolve-activity --brief -c android.intent.category.LAUNCHER {package}").split()[-1]
    record = subprocess.Popen(["adb", "-s", SERIAL, "shell", "screenrecord --time-limit 9 --bit-rate 8000000 /sdcard/bench.mp4"])
    time.sleep(1.5)
    started = sh(f"am start -W -n {activity}")
    record.wait()
    video = os.path.join(work, f"{name}.mp4")
    adb("pull", "/sdcard/bench.mp4", video)
    sh("rm /sdcard/bench.mp4")
    time.sleep(6)
    focused(package)
    own = pids(package, others)
    total, graphics = memory_mb(own)
    row = {"first_frame_ms": int(re.search(r"TotalTime: (\d+)", started).group(1)), "content_s": shown_after(video),
           "processes": len(own), "pss_mb": round(total), "graphics_mb": round(graphics, 1),
           "pss_without_graphics_mb": round(total - graphics)}
    c0, s0, t0 = ticks(own), switches(own), time.monotonic()
    time.sleep(30)
    span = time.monotonic() - t0
    row["idle_cpu_pct"] = round((ticks(own) - c0) / span, 2)
    row["idle_wakeups_s"] = round((switches(own) - s0) / span, 1)
    sh(f"dumpsys gfxinfo {package} reset")
    c0, t0 = ticks(own), time.monotonic()
    w, h = size()
    x, low, high = w // 2, h * 19 // 24, h * 7 // 24
    for start, end in ((low, high), (high, low)):
        for _ in range(6):
            focused(package)
            sh(f"input swipe {x} {start} {x} {end} 180; sleep 0.6; input swipe {x} {start} {x} {end} 180; sleep 0.6")
    own = pids(package, others)
    row["scroll_cpu_pct"] = round((ticks(own) - c0) / (time.monotonic() - t0), 1)
    gfx = sh(f"dumpsys gfxinfo {package}")
    for key, pattern in (("janky_pct", r"Janky frames: \d+ \(([\d.]+)%\)"), ("frame_p90_ms", r"90th percentile: (\d+)ms"),
                         ("frame_p99_ms", r"99th percentile: (\d+)ms"), ("frames", r"Total frames rendered: (\d+)")):
        found = re.search(pattern, gfx)
        row[key] = float(found.group(1)) if found else None
    total, graphics = memory_mb(own)
    row["pss_after_scroll_mb"] = round(total)
    row["graphics_after_scroll_mb"] = round(graphics, 1)
    return row

def option(name, default):
    return sys.argv[sys.argv.index(name) + 1] if name in sys.argv else default

def version(package):
    found = re.search(r"versionName=(\S+)", sh(f"dumpsys package {package}"))
    return found.group(1) if found else "unknown"

with tempfile.TemporaryDirectory() as work:
    runs = int(sys.argv[1]) if len(sys.argv) > 1 and sys.argv[1].isdigit() else 5
    saved = Path(option("--out", Path(__file__).resolve().parents[1] / "results"
                        / time.strftime("%Y-%m-%d-%H%M-android-vs-obsidian.json")))
    result = {"device": sh("getprop ro.product.model").strip(), "android": sh("getprop ro.build.version.release").strip(),
              "abi": sh("getprop ro.product.cpu.abi").strip(), "screen": "x".join(map(str, size())),
              "ram_kb": int(re.search(r"MemTotal:\s+(\d+)", sh("cat /proc/meminfo")).group(1)),
              "renderer": sh("dumpsys SurfaceFlinger | grep -m1 GLES").strip(),
              "versions": {name: version(package) for name, package in APPS.items()},
              "commit": option("--commit", ""), "runs": {name: [] for name in APPS}}
    for name in APPS:
        run(name, work)  # warm-up, discarded
    for i in range(runs):
        for name in (list(APPS) if i % 2 == 0 else list(APPS)[::-1]):
            result["runs"][name].append(run(name, work))
            print(name, json.dumps(result["runs"][name][-1]), flush=True)
            saved.write_text(json.dumps(result, indent=1))
    for name, rows in result["runs"].items():
        print("MEDIAN", name, json.dumps({k: statistics.median(x[k] for x in rows if x[k] is not None)
                                          for k in rows[0] if any(x[k] is not None for x in rows)}))
    sh("input keyevent HOME")
