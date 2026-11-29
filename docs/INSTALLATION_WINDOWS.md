# MailPilot installeren op Windows 11

MailPilot 0.1.0 is nog niet gepubliceerd. U kunt het installatieprogramma zelf maken
(`scripts\windows\package.ps1`, vraagt NSIS) of de workflow *Release* op GitHub laten bouwen; beide
leveren niet-ondertekende bestanden. Daarnaast kunt u MailPilot vanuit de broncode bouwen (zie hieronder).

## Installatieprogramma (aanbevolen)

`mailpilot-<versie>-setup.exe` installeert MailPilot **alleen voor uw Windows-account**; er zijn
geen beheerdersrechten, geen Rust en geen andere software nodig. U maakt het bestand met
`pwsh scripts\windows\package.ps1` (vraagt NSIS 3; het staat daarna in `dist\`) of haalt het uit de
workflow *Release* op GitHub.

### Stap 1: het installatieprogramma starten

Dubbelklik op `mailpilot-<versie>-setup.exe`. Het installatieprogramma is **niet digitaal
ondertekend**. Windows SmartScreen kan daarom "Windows heeft uw pc beveiligd" tonen: klik
**Meer info** → **Toch uitvoeren**. Controleer het bestand desgewenst eerst:

```powershell
Get-FileHash mailpilot-<versie>-setup.exe   # vergelijk met SHA256SUMS.txt
```

### Stap 2: onderdelen kiezen

| Onderdeel | Standaard | Wat het doet |
|---|---|---|
| MailPilot | altijd | Programma in `%LOCALAPPDATA%\Programs\MailPilot`, Startmenu-map *MailPilot* (Dashboard, Setup, Doctor, Handleiding), vermelding onder *Instellingen > Apps* |
| Toevoegen aan PATH | aan | Voegt de installatiemap toe aan uw **gebruikers**-PATH, zodat `mailpilot` in elke nieuwe terminal werkt. **Laat dit aan staan**: `mailpilot install claude/codex` heeft het nodig |
| Grafische app | aan | De app **MailPilot** (Startmenu). Vraagt Microsoft Edge WebView2, dat in Windows 11 zit |
| Snelkoppeling op het bureaublad | uit | Snelkoppeling naar de app (of naar het dashboard als de app niet is gekozen) |

Klik daarna op **Installeren**.

### Stap 3: eerste keer instellen

Open een **nieuwe** terminal (een terminal die al open stond, ziet het nieuwe PATH nog niet) en
voer uit:

```powershell
mailpilot version
mailpilot doctor
mailpilot setup
```

De wizard vraagt de servernaam, uw e-mailadres en uw wachtwoord (zie
[PROTAGONIST_SETUP.md](PROTAGONIST_SETUP.md)). Het wachtwoord gaat rechtstreeks naar Windows
Referentiebeheer, nooit naar een bestand. Typ uw wachtwoord nooit in een chat met een AI-assistent.

### Stap 4: koppelen aan Claude Code en/of Codex

In dezelfde terminal (dit kan ook als stap in de wizard):

```powershell
mailpilot install claude
mailpilot install codex
```

Start Claude Code of Codex daarna opnieuw; MailPilot verschijnt daar als MCP-server.

### Stap 5: dagelijks gebruik

- **App:** Startmenu → MailPilot → **MailPilot**. Goedkeuren kan daar ook: *Bekijken en goedkeuren…*
  opent een apart venster waar u de code van 4 letters typt.
- **Dashboard:** `mailpilot dashboard`, of Startmenu → MailPilot → *MailPilot Dashboard*.
- **Goedkeuren:** wat de AI-assistent voorbereidt, is alleen een voorstel. U keurt het zelf goed in
  een eigen terminal met `mailpilot approvals review` (of in het dashboard) en de getoonde code van
  4 letters. Zonder die stap wordt niets verzonden.
- **Handleiding:** Startmenu → MailPilot → *Handleiding* (opent in Kladblok).

### Bijwerken

Sluit eerst Claude Code en Codex (of verbreek daar de MCP-verbinding): Windows kan `mailpilot.exe`
niet overschrijven zolang het als MCP-server draait. Voer daarna het nieuwe installatieprogramma uit;
het gebruikt dezelfde map en laat uw gegevens staan.

### Verwijderen

1. Verwijder eerst de koppelingen: `mailpilot uninstall claude` en `mailpilot uninstall codex`
   (het verwijderscherm herinnert u hieraan).
2. Verwijder MailPilot via *Instellingen > Apps > MailPilot > Verwijderen*.

Het programma, de snelkoppelingen en de PATH-vermelding worden verwijderd. Uw configuratie, lokale
database en de wachtwoorden in Windows Referentiebeheer blijven **bewaard**, tenzij u in het
verwijderprogramma expliciet *"Ook mijn MailPilot-gegevens en opgeslagen wachtwoorden verwijderen"*
aanvinkt. Uw e-mail bij de provider wordt nooit aangeraakt.

### Stil installeren en verwijderen (beheer)

`mailpilot-<versie>-setup.exe /S`: met `/NOPATH` blijft het PATH ongewijzigd, met `/D=<map>` (als
laatste argument) kiest u een andere map. Een stille verwijdering (`uninstall.exe /S`) verwijdert
nooit gegevens.

### Wat getest is

Getest (2026-11-29, Windows 11): installeren met en zonder PATH, opnieuw installeren over een
bestaande installatie (geen dubbele PATH-vermelding), een installatiemap met spaties en haakjes,
stil verwijderen (map, Startmenu, registervermelding en PATH-vermelding weg; PATH exact hersteld;
gegevens bewaard) en het verwijderscript voor gegevens (alleen exacte MailPilot-vermeldingen in
Referentiebeheer). Het PATH wordt ruw in het register bewerkt: vermeldingen als `%USERPROFILE%\bin` en
het registertype blijven ongewijzigd; na verwijderen is de registerwaarde byte-voor-byte gelijk aan
ervoor. Een map die al in uw PATH stond, wordt bij verwijderen niet weggehaald. Niet getest: de
grafische schermen, een echte Nederlandstalige `cmdkey`-uitvoer (gesimuleerd) en een omgeving waar
groepsbeleid PowerShell-scripts blokkeert (de PATH-stap mislukt dan zichtbaar).

## Installatiescript (alternatief, zip)

Het script `scripts/windows/install.ps1` staat in de repository; het is bij het bijwerken van
deze documentatie niet opnieuw uitgeprobeerd. U voert het uit vanuit de hoofdmap van de repository:

```powershell
pwsh scripts\windows\install.ps1
```

Lees een script altijd door voordat u het uitvoert. U kunt in plaats daarvan ook de stappen
hieronder volgen.

## Wat u nodig hebt om zelf te bouwen

Voor het installatieprogramma hebt u alleen Windows 11 en een terminal nodig. Om MailPilot of het
installatieprogramma zelf te bouwen:

| Onderdeel | Waarom |
|---|---|
| Windows 11 | het platform waarop MailPilot wordt ontwikkeld |
| Git | om de broncode op te halen |
| Rust (stable, via [rustup](https://rustup.rs)) | de workspace vraagt minimaal Rust 1.89; `rust-toolchain.toml` kiest het kanaal `stable` |
| Microsoft C++ Build Tools (MSVC) | Rust op Windows heeft de MSVC-linker nodig, en twee afhankelijkheden (de ingebouwde SQLite en de cryptobibliotheek `ring`) compileren C-code |
| Windows Credential Manager | staat standaard aan; MailPilot bewaart hier uw wachtwoorden |
| Een terminal | Windows Terminal met PowerShell wordt aanbevolen |

Optioneel: Claude Code en/of Codex, als u MailPilot met een AI-assistent wilt gebruiken.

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

## Eerste keer instellen (zelf gebouwd)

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

## Bijwerken (zelf gebouwd)

```powershell
git pull
cargo build --release
Copy-Item target\release\mailpilot.exe "$env:LOCALAPPDATA\Programs\MailPilot\" -Force
```

Sluit eerst Claude Code en Codex, of verbreek daar de MCP-verbinding: Windows kan een programma dat
draait niet overschrijven. De database wordt bij de eerstvolgende start zo nodig automatisch
bijgewerkt naar een nieuwere indeling.

## Verwijderen (zelf gebouwd)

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
