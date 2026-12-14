#!/usr/bin/env bash
# Claude Desktop extension (MCPB) for Linux x86_64 into dist/:
#   mailpilot-<version>-linux-x86_64.mcpb   (manifest.json, server/mailpilot, icon.png, LICENSE, README.md)
#   mailpilot-<version>-linux-x86_64.mcpb.sha256
# Usage: scripts/linux/package-mcpb.sh [output directory, default dist]
# Prerequisites: rustup stable, a C compiler (build-essential), zip and jq. Needs no sudo.
# The file is not signed. Version = [workspace.package] in Cargo.toml; the manifest must match.
#
# The extension only contains the MCP server (`mailpilot mcp`). Accounts, passwords and
# approvals stay in the regular MailPilot installation of the same version (scripts/linux/install.sh
# or the .deb): both use the same configuration, database and Secret Service entries.
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
out="${1:-dist}"
version="$(grep -m1 '^version = ' Cargo.toml | cut -d'"' -f2)"
[ -n "$version" ] || { echo "no version found in Cargo.toml" >&2; exit 1; }
manifest="packaging/mcpb/manifest.json"
mversion="$(jq -r '.version' "$manifest")"
if [ "$mversion" != "$version" ]; then
    echo "version mismatch: $manifest has $mversion, Cargo.toml has $version" >&2
    exit 1
fi
name="mailpilot-${version}-linux-x86_64.mcpb"
mkdir -p "$out"
out="$(cd "$out" && pwd)"
rm -f "$out/$name" "$out/$name.sha256"

cargo build --locked --release -p mailpilot-cli

stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
install -m 0644 "$manifest" "$stage/manifest.json"
install -d -m 0755 "$stage/server"
install -m 0755 target/release/mailpilot "$stage/server/mailpilot"
install -m 0644 packaging/linux/mailpilot.png "$stage/icon.png"
for f in LICENSE NOTICE README.md; do
    if [ -f "$f" ]; then install -m 0644 "$f" "$stage/$f"; fi
done
# -X: no extra uid/gid fields; Info-ZIP keeps the unix mode so server/mailpilot stays executable.
(cd "$stage" && zip -q -X -r "$out/$name" manifest.json server icon.png LICENSE README.md \
    $( [ -f NOTICE ] && echo NOTICE ))

# Self-check: the packed binary answers the MCP handshake.
check="$(mktemp -d)"
trap 'rm -rf "$stage" "$check"' EXIT
unzip -q "$out/$name" -d "$check/x"
[ -x "$check/x/server/mailpilot" ] || { echo "server/mailpilot is not executable in the archive" >&2; exit 1; }
"$check/x/server/mailpilot" version >/dev/null

(cd "$out" && sha256sum -- "$name" > "$name.sha256" && sha256sum -c "$name.sha256")
ls -l "$out/$name"
echo "NOTE: unsigned build. Install in Claude Desktop: Settings > Extensions > Advanced settings > Install Extension."
