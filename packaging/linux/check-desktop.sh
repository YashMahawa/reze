#!/bin/sh
# Check that Reze is properly in the desktop (used by CI in clean
# containers): its launcher entry validates, the hicolor icons and the
# .reze MIME type are installed, and the MIME and desktop caches know them.
#   check-desktop.sh system    packages (/usr/share)
#   check-desktop.sh user      AppImage or tarball (~/.local/share)
set -eu
APP_ID=dev.agichaos.Reze
scope="${1:-system}"
fail() { echo "FAIL ($scope): $*" >&2; exit 1; }
case "$scope" in
    system) data=/usr/share ;;
    user) data="${XDG_DATA_HOME:-$HOME/.local/share}" ;;
    *) fail "usage: check-desktop.sh system|user" ;;
esac

entry="$data/applications/$APP_ID.desktop"
test -f "$entry" || fail "$entry missing"
desktop-file-validate "$entry" || fail "$entry does not validate"
command=$(sed -n 's/^TryExec=//p' "$entry")
if [ "$scope" = user ]; then
    test -x "$command" || fail "TryExec $command is not an executable path"
else
    command -v "$command" >/dev/null || fail "TryExec $command is not on PATH"
fi
for icon in scalable/apps/$APP_ID.svg symbolic/apps/$APP_ID-symbolic.svg 16x16/apps/$APP_ID.png 48x48/apps/$APP_ID.png 256x256/apps/$APP_ID.png 512x512/apps/$APP_ID.png; do
    test -f "$data/icons/hicolor/$icon" || fail "icon $icon missing"
done
test -f "$data/mime/packages/$APP_ID.xml" || fail "MIME definition missing"
grep -q 'application/vnd\.reze:\*\.reze' "$data/mime/globs2" || fail "the MIME cache does not know *.reze"
grep -q 'application/vnd\.supermd\.smd:\*\.smd' "$data/mime/globs2" || fail "the MIME cache does not know *.smd"
grep -q 'application/vnd\.supermd\.fmd:\*\.fmd' "$data/mime/globs2" || fail "the MIME cache does not know *.fmd"
for type in reze:reze supermd.smd:smd; do
    grep -q "^application/vnd\.$(echo "${type%:*}" | sed 's/\./\\./g')=.*$APP_ID\.desktop" "$data/applications/mimeinfo.cache" ||
        fail "the desktop cache does not offer Reze for .${type#*:} (Open with)"
done
# The installer and the AppImage make Reze the .reze and .smd default
# (nothing else claims them in a clean container); a bare package install does not.
if { [ "$scope" = user ] || [ -n "${SUPERMD_CHECK_DEFAULT-}" ]; } && command -v xdg-mime >/dev/null 2>&1; then
    for type in reze:reze supermd.smd:smd; do
        default=$(xdg-mime query default "application/vnd.${type%:*}" 2>/dev/null || true)
        test "$default" = "$APP_ID.desktop" || fail "xdg-mime default for .${type#*:} is '$default'"
    done
fi
echo "OK: desktop integration ($scope): $entry"
