#!/usr/bin/env bash
# macOS packages into dist/, universal (Apple Silicon + Intel):
#   mailpilot-<version>-macos-universal.pkg    (installer: /Applications/MailPilot.app with the
#                                               graphical app and the terminal client, plus
#                                               /etc/paths.d/mailpilot so `mailpilot` is on PATH)
#   mailpilot-<version>-macos-universal.mcpb   (Claude Desktop extension)
#   SHA256SUMS-macos.txt
# Usage: scripts/macos/package.sh [output directory, default dist]
# Prerequisites (macOS only): Xcode command line tools, rustup stable with the targets
# aarch64-apple-darwin and x86_64-apple-darwin, and jq. Needs no sudo.
#
# The files are NOT signed with an Apple Developer ID and not notarised. The programs do get an
# ad-hoc signature (Apple Silicon refuses to run unsigned code) with the hardened runtime, which
# blocks library injection (DYLD_*). The extension contains byte for byte the same `mailpilot` as
# the app: macOS ties keychain access to the program's code hash, so a password saved by the
# terminal client can be read by the extension without another keychain prompt
# (measured by smoke-test.sh).
#
# Written for the bash 3.2 that macOS ships.
set -euo pipefail
umask 022 # the installer applies the modes of the payload folders, also to /private/etc
[ "$(uname -s)" = "Darwin" ] || { echo "this script only runs on macOS" >&2; exit 1; }
root="$(cd "$(dirname "$0")/../.." && pwd)"
out="${1:-$root/dist}"
mkdir -p "$out"
out="$(cd "$out" && pwd)"
cd "$root"

min_macos="12.0"
export MACOSX_DEPLOYMENT_TARGET="$min_macos"
targets="aarch64-apple-darwin x86_64-apple-darwin"

version="$(grep -m1 '^version = ' Cargo.toml | cut -d'"' -f2)"
[ -n "$version" ] || { echo "no version found in Cargo.toml" >&2; exit 1; }
manifest="packaging/mcpb/manifest.macos.json"
mversion="$(jq -r '.version' "$manifest")"
[ "$mversion" = "$version" ] || {
    echo "version mismatch: $manifest has $mversion, Cargo.toml has $version" >&2
    exit 1
}
name="mailpilot-${version}-macos-universal"
rm -f "$out/$name.pkg" "$out/$name.mcpb" "$out/SHA256SUMS-macos.txt"

for t in $targets; do
    cargo build --locked --release --target "$t" -p mailpilot-cli -p mailpilot-gui
done
target_dir="$(cargo metadata --format-version 1 --no-deps | jq -r '.target_directory')"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# --- MailPilot.app
pkgroot="$work/root"
app="$pkgroot/Applications/MailPilot.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
for b in mailpilot mailpilot-gui; do
    lipo -create -output "$app/Contents/MacOS/$b" \
        "$target_dir/aarch64-apple-darwin/release/$b" "$target_dir/x86_64-apple-darwin/release/$b"
    chmod 0755 "$app/Contents/MacOS/$b"
done
fill() { sed -e "s/@VERSION@/$version/g" -e "s/@MIN_MACOS@/$min_macos/g" "$1" > "$2"; }
fill packaging/macos/Info.plist "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"
install -m 0755 packaging/macos/goedkeuren.command "$app/Contents/Resources/goedkeuren.command"
install -m 0644 LICENSE "$app/Contents/Resources/LICENSE"

iconset="$work/mailpilot.iconset"
mkdir "$iconset"
for s in 16 32 128 256; do
    sips -z "$s" "$s" packaging/linux/mailpilot.png --out "$iconset/icon_${s}x${s}.png" >/dev/null
done
cp "$iconset/icon_32x32.png" "$iconset/icon_16x16@2x.png"
cp "$iconset/icon_256x256.png" "$iconset/icon_128x128@2x.png"
iconutil -c icns "$iconset" -o "$app/Contents/Resources/mailpilot.icns"

# Inside out: first the terminal client, then the bundle (which seals the client as it is).
xattr -cr "$app"
codesign --force --sign - --options runtime --timestamp=none \
    --identifier nl.vandeblaak.mailpilot.cli "$app/Contents/MacOS/mailpilot"
codesign --force --sign - --options runtime --timestamp=none "$app"
codesign --verify --deep --strict --verbose=2 "$app"

# --- installer
# The installer applies the modes in the payload to folders that already exist:
# /Applications must stay writable for administrators.
chmod 0775 "$pkgroot/Applications"
mkdir -p "$pkgroot/private/etc/paths.d"
echo "/Applications/MailPilot.app/Contents/MacOS" > "$pkgroot/private/etc/paths.d/mailpilot"
chmod 0644 "$pkgroot/private/etc/paths.d/mailpilot"
# Not relocatable: otherwise the installer "updates" any copy of the app it finds elsewhere
# and /Applications (and the PATH entry) stay behind.
pkgbuild --analyze --root "$pkgroot" "$work/components.plist" >/dev/null
plutil -replace 0.BundleIsRelocatable -bool NO "$work/components.plist"
mkdir "$work/pkgs"
pkgbuild --root "$pkgroot" --component-plist "$work/components.plist" \
    --identifier nl.vandeblaak.mailpilot.pkg --version "$version" \
    --install-location / --ownership recommended "$work/pkgs/mailpilot-component.pkg"
fill packaging/macos/distribution.xml "$work/distribution.xml"
productbuild --distribution "$work/distribution.xml" --package-path "$work/pkgs" "$out/$name.pkg"

# --- Claude Desktop extension: only the MCP server; accounts, passwords and approvals stay in
# the regular installation of the same version.
stage="$work/mcpb"
mkdir -p "$stage/server"
install -m 0644 "$manifest" "$stage/manifest.json"
install -m 0755 "$app/Contents/MacOS/mailpilot" "$stage/server/mailpilot"
install -m 0644 packaging/linux/mailpilot.png "$stage/icon.png"
install -m 0644 LICENSE README.md "$stage/"
(cd "$stage" && zip -q -X -r "$out/$name.mcpb" manifest.json server icon.png LICENSE README.md)

# --- self-check on the finished files
check="$work/check"
mkdir "$check"
unzip -q "$out/$name.mcpb" -d "$check/x"
pkgutil --expand-full "$out/$name.pkg" "$check/pkg"
installed="$(find "$check/pkg" -type d -name MailPilot.app | head -n 1)/Contents/MacOS"
for b in "$check/x/server/mailpilot" "$installed/mailpilot" "$installed/mailpilot-gui"; do
    [ -x "$b" ] || { echo "not executable in the package: $b" >&2; exit 1; }
    codesign --verify --strict "$b"
    lipo "$b" -verify_arch arm64 x86_64
done
cmp "$check/x/server/mailpilot" "$installed/mailpilot"
[ "$("$installed/mailpilot" --version)" = "mailpilot $version" ] || {
    echo "unexpected version: $("$installed/mailpilot" --version)" >&2
    exit 1
}
# The packed server answers an MCP initialize, in a temporary MAILPILOT_HOME so the real
# profile is never touched. (perl: macOS has no `timeout`.)
init='{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"package-macos","version":"0"}}}'
reply="$(printf '%s\n' "$init" | MAILPILOT_HOME="$check/home" \
    perl -e 'alarm 20; exec @ARGV' "$check/x/server/mailpilot" mcp | head -n 1)"
printf '%s' "$reply" | jq -e --arg v "$version" \
    '.result.serverInfo.name == "mailpilot" and .result.serverInfo.version == $v' >/dev/null \
    || { echo "MCP self-check failed: $reply" >&2; exit 1; }

cd "$out"
shasum -a 256 "$name.pkg" "$name.mcpb" > SHA256SUMS-macos.txt
shasum -a 256 -c SHA256SUMS-macos.txt
ls -l "$name.pkg" "$name.mcpb"
echo "NOTE: not signed by Apple and not notarised; see docs/HANDLEIDING_COLLEGAS_MACOS.md for the first start."
