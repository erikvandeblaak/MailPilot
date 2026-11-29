#!/usr/bin/env bash
# Installs or removes MailPilot for the current user. No sudo, no services.
#
#   ./install.sh                 copy mailpilot to ~/.local/bin
#   ./install.sh <path>          install a specific mailpilot binary
#   ./install.sh --uninstall     remove the program; asks SEPARATELY (type VERWIJDER) before
#                                deleting configuration, data and the saved passwords
#
# Install and upgrade never touch user data (configuration, database, logs, saved passwords).
# Without a path the script takes the mailpilot binary next to itself (release tar.gz) or, in
# a checkout, target/release/mailpilot (build first: cargo build --release).
#
# Requirement: MailPilot stores passwords in the Secret Service (gnome-keyring on Linux Mint /
# Ubuntu, or KWallet with its Secret Service interface). It must be running and unlocked; there
# is no plaintext fallback. Without it (headless, WSL) you enter the password per session.
set -euo pipefail

bin_dir="$HOME/.local/bin"
target="$bin_dir/mailpilot"
# User data, see crates/mailpilot-app/src/paths.rs.
config_dir="${XDG_CONFIG_HOME:-$HOME/.config}/mailpilot"
data_dir="${XDG_DATA_HOME:-$HOME/.local/share}/mailpilot"
here="$(cd "$(dirname "$0")" && pwd)"

uninstall() {
    if [ -e "$target" ]; then
        rm -f "$target"
        echo "Verwijderd: $target"
    else
        echo "Niet geinstalleerd: $target"
    fi
    # ~/.local/bin itself and your shell configuration (PATH) are never changed by this script.

    # --- User data: only after a separate, explicit confirmation -------------------------
    local found=() have_secrets=0
    [ -d "$config_dir" ] && found+=("$config_dir")
    [ -d "$data_dir" ] && found+=("$data_dir")
    if command -v secret-tool >/dev/null 2>&1 \
        && secret-tool search --all service MailPilot 2>/dev/null | grep -q .; then
        have_secrets=1
    fi
    if [ "${#found[@]}" -eq 0 ] && [ "$have_secrets" -eq 0 ]; then
        echo "Geen configuratie, gegevens of opgeslagen wachtwoorden gevonden."
        if ! command -v secret-tool >/dev/null 2>&1; then
            echo "(secret-tool ontbreekt: opgeslagen wachtwoorden kun je nakijken in 'Wachtwoorden en sleutels', zoek op MailPilot.)"
        fi
        return 0
    fi
    echo
    echo "Je configuratie, gegevens en opgeslagen wachtwoorden staan er nog:"
    for d in "${found[@]}"; do echo "  map         $d"; done
    [ "$have_secrets" -eq 1 ] && echo "  wachtwoord  Secret Service-items met service=MailPilot"
    echo "Dit zijn accounts, concepten, het auditlogboek en de wachtwoorden van je mailaccounts."
    echo "Verwijderen kan niet ongedaan worden gemaakt. Je e-mail op de server blijft staan."
    local answer=""
    read -r -p "Typ VERWIJDER om dit alles definitief te wissen (iets anders = bewaren): " answer || true
    if [ "$answer" != "VERWIJDER" ]; then
        echo "Gegevens en wachtwoorden zijn bewaard."
        return 0
    fi
    for d in "${found[@]}"; do
        rm -rf -- "$d"
        echo "Gewist: $d"
    done
    if [ "$have_secrets" -eq 1 ]; then
        if secret-tool clear service MailPilot; then
            echo "Gewist: Secret Service-items met service=MailPilot"
        else
            echo "Kon de Secret Service-items niet wissen; verwijder ze in 'Wachtwoorden en sleutels'." >&2
        fi
    elif ! command -v secret-tool >/dev/null 2>&1; then
        echo "secret-tool ontbreekt: verwijder opgeslagen wachtwoorden zelf in 'Wachtwoorden en sleutels' (zoek op MailPilot)."
    fi
}

install_binary() {
    local source="${1:-}"
    if [ -z "$source" ]; then
        for c in "$here/mailpilot" "$here/../../target/release/mailpilot"; do
            if [ -f "$c" ]; then source="$c"; break; fi
        done
    fi
    if [ -z "$source" ] || [ ! -f "$source" ]; then
        echo "mailpilot niet gevonden. Bouw eerst (cargo build --release) of geef het pad mee." >&2
        exit 1
    fi
    mkdir -p "$bin_dir"
    install -m 0755 "$source" "$target"
    echo "Geinstalleerd: $target"
    "$target" --version || true
    case ":$PATH:" in
        *":$bin_dir:"*) ;;
        *) echo "Let op: $bin_dir staat niet in je PATH. Voeg het zelf toe aan je shellprofiel of start MailPilot met $target." ;;
    esac
    if ! command -v gnome-keyring-daemon >/dev/null 2>&1 && ! command -v kwalletd6 >/dev/null 2>&1 \
        && ! command -v kwalletd5 >/dev/null 2>&1; then
        echo "Let op: geen Secret Service (gnome-keyring / KWallet) gevonden. Wachtwoorden worden dan niet"
        echo "opgeslagen; MailPilot vraagt ze per sessie. Controleer met: mailpilot doctor"
    fi
    echo "Start met: mailpilot setup"
}

case "${1:-}" in
    --uninstall) uninstall ;;
    -h | --help) sed -n '2,15p' "$0" | sed 's/^# \{0,1\}//' ;;
    *) install_binary "${1:-}" ;;
esac
