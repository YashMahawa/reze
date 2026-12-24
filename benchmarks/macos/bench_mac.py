"""Reze vs Obsidian on macOS: same notes, both on a virtual monitor, fresh profiles.

Put in one folder (~/reze-bench): this file, vdisplay and wins (compiled), notes/,
Obsidian.app and "Reze Bench.app" (the release build, opening on the second
monitor when REZE_BENCH_DISPLAY is set). Start ./vdisplay, then
    python3 bench_mac.py <x of that display> --out results.json --commit HASH

Memory is phys_footprint (Activity Monitor's figure, graphics included). The
graphics part is read from footprint(1) (needs `sudo -n`): its IOSurface,
IOAccelerator and "(graphics)" categories. Scrolling and pixel-based "ready"
times need Accessibility and Screen Recording grants and are not measured."""
import ctypes, json, os, re, shutil, statistics, subprocess, sys, time
from pathlib import Path
B = Path.home() / "reze-bench"
libproc = ctypes.CDLL("/usr/lib/libproc.dylib")
APPS = ("reze", "obsidian")
NOTES = ("small.md", "medium.md", "large.md")
IDLE_S, SETTLE_S = 30, 10

class Usage(ctypes.Structure):
    _fields_ = [("uuid", ctypes.c_uint8 * 16)] + [(n, ctypes.c_uint64) for n in (
        "user", "system", "pkg_wkups", "int_wkups", "pageins", "wired", "rss", "footprint",
        "start", "exit", "cu", "cs", "cpw", "ciw", "cpi", "cel", "diskr", "diskw")] + [("pad", ctypes.c_uint64 * 20)]

def usage(pid):
    u = Usage()
    return u if libproc.proc_pid_rusage(pid, 2, ctypes.byref(u)) == 0 else None

def bundle(app):
    return str(B / ("Reze Bench.app" if app == "reze" else "Obsidian.app")) + "/"

def pids_of(marker):
    out = subprocess.run(["ps", "-axo", "pid=,command="], capture_output=True, text=True).stdout
    return [int(l.split()[0]) for l in out.splitlines() if marker in l and "bench_mac" not in l]

def windows():
    out = subprocess.run([str(B / "wins")], capture_output=True, text=True).stdout
    return [tuple(int(v) for v in l.split()) for l in out.splitlines()]

def totals(pids):
    us = [u for u in map(usage, pids) if u]
    # CPU times are mach units: 125/3 ns each on Apple chips.
    return (sum(u.footprint for u in us) / 1048576, sum(u.user + u.system for u in us) * 125 / 3 / 1e9,
            sum(u.pkg_wkups + u.int_wkups for u in us))

def breakdown(pids):
    """(total, graphics) MB from footprint(1), and the categories counted as graphics."""
    out = B / "work" / "footprint.json"
    args = ["sudo", "-n", "footprint", "-j", str(out)]
    for p in pids:
        args += ["-p", str(p)]
    if subprocess.run(args, capture_output=True).returncode != 0:
        return None
    report = json.loads(out.read_text())
    subprocess.run(["sudo", "-n", "rm", "-f", str(out)])
    unit = report.get("bytes per unit", 1)
    total = graphics = 0
    seen = {}
    for process in report["processes"]:
        total += process["footprint"] * unit
        for name, c in process["categories"].items():
            if re.search(r"IOSurface|IOAccelerator|graphics", name, re.I):
                size = (c.get("dirty", 0) + c.get("swapped", 0)) * unit
                graphics += size
                seen[name] = seen.get(name, 0) + size
    return total / 1048576, graphics / 1048576, {k: round(v / 1048576, 1) for k, v in seen.items() if v}

def busy_pct():
    """CPU used by everything but this script, percent of one core."""
    out = subprocess.run(["ps", "-A", "-o", "pid=,%cpu="], capture_output=True, text=True).stdout
    return sum(float(c) for p, c in (l.split() for l in out.splitlines()) if int(p) != os.getpid())

def no_blender():
    """A render would skew the figures (and ours would slow it): stop the session."""
    if subprocess.run(["pgrep", "-ix", "blender"], capture_output=True).returncode == 0:
        for app in APPS:
            stop(bundle(app))
        raise SystemExit("BLENDER is running: session stopped")

def wait_quiet():
    for _ in range(60):
        busy = busy_pct()
        if busy < 200:  # of 1200 % on 12 cores: ordinary background
            break
        print(f"  waiting: {busy:.0f}% of a core busy", flush=True)
        time.sleep(10)
    return round(busy)

def stop(marker):
    for _ in range(50):
        pids = pids_of(marker)
        if not pids:
            return
        for p in pids:
            try: os.kill(p, 15 if _ < 30 else 9)
            except ProcessLookupError: pass
        time.sleep(0.2)

def prepare(app, note, display_x):
    work = B / "work" / app
    shutil.rmtree(work, ignore_errors=True)
    vault = work / "notes"
    vault.mkdir(parents=True)
    shutil.copyfile(B / "notes" / note, vault / note)
    if (B / "notes" / "assets").is_dir():
        shutil.copytree(B / "notes" / "assets", vault / "assets")
    x, y = display_x + 240, 80
    if app == "reze":
        cfg = work / "config"; cfg.mkdir()
        # updateLastCheck: as if today's update check had already run.
        (cfg / "settings.json").write_text(json.dumps(
            {"gpuiMode": "read", "startup": "new", "updateLastCheck": int(time.time())}))
        return ["open", "-n", "-g", "-a", str(B / "Reze Bench.app"), "--env", f"REZE_CONFIG_DIR={cfg}",
                "--env", "REZE_BENCH_DISPLAY=1", "--env", "SUPERMD_NO_DESKTOP_INTEGRATION=1",
                "--args", str(vault / note)]
    data = work / "userdata"; data.mkdir()
    (vault / ".obsidian").mkdir()
    (data / "obsidian.json").write_text(json.dumps({"vaults": {"smdbench0000000": {
        "path": str(vault), "ts": int(time.time() * 1000), "open": True}}, "updateDisabled": True}))
    (data / "smdbench0000000.json").write_text(json.dumps(
        {"x": x, "y": y, "width": 1440, "height": 920, "isMaximized": False, "devTools": False, "zoom": 0}))
    (vault / ".obsidian" / "workspace.json").write_text(json.dumps({
        "main": {"id": "m", "type": "split", "direction": "vertical", "children": [{"id": "t", "type": "tabs",
            "children": [{"id": "l", "type": "leaf", "state": {"type": "markdown",
                "state": {"file": note, "mode": "preview", "source": False}}}]}]},
        "active": "l", "lastOpenFiles": [note]}))
    return ["open", "-n", "-g", "-a", str(B / "Obsidian.app"), "--args", f"--user-data-dir={data}"]

def run(app, note, display_x):
    marker = bundle(app)
    for other in APPS:
        stop(bundle(other))
    no_blender()
    busy = wait_quiet()
    command = prepare(app, note, display_x)
    start = time.monotonic()
    subprocess.run(command, check=True)
    shown = None
    while time.monotonic() - start < 40:
        own = set(pids_of(marker))
        found = [w for w in windows() if w[0] in own]
        if found:
            shown = (time.monotonic() - start, found[0]); break
        time.sleep(0.02)
    if not shown:
        stop(marker); raise SystemExit(f"{app}: no window")
    if shown[1][1] < display_x:
        stop(marker); raise SystemExit(f"{app}: window opened on the user's screen at {shown[1][1:]}")
    # Settled: the last 100 ms sample before 2 s with the app under 5 % of a core.
    last_busy, previous, before = time.monotonic(), totals(pids_of(marker))[1], time.monotonic()
    while time.monotonic() - last_busy < 2 and time.monotonic() - start < 30:
        time.sleep(0.1)
        cpu, now = totals(pids_of(marker))[1], time.monotonic()
        if (cpu - previous) / (now - before) > 0.05:
            last_busy = now
        previous, before = cpu, now
    settled = last_busy - start
    cpu_to_settle = totals(pids_of(marker))[1]
    time.sleep(SETTLE_S)
    pids = pids_of(marker)
    mem, cpu0, wk0 = totals(pids)
    t0 = time.monotonic(); time.sleep(IDLE_S)
    pids = pids_of(marker)
    mem, cpu1, wk1 = totals(pids)
    if not pids:
        return None  # the app exited while idle: the run is repeated and counted
    span = time.monotonic() - t0
    no_blender()  # a run it overlapped is not kept
    detail = breakdown(pids)
    result = {"window_s": round(shown[0], 3), "cpu_settled_s": round(settled, 2), "cpu_s_to_settle": round(cpu_to_settle, 2),
              "footprint_mb": round(mem, 1), "idle_cpu_pct": round((cpu1 - cpu0) / span * 100, 2),
              "wakeups_s": round((wk1 - wk0) / span, 1), "processes": len(pids), "window": shown[1][1:],
              "other_cpu_pct_before": busy}
    if detail:
        result.update(footprint_tool_mb=round(detail[0], 1), gpu_mb=round(detail[1], 1),
                      main_mb=round(detail[0] - detail[1], 1), gpu_categories=detail[2])
    stop(marker)
    return result

def measured(app, note, display_x):
    """One valid run, and how often the app had exited before it."""
    for exits in range(3):
        result = run(app, note, display_x)
        if result:
            return {**result, "app_exited_runs_before": exits}
        print(f"  {app} exited while idle on {note}; repeating", flush=True)
    raise SystemExit(f"{app} exited three times on {note}")

def option(name, default=""):
    return sys.argv[sys.argv.index(name) + 1] if name in sys.argv else default

def sh(*args):
    return subprocess.run(args, capture_output=True, text=True).stdout.strip()

display_x = int(sys.argv[1])
saved = Path(option("--out", str(B / "results" / time.strftime("%Y-%m-%d-%H%M-macos-vs-obsidian.json"))))
saved.parent.mkdir(exist_ok=True)
runs = int(option("--runs", "5"))
everything = {"machine": sh("sysctl", "-n", "hw.model", "machdep.cpu.brand_string", "hw.memsize").split("\n"),
              "macos": sh("sw_vers", "-productVersion"), "commit": option("--commit"),
              "versions": {a: sh("/usr/libexec/PlistBuddy", "-c", "Print CFBundleShortVersionString",
                                 bundle(a) + "Contents/Info.plist") for a in APPS},
              "settings": {"runs": runs, "idle_s": IDLE_S, "settle_s": SETTLE_S, "display": "1920x1080 virtual, 1x"},
              "started": time.strftime("%Y-%m-%dT%H:%M:%S%z"), "runs": []}
(B / "work").mkdir(exist_ok=True)
for note in option("--notes", ",".join(NOTES)).split(","):
    for app in APPS:
        run(app, note, display_x)  # warm-up
    for i in range(runs):
        for app in (APPS if i % 2 == 0 else APPS[::-1]):
            row = {"note": note, "app": app, **measured(app, note, display_x)}
            print(json.dumps(row), flush=True)
            everything["runs"].append(row)
            saved.write_text(json.dumps(everything, indent=1))
everything["finished"] = time.strftime("%Y-%m-%dT%H:%M:%S%z")
saved.write_text(json.dumps(everything, indent=1))
print("DONE")
