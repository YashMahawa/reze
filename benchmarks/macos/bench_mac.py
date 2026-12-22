"""Reze vs Obsidian on macOS: same notes, both on a virtual monitor, fresh profiles.
Memory is phys_footprint (what Activity Monitor shows; it includes graphics memory)."""
import ctypes, json, os, shutil, statistics, subprocess, sys, time
from pathlib import Path
B = Path.home() / "reze-bench"
libproc = ctypes.CDLL("/usr/lib/libproc.dylib")

class Usage(ctypes.Structure):
    _fields_ = [("uuid", ctypes.c_uint8 * 16)] + [(n, ctypes.c_uint64) for n in (
        "user", "system", "pkg_wkups", "int_wkups", "pageins", "wired", "rss", "footprint",
        "start", "exit", "cu", "cs", "cpw", "ciw", "cpi", "cel", "diskr", "diskw")] + [("pad", ctypes.c_uint64 * 20)]

def usage(pid):
    u = Usage()
    return u if libproc.proc_pid_rusage(pid, 2, ctypes.byref(u)) == 0 else None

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
        (cfg / "settings.json").write_text(json.dumps({"gpuiMode": "read", "startup": "blank"}))
        return ["open", "-n", "-g", "-a", str(B / "Reze Bench.app"), "--env", f"REZE_CONFIG_DIR={cfg}",
                "--env", "REZE_BENCH_DISPLAY=1", "--args", str(vault / note)]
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
    marker = str(B / ("Reze Bench.app" if app == "reze" else "Obsidian.app")) + "/"
    stop(marker)
    command = prepare(app, note, display_x)
    start = time.monotonic()
    subprocess.run(command, check=True)
    shown = None
    while time.monotonic() - start < 40:
        own = set(pids_of(marker))
        found = [w for w in windows() if w[0] in own]
        if found:
            shown = (time.monotonic() - start, found[0]); break
        time.sleep(0.05)
    if not shown:
        stop(marker); raise SystemExit(f"{app}: no window")
    if shown[1][1] < display_x:
        stop(marker); raise SystemExit(f"{app}: window opened on the user's screen at {shown[1][1:]}")
    time.sleep(12)
    pids = pids_of(marker)
    mem, cpu0, wk0 = totals(pids)
    t0 = time.monotonic(); time.sleep(15)
    mem2, cpu1, wk1 = totals(pids_of(marker))
    span = time.monotonic() - t0
    result = {"window_s": round(shown[0], 2), "footprint_mb": round(mem2), "idle_cpu_pct": round((cpu1 - cpu0) / span * 100, 2),
              "wakeups_s": round((wk1 - wk0) / span, 1), "processes": len(pids), "window": shown[1][1:]}
    stop(marker)
    return result

display_x = int(sys.argv[1])
saved = B / "results" / time.strftime("%Y-%m-%d-%H%M-macos-vs-obsidian.json")
saved.parent.mkdir(exist_ok=True)
everything = {"machine": subprocess.run(["sysctl", "-n", "hw.model", "machdep.cpu.brand_string", "hw.memsize"],
              capture_output=True, text=True).stdout.split("\n"), "runs": []}
for note in ("small.md", "large.md"):
    for app in ("reze", "obsidian"):
        run(app, note, display_x)  # warm-up
    rows = {"reze": [], "obsidian": []}
    for i in range(int(os.environ.get("RUNS", "2"))):
        for app in (("reze", "obsidian") if i % 2 == 0 else ("obsidian", "reze")):
            rows[app].append(run(app, note, display_x))
            print(note, app, rows[app][-1], flush=True)
            everything["runs"].append({"note": note, "app": app, **rows[app][-1]})
            saved.write_text(json.dumps(everything, indent=1))
    for app, r in rows.items():
        print("MEDIAN", note, app, {k: statistics.median(x[k] for x in r) for k in ("window_s", "footprint_mb", "idle_cpu_pct", "wakeups_s")})
