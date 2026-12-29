#!/usr/bin/env bash
# Compile desktop/brand/Reze.icon (Icon Composer's format) into the Assets.car
# the macOS app carries. Needs Xcode 26 or later; run it when the icon changes.
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
out=$(mktemp -d)
xcrun actool "$root/desktop/brand/Reze.icon" --compile "$out" --app-icon Reze --platform macosx \
  --minimum-deployment-target 11.0 --output-partial-info-plist "$out/info.plist" --errors --warnings
cp "$out/Assets.car" "$root/desktop/brand/Assets.car"
rm -rf "$out"
