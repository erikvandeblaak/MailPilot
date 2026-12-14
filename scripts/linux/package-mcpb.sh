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
# Output directory relative to the caller's working directory (default: <repo>/dist).
out="${1:-$root/dist}"
mkdir -p "$out"
out="$(cd "$out" && pwd)"
cd "$root"
arch="$(uname -m)"
[ "$arch" = "x86_64" ] || { echo "this script packages linux-x86_64 only (this machine: $arch)" >&2; exit 1; }
version="$(grep -m1 '^version = ' Cargo.toml | cut -d'"' -f2)"
[ -n "$version" ] || { echo "no version found in Cargo.toml" >&2; exit 1; }
manifest="packaging/mcpb/manifest.json"
mversion="$(jq -r '.version' "$manifest")"
if [ "$mversion" != "$version" ]; then
    echo "version mismatch: $manifest has $mversion, Cargo.toml has $version" >&2
    exit 1
fi
name="mailpilot-${version}-linux-x86_64.mcpb"
for f in LICENSE README.md packaging/linux/mailpilot.png; do
    [ -f "$f" ] || { echo "missing $f" >&2; exit 1; }
done
rm -f "$out/$name" "$out/$name.sha256"

cargo build --locked --release -p mailpilot-cli
bin="$(cargo metadata --format-version 1 --no-deps | jq -r '.target_directory')/release/mailpilot"
[ -x "$bin" ] || { echo "release binary not found: $bin" >&2; exit 1; }

stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
install -m 0644 "$manifest" "$stage/manifest.json"
install -d -m 0755 "$stage/server"
install -m 0755 "$bin" "$stage/server/mailpilot"
install -m 0644 packaging/linux/mailpilot.png "$stage/icon.png"
for f in LICENSE NOTICE README.md; do
    if [ -f "$f" ]; then install -m 0644 "$f" "$stage/$f"; fi
done
# -X: no extra uid/gid fields; Info-ZIP keeps the unix mode so server/mailpilot stays executable.
(cd "$stage" && zip -q -X -r "$out/$name" manifest.json server icon.png LICENSE README.md \
    $( [ -f NOTICE ] && echo NOTICE ))

# Self-check: the packed binary is executable and answers an MCP initialize. It runs with
# MAILPILOT_HOME in a temporary directory, so the real profile is never touched.
check="$(mktemp -d)"
trap 'rm -rf "$stage" "$check"' EXIT
unzip -q "$out/$name" -d "$check/x"
[ -x "$check/x/server/mailpilot" ] || { echo "server/mailpilot is not executable in the archive" >&2; exit 1; }
init='{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"package-mcpb","version":"0"}}}'
reply="$(printf '%s\n' "$init" | MAILPILOT_HOME="$check/home" timeout 20 "$check/x/server/mailpilot" mcp | head -n 1)"
printf '%s' "$reply" | jq -e --arg v "$version" \
    '.result.serverInfo.name == "mailpilot" and .result.serverInfo.version == $v' >/dev/null \
    || { echo "MCP self-check failed: $reply" >&2; exit 1; }

(cd "$out" && sha256sum -- "$name" > "$name.sha256" && sha256sum -c "$name.sha256")
ls -l "$out/$name"
echo "NOTE: unsigned build. Install in Claude Desktop: Settings > Extensions > Advanced settings > Install Extension."
