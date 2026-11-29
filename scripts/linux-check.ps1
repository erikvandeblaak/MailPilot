# Linux validation in WSL Ubuntu 24.04 (base of Linux Mint 22): copies the repo into the WSL
# home (never builds over /mnt/c) and runs fmt-check, clippy -D warnings and all tests.
# All three steps always run; the script fails at the end if any of them failed.
# MAILPILOT_HOME points at a fresh temp dir, so no real profile is touched. Needs no sudo.
# A Secret Service (gnome-keyring) is usually absent in WSL; the tests do not need one.
param(
    [string]$Distro = 'Ubuntu',
    [switch]$SkipFmt
)
$ErrorActionPreference = 'Stop'
$root = (Split-Path -Parent $PSScriptRoot) -replace '\\', '/'
$drive = $root.Substring(0, 1).ToLower()
$wslPath = "/mnt/$drive" + $root.Substring(2)
$script = @'
set -u
source ~/.cargo/env
mkdir -p ~/mailpilot-check
rsync -a --delete --exclude target --exclude dist --exclude out --exclude .git '__SRC__/' ~/mailpilot-check/ || exit 1
cd ~/mailpilot-check
export MAILPILOT_HOME="$(mktemp -d)"
trap 'rm -rf "$MAILPILOT_HOME"' EXIT
export CARGO_TERM_COLOR=never
rustc --version
fail=""
if [ "__SKIPFMT__" != "1" ]; then
    cargo fmt --all --check || fail="$fail fmt"
fi
cargo clippy --workspace --all-targets -- -D warnings || fail="$fail clippy"
cargo test --workspace --no-fail-fast || fail="$fail test"
if [ -n "$fail" ]; then echo "LINUX_FAILED:$fail"; exit 1; fi
echo LINUX_OK
'@
$script = $script.Replace('__SRC__', $wslPath).Replace('__SKIPFMT__', $(if ($SkipFmt) { '1' } else { '0' })).Replace("`r`n", "`n")
# Base64 keeps quotes and newlines intact across the pwsh -> wsl.exe -> bash argument passing.
$b64 = [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($script))
wsl -d $Distro -- bash -lc "echo $b64 | base64 -d | bash"
if ($LASTEXITCODE -ne 0) { throw "Linux validation failed" }
