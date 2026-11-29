# MailPilot installeren op Linux (Linux Mint)

MailPilot wordt in deze versie (0.1.0, ongepubliceerd) vanuit de broncode gebouwd. Het doelplatform
is Linux Mint; ontwikkeling en validatie gebeuren op Windows 11 en in WSL met Ubuntu 24.04 (de basis
van Mint 22).

> **Stand van de Linux-validatie.** Wat er op Linux daadwerkelijk is getest, staat in
> [../PROJECT_STATUS.md](../PROJECT_STATUS.md). Deze handleiding beschrijft wat de code doet; ze
> claimt geen test op een echte Mint-desktop.

## Wat u nodig hebt

| Onderdeel | Waarom |
|---|---|
| Git | om de broncode op te halen |
| Rust (stable, via [rustup](https://rustup.rs), per gebruiker) | de workspace vraagt minimaal Rust 1.89 |
| Een C-compiler (`build-essential`) | twee afhankelijkheden (de ingebouwde SQLite en de cryptobibliotheek `ring`) compileren C-code |
| **Een Secret Service met een ontgrendelde sleutelbos** (bijvoorbeeld GNOME Keyring) | MailPilot bewaart wachtwoorden uitsluitend daar |
| Een terminal met UTF-8 | voor de tekens in de uitvoer |

```bash
sudo apt update
sudo apt install git build-essential
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

## De Secret Service: verplicht voor wachtwoorden

MailPilot bewaart wachtwoorden via de Secret Service (D-Bus). Er is **geen terugval naar een
wachtwoordbestand**: zonder werkende Secret Service kan MailPilot geen wachtwoord opslaan en dus geen
account gebruiken.

- Op een gewone desktopsessie (Cinnamon, MATE, Xfce, GNOME) draait meestal al een sleutelbos die bij
  het inloggen wordt ontgrendeld. Controleer het met `mailpilot doctor`: de regel
  **Beveiligde opslag** moet `[OK]` zijn.
- Ontbreekt de dienst, installeer en start dan bijvoorbeeld GNOME Keyring en log opnieuw in:

  ```bash
  sudo apt install gnome-keyring libsecret-tools
  ```

- Is de sleutelbos vergrendeld, dan meldt MailPilot *"Geen toegang tot de beveiligde opslag
  (vergrendeld of geweigerd)."* Ontgrendel de sleutelbos (bijvoorbeeld via *Wachtwoorden en
  sleutels*) en probeer het opnieuw.
- **Zonder grafische sessie** (SSH, server, WSL) is er doorgaans geen Secret Service. MailPilot
  werkt dan niet met accounts, tenzij u zelf een Secret Service met D-Bus-sessie opzet. Dat valt
  buiten deze handleiding.

De sleutelbos beschermt tegen andere gebruikers en tegen het lezen van bestanden, niet tegen
programma's die onder uw eigen account draaien terwijl de sleutelbos ontgrendeld is. Zie
[../SECURITY.md](../SECURITY.md).

## Debian-pakket (aanbevolen voor Linux Mint 22)

```bash
sudo apt install ./mailpilot_<versie>_amd64.deb
```

Het pakket bevat `/usr/bin/mailpilot`, een menu-item *MailPilot* (opent het dashboard in een
terminal), het pictogram en de handleidingen in `/usr/share/doc/mailpilot/`. Afhankelijkheden:
`libc6 (>= 2.39)` — dus **Linux Mint 22 of nieuwer** (Ubuntu 24.04-basis); Linux Mint 21 wordt met
dit pakket niet ondersteund. `gnome-keyring` wordt aanbevolen (standaard aanwezig op Mint) voor de
opslag van wachtwoorden.

Verwijderen: `sudo apt remove mailpilot`. Uw gegevens in `~/.config/mailpilot` en
`~/.local/share/mailpilot` en de wachtwoorden in de sleutelbos blijven bewaard; verwijder die
desgewenst zelf (of gebruik `scripts/linux/install.sh --uninstall`, dat daarvoor apart om
bevestiging vraagt).

Getest (2026-11-29, Ubuntu 24.04 in WSL, zonder sudo): pakketmetadata en -inhoud, installeren en
verwijderen met `dpkg` in een aparte root (alle bestanden weer weg, gebruikersgegevens onaangeroerd),
`mailpilot version`, `doctor` en de MCP-server vanuit het geïnstalleerde pakket. **Niet getest op een
echte Linux Mint-desktop** (menu-item, pictogram en GNOME Keyring).

## Installatiescript (alternatief, tar.gz)

Het script `scripts/linux/install.sh` staat in de repository. Het is niet op een echte
Linux Mint-installatie geverifieerd. U voert het uit vanuit de hoofdmap van de repository:

```bash
bash scripts/linux/install.sh
```

Lees een script altijd door voordat u het uitvoert. U kunt in plaats daarvan ook de stappen
hieronder volgen.

## Bouwen vanuit de broncode

```bash
git clone <url-van-deze-repository>
cd MailPilot
cargo build --release
./target/release/mailpilot version
```

Zet het programma op een vaste plek in uw `PATH`:

```bash
mkdir -p ~/.local/bin
install -m 0755 target/release/mailpilot ~/.local/bin/mailpilot
mailpilot version
```

Staat `~/.local/bin` nog niet in uw `PATH`, log dan opnieuw in of voeg de map toe in `~/.profile`.

**Kies de plek voordat u een AI-client koppelt.** `mailpilot install` legt het volledige pad van het
programma vast in de configuratie van Claude Code of Codex. Verplaatst u het programma later, voer
`mailpilot install claude` of `mailpilot install codex` dan opnieuw uit.

## Eerste keer instellen

```bash
mailpilot doctor
mailpilot setup
```

Zie [USER_GUIDE.md](USER_GUIDE.md) en [PROTAGONIST_SETUP.md](PROTAGONIST_SETUP.md).

## Waar MailPilot gegevens bewaart

| Wat | Locatie | Rechten |
|---|---|---|
| Configuratie | `~/.config/mailpilot/config.toml` | map `0700`, bestand `0600` |
| Database | `~/.local/share/mailpilot/mailpilot.db` | map `0700`, bestand `0600` |
| Back-ups van de configuratie van Claude Code/Codex | `~/.local/share/mailpilot/backups/` | bestanden `0600` |
| Logmap (`mailpilot.log`: waarschuwingen en fouten) | `~/.local/share/mailpilot/logs/` | map `0700` |
| Wachtwoorden | Secret Service, service `MailPilot` | — |

`mailpilot config` toont de werkelijke paden.

### Een apart profiel

Met `MAILPILOT_HOME` zet u alles onder één map, met een eigen servicenaam in de sleutelbos:

```bash
MAILPILOT_HOME=/tmp/mailpilot-test mailpilot doctor
```

Als `MAILPILOT_HOME` is ingesteld wanneer u `mailpilot install claude` of `mailpilot install codex`
uitvoert, wordt die variabele ook aan de koppeling meegegeven.

## Bijwerken

```bash
git pull
cargo build --release
install -m 0755 target/release/mailpilot ~/.local/bin/mailpilot
```

De database wordt bij de eerstvolgende start zo nodig automatisch bijgewerkt naar een nieuwere
indeling.

## Verwijderen

1. Verwijder de koppelingen: `mailpilot uninstall claude` en `mailpilot uninstall codex`.
2. Verwijder elk account: `mailpilot accounts remove <account>`. Dat wist ook de wachtwoorden uit de
   sleutelbos.
3. Verwijder het programma: `rm ~/.local/bin/mailpilot`.
4. Verwijder de gegevens: `rm -r ~/.config/mailpilot ~/.local/share/mailpilot`.

## Voor ontwikkelaars: valideren in WSL

Vanaf Windows draait `pwsh scripts/linux-check.ps1` de fmt-check, clippy en alle tests in WSL
(Ubuntu). Het script kopieert de repository naar de WSL-thuismap (bouwen via `/mnt/c` wordt
vermeden) en zet `MAILPILOT_HOME` op een tijdelijke map. In WSL is meestal geen Secret Service
aanwezig; de tests hebben die niet nodig.

Problemen? Zie [TROUBLESHOOTING.md](TROUBLESHOOTING.md).
