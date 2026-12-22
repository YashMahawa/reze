#!/usr/bin/env python3
"""Stage the Linux install tree shared by every package format.

    packaging/linux/stage.py --out DIR --kind deb [--app BIN]

Produces DIR/usr/… exactly as it is installed under /usr:

    usr/bin/reze                           → ../lib/reze/bin/reze
    usr/bin/super-md                       the same, under Reze's former name
    usr/lib/reze/                          bin/reze (the GPUI app), VERSION,
                                           install-kind, licences
    usr/share/applications/dev.agichaos.Reze.desktop
    usr/share/applications/dev.supermd.SuperMD.desktop   hidden alias (old ID)
    usr/share/metainfo/dev.agichaos.Reze.metainfo.xml
    usr/share/mime/packages/dev.agichaos.Reze.xml
    usr/share/icons/hicolor/*/apps/dev.agichaos.Reze{.png,.svg,-symbolic.svg}
    usr/share/licenses/reze/…

`--kind` (deb, rpm, arch, flatpak, appimage, tarball) is written to
install-kind; the in-app updater uses it to decide who installs updates.
"""
from __future__ import annotations

import argparse
import datetime
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FILES = Path(__file__).resolve().parent / "files"
APP_ID = "dev.agichaos.Reze"
# Super MD's ID before the rename; its desktop entry stays as a hidden alias.
OLD_APP_ID = "dev.supermd.SuperMD"
KINDS = ("deb", "rpm", "arch", "flatpak", "appimage", "tarball")
ICON_SIZES = (16, 24, 32, 48, 64, 128, 256, 512)


def version() -> str:
    text = (ROOT / "desktop/gpui/Cargo.toml").read_text()
    return re.search(r'^version = "([^"]+)"', text, re.M).group(1)


# Cargo's "0.7.0-beta.1" (SemVer) sorts before "0.7.0"; each package manager
# needs its own spelling for that. The AppImage, tarball, release tag and
# file names keep the Cargo form.
_SEMVER = re.compile(r"(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.]+))?")


def split_version(ver: str) -> tuple[str, str]:
    """("0.7.0", "beta.1") for "0.7.0-beta.1"; ("0.7.0", "") for a release."""
    match = _SEMVER.fullmatch(ver)
    if not match:
        raise ValueError(f"not a MAJOR.MINOR.PATCH[-PRE] version: {ver!r}")
    return ".".join(match.group(1, 2, 3)), match.group(4) or ""


def deb_version(ver: str) -> str:
    """dpkg and rpm: "~" sorts before everything, so 0.7.0~beta.1 < 0.7.0."""
    base, pre = split_version(ver)
    return f"{base}~{pre}" if pre else base


rpm_version = deb_version


def arch_version(ver: str) -> str:
    """pacman's vercmp ignores "~" (0.7.0~beta.1 > 0.7.0) and pkgver may not
    contain "-", but a letter right after the number sorts it first:
    0.7.0beta.1 < 0.7.0rc.1 < 0.7.0."""
    base, pre = split_version(ver)
    return base + pre


def version_key(ver: str) -> tuple:
    """SemVer precedence: 0.6.34 < 0.7.0-beta.1 < 0.7.0-beta.10 < 0.7.0-rc.1 < 0.7.0."""
    base, pre = split_version(ver)
    identifiers = tuple((0, int(part), "") if part.isdigit() else (1, 0, part) for part in pre.split(".")) if pre else ()
    return (*map(int, base.split(".")), 0 if pre else 1, identifiers)


def render_icons(destination: Path) -> None:
    """The Reze app icon: the full logo, and from 48 px down the version with
    thicker strokes that stays legible; plus the symbolic (monochrome) icon."""
    svg = ROOT / "public/brand-mark-fixed.svg"
    small = ROOT / "public/brand-mark-small.svg"
    scalable = destination / "scalable/apps" / f"{APP_ID}.svg"
    scalable.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(svg, scalable)
    symbolic = destination / "symbolic/apps" / f"{APP_ID}-symbolic.svg"
    symbolic.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(FILES / f"{APP_ID}-symbolic.svg", symbolic)
    for size in ICON_SIZES:
        target = destination / f"{size}x{size}/apps/{APP_ID}.png"
        target.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run(["rsvg-convert", f"--width={size}", f"--height={size}", "--keep-aspect-ratio",
                        "--output", str(target), str(small if size <= 48 else svg)], check=True)


def stage(out: Path, kind: str, app: Path, exec_name: str = "reze") -> Path:
    ver = version()
    usr = out / "usr"
    lib = usr / "lib/reze"
    if out.exists():
        shutil.rmtree(out)
    # The app is `bin/reze`, so system monitors list it as "reze".
    (lib / "bin").mkdir(parents=True)
    shutil.copy2(app, lib / "bin/reze")
    (lib / "bin/reze").chmod(0o755)
    (lib / "VERSION").write_text(ver + "\n")
    (lib / "install-kind").write_text(kind + "\n")

    bin_dir = usr / "bin"
    bin_dir.mkdir()
    for name in ("reze", "super-md"):
        (bin_dir / name).symlink_to("../lib/reze/bin/reze")

    share = usr / "share"
    desktop = (FILES / f"{APP_ID}.desktop").read_text().replace("@EXEC@", exec_name).replace("@TRYEXEC@", exec_name)
    (share / "applications").mkdir(parents=True)
    (share / f"applications/{APP_ID}.desktop").write_text(desktop)
    alias = (FILES / f"{OLD_APP_ID}.desktop").read_text().replace("@EXEC@", exec_name).replace("@TRYEXEC@", exec_name)
    (share / f"applications/{OLD_APP_ID}.desktop").write_text(alias)
    (share / "mime/packages").mkdir(parents=True)
    shutil.copyfile(FILES / f"{APP_ID}.xml", share / f"mime/packages/{APP_ID}.xml")
    (share / "metainfo").mkdir(parents=True)
    date = datetime.datetime.fromtimestamp(int(os.environ.get("SOURCE_DATE_EPOCH", "0")) or
                                           datetime.datetime.now().timestamp(), datetime.timezone.utc)
    metainfo = (FILES / f"{APP_ID}.metainfo.xml").read_text().replace("@VERSION@", ver)
    (share / f"metainfo/{APP_ID}.metainfo.xml").write_text(metainfo.replace("@DATE@", date.strftime("%Y-%m-%d")))
    render_icons(share / "icons/hicolor")

    licenses = share / "licenses/reze"
    licenses.mkdir(parents=True)
    for source in (ROOT / "LICENSE", ROOT / "smd-core/fonts/OFL.txt",
                   ROOT / "desktop/licenses/Material-Symbols-Apache-2.0.txt",
                   ROOT / "smd-core/document/licenses/ONDINE-LICENSE.txt"):
        shutil.copyfile(source, licenses / source.name)
        shutil.copyfile(source, lib / source.name)
    return out


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")) / "release"
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--kind", choices=KINDS, required=True)
    parser.add_argument("--app", type=Path, default=target / "reze")
    parser.add_argument("--exec", dest="exec_name", default="reze",
                        help="Exec= command in the desktop entry (an absolute path for per-user installs)")
    parser.add_argument("--print-version", action="store_true")
    args = parser.parse_args(argv)
    if args.print_version:
        print(version())
        return 0
    if not args.app.is_file():
        parser.error(f"{args.app} is missing; build with cargo build --release first")
    print(stage(args.out, args.kind, args.app, args.exec_name))
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
