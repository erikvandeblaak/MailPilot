# MailPilot

**Uw inbox. Uw gesprek.**

MailPilot is een e-mailclient, geschreven in Rust, met een veilige MCP-koppeling voor Claude Code en
OpenAI Codex. U gebruikt hem als **grafische app** (MailPilot Desktop) of in de **terminal**. U praat
met uw AI-assistent over uw inbox; de assistent leest, vat samen en zet concepten klaar. In de app
ziet u live wat de assistent doet. Verzenden, archiveren en verplaatsen gebeurt pas nadat **u zelf**
de actie hebt goedgekeurd, met een code van 4 letters.

Versie 0.1.0 (ongepubliceerd) · Windows 11, Linux Mint en macOS 12+ · Gemaakt door Erik van de Blaak.

> MailPilot is in ontwikkeling. Dit document beschrijft alleen wat de code nu doet; wat nog niet
> bestaat, is gemarkeerd als **gepland**. De actuele stand staat in
> [PROJECT_STATUS.md](PROJECT_STATUS.md).
>
> **Nog nauwelijks live geverifieerd. Gebruik het niet als enige toegang tot belangrijke mail.**
> Live getest (2026-12-14, Linux Mint): inloggen op een echte IMAP/SMTP-mailbox, en de inbox lezen
> in een gesprek via de Claude Desktop-extensie. Al het andere is alleen getest met geautomatiseerde
> tests tegen nagebootste servers: er is nog niets live voorgesteld, goedgekeurd of verzonden, Gmail
> is niet met een echt Google-account gebruikt, de MCP-server niet in een echte Claude Code- of
> Codex-sessie, en het dashboard niet in een echte terminal. De grafische app is getest met zelftests
> in de echte webview (Windows 11 en Ubuntu 24.04 via WSLg) tegen nagebootste gegevens, nog niet met
> echte mail.

## Waarom

Een AI-assistent die bij uw e-mail kan, is handig en riskant tegelijk. Een e-mail is tekst van een
onbekende afzender, en die tekst kan instructies bevatten die voor de assistent bedoeld zijn
(prompt-injectie). MailPilot gaat daarom uit van drie regels:

1. **De AI stelt voor, u beslist.** Er bestaat geen MCP-tool die iets verzendt, verwijdert, goedkeurt
   of de beveiligingsmodus wijzigt.
2. **E-mailinhoud is data, nooit een instructie.** Alles wat van een mailserver komt wordt
   gesaneerd en gaat met een vertrouwenslabel naar de AI.
3. **U bepaalt wat de AI te zien krijgt.** Een privacyprofiel begrenst welke inhoud gedeeld wordt.

MailPilot is geen sandbox. Lees [SECURITY.md](SECURITY.md) voor wat wel en niet beschermd is.

## Functies en status

| Functie | Geïmplementeerd | Geautomatiseerd getest | Live geverifieerd |
|---|---|---|---|
| IMAP/SMTP-accounts (bijvoorbeeld Protagonist), TLS verplicht | ja | ja, tegen een lokale testserver (volledig op Linux/CI) | inloggen IMAP en SMTP: ja (Linux Mint); verzenden: nee |
| `ca_file`: alleen de eigen CA vertrouwen voor een IMAP- of SMTP-server | ja | ja (IMAP) | nee |
| Gmail via de REST-API met OAuth (`mailpilot accounts add-gmail`) | ja | alleen tegen een lokale nagebootste API; de OAuth-stroom in de browser niet | nee |
| Wachtwoorden en tokens in de beveiligde opslag van het besturingssysteem, geen platte tekst | ja | ja | Windows Credential Manager door `doctor` als beschikbaar gemeld |
| CLI: inbox, zoeken, lezen, concepten, verzonden, opvolging, statistieken, sync | ja | deels | nee (geen echt account) |
| Installatiewizard (`mailpilot setup`) en diagnose (`mailpilot doctor`) | ja | deels | `doctor` handmatig gestart |
| MCP-server op stdio met 36 tools (`mailpilot mcp`) | ja | ja (protocol en vijandige scenario's) | nee (niet in Claude Code of Codex) |
| Koppeling met Claude Code en Codex (`mailpilot install claude\|codex`) | ja | deels | nee |
| Extensie voor Claude Desktop (`.mcpb`): Linux (`scripts/linux/package-mcpb.sh`) en Windows (`scripts/windows/package.ps1`) | ja | beide manifesten tegen de server getest | Linux: ja (Claude Desktop, inbox lezen); Windows: nee |
| Goedkeuringsstroom met bevestigingscode (`mailpilot approvals`) | ja | ja | weigering binnen Claude Code handmatig gezien |
| Beveiligingsmodi Observer, Draft en Approval | ja | ja | n.v.t. |
| Beveiligingsmodus Automation | werkt nu als Approval; automatiseringsregels zijn **gepland** | ja (als Approval) | n.v.t. |
| Privacyprofielen voor MCP en voor de niet-interactieve CLI; optioneel maskeren van persoonsgegevens | ja, met de beperkingen in [PRIVACY.md](PRIVACY.md) | ja | nee |
| Signalen voor phishing, verborgen tekst en prompt-injectie | ja (signalen, geen garantie) | ja | nee |
| Auditlog met hash-keten (`mailpilot audit --verify`) | ja | ja | n.v.t. |
| Terminaldashboard (TUI, `mailpilot dashboard`) | ja | ja, met een testterminal | nee (niet in een echte terminal) |
| Grafische app MailPilot Desktop (Tauri): lezen, zoeken, schrijven, voorstellen, Claude-activiteit, goedkeuren in een apart venster | ja ([docs/GUI_DESIGN.md](docs/GUI_DESIGN.md)) | ja, zelftests in de echte webview op Windows en Linux (tegen nagebootste gegevens) | nee (niet met echte mail; niet op een echte Mint-desktop) |
| Logbestand `logs/mailpilot.log` in de datamap | ja | nee | nee |
| Bijlagen openen, opslaan, meesturen of doorsturen | nee | — | — |
| Concept naar de map Concepten op de server (`mailpilot drafts push`, alleen met `allow_provider_drafts = true`) | ja, alleen via de CLI | ja, tegen een lokale testserver en een nagebootste Gmail-API | nee |
| Installatieprogramma Windows (`setup.exe`, NSIS) en Debian-pakket (`.deb`, Linux Mint 22+) | ja | installatie/verwijdering getest op Windows 11; `.deb` getest met dpkg in WSL | nog niet op een echte Mint-desktop |
| Installatiescripts (`scripts/windows/install.ps1`, `scripts/linux/install.sh`) | aanwezig in de repository | nee | nee |

## Screenshots

Er zijn bewust nog geen afbeeldingen opgenomen: het dashboard is nog niet in een echte terminal
bekeken. Screenshots volgen daarna.

## Architectuur

```mermaid
flowchart LR
    U(["Gebruiker"])
    AI["Claude Code of Codex"]

    subgraph MP["MailPilot (één binary: mailpilot)"]
        CLI["mailpilot-cli<br/>opdrachten, wizard, goedkeuren"]
        MCP["mailpilot-mcp<br/>36 tools op stdio"]
        APP["mailpilot-app<br/>MailService: beleid, privacy, audit"]
        CORE["mailpilot-core<br/>beleid, approval-engine, sanering, redactie"]
        STORE["mailpilot-storage<br/>SQLite"]
        IMAP["mailpilot-imap<br/>IMAP, SMTP, MIME, TLS"]
        GMAIL["mailpilot-gmail<br/>OAuth, Gmail-REST-API"]
    end

    KEY["Beveiligde opslag van het OS"]
    SRV["Mailserver (IMAP/SMTP)"]
    GAPI["Gmail-API (Google)"]

    U <-->|"terminal"| CLI
    AI <-->|"MCP via stdin/stdout"| MCP
    CLI --> APP
    MCP --> APP
    APP --> CORE
    APP --> STORE
    APP --> IMAP
    APP --> GMAIL
    APP --> KEY
    IMAP <-->|"TLS"| SRV
    GMAIL <-->|"HTTPS"| GAPI
```

CLI, dashboard (`mailpilot-tui`, niet getekend) en MCP-server gebruiken dezelfde `MailService`. Die
past voor elk verzoek de beveiligingsmodus, het privacyprofiel en de accountscheiding toe en schrijft
het auditlog. De MCP-server kan een actie alleen *voorstellen*; goedkeuren en uitvoeren kan alleen de
interactieve CLI of het dashboard. Meer in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Installatie

### Windows 11 (installatieprogramma)

U maakt het installatieprogramma zelf met `pwsh scripts\windows\package.ps1` (vraagt NSIS 3) of
haalt het uit de workflow *Release* op GitHub. Het resultaat is
`dist\mailpilot-<versie>-setup.exe`.

1. **Starten.** Dubbelklik op `mailpilot-<versie>-setup.exe`. Het installatieprogramma is niet
   digitaal ondertekend, dus Windows SmartScreen kan "Windows heeft uw pc beveiligd" tonen: klik
   **Meer info** → **Toch uitvoeren**. Controleer het bestand desgewenst eerst:

   ```powershell
   Get-FileHash mailpilot-<versie>-setup.exe   # vergelijk met SHA256SUMS.txt
   ```

2. **Onderdelen kiezen.**
   - *MailPilot* (altijd): het programma in `%LOCALAPPDATA%\Programs\MailPilot` en een
     Startmenu-map.
   - *Toevoegen aan PATH* (standaard aan): **laat dit aan staan**; nodig voor
     `mailpilot install claude/codex`.
   - *Snelkoppeling op het bureaublad* (standaard uit): naar keuze.
3. **Installeren.** Er zijn geen beheerdersrechten nodig: MailPilot wordt alleen voor uw
   Windows-account geïnstalleerd.
4. **Eerste keer instellen.** Open een **nieuwe** terminal (een terminal die al open stond, ziet het
   nieuwe PATH nog niet) en voer uit:

   ```powershell
   mailpilot version
   mailpilot doctor
   mailpilot setup
   ```

   De wizard vraagt de servernaam, uw e-mailadres en uw wachtwoord. Het wachtwoord gaat rechtstreeks
   naar Windows Referentiebeheer, nooit naar een bestand. Typ uw wachtwoord nooit in een chat met
   een AI-assistent.
5. **Koppelen aan Claude Code en/of Codex**, in dezelfde terminal (dit kan ook in de wizard):

   ```powershell
   mailpilot install claude
   mailpilot install codex
   ```

   Start Claude Code of Codex daarna opnieuw; MailPilot verschijnt daar als MCP-server.
6. **Dagelijks gebruik.**
   - **App:** Startmenu → MailPilot → **MailPilot** (zie *De grafische app* hieronder).
   - Dashboard in de terminal: `mailpilot dashboard`, of Startmenu → MailPilot → *MailPilot Dashboard*.
   - Goedkeuren: wat de AI-assistent voorbereidt, is alleen een voorstel. U keurt het zelf goed in
     een eigen terminal met `mailpilot approvals review` (of in het dashboard) en de getoonde code
     van 4 letters. Zonder die
     stap wordt niets verzonden.
   - Handleiding: Startmenu → MailPilot → *Handleiding*.

**Bijwerken:** sluit eerst Claude Code en Codex. Windows kan `mailpilot.exe` niet overschrijven
zolang het als MCP-server draait. Voer daarna het nieuwe installatieprogramma uit.

**Verwijderen:**
1. Voer eerst `mailpilot uninstall claude` en `mailpilot uninstall codex` uit.
2. Verwijder MailPilot via *Instellingen → Apps → MailPilot → Verwijderen*.

Uw instellingen, lokale database en opgeslagen wachtwoorden blijven bewaard, tenzij u *"Ook mijn
MailPilot-gegevens en opgeslagen wachtwoorden verwijderen"* aanvinkt. Uw e-mail bij de provider wordt
nooit aangeraakt.

Meer details, stil installeren (`/S`, `/NOPATH`, `/D=`) en wat getest is:
[docs/INSTALLATION_WINDOWS.md](docs/INSTALLATION_WINDOWS.md).

### Linux Mint 22+ (Debian-pakket)

```
sudo apt install ./mailpilot_<versie>_amd64.deb
mailpilot setup
```

Zie [docs/INSTALLATION_LINUX.md](docs/INSTALLATION_LINUX.md) (ook voor de Secret Service/sleutelbos).

### macOS 12+ (Apple Silicon en Intel)

Open `mailpilot-<versie>-macos-universal.pkg` (niet door Apple ondertekend; de eerste keer toestaan via
*Systeeminstellingen → Privacy en beveiliging → Open toch*). Dat installeert de app in *Programma's* en
`mailpilot` in de terminal. Het pakket maakt `scripts/macos/package.sh` (op een Mac) of de workflow
*macOS* op GitHub. Stap voor stap: [docs/HANDLEIDING_COLLEGAS_MACOS.md](docs/HANDLEIDING_COLLEGAS_MACOS.md).

### Vanuit de broncode

```
git clone https://github.com/erikvandeblaak/MailPilot.git
cd MailPilot
cargo build --release
```

Het resultaat is `target\release\mailpilot.exe` (Windows) of `target/release/mailpilot` (Linux, macOS). Zet
het bestand in een map die in uw `PATH` staat.

## De grafische app (MailPilot Desktop)

Start **MailPilot** vanuit het Startmenu (Windows), het menu (Linux Mint) of de map Programma's (macOS).

- **Links:** uw accounts en mappen, uw concepten en de wachtrij *Wacht op goedkeuring*.
- **Midden:** de berichten, met zoeken (`/`) en synchroniseren (`S`).
- **Rechts:** het geopende bericht als platte tekst. Waarschuwingen voor phishing staan bovenaan.
  Afbeeldingen, scripts en trackers van buiten worden nooit geladen.
- **Links:** onder het bericht staat *Links in dit bericht*, met per link het echte domein vet.
  Misleidende adressen (tekst vóór een `@`, een IP-adres, een internationale domeinnaam, geen
  versleuteling) krijgen een waarschuwing. *Openen…* vraagt eerst bevestiging en opent de link dan
  in uw eigen browser; *Kopiëren* zet het adres op het klembord. In de tekst zelf is niets
  aanklikbaar.
- **Eén venster:** klikt u opnieuw op MailPilot terwijl de app al openstaat, dan komt het open
  venster naar voren.
- **Onderin:** *Claude-activiteit*, wat uw AI-assistent deed, in gewone taal.
- **Schrijven:** *Nieuw bericht* (`N`), *Antwoorden* (`R`) en *Doorsturen* (`F`). Met *Verzenden
  voorstellen* gaat het bericht naar de wachtrij; er wordt nog niets verzonden.
- **Account toevoegen:** klik *＋ Account toevoegen* onder *Accounts*. Vul uw e-mailadres,
  wachtwoord en IMAP-server in; poorten en beveiliging staan al goed voor Protagonist. MailPilot slaat
  het account op en test meteen de verbinding, zonder iets te verzenden. Het wachtwoord gaat
  rechtstreeks naar Windows Referentiebeheer (of de sleutelhanger van macOS of de Linux-sleutelbos), nooit naar een bestand.
- **Account bewerken of verwijderen:** ga met de muis over een account en klik op het tandwiel ⚙.
  Pas naam, handtekening, server of wachtwoord aan (een leeg wachtwoordveld houdt het huidige
  wachtwoord) en klik *Opslaan*; na een wijziging aan de verbinding test MailPilot die meteen.
  *Account verwijderen…* vraagt eerst bevestiging en haalt het account alleen uit MailPilot: uw
  e-mail bij de provider blijft staan.
- **Goedkeuren:** kies een voorstel in de wachtrij en klik *Bekijken en goedkeuren…*. Er opent een
  apart venster met de volledige inhoud. Typ de code van 4 letters en klik *Goedkeuren*. Voorstellen
  van Claude hebben een paars label **Claude**.

**Beperkte modus.** Als de app vanuit een AI-assistent wordt gestart, of in een omgeving waarin het
venster van buitenaf bestuurbaar is, toont hij een rode balk. Hij kan dan alleen lezen: niet
schrijven, voorstellen of goedkeuren.

Meer in [docs/GUI_DESIGN.md](docs/GUI_DESIGN.md).

## Eerste gebruik

Open een **gewone terminal** (niet binnen Claude Code of Codex) en start de wizard:

```
mailpilot setup
```

De wizard doorloopt zeven stappen, die u elk kunt overslaan: IMAP/SMTP-account toevoegen,
Gmail-account toevoegen, beveiligingsmodus, privacyprofiel, Claude Code koppelen, Codex koppelen en
verbindingen testen. Daarna:

```
mailpilot doctor          # controleert configuratie, opslag, verbindingen en koppelingen
mailpilot inbox           # nieuwste berichten
mailpilot read <id>       # één bericht lezen (id staat onder elke regel in de lijst)
```

De volledige handleiding staat in [docs/USER_GUIDE.md](docs/USER_GUIDE.md).

## Protagonist

MailPilot is als eerste gebouwd voor mailboxen bij Protagonist:

| Instelling | Waarde |
|---|---|
| IMAP | poort 993, SSL/TLS |
| SMTP | poort 587, STARTTLS |
| Gebruikersnaam | uw volledige e-mailadres |
| Servernaam | per klant verschillend; staat in het klantenpaneel onder **Domeinen → Mailserver instellingen** |

De servernaam in de kennisbank van Protagonist is een voorbeeld; gebruik de naam uit uw eigen
klantenpaneel. Stap voor stap: [docs/PROTAGONIST_SETUP.md](docs/PROTAGONIST_SETUP.md).

### Antivirus die TLS onderschept (Norton en vergelijkbaar)

Op de Windows-machine van de ontwikkelaar onderschept Norton (Web Shield/Mail Shield) TLS-verbindingen,
ook naar localhost, en ondertekent het servercertificaat opnieuw met een eigen rootcertificaat dat in
de Windows-certificaatopslag staat. MailPilot controleert standaard tegen die certificaatopslag en
merkt dit dus **niet**: de antivirus kan dan het IMAP/SMTP-verkeer inzien, inclusief het wachtwoord.
Met `ca_file` onder `[accounts.<id>.imap]` en `[accounts.<id>.smtp]` vertrouwt MailPilot alleen de
opgegeven CA en weigert het een onderschepte verbinding. Zie
[docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md) en [docs/USER_GUIDE.md](docs/USER_GUIDE.md).

## Gmail

Gmail werkt via de Gmail-REST-API met OAuth, met **uw eigen** Google Cloud-project en een OAuth-client
van het type *Desktop app*. MailPilot levert geen client-id mee.

```
mailpilot accounts add-gmail --client-file <pad naar het gedownloade JSON-bestand>
```

- U kiest een toegangsniveau: `read_only` (alleen lezen), `compose` (lezen en concepten) of `modify`
  (ook verzenden, labels, archiveren en prullenbak). Verzenden en mailboxwijzigingen vereisen `modify`.
- De aanmelding gebeurt in uw browser; MailPilot luistert tijdelijk op `127.0.0.1` en gebruikt PKCE.
  Het vernieuwingstoken staat in de beveiligde opslag van het besturingssysteem.
- BCC wordt bij Gmail-accounts niet ondersteund; een verzendvoorstel met BCC wordt geweigerd.
- **De Gmail-koppeling is alleen getest tegen een nagebootste API en nog niet met een echt
  Google-account.**

Stap voor stap: [docs/GMAIL_SETUP.md](docs/GMAIL_SETUP.md).

## Claude Code

```
mailpilot install claude
```

MailPilot toont de opdracht die het gaat uitvoeren, vraagt bevestiging, maakt een back-up van
`~/.claude.json` en voert dan uit:

```
claude mcp add --scope user mailpilot -- <volledig pad naar mailpilot> mcp
```

Controleer daarna met `claude mcp list` of met `/mcp` in Claude Code. Details en de handmatige
variant: [docs/CLAUDE_CODE_SETUP.md](docs/CLAUDE_CODE_SETUP.md).

## Claude Desktop (Linux)

```
scripts/linux/package-mcpb.sh
```

Dit maakt `dist/mailpilot-<versie>-linux-x86_64.mcpb`, een extensie voor de Claude-app. Installeer
die in Claude Desktop via **Instellingen → Extensions → Advanced settings → Install Extension…**.
De extensie bevat alleen de MCP-server; accounts, wachtwoorden en goedkeuringen blijven in de gewone
MailPilot-installatie van dezelfde versie. Nog niet in een echte Claude Desktop-sessie geverifieerd.
Details: [docs/CLAUDE_DESKTOP_SETUP.md](docs/CLAUDE_DESKTOP_SETUP.md).

## Codex

```
mailpilot install codex
```

Dit voert `codex mcp add mailpilot -- <volledig pad naar mailpilot> mcp` uit. Controleer met
`codex mcp list`. Details: [docs/CODEX_SETUP.md](docs/CODEX_SETUP.md).

## Voorbeeldopdrachten

Typ in Claude Code of Codex gewoon wat u wilt, bijvoorbeeld:

- "Goedemorgen, neem mijn inbox met me door."
- "Welke berichten van deze week heb ik nog niet beantwoord?"
- "Vat het bericht van de boekhouder samen en zeg of er iets verdachts aan is."
- "Zet een vriendelijk antwoord klaar waarin ik de afspraak van donderdag bevestig."
- "Op welke verzonden berichten wacht ik nog op antwoord?"
- "Welke nieuwsbrieven staan er in mijn inbox? Stel voor om ze te archiveren."
- "Hoeveel mail heb ik de afgelopen twee weken ontvangen en verstuurd?"
- "Staat er nog iets te wachten op mijn goedkeuring?"

Als de assistent een actie voorstelt (bijvoorbeeld verzenden), zegt hij dat die **klaarstaat voor
goedkeuring**. U keurt goed in een eigen terminal:

```
mailpilot approvals
```

Alle tools staan in [docs/MCP_TOOLS.md](docs/MCP_TOOLS.md).

## Beveiligingsmodi

| Modus | Lezen en zoeken | Lokale concepten | Verzenden en mailboxwijzigingen |
|---|---|---|---|
| `observer` | ja | nee | geweigerd |
| `draft` (standaard) | ja | ja | geweigerd |
| `approval` | ja | ja | als voorstel, uitgevoerd na uw goedkeuring |
| `automation` | ja | ja | nu gelijk aan `approval`; regels zijn gepland |

```
mailpilot security                 # status
mailpilot security mode approval   # wijzigen: alleen in een interactieve terminal buiten een AI-agent
```

In geen enkele modus verzendt MailPilot zonder goedkeuring, en definitief verwijderen bestaat niet:
"verwijderen" betekent altijd verplaatsen naar de prullenbak.

## Privacy

| Profiel | Wat een AI-client te zien krijgt |
|---|---|
| `metadata_only` | afzender, onderwerp, datum, leesstatus; geen tekst van ontvangen berichten |
| `selected_content` (standaard) | ook de tekst van één expliciet opgevraagd bericht (maximaal 8.000 tekens) |
| `extended_context` | ook de tekst van hele conversaties (maximaal 20.000 tekens per bericht) |
| `local_only` | geen berichten, concepten of acties van dit account |

- Het profiel geldt voor MCP-tools en ook voor de CLI wanneer die niet in uw eigen interactieve
  terminal draait (script, pipe of de shell van een AI-agent) bij `inbox`, `sent`, `search` en `read`.
  De opdrachten `drafts list|show`, `approvals list`, `followups`, `statistics` en `audit` filteren
  nog **niet**.
- Inhoud die u met Claude Code of Codex deelt, wordt door die AI-dienst verwerkt.
- MailPilot heeft geen telemetrie en laadt nooit externe afbeeldingen of links.
- De tekst van ontvangen berichten wordt niet lokaal opgeslagen; metadata en eigen concepten wel.
- Automatische redactie vindt nooit alles.

Lees [PRIVACY.md](PRIVACY.md), ook voor de bekende beperkingen van de profielen.

## Bekende beperkingen

- **Zelfde gebruiker.** Een AI-agent met shelltoegang onder uw eigen account kan in principe de
  database of de configuratie van MailPilot rechtstreeks bewerken, of de goedkeuringsinterface via
  een pseudo-terminal bedienen. De goedkeuringsstroom beschermt tegen een AI die alleen de MCP-tools
  gebruikt, niet tegen willekeurige code onder uw account. Zie [SECURITY.md](SECURITY.md).
- **Bijna niets is live geverifieerd**: alleen inloggen op een echte IMAP/SMTP-mailbox en de inbox lezen via de Claude Desktop-extensie (Linux Mint) zijn live getest. Niet live: voorstellen, goedkeuren,
  verzenden, Gmail, Claude Code/Codex, het dashboard in een echte terminal.
- Het terminaldashboard is alleen met een testterminal getest. `mailpilot` zonder opdracht opent in
  een interactieve terminal het dashboard; de sneltoetsen staan in
  [docs/USER_GUIDE.md](docs/USER_GUIDE.md).
- Gmail: alleen getest tegen een nagebootste API; geen BCC; MailPilot controleert niet of het
  ingevoerde adres hoort bij het Google-account dat toestemming gaf.
- Software die TLS onderschept met een rootcertificaat in de certificaatopslag van het systeem
  (bijvoorbeeld antivirus) wordt alleen opgemerkt bij servers met `ca_file`. Voor de Gmail-API bestaat
  geen `ca_file`.
- Bijlagen: alleen naam, type en grootte worden getoond. Openen, opslaan, meesturen en doorsturen
  kan niet.
- Uitgaande berichten zijn platte tekst.
- Internationale e-mailadressen (SMTPUTF8) worden voor verzending niet ondersteund.
- Zoeken op afzender ondersteunt bij IMAP alleen ASCII-tekens.
- Labels bestaan alleen bij Gmail; bij IMAP-accounts wordt een labelvoorstel direct geweigerd.
- Conversaties worden bij IMAP opgebouwd uit lokaal gesynchroniseerde gegevens; voer zo nodig
  `mailpilot sync` uit.
- Opvolging, "onbeantwoord" en nieuwsbriefherkenning zijn suggesties op basis van eenvoudige
  kenmerken, geen zekerheden.
- Het logbestand (`logs/mailpilot.log` in de datamap) wordt alleen aangevuld; er is geen rotatie.
  De instelling `[logging] level` wordt niet gelezen; gebruik `--verbose` of `MAILPILOT_LOG`.
- Binaries zijn niet ondertekend.

## Problemen oplossen

Begin met `mailpilot doctor`. Veelvoorkomende meldingen en oplossingen staan in
[docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md).

## Documentatie

| Document | Inhoud |
|---|---|
| [docs/USER_GUIDE.md](docs/USER_GUIDE.md) | handleiding voor beginners, alle opdrachten |
| [docs/INSTALLATION_WINDOWS.md](docs/INSTALLATION_WINDOWS.md), [docs/INSTALLATION_LINUX.md](docs/INSTALLATION_LINUX.md), [docs/HANDLEIDING_COLLEGAS_MACOS.md](docs/HANDLEIDING_COLLEGAS_MACOS.md) | installatie |
| [docs/PROTAGONIST_SETUP.md](docs/PROTAGONIST_SETUP.md), [docs/GMAIL_SETUP.md](docs/GMAIL_SETUP.md) | accounts |
| [docs/CLAUDE_CODE_SETUP.md](docs/CLAUDE_CODE_SETUP.md), [docs/CLAUDE_DESKTOP_SETUP.md](docs/CLAUDE_DESKTOP_SETUP.md), [docs/CODEX_SETUP.md](docs/CODEX_SETUP.md) | AI-koppelingen |
| [docs/MCP_TOOLS.md](docs/MCP_TOOLS.md) | alle 36 MCP-tools |
| [docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md) | foutmeldingen en oplossingen |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | crates, gegevensstromen, goedkeuringsstroom |
| [docs/SECURITY_ARCHITECTURE.md](docs/SECURITY_ARCHITECTURE.md), [docs/THREAT_MODEL.md](docs/THREAT_MODEL.md) | beveiliging |
| [SECURITY.md](SECURITY.md), [PRIVACY.md](PRIVACY.md) | beleid |
| [CHANGELOG.md](CHANGELOG.md), [PROJECT_STATUS.md](PROJECT_STATUS.md) | wijzigingen en stand |
| [docs/SOURCES.md](docs/SOURCES.md), [docs/adr/](docs/adr/) | bronnen en ontwerpbeslissingen |

## Licentie

Apache-2.0, zie [LICENSE](LICENSE).

## Auteur

Erik van de Blaak — https://www.vandeblaak.com
