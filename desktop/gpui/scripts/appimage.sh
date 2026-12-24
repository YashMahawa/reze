#!/usr/bin/env bash
# Package the CI-tested GPUI executable for private Linux desktop testing.
# Run from the repository root. No GTK runtime or external engine is needed.
set -euo pipefail
binary=${1:?expected path to reze}
out=${2:?expected output AppImage path}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
tool="$work/appimagetool"
# Match linux-packages.yml. Reuse the verified tool's own type-2 runtime
# so packaging never fetches a second, unpinned executable.
curl -fsSL --retry 3 --proto '=https' --proto-redir '=https' -o "$tool" \
    https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage
echo "ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0  $tool" | sha256sum -c -
# An AppImage's "AI\2" header bytes stop Rosetta/qemu binfmt from running
# it (an x86_64 build container on an Apple silicon Mac), so run copies
# with those three bytes cleared; the originals are what ship.
runnable() {
    cp "$1" "$2"
    printf '\0\0\0' | dd of="$2" bs=1 seek=8 conv=notrunc status=none
    chmod +x "$2"
}
runnable "$tool" "$work/appimagetool.run"
head -c "$("$work/appimagetool.run" --appimage-offset)" "$tool" > "$work/runtime"
app="$work/Reze.AppDir"
install -Dm755 "$binary" "$app/usr/bin/reze"
# A packaged copy takes the released app's desktop id (`app_pages`).
echo appimage > "$app/usr/bin/install-kind"
install -m644 desktop/brand/icon-source.png "$app/dev.agichaos.Reze.png"
ln -s dev.agichaos.Reze.png "$app/.DirIcon"
ln -s usr/bin/reze "$app/AppRun"
cat > "$app/dev.agichaos.Reze.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Reze
Exec=reze %F
Icon=dev.agichaos.Reze
Terminal=false
Categories=Office;Utility;TextEditor;
DESKTOP
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$work/appimagetool.run" --runtime-file "$work/runtime" --no-appstream "$app" "$out"
# Verify the executable in the archive without needing FUSE or a display.
out=$(realpath "$out")
runnable "$out" "$work/out.run"
(cd "$work" && ./out.run --appimage-extract usr/bin/reze)
cmp "$binary" "$work/squashfs-root/usr/bin/reze"
