#!/bin/sh
# Opened in Terminal.app by the MailPilot app ("Goedkeuren in terminal", see
# crates/mailpilot-gui/src/terminal.rs). Starts only the terminal client in this app bundle.
here="$(cd "$(/usr/bin/dirname "$0")" && pwd)" || exit 1
"$here/../MacOS/mailpilot" approvals review
echo
printf 'Druk op Enter om te sluiten.'
read -r _
