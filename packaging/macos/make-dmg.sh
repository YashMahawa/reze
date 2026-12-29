#!/usr/bin/env bash
# Build Reze.app (universal: Apple silicon + Intel) from the GPUI app and a
# drag-to-Applications DMG. Usage: packaging/macos/make-dmg.sh VERSION OUTDIR
# The app is ad-hoc signed (Apple silicon refuses unsigned code); without a
# Developer ID it is not notarized, so the first open needs right-click → Open.
# REZE_CARGO_FEATURES=gpui_platform/runtime_shaders builds without Xcode's
# Metal compiler (a Mac with only the command line tools).
set -euo pipefail
version=${1:?version}
out=$(mkdir -p "${2:?outdir}" && cd "$2" && pwd)
root=$(cd "$(dirname "$0")/../.." && pwd)
manifest="$root/desktop/gpui/Cargo.toml"
target=${CARGO_TARGET_DIR:-$root/desktop/gpui/target}
export MACOSX_DEPLOYMENT_TARGET=11.0

for triple in aarch64-apple-darwin x86_64-apple-darwin; do
  cargo build --locked --release --manifest-path "$manifest" --target "$triple" \
    ${REZE_CARGO_FEATURES:+--features "$REZE_CARGO_FEATURES"}
done

app="$out/Reze.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
lipo -create -output "$app/Contents/MacOS/Reze" \
  "$target/aarch64-apple-darwin/release/reze" "$target/x86_64-apple-darwin/release/reze"

# macOS 26 and later read the layered icon from Assets.car (light, dark, clear
# and tinted); older ones the .icns. build-mac-icon.sh makes both from Reze.icon.
cp "$root/desktop/brand/icon.icns" "$app/Contents/Resources/Reze.icns"
cp "$root/desktop/brand/Assets.car" "$app/Contents/Resources/Assets.car"
cp "$root/LICENSE" "$app/Contents/Resources/LICENSE.txt"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key><string>dev.agichaos.reze</string>
  <key>CFBundleName</key><string>Reze</string>
  <key>CFBundleDisplayName</key><string>Reze</string>
  <key>CFBundleExecutable</key><string>Reze</string>
  <key>CFBundleIconFile</key><string>Reze</string>
  <key>CFBundleIconName</key><string>Reze</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${version%%-*}</string>
  <key>CFBundleVersion</key><string>${version}</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSPrincipalClass</key><string>NSApplication</string>
  <key>NSHumanReadableCopyright</key><string>MIT licence</string>
  <key>UTExportedTypeDeclarations</key>
  <array>
    <dict>
      <key>UTTypeIdentifier</key><string>dev.agichaos.reze.note</string>
      <key>UTTypeDescription</key><string>Reze Note</string>
      <key>UTTypeConformsTo</key>
      <array><string>public.data</string><string>public.content</string></array>
      <key>UTTypeTagSpecification</key>
      <dict>
        <key>public.filename-extension</key><array><string>reze</string></array>
        <key>public.mime-type</key><string>application/vnd.reze</string>
      </dict>
    </dict>
  </array>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key><string>Reze Note</string>
      <key>CFBundleTypeRole</key><string>Editor</string>
      <key>LSHandlerRank</key><string>Owner</string>
      <key>LSItemContentTypes</key>
      <array><string>dev.agichaos.reze.note</string></array>
    </dict>
    <dict>
      <key>CFBundleTypeName</key><string>Note</string>
      <key>CFBundleTypeRole</key><string>Editor</string>
      <key>LSHandlerRank</key><string>Alternate</string>
      <key>CFBundleTypeExtensions</key>
      <array><string>smd</string><string>fmd</string><string>md</string><string>markdown</string></array>
    </dict>
  </array>
</dict>
</plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
# The `reze` command where 0.8 carried it: agent settings, `install-cli.py`
# and PATH links made then point here.
mkdir -p "$app/Contents/Resources/bin"
ln -s ../../MacOS/Reze "$app/Contents/Resources/bin/reze"
codesign --force --sign - "$app"
codesign --verify --strict --deep "$app"
lipo -archs "$app/Contents/MacOS/Reze"
test "$("$app/Contents/MacOS/Reze" --version)" = "$version" || echo "note: stamped $version, built $("$app/Contents/MacOS/Reze" --version)"

stage=$(mktemp -d)
cp -R "$app" "$stage/"
ln -s /Applications "$stage/Applications"
dmg="$out/Reze-$version-macos-universal.dmg"
rm -f "$dmg"
hdiutil create -quiet -volname "Reze $version" -srcfolder "$stage" -fs HFS+ -format UDZO -ov "$dmg"
rm -rf "$stage"
echo "$dmg"
