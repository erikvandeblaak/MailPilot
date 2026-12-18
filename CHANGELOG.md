# Changelog

Alle noemenswaardige wijzigingen in MailPilot staan in dit bestand. De indeling volgt
[Keep a Changelog](https://keepachangelog.com/nl/1.1.0/); versienummers volgen
[Semantic Versioning](https://semver.org/lang/nl/).

## [0.1.0] — ongepubliceerd

Eerste versie, in ontwikkeling. Er is nog geen release uitgebracht.

### Toegevoegd

**macOS 12+ (Apple Silicon en Intel)**

- Installatiepakket `mailpilot-<versie>-macos-universal.pkg` (app in Programma's, `mailpilot` in de
  Terminal) en Claude Desktop-extensie `mailpilot-<versie>-macos-universal.mcpb`, gebouwd door
  `scripts/macos/package.sh`. Niet door Apple ondertekend. De workflow macOS draait op een echte Mac alle
  tests, een proef met de sleutelhanger, de zelftests van de app en een installatie van het pakket; de
  workflow Release levert de bestanden mee. Handleiding: `docs/HANDLEIDING_COLLEGAS_MACOS.md`. **Nog niet
  met Claude Desktop op een Mac getest.**
- De wachtwoordvraag in de terminal verschijnt pas als het meelezen op het scherm uit staat (Linux
  en macOS); wie meteen begon te typen, kon het begin van het wachtwoord zien.
- `DYLD_*`-variabelen zetten de app in beperkte modus, net als `LD_PRELOAD` op Linux.

**Claude Desktop (Linux en Windows)**

- Windows-extensie `mailpilot-<versie>-windows-x86_64.mcpb` (`packaging/mcpb/manifest.windows.json`),
  gebouwd door `scripts/windows/package.ps1` met een MCP-zelftest; de workflow Release levert beide
  `.mcpb`-pakketten. Handleiding voor collega's: `docs/HANDLEIDING_COLLEGAS_WINDOWS.md`. **Nog niet op
  Windows gebouwd of getest.**

- Extensie voor Claude Desktop (`.mcpb`, manifest 0.3, type binary) met `packaging/mcpb/manifest.json`
  en `scripts/linux/package-mcpb.sh`. De extensie bevat alleen `mailpilot mcp`, vraagt geen
  wachtwoord of instellingen en gebruikt de configuratie, database en sleutelbos van de gewone
  installatie. Een test controleert dat het manifest precies de tools van de server noemt.
  Handleiding: `docs/CLAUDE_DESKTOP_SETUP.md`. **Nog niet in een echte Claude Desktop-sessie
  geverifieerd.**

**Concepten bij de provider**

- `mailpilot drafts push <id>` zet een kopie van een lokaal concept in de map Concepten op de server
  (IMAP `APPEND` met `\Draft`, Gmail `POST /drafts`), alleen met
  `[security] allow_provider_drafts = true` en nooit in Observer. Elke push maakt een nieuwe kopie;
  een eerdere kopie wordt nooit vervangen of verwijderd (die kan in een andere client bewerkt zijn).
  Het privacyprofiel geldt: buiten een vertrouwde interface wordt een `local_only`-account geweigerd.
  BCC blijft als `Bcc`-header in de kopie staan; een concept zonder ontvanger krijgt geen
  nep-ontvanger meer.
  Tests tegen de nagebootste IMAP-server en Gmail-API en voor het beleid; niet geverifieerd met een
  echte server of mailclient.

**Accounts en verbindingen**

- IMAP/SMTP-accounts (als eerste Protagonist): mappen, berichtenlijsten, zoeken, berichten lezen,
  verzenden via SMTP, kopie in "Verzonden".
- TLS verplicht: impliciete TLS of STARTTLS, certificaatcontrole tegen de certificaatopslag van het
  besturingssysteem, geen terugval naar onversleuteld.
- Optie `ca_file` per `[accounts.<id>.imap]` en `[accounts.<id>.smtp]`: als die is ingesteld, wordt
  voor die server **alleen** de CA uit dat PEM-bestand vertrouwd (pinning); de hostnaamcontrole blijft
  aan. Een door lokale software (bijvoorbeeld antivirus) onderschepte verbinding wordt dan geweigerd.
- Gmail-accounts via de Gmail-REST-API (crate `mailpilot-gmail`): OAuth 2.0 met loopback-redirect op
  `127.0.0.1` en PKCE (S256) via uw eigen Google Cloud-client; lezen, zoeken, conversaties, labels,
  archiveren, prullenbak, herstellen en verzenden. Toegangsniveaus `read_only`, `compose` en `modify`
  (`gmail_access`). Herhaalpogingen alleen voor idempotente aanroepen; een verzending wordt nooit
  herhaald. Het vernieuwingstoken staat in de beveiligde opslag van het besturingssysteem.
  **Alleen getest tegen een lokale nagebootste API; niet geverifieerd met een echt Google-account.**
- BCC wordt bij Gmail-accounts geweigerd bij het voorstellen van een verzending, omdat MailPilot nooit
  een Bcc-header schrijft en de Gmail-API ontvangers uit de headers afleidt.
- Wachtwoorden in de beveiligde opslag van het besturingssysteem (Windows Credential Manager, Secret
  Service); geen terugval naar platte tekst. Optioneel een apart SMTP-wachtwoord.
- Strikte `config.toml`: onbekende sleutels en sleutels die op een geheim lijken worden geweigerd;
  atomair opslaan.
- `MAILPILOT_HOME` voor een geïsoleerd profiel (eigen map en eigen servicenaam in de sleutelbos).

**CLI (`mailpilot`)**

- `setup` (wizard), `accounts list|add|add-gmail|remove|test|password`, `inbox`, `search`, `read [--risk]`,
  `sent`, `drafts list|show|new|delete|send`, `followups`, `statistics`, `sync`,
  `security status|mode`, `privacy status|profile`, `approvals list|review|cancel|resolve`,
  `audit [--verify]`, `doctor`, `config`, `install claude|codex`, `uninstall claude|codex`, `mcp`,
  `version`.
- `accounts add-gmail [--client-file <pad>]`; `doctor` controleert ook Gmail-accounts; bij
  `accounts remove` wordt het Gmail-token bij Google ingetrokken (lukt dat niet, dan meldt MailPilot
  dat).
- Globale opties `--json`, `--no-color`, `--verbose`; onderscheidende exitcodes per foutsoort.
- Logbestand `<datamap>/logs/mailpilot.log`; diagnostiek op stderr alleen met `--verbose`.
- Terminaldashboard (`mailpilot dashboard`, ratatui). Getest met een testterminal; nog niet in een
  echte interactieve terminal geverifieerd.
- Nederlandse foutmeldingen met oorzaak en aanwijzingen.

**MCP-server (`mailpilot mcp`)**

- Stdio-server op basis van de officiële Rust-SDK `rmcp`, met 36 tools: accounts (3), lezen (8),
  concepten (5), actievoorstellen (8), actiestatus (3), analyse (6), beveiliging en privacy (3).
- Geen tool om goed te keuren, uit te voeren, de modus of het privacyprofiel te wijzigen, bestanden te
  lezen, opdrachten te draaien of URL's op te halen.
- Serverinstructies en toolannotaties; gestructureerde uitvoer met vertrouwenslabel voor
  e-mailinhoud.
- `install`/`uninstall` registreren de server via `claude mcp add --scope user` en `codex mcp add`,
  met voorvertoning van de opdracht, bevestiging en een back-up van het configuratiebestand van de
  client.

**Beveiliging**

- Beveiligingsmodi Observer, Draft (standaard), Approval en Automation (gedraagt zich nu als
  Approval).
- Goedkeuringsstroom: actievoorstellen met SHA-256-hash over de volledige inhoud, goedkeuring
  gebonden aan de getoonde hash, eenmalig bruikbaar, met vervaltijd; toestandsovergangen met
  compare-and-swap.
- Vertrouwde goedkeuringsinterface in de CLI: vereist een interactieve terminal, weigert in een
  gedetecteerde AI-agentomgeving en vraagt een willekeurige bevestigingscode van vier letters. De
  code in de CLI wordt zonder modulo-afwijking getrokken (rejection sampling); als de
  toevalsgenerator van het besturingssysteem faalt, wordt goedkeuren geweigerd.
- De handtekening van het account is onderdeel van de concepttekst: zichtbaar in de voorvertoning en
  gedekt door de hash. Bij het verzenden wordt niets meer toegevoegd.
- Per concept kan maar één verzendvoorstel tegelijk openstaan.
- Een draaiende MCP-server neemt wijzigingen in `config.toml` door een ander MailPilot-proces
  (bijvoorbeeld een strengere modus of een strenger privacyprofiel) bij het eerstvolgende verzoek
  over. Een ongeldig nieuw bestand wordt genegeerd; de vorige instellingen blijven gelden.
- Windows: `.cmd`-bestanden van AI-clients worden gestart met `cmd /d /s /c` en aanhalingstekens;
  argumenten met tekens die `cmd.exe` interpreteert worden geweigerd.
- Goedkeuringsvoorvertoning die niets weglaat en stuurtekens zichtbaar maakt.
- Beleid opnieuw gecontroleerd bij goedkeuren en bij uitvoeren.
- Onzekere verzendingen krijgen de status "Onbekende uitkomst"; nooit automatisch opnieuw
  verzenden; `approvals resolve` met controle in de map Verzonden.
- Sanering van onbetrouwbare tekst (ANSI/OSC-reeksen, stuurtekens, bidi- en onzichtbare tekens);
  HTML wordt tekst; geen externe inhoud.
- Signalen voor phishing (onder meer afwijkend Reply-To, misleidende afzendernaam, verdachte links,
  gevaarlijke bijlagen, verborgen tekst) en prompt-injectie.
- Auditlog met hash-keten, bewaartermijn en verificatie; elke MCP-toolaanroep wordt vastgelegd
  (alleen de toolnaam).
- Accountscheiding: bericht- en conversatie-id's zijn aan een account gebonden; de afzender volgt
  altijd uit het account.

**Privacy**

- Privacyprofielen `metadata_only`, `selected_content` (standaard), `extended_context` en
  `local_only`, globaal en per account.
- Optioneel maskeren van e-mailadressen, telefoonnummers en IBAN's in inhoud voor AI-clients; altijd
  maskeren van herkende geheimen.
- Geen telemetrie; de tekst van ontvangen berichten wordt niet lokaal opgeslagen.
- Het privacyprofiel geldt voor elke interface behalve het dashboard en de interactieve CLI, dus ook
  voor de CLI in een script of in de shell van een AI-agent (`inbox`, `sent`, `search`, `read`,
  concepten maken en voorstellen).
- Accounts met `local_only` zijn voor MCP-tools verborgen in openstaande acties, actiestatus,
  concepten, opvolging, onbeantwoord, statistieken, briefingtellingen, accountstatus en
  mogelijkheden; concepten maken, wijzigen en verzending voorstellen wordt voor zulke accounts
  geweigerd.
- Bij `metadata_only` wordt berichttekst ook in actievoorvertoningen en conceptweergaven voor
  AI-clients achtergehouden, en beveiligingssignalen die uit de berichttekst komen worden zonder
  details gemeld.

**Analyse**

- Metadatacache met `sync`; statistieken per dag en per account; opvolging van verzonden berichten
  zonder waargenomen antwoord; onbeantwoorde ontvangen berichten; briefinggegevens;
  opruimkandidaten (mogelijke nieuwsbrieven); stijlvoorbeelden uit verzonden berichten.

**Documentatie**

- README, gebruikershandleiding, installatie-, koppelings- en probleemoplossingsgidsen,
  MCP-toolreferentie, architectuur, beveiligingsarchitectuur, dreigingsmodel, bronnen en ADR's.

### Beveiliging

- Afhankelijkheden bijgewerkt voor nieuwe RustSec-adviezen: `lettre` 0.11.26 (RUSTSEC-2026-0665 t/m
  -0669, onder meer header- en SMTP-commando-injectie), `serde_json` 1.0.157 (RUSTSEC-2026-0649,
  -0650, -0659) en `serde` 1.0.230 (1.0.229 was ingetrokken). Ondergrenzen in `Cargo.toml` verhoogd.
- Het terminaldashboard buiten een vertrouwde terminal (bijvoorbeeld gestart in een AI-agent)
  gebruikte voor alle serviceaanroepen `Interface::Tui`. Alleen de interface zelf blokkeerde
  goedkeuren; het privacyprofiel gold niet. Nu gebruikt zo'n dashboard `Interface::Cli`: het
  privacyprofiel geldt (ook voor concepten, acties, opvolging en statistieken via de `*_for`-functies
  en het nieuwe `MailService::pending_for`) en de service weigert zelf goedkeuren, afwijzen en
  instellingen wijzigen. Zo'n dashboard is nu bovendien alleen-lezen, net als de app in beperkte
  modus: niet schrijven, beantwoorden, doorsturen, voorstellen of concepten wijzigen. Anders kon
  een antwoord de door het profiel verborgen tekst citeren, of kon opslaan de echte concepttekst
  vervangen door de maskeringstekst. Accounts en synchronisatie volgen het privacyprofiel
  (`visible_to`, `sync_for`).

### Nog niet geverifieerd

- Geen enkele functie is getest met een echt Protagonist- of Gmail-account, in een echte Claude
  Code- of Codex-sessie, of (voor het dashboard) in een echte interactieve terminal. Zie
  [PROJECT_STATUS.md](PROJECT_STATUS.md).

### Nog niet in deze versie

- Automatiseringsregels voor de modus Automation: gepland; de modus gedraagt zich als Approval.
- Bijlagen openen, opslaan, meesturen of doorsturen.
- Concepten opslaan bij de provider vanuit CLI, dashboard of MCP.
- BCC bij Gmail-accounts.
- Privacyfilter op de CLI-opdrachten `drafts list|show`, `approvals list`, `followups`, `statistics`
  en `audit` wanneer die niet-interactief of binnen een AI-agent draaien.
- Ondertekende binaries.
