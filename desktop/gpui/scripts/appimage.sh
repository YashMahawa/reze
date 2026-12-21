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
chmod +x "$tool"
head -c "$("$tool" --appimage-offset)" "$tool" > "$work/runtime"
app="$work/Reze.AppDir"
install -Dm755 "$binary" "$app/usr/bin/reze"
install -m644 desktop/brand/icon-source.png "$app/reze-gpui.png"
ln -s reze-gpui.png "$app/.DirIcon"
ln -s usr/bin/reze "$app/AppRun"
cat > "$app/reze-gpui.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Reze GPUI
Exec=reze %F
Icon=reze-gpui
Terminal=false
Categories=Office;
DESKTOP
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$tool" --runtime-file "$work/runtime" --no-appstream "$app" "$out"
# Verify the executable in the archive without needing FUSE or a display.
out=$(realpath "$out")
(cd "$work" && "$out" --appimage-extract usr/bin/reze)
cmp "$binary" "$work/squashfs-root/usr/bin/reze"
