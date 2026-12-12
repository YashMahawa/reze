#!/usr/bin/env python3
"""Rewrite android/app/src/main/python/reze_wheel_hashes.py from Chaquopy's index.

Downloads every Android wheel Reze may install and records its SHA-256:
Python 3.13 (or pure py3) builds for arm64-v8a and x86_64, and Python 3.11
builds for armeabi-v7a (Chaquopy's newest Python for 32-bit ARM). Review the
diff before committing: a changed digest for an existing file name means the
index served different bytes.

    python3 scripts/android-wheel-hashes.py
    REZE_WHEEL_SETS="cp311:armeabi_v7a" python3 scripts/android-wheel-hashes.py

REZE_WHEEL_SETS (tag:abi|abi;…) re-pins only those sets and keeps the rest.
"""
import ast
import hashlib
import re
import sys
import urllib.request
from pathlib import Path

INDEX = "https://chaquo.com/pypi-13.1/"
OUT = Path(__file__).resolve().parent.parent / "android/app/src/main/python/reze_wheel_hashes.py"
AGENT = {"User-Agent": "Reze-build"}
import os
ALL_SETS = "cp313:arm64_v8a|x86_64;cp311:armeabi_v7a"
# The armv7 test workflow's older REZE_PY_TAG/REZE_WHEEL_ABIS still work.
if "REZE_PY_TAG" in os.environ or "REZE_WHEEL_ABIS" in os.environ:
    SETS = "{}:{}".format(os.environ.get("REZE_PY_TAG", "cp313"), os.environ.get("REZE_WHEEL_ABIS", "arm64_v8a|x86_64"))
else:
    SETS = os.environ.get("REZE_WHEEL_SETS", ALL_SETS)
SELECTED = [(tag, abis) for tag, abis in (part.split(":", 1) for part in SETS.split(";") if part)]


def selected(name):
    parts = name[:-4].split("-")
    return len(parts) == 6 and any(
        parts[3] in (tag, "py3", "py2.py3") and re.fullmatch(r"android_\d+_(" + abis + ")", parts[5])
        for tag, abis in SELECTED)


def get(url):
    with urllib.request.urlopen(urllib.request.Request(url, headers=AGENT), timeout=120) as response:
        return response.read()


def wheels():
    for package in re.findall(r'href="([^"/]+)/"', get(INDEX).decode()):
        for name in re.findall(r'href="([^"]+\.whl)"', get(INDEX + package + "/").decode()):
            if selected(name):
                yield package, name


def main():
    old = OUT.read_text()
    kept = ast.literal_eval(old.split("CHAQUOPY_SHA256 = ", 1)[1])
    digests = {name: digest for name, digest in kept.items() if not selected(name)}
    for package, name in wheels():
        digests[name] = hashlib.sha256(get(INDEX + package + "/" + name)).hexdigest()
        print(name, file=sys.stderr)
    head = old.split("CHAQUOPY_SHA256 = {")[0]
    body = "".join('    "{}": "{}",\n'.format(name, digests[name]) for name in sorted(digests, key=str.lower))
    OUT.write_text(head + "CHAQUOPY_SHA256 = {\n" + body + "}\n")


if __name__ == "__main__":
    main()
