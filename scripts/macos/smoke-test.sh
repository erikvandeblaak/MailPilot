#!/usr/bin/env bash
# Installs the finished package on this Mac and checks it from the outside. ONLY for the
# throw-away macOS runner of .github/workflows/macos.yml: it uses sudo, the real profile
# (~/Library/Application Support) and the real login keychain, with fictitious data.
# Usage: scripts/macos/smoke-test.sh <dist directory> <screenshot directory>
# Not covered here: Gatekeeper on a downloaded (quarantined) file, Claude Desktop itself, and a
# person answering the keychain prompt.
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
folders() { stat -f '%N %Su:%Sg %Lp' / /Applications /private /private/etc /etc/paths.d; }
before="$(folders)"
sudo installer -pkg "$dist"/mailpilot-*-macos-universal.pkg -target /
after="$(folders)"
echo "$after"
[ "$before" = "$after" ] || fail "the installer changed existing folders; before: $before"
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

step "The extension answers Claude Desktop's requests"
ext="$(mktemp -d)"
unzip -q "$dist"/mailpilot-*-macos-universal.mcpb -d "$ext"
{
    printf '%s\n' \
        '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"smoke","version":"0"}}}' \
        '{"jsonrpc":"2.0","method":"notifications/initialized"}' \
        '{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}' \
        '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"mail_accounts","arguments":{}}}'
    sleep 5
} | limit 60 "$ext/server/mailpilot" mcp > "$ext/out.jsonl" || true
cat "$ext/out.jsonl" | cut -c1-600
jq -es 'map(select(.id == 2))[0].result.tools | length == 36' "$ext/out.jsonl" >/dev/null || fail "tools/list"
jq -es 'map(select(.id == 3))[0] | tostring | contains("proef@example.org")' "$ext/out.jsonl" >/dev/null || fail "mail_accounts"

step "The extension's program reads the saved password without a keychain prompt"
# `accounts list` reads the password of every account and says so when it cannot. An unanswered
# prompt ends at the limit, which is a failure too.
no_password="geen wachtwoord opgeslagen"
list="$(limit 20 "$ext/server/mailpilot" accounts list)" || fail "no answer (keychain prompt?)"
echo "$list"
case "$list" in *proef@example.org*) ;; *) fail "account missing" ;; esac
case "$list" in *"$no_password"*) fail "the extension cannot read the password" ;; esac

step "The app starts from Finder and stays open"
open "$app"
sleep 12
pgrep -f "$app/Contents/MacOS/mailpilot-gui" || fail "the app is not running"
screencapture -x "$shots/app.png" || echo "no screenshot"
open "$app"
sleep 3
[ "$(pgrep -f "$app/Contents/MacOS/mailpilot-gui" | wc -l | tr -d ' ')" = "1" ] || fail "opening twice starts a second copy"
pkill -f "$app/Contents/MacOS/mailpilot-gui"
echo "Window state kept by macOS outside our folder (information):"
ls -la "$HOME/Library/Saved Application State/" 2>/dev/null | grep -i mailpilot || echo "none"

step "The app's own code opens the approval script in Terminal"
# The real function (terminal.rs), run from inside the installed bundle.
test_bin="$(cargo test -p mailpilot-gui --no-run --message-format=json 2>/dev/null \
    | jq -r 'select(.target.name == "mailpilot-gui" and .profile.test == true) | .executable // empty' | head -n 1)"
[ -x "$test_bin" ] || fail "test program not found"
sudo install -m 0755 "$test_bin" "$app/Contents/MacOS/smoke-terminal"
"$app/Contents/MacOS/smoke-terminal" --ignored --exact terminal::tests::opens_the_bundled_approval_script
for _ in 1 2 3 4 5 6 7 8 9 10; do
    sleep 2
    pgrep -f "Resources/goedkeuren.command" >/dev/null && break
done
pgrep -f "Resources/goedkeuren.command" || fail "Terminal does not run the approval script"
sleep 3
screencapture -x "$shots/terminal.png" || echo "no screenshot"

step "Control: another program does not get the password silently"
# Proves that the read above measured something, and shows the prompt that colleagues see when
# the account was added in the app. Same program, other signature: macOS must ask.
cp "$ext/server/mailpilot" "$ext/mailpilot"
codesign --force --sign - --identifier nl.vandeblaak.mailpilot.other "$ext/mailpilot"
limit 25 "$ext/mailpilot" accounts list > "$ext/other.txt" 2>&1 &
other=$!
sleep 10
screencapture -x "$shots/keychain-prompt.png" || echo "no screenshot"
rc=0
wait "$other" || rc=$?
cat "$ext/other.txt"
case "$rc" in
    0) grep -q "$no_password" "$ext/other.txt" || fail "another program read the password without a prompt" ;;
    142) echo "stopped by our time limit while waiting: macOS asked and nobody answered" ;; # 128 + SIGALRM
    *) fail "the other program stopped for another reason (exit $rc)" ;;
esac
# It does run: without a saved account there is nothing to ask for.
MAILPILOT_HOME="$ext/empty" limit 20 "$ext/mailpilot" accounts list || fail "the re-signed program does not run"

step "Same steps as the uninstall instructions"
limit 20 "$found" accounts list
sudo rm -rf "$app" /etc/paths.d/mailpilot
sudo pkgutil --forget nl.vandeblaak.mailpilot.pkg
echo
echo "SMOKE TEST PASSED"
