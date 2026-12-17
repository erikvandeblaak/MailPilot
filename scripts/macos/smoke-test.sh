#!/usr/bin/env bash
# Installs the finished package on this Mac and checks it from the outside. ONLY for the
# throw-away macOS runner of .github/workflows/macos.yml: it uses sudo, the real profile
# (~/Library/Application Support) and the real login keychain, with fictitious data.
# Usage: scripts/macos/smoke-test.sh <dist directory> <screenshot directory>
set -euo pipefail
[ "${GITHUB_ACTIONS:-}" = "true" ] || { echo "refused: only on a GitHub Actions runner" >&2; exit 1; }
dist="$(cd "$1" && pwd)"
mkdir -p "$2"
shots="$(cd "$2" && pwd)"
unset MAILPILOT_HOME
app="/Applications/MailPilot.app"
profile="$HOME/Library/Application Support/nl.vandeblaak.MailPilot"
step() { printf '\n== %s\n' "$*"; }
fail() { echo "FAILED: $*" >&2; exit 1; }
# macOS has no `timeout`; a keychain prompt nobody answers must not hang the job.
limit() { perl -e 'alarm shift; exec @ARGV' "$@"; }

step "Install the package"
sudo installer -pkg "$dist"/mailpilot-*-macos-universal.pkg -target /
codesign --verify --deep --strict "$app"
[ "$(stat -f '%Su:%Sg' "$app/Contents/MacOS/mailpilot")" = "root:wheel" ] || fail "owner of the app"
[ "$(stat -f '%Su:%Sg %Lp' /etc/paths.d/mailpilot)" = "root:wheel 644" ] || fail "owner of the PATH entry"

step "mailpilot is on PATH in a new login shell"
found="$(env -i HOME="$HOME" USER="$USER" TERM=xterm /bin/zsh -lc 'command -v mailpilot')"
[ "$found" = "$app/Contents/MacOS/mailpilot" ] || fail "found: $found"

step "Both architectures start"
arch -arm64 "$found" --version
if arch -x86_64 /usr/bin/true 2>/dev/null; then
    arch -x86_64 "$found" --version
else
    echo "NOT TESTED: Rosetta is not available, the Intel part was not started"
fi

step "Save a fictitious account and password with the terminal client"
# Port 9 on this machine: nothing listens, so the connection test fails; the password is
# saved before that.
expect <<EXPECT
set timeout 60
spawn $found accounts add --id proef --email proef@example.org --display-name Proef \
    --sender-name Proef --imap-host localhost --imap-port 9 --imap-security tls \
    --smtp-host localhost --smtp-port 9 --smtp-security tls \
    --username proef@example.org --signature=
expect "IMAP-wachtwoord: " { send "fictief-wachtwoord\r" } timeout { exit 10 }
expect "Herhaal: " { send "fictief-wachtwoord\r" } timeout { exit 11 }
expect "opgeslagen." {} timeout { exit 12 } eof { exit 13 }
expect eof
EXPECT
[ -f "$profile/config.toml" ] || fail "no configuration in $profile"
[ "$(stat -f '%Lp' "$profile")" = "700" ] || fail "permissions of $profile"
if grep -rq "fictief-wachtwoord" "$profile"; then fail "password in a file"; fi
security find-generic-password -s MailPilot -a proef/imap-password >/dev/null || fail "not in the keychain"

step "The extension reads that password without a keychain prompt"
ext="$(mktemp -d)"
unzip -q "$dist"/mailpilot-*-macos-universal.mcpb -d "$ext"
# Without a readable password the status is a password or keychain error (or the prompt hangs
# until the limit); with it, MailPilot gets as far as the refused connection.
{
    printf '%s\n' \
        '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"smoke","version":"0"}}}' \
        '{"jsonrpc":"2.0","method":"notifications/initialized"}' \
        '{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}' \
        '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"mail_accounts","arguments":{}}}' \
        '{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"mail_account_status","arguments":{"account":"proef"}}}'
    sleep 25
} | limit 60 "$ext/server/mailpilot" mcp > "$ext/out.jsonl" || true
cat "$ext/out.jsonl" | cut -c1-600
jq -es 'map(select(.id == 2))[0].result.tools | length == 36' "$ext/out.jsonl" >/dev/null || fail "tools/list"
jq -es 'map(select(.id == 3))[0] | tostring | contains("proef@example.org")' "$ext/out.jsonl" >/dev/null || fail "mail_accounts"
status="$(jq -rs 'map(select(.id == 4))[0] | tostring' "$ext/out.jsonl")"
[ "$status" != "null" ] || fail "no answer to mail_account_status (keychain prompt?)"
if printf '%s' "$status" | grep -qiE 'wachtwoord|sleutel|beveiligde opslag|credential'; then
    fail "the extension cannot read the password: $status"
fi

step "The app starts from Finder and stays open"
open "$app"
sleep 12
pgrep -f "$app/Contents/MacOS/mailpilot-gui" || fail "the app is not running"
screencapture -x "$shots/app.png" || echo "no screenshot"
open "$app"
sleep 3
[ "$(pgrep -f "$app/Contents/MacOS/mailpilot-gui" | wc -l | tr -d ' ')" = "1" ] || fail "second copy of the app"

step "The approval script opens in Terminal"
/usr/bin/open -b com.apple.Terminal "$app/Contents/Resources/goedkeuren.command"
for _ in 1 2 3 4 5 6 7 8 9 10; do
    sleep 2
    pgrep -f "Resources/goedkeuren.command" >/dev/null && break
done
pgrep -f "Resources/goedkeuren.command" || fail "Terminal does not run the approval script"
sleep 3
screencapture -x "$shots/terminal.png" || echo "no screenshot"
pkill -f "$app/Contents/MacOS/mailpilot-gui" || true

step "Same steps as the uninstall instructions"
"$found" accounts list
sudo rm -rf "$app" /etc/paths.d/mailpilot
sudo pkgutil --forget nl.vandeblaak.mailpilot.pkg
echo
echo "SMOKE TEST PASSED"
