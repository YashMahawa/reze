#!/bin/sh
# CI check: a per-user AppImage install made before a package install must
# not shadow the package, and a foreign ~/.local/bin/reze link must be
# moved aside without its target being touched.
#
#   sh check-user-migration.sh plant    # before install.sh (HOME set)
#   sh check-user-migration.sh verify   # after install.sh installed a package
set -eu
APP_ID=dev.agichaos.Reze
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
FOREIGN="$HOME/other-app/reze"
FOREIGN_TEXT='#!/bin/sh
exec other-app "$@"'
planted() {
    printf '%s\n' "$HOME/.local/bin/reze" "$HOME/.local/lib/reze/Reze.AppImage" \
        "$DATA/applications/$APP_ID.desktop" "$DATA/mime/packages/$APP_ID.xml" \
        "$DATA/icons/hicolor/48x48/apps/$APP_ID.png"
}
fail() { echo "check-user-migration: $*" >&2; exit 1; }

case "${1-}" in
    plant)
        mkdir -p "$HOME/.local/bin" "$HOME/.local/lib/reze" "$DATA/applications" \
            "$DATA/mime/packages" "$DATA/icons/hicolor/48x48/apps" "${FOREIGN%/*}"
        printf '%s\n' "$FOREIGN_TEXT" > "$FOREIGN"
        chmod 755 "$FOREIGN"
        # Someone else's command, linked where the AppImage launcher goes.
        ln -s "$FOREIGN" "$HOME/.local/bin/reze"
        printf '#!/bin/sh\necho old beta\n' > "$HOME/.local/lib/reze/Reze.AppImage"
        chmod 755 "$HOME/.local/lib/reze/Reze.AppImage"
        printf '[Desktop Entry]\nType=Application\nName=Reze\nExec=%s/.local/bin/reze %%F\nX-Reze-Source=%s/.local/lib/reze/Reze.AppImage\n' \
            "$HOME" "$HOME" > "$DATA/applications/$APP_ID.desktop"
        printf '<?xml version="1.0"?>\n<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info"/>\n' \
            > "$DATA/mime/packages/$APP_ID.xml"
        printf 'png' > "$DATA/icons/hicolor/48x48/apps/$APP_ID.png"
        ;;
    verify)
        for path in $(planted); do
            if [ -e "$path" ] || [ -L "$path" ]; then fail "$path still shadows the package"; fi
        done
        backup=$(ls -d "$DATA"/reze/old-user-install-* 2>/dev/null | tail -n1)
        [ -n "$backup" ] || fail "no old-user-install backup folder"
        for path in $(planted); do
            kept="$backup/${path#"$HOME"/}"
            if [ ! -e "$kept" ] && [ ! -L "$kept" ]; then fail "$path was not kept in $backup"; fi
        done
        [ -L "$backup/.local/bin/reze" ] || fail "the foreign link was not moved as a link"
        [ "$(readlink "$backup/.local/bin/reze")" = "$FOREIGN" ] || fail "the foreign link points elsewhere"
        [ "$(cat "$FOREIGN")" = "$FOREIGN_TEXT" ] || fail "the foreign command was written through"
        # With ~/.local/bin first on PATH the package's command now runs.
        found=$(PATH="$HOME/.local/bin:$PATH" command -v reze) || fail "no reze command after the install"
        [ "$found" != "$HOME/.local/bin/reze" ] || fail "reze resolves to ~/.local/bin"
        echo "check-user-migration: the per-user install was moved to $backup; reze is $found"
        ;;
    *) echo "usage: $0 plant|verify" >&2; exit 2 ;;
esac
