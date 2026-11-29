# MailPilot installeren op Windows 11

MailPilot wordt in deze versie (0.1.0, ongepubliceerd) vanuit de broncode gebouwd. Er zijn nog geen
kant-en-klare of ondertekende installatiebestanden.

## Wat u nodig hebt

| Onderdeel | Waarom |
|---|---|
| Windows 11 | het platform waarop MailPilot wordt ontwikkeld |
| Git | om de broncode op te halen |
| Rust (stable, via [rustup](https://rustup.rs)) | de workspace vraagt minimaal Rust 1.89; `rust-toolchain.toml` kiest het kanaal `stable` |
| Microsoft C++ Build Tools (MSVC) | Rust op Windows heeft de MSVC-linker nodig, en twee afhankelijkheden (de ingebouwde SQLite en de cryptobibliotheek `ring`) compileren C-code |
| Windows Credential Manager | staat standaard aan; MailPilot bewaart hier uw wachtwoorden |
| Een terminal | Windows Terminal met PowerShell wordt aanbevolen |

Optioneel: Claude Code en/of Codex, als u MailPilot met een AI-assistent wilt gebruiken.

## Installatiescript

Het script `scripts/windows/install.ps1` staat in de repository; het is bij het bijwerken van
deze documentatie niet opnieuw uitgeprobeerd. U voert het uit vanuit de hoofdmap van de repository:

```powershell
pwsh scripts\windows\install.ps1
```

Lees een script altijd door voordat u het uitvoert. U kunt in plaats daarvan ook de stappen
hieronder volgen.

## Bouwen vanuit de broncode

1. Installeer Rust met rustup en de C++ Build Tools (de installatie van rustup wijst de weg).
   Controleer:

   ```powershell
   rustc --version
   cargo --version
   ```

2. Haal de broncode op en bouw:

   ```powershell
   git clone <url-van-deze-repository>
   cd MailPilot
   cargo build --release
   ```

   De eerste keer worden alle afhankelijkheden gedownload en gecompileerd; dat duurt even.

3. Het programma staat nu in `target\release\mailpilot.exe`. Controleer:

   ```powershell
   .\target\release\mailpilot.exe version
   ```

4. Zet het programma op een vaste plek die in uw `PATH` staat. Bijvoorbeeld:

   ```powershell
   New-Item -ItemType Directory -Force "$env:LOCALAPPDATA\Programs\MailPilot" | Out-Null
   Copy-Item target\release\mailpilot.exe "$env:LOCALAPPDATA\Programs\MailPilot\"
   ```

   Voeg die map daarna toe aan uw gebruikers-`PATH` (Instellingen → Systeem → Info → Geavanceerde
   systeeminstellingen → Omgevingsvariabelen) en open een nieuwe terminal.

   **Kies de plek voordat u een AI-client koppelt.** `mailpilot install` legt het volledige pad van
   het programma vast in de configuratie van Claude Code of Codex. Verplaatst u `mailpilot.exe`
   later, voer dan `mailpilot install claude` of `mailpilot install codex` opnieuw uit.

5. Controleer:

   ```powershell
   mailpilot version
   mailpilot doctor
   ```

## Eerste keer instellen

```powershell
mailpilot setup
```

Zie [USER_GUIDE.md](USER_GUIDE.md) en [PROTAGONIST_SETUP.md](PROTAGONIST_SETUP.md).

## Waar MailPilot gegevens bewaart

| Wat | Locatie |
|---|---|
| Configuratie | `%APPDATA%\vandeblaak\MailPilot\config\config.toml` |
| Database | `%LOCALAPPDATA%\vandeblaak\MailPilot\data\mailpilot.db` |
| Back-ups van de configuratie van Claude Code/Codex | `%LOCALAPPDATA%\vandeblaak\MailPilot\data\backups\` |
| Logmap (`mailpilot.log`: waarschuwingen en fouten) | `%LOCALAPPDATA%\vandeblaak\MailPilot\data\logs\` |
| Wachtwoorden | Windows Credential Manager (Referentiebeheer → Windows-referenties), service `MailPilot` |

`mailpilot config` toont de werkelijke paden. MailPilot zet op Windows zelf geen toegangsrechten; de
bestanden zijn beschermd door de rechten van uw profielmap.

### Een apart profiel

Met de omgevingsvariabele `MAILPILOT_HOME` zet u alles onder één map, met een eigen servicenaam in
Credential Manager. Handig om te proberen zonder uw echte profiel te raken:

```powershell
$env:MAILPILOT_HOME = "C:\Temp\mailpilot-test"
mailpilot doctor
```

Als `MAILPILOT_HOME` is ingesteld wanneer u `mailpilot install claude` of `mailpilot install codex`
uitvoert, wordt die variabele ook aan de koppeling meegegeven.

## Bijwerken

```powershell
git pull
cargo build --release
Copy-Item target\release\mailpilot.exe "$env:LOCALAPPDATA\Programs\MailPilot\" -Force
```

Sluit eerst Claude Code en Codex, of verbreek daar de MCP-verbinding: Windows kan een programma dat
draait niet overschrijven. De database wordt bij de eerstvolgende start zo nodig automatisch
bijgewerkt naar een nieuwere indeling.

## Verwijderen

1. Verwijder de koppelingen: `mailpilot uninstall claude` en `mailpilot uninstall codex`.
2. Verwijder elk account: `mailpilot accounts remove <account>`. Dat wist ook de wachtwoorden uit
   Credential Manager.
3. Verwijder `mailpilot.exe`.
4. Verwijder de mappen `%APPDATA%\vandeblaak\MailPilot` en `%LOCALAPPDATA%\vandeblaak\MailPilot`.

## Bekende aandachtspunten op Windows

- **Antivirus.** Een zelfgebouwd, niet-ondertekend programma kan door een virusscanner worden
  onderzocht of vertraagd bij de eerste start.
- **Kleuren en tekens.** MailPilot gebruikt Unicode-tekens (✓, ●, lijnen). Windows Terminal toont die
  goed; de oude console (`conhost`) mogelijk niet. Gebruik `--no-color` als kleuren storen.
- **`claude` of `codex` als `.cmd`-bestand.** MailPilot start zulke bestanden via `cmd /d /c` en
  weigert paden of argumenten met tekens die `cmd.exe` zou interpreteren (`& | < > ^ % " !`). Zet
  `mailpilot.exe` daarom in een map zonder zulke tekens in het pad.

Problemen? Zie [TROUBLESHOOTING.md](TROUBLESHOOTING.md).
