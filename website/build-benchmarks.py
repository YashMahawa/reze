"""Fill the benchmark figures of the website and the README from data/benchmarks.json, and the
contrast figures from test-fixtures/theme-colours.json.

    python3 website/build-benchmarks.py                                          rebuild
    python3 website/build-benchmarks.py benchmarks/results/summary-DATE.json     import a run, then rebuild

An import replaces the numbers, date, commit and versions of each platform in the summary.
Check that platform's "run", "machine", "memory" and "caveats" by hand afterwards.
Only the text between <!-- bench:NAME --> and <!-- /bench:NAME --> is rewritten."""
import html, json, pathlib, re, subprocess, sys

SITE = pathlib.Path(__file__).resolve().parent
DATA = SITE / "data/benchmarks.json"
NOTES = {"small": ("Small note", "0.1 KB"), "medium": ("Medium note", "35 KB"), "large": ("Large note", "241 KB")}
# id: label, unit, decimals, word for "lower", what it is
METRICS = {
    "memory_mb": ("Memory", "MB", 0, "less", "With the note open and idle"),
    "memory_total_mb": ("Memory, GPU included", "MB", 0, "less", "With the note open and idle"),
    "ready_s": ("Note fully drawn", "s", 2, "sooner", "From launch to the last change on screen"),
    "window_s": ("Window shown", "s", 2, "sooner", "From launch to the window"),
    "first_frame_s": ("First frame", "s", 2, "sooner", "From a cold start"),
    "scroll_cpu_pct": ("CPU while scrolling", "%", 1, "less", "Share of one core"),
    "idle_cpu_pct": ("CPU while idle", "%", 1, "less", "Share of one core, nothing happening"),
    "idle_wakeups_s": ("Wakeups while idle", "/s", 1, "fewer", "Times a second the app wakes the processor"),
}
SHORT = {"memory_mb": "less memory", "memory_total_mb": "less memory", "ready_s": "sooner to a fully drawn note",
         "window_s": "sooner to a window", "scroll_cpu_pct": "less CPU while scrolling"}
ORDER = ["linux", "macos", "windows", "android"]
MONTHS = "January February March April May June July August September October November December".split()
esc = html.escape


def import_summary(data, path):
    summary = json.loads(pathlib.Path(path).read_text())
    by_id = {p["id"]: p for p in data["platforms"]}
    pairs = lambda s: {n: {k: [m["reze"], m["obsidian"]] for k, m in v.items() if "after_scroll" not in k and k in METRICS or k == "gpu_mb"}
                       for n, v in s["notes"].items()}
    version = lambda s: re.search(r"\d+\.\d+\.\d+", s["versions"]["obsidian"]).group()
    for key, new in summary["platforms"].items():
        target = by_id.get(key.split("-")[0])
        if not target:
            print("skipped", key); continue
        if key == "linux" and any(k.startswith("linux-obsidian-") for k in summary["platforms"]):
            target["also"] = {"obsidian": version(new), "notes": pairs(new)}
            continue
        target.pop("pending", None)
        if key != "linux" and not key.startswith("linux-"):
            target.pop("also", None)
        target.update(date=summary["date"], commit=new["commit"], reze=new["versions"]["reze"], obsidian=version(new), notes=pairs(new))
        for field in ("run", "machine", "memory", "caveats", "raw"):
            target.setdefault(field, [] if field == "caveats" else "")
        print("imported", key, "- check its run, machine, memory, caveats and raw link")
    DATA.write_text(re.sub(r"\[\s+(-?[\d.]+|null),\s+(-?[\d.]+|null)\s+\]", r"[\1, \2]", json.dumps(data, indent=1, ensure_ascii=False)) + "\n")


def day(iso):
    y, m, d = iso.split("-")
    return f"{int(d)} {MONTHS[int(m) - 1]} {y}"


def num(value, metric):
    _, unit, decimals, *_ = METRICS.get(metric, ("", "MB", 0))
    if value is None:
        return "not measured"
    text = f"{value:.{decimals}f}"
    if float(text) == 0 and value > 0:
        text = f"{value:.2f}"
    return text + ("" if unit in ("/s", "%") else " ") + unit


def percent(pair):
    return round((pair[1] - pair[0]) / pair[1] * 100)


def verdict(pair, metric):
    reze, other = pair
    if reze is None or not other:
        return ""
    if reze == 0:
        return "none for Reze"
    word = METRICS[metric][3]
    p = percent(pair)
    if p == 0:
        return "the same"
    return f"{p}% {word}" if p > 0 else f"{-p}% " + {"less": "more", "fewer": "more", "sooner": "later"}[word]


def value(note, metric, side):
    text = num(note[metric][side], metric)
    if metric == "memory_mb" and "gpu_mb" in note:
        text += f' <small>(+{note["gpu_mb"][side]:.0f} MB)</small>'
    return text


def bars(note, reze_label, obsidian_label):
    out = []
    for metric, (label, _, _, _, what) in METRICS.items():
        if metric not in note:
            continue
        pair = note[metric]
        top = max(v or 0 for v in pair) or 1
        rows = "".join(
            f'<div class="bar-row {cls}"><span>{name}</span><span class="track"><i style="width:{(pair[i] or 0) / top * 100:.1f}%"></i></span><b>{value(note, metric, i)}</b></div>'
            for i, (cls, name) in enumerate((("is-reze", "Reze"), ("is-other", "Obsidian"))))
        out.append(f'<li><div class="bar-head"><h4>{label}</h4><p>{what}</p></div><div class="bar-rows">{rows}</div><strong>{verdict(pair, metric)}</strong></li>')
    return '<ul class="bars">' + "".join(out) + "</ul>"


def table(p):
    also = p.get("also")
    head = f'<th scope="col">Note</th><th scope="col">Measurement</th><th scope="col">Reze</th><th scope="col">Obsidian {p["obsidian"]}</th>'
    if also:
        head += f'<th scope="col">Obsidian {also["obsidian"]}</th>'
    head += f'<th scope="col">Reze against {p["obsidian"]}</th>'
    body = ""
    for key, note in p["notes"].items():
        rows = [m for m in METRICS if m in note]
        for i, m in enumerate(rows):
            first = f'<th scope="rowgroup" rowspan="{len(rows)}">{NOTES[key][0]}<small>{NOTES[key][1]}</small></th>' if i == 0 else ""
            old = f'<td data-label="Obsidian {also["obsidian"]}">{value(also["notes"][key], m, 1)}</td>' if also else ""
            body += (f'<tr>{first}<td class="what">{METRICS[m][0]}</td><td data-label="Reze">{value(note, m, 0)}</td><td data-label="Obsidian {p["obsidian"]}">{value(note, m, 1)}</td>'
                     f'{old}<td data-label="Reze against {p["obsidian"]}">{verdict(note[m], m)}</td></tr>')
        body = f"{body}</tbody><tbody>"
    return f'<div class="table-wrap" tabindex="0" role="region" aria-label="Every {p["name"]} figure"><table><thead><tr>{head}</tr></thead><tbody>{body.removesuffix("<tbody>")}</table></div>'


def platform(p):
    top = f'<section class="plat{" is-on" if p["id"] == ORDER[0] else ""}" id="{p["id"]}"{" data-pending" if p.get("pending") else ""} aria-labelledby="{p["id"]}-title"><div class="plat-head"><h2 id="{p["id"]}-title">{p["name"]}</h2>'
    if p.get("pending"):
        return top + f'<p class="statement">{esc(p["pending"])}</p></div></section>'
    note = p["notes"]["large"]
    memory = esc(p["memory"]) + "."
    if "gpu_mb" in note:
        memory += " GPU memory is left out of the figure and shown in brackets."
        total = [note["memory_mb"][i] + note["gpu_mb"][i] for i in (0, 1)]
        memory += f" Added together, Reze holds {total[0]:.0f} MB and Obsidian {total[1]:.0f} MB on the large note, {percent(total)}% less."
    facts = [("Measured", f'{day(p["date"])}. {esc(p["run"])}.'), ("Reze", f'Latest figures for {esc(p["reze"]) if p["id"] == "linux" else "1.0.1"}'),
             ("Obsidian", p["obsidian"] + (f', and {p["also"]["obsidian"]} in the table' if p.get("also") else "")),
             ("Machine", esc(p["machine"]) + "."), ("Memory", memory)]
    dl = "".join(f"<div><dt>{k}</dt><dd>{v}</dd></div>" for k, v in facts)
    caveats = "".join(f"<li>{esc(c)}</li>" for c in p["caveats"])
    return (top + f'<p class="statement">The large note, {NOTES["large"][1]} of maths, tables, code and diagrams.</p></div>'
            + bars(note, "", "") + f'<div class="plat-foot"><dl class="facts">{dl}</dl><ul class="caveats">{caveats}<li><a href="{p["raw"]}">Every raw run</a></li></ul></div>'
            + f'<details class="all"><summary>Every {p["name"]} figure</summary>{table(p)}</details></section>')


def contrast_figures():
    themes = json.loads((SITE.parent / "test-fixtures/theme-colours.json").read_text())["red"]

    def light(colour):
        channels = [int(colour[i:i + 2], 16) / 255 for i in (1, 3, 5)]
        r, g, b = (c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4 for c in channels)
        return 0.2126 * r + 0.7152 * g + 0.0722 * b

    def ratio(a, b):
        a, b = sorted((light(a), light(b)))
        return (b + 0.05) / (a + 0.05)

    out = ""
    for name in ("light", "dark", "black"):
        t = themes[name]
        code = min(ratio(t[k], t["code-body"]) for k in t if k.startswith("syntax-"))
        rows = [("Body text", ratio(t["text"], t["surface"])), ("Headings", ratio(t["heading"], t["surface"])),
                ("Links", ratio(t["link"], t["surface"])), ("Faintest code colour", code)]
        cells = "".join(f"<div><dt>{k}</dt><dd>{int(v * 10) / 10}:1</dd></div>" for k, v in rows)
        out += f'<dl class="cread{" is-on" if name == "light" else ""}" data-cread="{name}">{cells}</dl>'
    return f'<div class="creads" aria-live="polite">{out}</div>'


def regions(data):
    by_id = {p["id"]: p for p in data["platforms"]}
    platforms = sorted(data["platforms"], key=lambda q: ORDER.index(q["id"]))
    head = data["headline"]
    p = by_id[head["platform"]]
    note = p["notes"][head["note"]]
    size = NOTES[head["note"]][1]
    gains = "".join(f"<li><strong>{percent(note[m])}%</strong><span>{SHORT[m]}</span></li>" for m in head["metrics"])
    first = head["metrics"][0]
    foot = f'Reze {p["reze"]} for {p["name"]} against Obsidian {p["obsidian"]}, the same {size} note, {p["run"].lower()}. Memory leaves GPU memory out for both. {esc(p["caveats"][0]) if p["caveats"] else ""}'
    rows = "\n".join(f"| {METRICS[m][0]} | {num(note[m][0], m)}{gpu(note, m, 0)} | {num(note[m][1], m)}{gpu(note, m, 1)} | {verdict(note[m], m)} |" for m in METRICS if m in note)
    readme = (f'\n| {NOTES[head["note"]][0]} ({size}), {p["name"]} | Reze {p["reze"]} | Obsidian {p["obsidian"]} | Reze |\n|---|---:|---:|---:|\n{rows}\n\n'
              + f'{p["run"]}, {day(p["date"])}, on an {p["machine"]}. Memory is {p["memory"]}, without GPU memory, which is in brackets. ' + " ".join(p["caveats"]) + "\n")
    nav = "".join(f'<a href="#{q["id"]}">{q["name"]}</a>' for q in platforms)
    return {"gains": f'<ul class="gains">{gains}</ul>', "foot": f'<p class="bench-foot">{foot}</p>',
            "hero": f'<p class="hero-proof"><b>{percent(note[first])}%</b> {SHORT[first]} than Obsidian with the same note open. <a class="link" href="/benchmarks">See the benchmarks <span aria-hidden="true">→</span></a></p>',
            "nav": f'<nav class="plat-nav" aria-label="Platforms">{nav}</nav>', "platforms": "\n".join(map(platform, platforms)), "readme": readme, "contrast": contrast_figures()}


def gpu(note, metric, side):
    return f' (+{note["gpu_mb"][side]:.0f} MB)' if metric == "memory_mb" and "gpu_mb" in note else ""


data = json.loads(DATA.read_text())
if len(sys.argv) > 1:
    import_summary(data, sys.argv[1])
made = regions(data)
for page in (SITE / "index.html", SITE / "benchmarks.html", SITE.parent / "README.md"):
    text = page.read_text()
    for name, body in made.items():
        text = re.sub(rf"(<!-- bench:{name} -->).*?(<!-- /bench:{name} -->)", lambda m: m.group(1) + body + m.group(2), text, flags=re.S)
    page.write_text(text)
    print(page.name, len(re.findall("<!-- bench:", text)), "regions")
subprocess.run([sys.executable, SITE / "version-assets.py"], check=True)
