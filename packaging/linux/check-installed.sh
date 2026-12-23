#!/bin/sh
# Smoke-test an installed Reze package (used by CI in clean containers):
# the command, the shared library closure, desktop integration and the MCP
# server.
set -eu
lib=/usr/lib/reze
fail() { echo "FAIL: $*" >&2; exit 1; }

reze --version
# Super MD's command name stays as an alias.
test "$(super-md --version)" = "$(reze --version)" || fail "super-md alias missing"
kind=$(cat "$lib/install-kind")
case "$kind" in deb|rpm|arch|pacman) echo "install-kind: $kind" ;; *) fail "install-kind is $kind" ;; esac
if ldd "$lib/bin/reze" | grep 'not found'; then fail "missing shared libraries"; fi
for file in /usr/share/applications/dev.agichaos.Reze.desktop /usr/share/mime/packages/dev.agichaos.Reze.xml \
    /usr/share/metainfo/dev.agichaos.Reze.metainfo.xml /usr/share/icons/hicolor/scalable/apps/dev.agichaos.Reze.svg \
    /usr/share/applications/dev.supermd.SuperMD.desktop; do
    test -f "$file" || fail "$file missing"
done
if [ -f /usr/share/mime/mime.cache ]; then
    grep -q 'vnd.reze' /usr/share/mime/globs2 || fail ".reze MIME type not registered"
    grep -q 'vnd.supermd.smd' /usr/share/mime/globs2 || fail ".smd MIME type not registered"
fi
HOME=$(mktemp -d "${RUNNER_TEMP:-/var/tmp}/home.XXXXXX")
export HOME
# The MCP server agents are configured to start.
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"ci","version":"1"}}}' |
    timeout 20 reze --live-mcp | grep -q protocolVersion || fail "reze --live-mcp did not answer"
reze engine doctor | grep -q typst || fail "reze engine did not answer"
[ "$(reze agent runtime-status)" = ready ] || fail "reze agent did not answer"
reze agent --root "$HOME" create check.md --content '# check' | grep -q '"ok":true' || fail "reze agent cannot write a note"
echo "OK: $kind package works"
