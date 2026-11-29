#!/usr/bin/env bash
# Linux (Linux Mint 22 / Ubuntu 24.04, x86_64) release package into dist/:
#   mailpilot-<version>-linux-x86_64.tar.gz   (mailpilot, mailpilot-gui, install.sh, LICENSE/README.md)
#   mailpilot_<version>_amd64.deb             (terminal client; only when cargo-deb is installed)
#   mailpilot-gui_<version>_amd64.deb         (graphical app; needs libwebkit2gtk-4.1-dev to build)
#   SHA256SUMS.txt
# Usage: scripts/linux/package.sh [output directory, default dist]
# Prerequisites: rustup stable, a C compiler (build-essential; SQLite is compiled in) and
# libwebkit2gtk-4.1-dev for the graphical app.
# Needs no sudo. The files are not signed. Version = [workspace.package] in Cargo.toml.
# At runtime MailPilot stores passwords in the Secret Service (gnome-keyring or KWallet).
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
out="${1:-dist}"
version="$(grep -m1 '^version = ' Cargo.toml | cut -d'"' -f2)"
[ -n "$version" ] || { echo "no version found in Cargo.toml" >&2; exit 1; }
name="mailpilot-${version}-linux-x86_64"
mkdir -p "$out"
# Only this script's own output is replaced; other files in the output directory are left alone.
rm -f "$out"/mailpilot-*-linux-x86_64.tar.gz "$out"/mailpilot*_amd64.deb "$out/SHA256SUMS.txt"

cargo build --locked --release -p mailpilot-cli -p mailpilot-gui

# mailpilot + install.sh in one directory; fixed owner and mode so the archive does not carry
# the build user.
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
mkdir "$stage/$name"
install -m 0755 target/release/mailpilot "$stage/$name/mailpilot"
install -m 0755 target/release/mailpilot-gui "$stage/$name/mailpilot-gui"
install -m 0755 scripts/linux/install.sh "$stage/$name/install.sh"
for f in LICENSE NOTICE README.md; do
    if [ -f "$f" ]; then install -m 0644 "$f" "$stage/$name/$f"; fi
done
tar -C "$stage" --owner=0 --group=0 --numeric-owner -czf "$out/$name.tar.gz" "$name"
files=("$name.tar.gz")

# Optional .deb: only when cargo-deb is already installed (never installed by this script).
if cargo deb --version >/dev/null 2>&1; then
    deb="mailpilot_${version}_amd64.deb"
    if cargo deb -p mailpilot-cli --no-build --no-strip --output "$out/$deb"; then
        files+=("$deb")
    else
        rm -f "$out/$deb"
        echo "WARNING: cargo-deb failed; continuing without a .deb" >&2
    fi
    gdeb="mailpilot-gui_${version}_amd64.deb"
    if cargo deb -p mailpilot-gui --no-build --no-strip --output "$out/$gdeb"; then
        files+=("$gdeb")
    else
        rm -f "$out/$gdeb"
        echo "WARNING: cargo-deb failed for the app; continuing without it" >&2
    fi
else
    echo "cargo-deb not installed: no .deb (optional; cargo install cargo-deb)"
fi

cd "$out"
sha256sum -- "${files[@]}" > SHA256SUMS.txt
sha256sum -c SHA256SUMS.txt
ls -l
echo "NOTE: unsigned build. Verify with: sha256sum -c SHA256SUMS.txt"
