# MailPilot — architectuur

Dit document beschrijft de opbouw van MailPilot 0.1.0: de crates, de gegevensstromen en de
goedkeuringsstroom. De beveiligingskant staat uitgebreider in
[SECURITY_ARCHITECTURE.md](SECURITY_ARCHITECTURE.md) en [THREAT_MODEL.md](THREAT_MODEL.md); de
ontwerpbeslissingen staan in [adr/](adr/).

> Dit document beschrijft wat de code doet. Wat geautomatiseerd getest is en wat nog niet live is
> geverifieerd (geen echt mailaccount, geen echte Claude Code- of Codex-sessie, geen echte terminal
> voor het dashboard) staat in [../PROJECT_STATUS.md](../PROJECT_STATUS.md).

## 1. Uitgangspunten

1. **Eén binary, geen daemon.** `mailpilot` is de CLI, de MCP-server (`mailpilot mcp`) en het
   dashboard (`mailpilot dashboard`). Processen delen één SQLite-database; er is geen achtergronddienst en geen
   IPC (ADR 0004).
2. **Eén ingang voor alle interfaces.** CLI, dashboard en MCP-server roepen dezelfde `MailService`
   aan en geven daarbij aan welke `Interface` het verzoek doet. Beleid, privacy, accountscheiding en
   audit zitten in die ene laag.
3. **De kern doet geen I/O.** `mailpilot-core` bevat de regels; netwerk, schijf en sleutelbos zitten
   in andere crates (ADR 0001).
4. **Ports & adapters.** De applicatielaag kent een mailprovider alleen via de traits `MailProvider`
   en `MailSender`. Verzenden staat bewust op een aparte trait en is alleen bereikbaar via de
   uitvoering van een goedgekeurde actie.
5. **De AI stelt voor, de mens beslist.**

## 2. Crates

```mermaid
flowchart TD
    CLI["mailpilot-cli<br/>binary: mailpilot"]
    TUI["mailpilot-tui<br/>dashboard"]
    MCP["mailpilot-mcp<br/>MCP-server op stdio"]
    APP["mailpilot-app<br/>MailService, config, paden, sleutelbos"]
    IMAP["mailpilot-imap<br/>IMAP, SMTP, MIME, TLS"]
    GMAIL["mailpilot-gmail<br/>OAuth, Gmail-REST-API"]
    STORE["mailpilot-storage<br/>SQLite"]
    CORE["mailpilot-core<br/>model, beleid, approval, sanering"]

    CLI --> MCP
    CLI --> TUI
    CLI --> APP
    CLI --> GMAIL
    TUI --> APP
    MCP --> APP
    APP --> IMAP
    APP --> GMAIL
    APP --> STORE
    APP --> CORE
    GMAIL --> IMAP
    GMAIL --> CORE
    IMAP --> CORE
    STORE --> CORE
    MCP --> CORE
    CLI --> CORE
```

| Crate | Verantwoordelijkheid | Belangrijkste modules |
|---|---|---|
| `mailpilot-core` | Domeinmodel en regels, zonder I/O | `model`, `ids` (account-gebonden `MessageKey`/`ThreadKey`), `policy` (modi, profielen, `evaluate`), `approval` (acties, hash, toestandsmachine, voorvertoning), `sanitize`, `injection`, `phishing`, `redact`, `provider` (traits), `error` |
| `mailpilot-storage` | Lokale opslag in SQLite (rusqlite, meegecompileerd) | concepten, acties met compare-and-swap, goedkeuringen, auditlog met hash-keten (`audit`), metadatacache, synchronisatiestand, migraties (`schema`) |
| `mailpilot-imap` | Adapter voor IMAP/SMTP | `imap` (provider op async-imap), `smtp` (verzender op lettre), `mime` (lezen, HTML naar tekst, opbouwen), `tls` (rustls; certificaatopslag van het OS, of met `ca_file` uitsluitend de opgegeven CA; STARTTLS), `utf7` (mapnamen) |
| `mailpilot-gmail` | Adapter voor Gmail (ADR 0007) | `oauth` (loopback-redirect op `127.0.0.1`, PKCE S256, `state`, verversen, intrekken; toegangsniveaus `Access`), `api` (REST-client op reqwest: token verversen, herhaalpogingen alleen voor idempotente aanroepen, `call_once` zonder herhaling voor verzenden en concepten), `provider` (`GmailProvider` implementeert `MailProvider` en `MailSender`) |
| `mailpilot-app` | Applicatielaag | `service` (`MailService`), `config`, `paths`, `credentials`, `factory` (bedrading van IMAP/SMTP en Gmail), `views` (weergaven met privacyfilter), `analysis`, `testkit` |
| `mailpilot-mcp` | MCP-server (rmcp), 36 tools | `lib` |
| `mailpilot-cli` | De opdracht `mailpilot` | `args`, `cmd`, `setup` (wizard, `accounts add`, `accounts add-gmail`), `doctor`, `approvals`, `install`, `term`, `main` (logging) |
| `mailpilot-tui` | Terminaldashboard (ratatui) | `app`, `ui`, `editor`, `theme` |

### De Gmail-adapter

- `mailpilot-gmail` hergebruikt uit `mailpilot-imap` de TLS-configuratie (`tls::client_config`: rustls
  met `ring` en de certificaatopslag van het OS) en de MIME-code (`mime::summary_from_headers`,
  `parse_full`, `build_outgoing`). Er is geen tweede MIME- of TLS-implementatie.
- `factory::RealFactory` kiest per account op `provider`: `imap_smtp` → `ImapProvider` + `SmtpSender`,
  `gmail` → één `GmailProvider` voor zowel lezen als verzenden. Het vernieuwingstoken komt bij elke
  verversing uit de sleutelbos (`SecretKind::GmailRefreshToken`); het toegangstoken staat alleen in
  het geheugen.
- **Herhaalpogingen.** `GmailApi::call` probeert bij HTTP 429, 5xx, een 403 met een
  snelheidslimiet-reden of een netwerkfout hoogstens drie keer opnieuw, met oplopende wachttijd, en
  ververst één keer het token bij 401. `GmailApi::call_once` (voor `messages.send` en het opslaan van
  een concept) herhaalt alleen na een 401; een 5xx of een verbroken verbinding wordt
  `SendOutcome::Unknown`, een 4xx `Rejected`.
- **Toegangsniveau lokaal afgedwongen.** `GmailProvider` weigert mailboxwijzigingen en verzenden
  zonder `Access::Modify`, vóór er een verzoek naar Google gaat.
- **Afbeelding op het model.** Mappen zijn labels; archiveren verwijdert INBOX; prullenbak is
  `messages.trash` (nooit definitief verwijderen); verplaatsen voegt het doellabel toe en verwijdert
  INBOX; conversaties komen van Gmail zelf.
- **Getest tegen een lokale nagebootste API** (`tests/mock_api.rs`, via `GmailApi::with_endpoints`),
  niet tegen Google.

## 3. Componenten tijdens gebruik

```mermaid
flowchart LR
    U(["Gebruiker"])
    AI["AI-client<br/>Claude Code of Codex"]
    LLM["AI-dienst"]

    subgraph P1["Proces: mailpilot (interactief)"]
        CLI["CLI / dashboard<br/>Interface: cli_interactive / tui"]
        S1["MailService"]
    end

    subgraph P2["Proces: mailpilot mcp (kindproces van de AI-client)"]
        MCP["MCP-server<br/>Interface: mcp"]
        S2["MailService"]
    end

    DB[("mailpilot.db<br/>SQLite, WAL")]
    CFG["config.toml"]
    KEY["Sleutelbos van het OS"]
    SRV["Mailserver<br/>IMAP 993 / SMTP 587<br/>of Gmail-API (HTTPS)"]

    U <--> CLI
    AI <-->|"JSON-RPC via stdin/stdout"| MCP
    AI <--> LLM
    CLI --> S1
    MCP --> S2
    S1 <--> DB
    S2 <--> DB
    S1 <-->|"lezen en schrijven"| CFG
    S2 -.->|"alleen lezen"| CFG
    S1 --> KEY
    S2 --> KEY
    S1 <-->|"TLS"| SRV
    S2 <-->|"TLS, alleen lezen"| SRV
```

De twee processen weten niets van elkaar; ze ontmoeten elkaar in de database en in `config.toml`. Het
MCP-proces kan een actie in de database zetten. Alleen het interactieve proces kan haar goedkeuren en
uitvoeren, en alleen dat proces verzendt (via SMTP of de Gmail-API) of wijzigt de mailbox.

**Configuratie opnieuw lezen.** Elke aanroep van `MailService::config()` vergelijkt de wijzigingstijd
en grootte van `config.toml` met de laatst geladen versie (`refresh_config`). Is het bestand
gewijzigd, dan wordt het opnieuw gelezen en gevalideerd en worden de providerverbindingen opnieuw
opgebouwd. Zo past een al draaiende MCP-server een strengere modus of een strenger privacyprofiel toe
bij het eerstvolgende verzoek. Is het nieuwe bestand ongeldig, dan blijven de vorige, gevalideerde
instellingen gelden en komt er een waarschuwing in het logbestand.

## 4. De applicatielaag: `MailService`

Elke operatie krijgt een `Interface` mee:

| Interface | Wie | Mag goedkeuren en instellingen wijzigen |
|---|---|---|
| `mcp` | de MCP-server | nee |
| `cli` | de CLI zonder interactieve terminal (script, pipe), of binnen een AI-agent | nee |
| `cli_interactive` | de CLI in een echte terminal buiten een AI-agent | ja |
| `tui` | het dashboard in een interactieve terminal buiten een AI-agent | ja |
| `automation` | gereserveerd voor automatiseringsregels (gepland) | nee |

Wat de service per verzoek doet:

- **Privacypoort** (`ai_gate`): voor elke interface die niet mag goedkeuren (`mcp`, `cli`,
  `automation`) wordt een account met het profiel `local_only` geweigerd bij lezen, zoeken, mappen,
  conversaties, concepten maken en wijzigen, beantwoorden, doorsturen en verzending voorstellen. In
  gecombineerde overzichten wordt zo'n account stil overgeslagen.
- **Inhoudsbeleid** (`content_policy`): voor dezelfde interfaces bepaalt het profiel of en hoeveel
  tekst in een weergave komt; alleen `tui` en `cli_interactive` krijgen alles.
- **Actieweergave** (`action_view_for`): een actie van een `local_only`-account is voor die
  interfaces onzichtbaar; mag de interface de berichttekst niet zien, dan wordt die in de
  voorvertoning vervangen (`views::action_view_without_body`).
- **Signalen** (`views::message_view`): als de tekst wordt achtergehouden, krijgen signalen die uit de
  berichttekst komen een vaste melding zonder details.
- **Beleid** (`policy::evaluate`): voor elke actie met een extern gevolg. De uitkomst is weigeren of
  "goedkeuring vereist"; er is geen directe uitvoering van verzenden of mailboxwijzigingen.
- **Accountscheiding**: een `MessageKey` bevat het account en de providersoort;
  `ensure_account` weigert een sleutel bij het verkeerde account. De afzender wordt altijd uit de
  accountconfiguratie genomen.
- **Audit**: voorbereiden, goedkeuren, uitvoeren, weigeren, configuratiewijzigingen en elke
  MCP-toolaanroep.
- **Onderhoud bij het openen**: verlopen acties markeren, vastgelopen uitvoeringen (ouder dan 15
  minuten) herstellen naar "Onbekende uitkomst", bewaartermijn van het auditlog toepassen.

Bekende gaten in deze laag (zie ook [../PRIVACY.md](../PRIVACY.md)):

- Een aantal servicefuncties krijgt geen `Interface` mee en filtert dus niet zelf: `drafts`,
  `get_draft`, `followups`, `unanswered`, `statistics`, `pending`, `action`. De MCP-server filtert de
  uitkomst daarvan zelf (`ai_metadata_allowed`, `action_view_for`, `statistics_ai`, `draft_out_for`).
  De CLI gebruikt daarvoor de `*_for`-varianten met `cmd::local_iface()`: `drafts_for`,
  `pending_views`, `followups_for`, `statistics_for`, `audit_for` (tests `untrusted_cli_*` in
  `service_flow.rs`).
- `prepare_mailbox` roept de privacypoort aan vóór het aanmaken van de actie, en `cancel` behandelt een
  actie van een `local_only`-account voor een niet-vertrouwde interface als niet bestaand
  (`local_only_actions_can_be_neither_created_nor_cancelled_by_untrusted_interfaces`).
- `mail_accounts` en `mail_audit` filteren op profiel. `mail_privacy_status` noemt bewust ook de id
  van een `local_only`-account; `mail_security_status` telt en toont geweigerde acties over alle
  accounts.
- Voor de modus Automation bestaat nog geen regelmechanisme; `evaluate` behandelt haar als Approval.
- `save_provider_draft` wordt alleen door de CLI aangeroepen (`mailpilot drafts push <id>`), niet door
  MCP, dashboard of app. Het beleid staat het alleen toe met `allow_provider_drafts = true` en nooit in
  Observer. De opdracht vraagt geen mens: ook een script of de shell van een AI-agent kan hem
  uitvoeren zodra de instelling aan staat. Het privacyprofiel geldt wel (`ai_gate`, `local_only`
  geweigerd). Elke push maakt een nieuwe kopie; een eerdere kopie blijft staan.

## 5. Gegevensstroom: een bericht lezen via MCP

```mermaid
sequenceDiagram
    autonumber
    participant AI as AI-client
    participant MCP as mailpilot-mcp
    participant SVC as MailService
    participant IMAP as mailpilot-imap
    participant SRV as Mailserver
    participant DB as SQLite

    AI->>MCP: mail_read(message_id)
    MCP->>MCP: parameters strikt parsen, MessageKey::parse
    MCP->>SVC: read(key, Interface::Mcp)
    SVC->>SVC: ai_gate: privacyprofiel van het account
    SVC->>IMAP: get_message(key)
    IMAP->>SRV: FETCH via TLS (zonder het bericht als gelezen te markeren)
    SRV-->>IMAP: ruwe MIME
    IMAP-->>SVC: MailMessage (HTML naar tekst)
    SVC->>SVC: phishing::analyse → signalen (incl. injectie, verborgen tekst)
    SVC->>SVC: content_policy → message_view: saneren, inkorten, redigeren
    SVC->>DB: auditregel mcp.read
    SVC-->>MCP: MessageView met trust-label en security_signals
    MCP->>DB: auditregel mcp.tool_call (alleen toolnaam)
    MCP-->>AI: structuredContent
```

Op de grens naar de AI-client gebeurt het volgende met tekst van de mailserver:

1. **Saneren** (`sanitize`): terminal-escapes, stuurtekens, bidi-tekens en onzichtbare tekens
   verdwijnen.
2. **Begrenzen**: tekst alleen als het profiel dat toestaat, tot het maximum van het profiel.
3. **Redigeren** (`redact`): herkende geheimen altijd; e-mailadressen, telefoonnummers en IBAN's als
   `redact_personal_data` aan staat.
4. **Labelen**: `trust = { source: "external_email", trusted: false, … }`.

De tekst van ontvangen berichten wordt niet in de database bewaard; alleen metadata gaat naar de
cache.

## 6. De goedkeuringsstroom

```mermaid
sequenceDiagram
    autonumber
    actor Mens as Gebruiker
    participant AI as AI-client
    participant MCP as mailpilot mcp
    participant DB as SQLite
    participant CLI as mailpilot approvals
    participant SRV as Mailserver

    AI->>MCP: mail_prepare_send(draft_id)
    MCP->>MCP: policy::evaluate(modus, send)
    alt Observer of Draft
        MCP-->>AI: policy_violation, met uitleg
    else Approval of Automation
        MCP->>MCP: PendingAction::new → content_hash (SHA-256)
        MCP->>DB: actie opslaan (awaiting_approval) + audit action.prepared
        MCP-->>AI: voorvertoning, action_id, check_code
        Note over AI,MCP: De MCP-server stopt hier. Er is geen tool om goed te keuren.
        Mens->>CLI: mailpilot approvals (eigen terminal)
        CLI->>CLI: require_human: echte TTY, geen agentomgeving
        CLI->>DB: actie opnieuw lezen
        CLI-->>Mens: volledige voorvertoning (sanitize::visible)
        Mens->>CLI: g + bevestigingscode van vier letters
        CLI->>CLI: beleid opnieuw controleren tegen de huidige modus
        CLI->>DB: approve_action(getoonde hash) — awaiting_approval → approved
        CLI->>DB: begin_execution — approved → executing (compare-and-swap, eenmalig)
        CLI->>SRV: exact de goedgekeurde inhoud uitvoeren
        alt geaccepteerd
            CLI->>DB: succeeded
        else geweigerd
            CLI->>DB: failed
        else verbinding verloren op een onzeker moment
            CLI->>DB: unknown_outcome
            Note over CLI,DB: Geen automatische herhaling. Daarna: approvals resolve.
        end
        CLI->>DB: audit action.approved / action.executing / action.executed
    end
```

Eigenschappen die de code afdwingt:

- **Hash over de volledige inhoud.** `PendingAction::compute_hash` neemt SHA-256 over id, account,
  soort, de volledige payload (afzender, ontvangers, onderwerp, tekst), aanmaak- en vervaltijd, nonce,
  aanvragende interface en toelichting.
- **Binding aan wat getoond is.** De CLI geeft de hash van de getoonde actie mee aan
  `approve_and_execute`; wijkt de opgeslagen actie af, dan wordt geweigerd.
- **Eenmalig.** De overgang `approved → executing` gebeurt met compare-and-swap in één transactie.
- **Vervaltijden.** Wachten op goedkeuring: standaard 3.600 seconden
  (`pending_action_ttl_seconds`). Tussen goedkeuren en uitvoeren: standaard 300 seconden
  (`approval_timeout_seconds`).
- **Beleid twee keer opnieuw gecontroleerd**: bij goedkeuren en bij uitvoeren, tegen de modus van dat
  moment.
- **Uitvoering gebruikt de goedgekeurde payload**, niet het concept zoals het er op dat moment
  uitziet. Er wordt bij het verzenden niets toegevoegd: de handtekening van het account is al bij het
  maken van het concept onder de tekst gezet (`signature_block`) en valt dus onder de voorvertoning
  en de hash.
- **Eén open verzendvoorstel per concept.** `prepare_send` weigert als voor hetzelfde concept al een
  actie in `awaiting_approval` of `approved` staat.
- **Afzender = account.** `prepare_send` en de uitvoering weigeren als het `From`-adres van het
  concept niet het adres van het account is.
- **Gmail en BCC.** `prepare_send` weigert een concept met BCC-ontvangers voor een Gmail-account,
  omdat MailPilot nooit een Bcc-header schrijft en de Gmail-API ontvangers uit de headers afleidt.
- **Labels.** `prepare_mailbox` weigert een labelactie voor een IMAP-account al bij het voorstellen.
- **Menselijke drempel**: `term::require_human` plus een willekeurige code van vier letters. In de
  CLI komt de code uit de toevalsgenerator van het OS met rejection sampling (geen modulo-afwijking);
  faalt die generator, dan wordt niet goedgekeurd (`term::confirmation_code`). Het dashboard maakt zijn
  code uit een willekeurige UUID met modulo (`mailpilot-tui/src/app.rs`, `code()`), dus zonder
  rejection sampling. Het is een extra drempel, geen beveiligingsgrens (zie §9).

### Toestanden van een actie

```mermaid
stateDiagram-v2
    [*] --> prepared
    prepared --> awaiting_approval
    prepared --> cancelled
    awaiting_approval --> approved: goedkeuren (mens)
    awaiting_approval --> rejected: afwijzen (mens)
    awaiting_approval --> cancelled: annuleren
    awaiting_approval --> expired: vervaltijd
    approved --> executing: begin_execution
    approved --> cancelled
    approved --> expired
    executing --> succeeded
    executing --> failed
    executing --> unknown_outcome
    unknown_outcome --> succeeded: reconciliatie of gebruiker
    unknown_outcome --> failed: gebruiker
    succeeded --> [*]
    failed --> [*]
    rejected --> [*]
    cancelled --> [*]
    expired --> [*]
```

## 7. Opslag

Eén SQLite-bestand (`mailpilot.db`), WAL-modus, `foreign_keys` en `secure_delete` aan, niet
versleuteld. Migraties zijn voorwaarts-alleen op `PRAGMA user_version` (ADR 0003).

| Tabel | Inhoud |
|---|---|
| `meta` | interne gegevens van de opslag |
| `drafts` | lokale concepten, volledig |
| `pending_actions` | acties met payload, hash, status en resultaat |
| `approvals` | goedkeuringen: goedgekeurde hash, geldigheid, interface, eenmalige nonce |
| `audit` | auditlog met hash-keten |
| `chain_breaks` | vastgelegde onderbrekingen van de keten door de bewaartermijn |
| `messages` | metadatacache: afzender, ontvangers, onderwerp, datum, status, conversatiegegevens |
| `sync_state` | synchronisatiestand per account |

Locaties en `MAILPILOT_HOME`: zie [SECURITY_ARCHITECTURE.md](SECURITY_ARCHITECTURE.md) §10 of
`mailpilot config`.

## 8. Configuratie en geheimen

- `config.toml` wordt strikt gelezen (`deny_unknown_fields`), gevalideerd en atomair opgeslagen
  (tijdelijk bestand en hernoemen). Secties: `[application]`, `[security]`, `[privacy]`, `[sync]`,
  `[logging]`, `[followups]` en `[accounts.<id>]` met `imap`, `smtp` en `folders`.
- Een IMAP/SMTP-account heeft de secties `imap` en `smtp` (elk met `host`, `port`, `security`,
  `username` en optioneel `ca_file`). Een Gmail-account heeft in plaats daarvan `oauth_client_file`
  (pad naar het clientbestand van Google) en `gmail_access` (`read_only`, `compose` of `modify`);
  `imap`/`smtp` worden daar geweigerd.
- `ca_file`: als deze sleutel is gezet, laadt `factory` de PEM-certificaten en vertrouwt de
  verbinding met die server **uitsluitend** die CA's (`tls::client_config_with`, webpki; voor SMTP
  dezelfde semantiek via lettre). De certificaatopslag van het OS telt dan niet mee. Certificaat- en
  hostnaamcontrole blijven aan; er is geen optie om ze uit te zetten.
- Opslaan via de service kan alleen vanuit een interface die mag goedkeuren. Een draaiend proces
  neemt een gewijzigd bestand vanzelf over (zie §3).
- Niet elke sleutel heeft effect. `[logging] level`, `[logging] redact_secrets` en
  `[sync] max_concurrent_requests` worden door geen code gelezen; `[application] theme` en `language`
  worden alleen getoond in het instellingenscherm van het dashboard; `[sync] interval_seconds` wordt
  alleen door het dashboard gebruikt; `allow_provider_drafts` bepaalt of `mailpilot drafts push`
  mag.
- **Logging** (`main.rs`, `init_logging`): altijd naar `<datamap>/logs/mailpilot.log` (aanvullen, geen
  rotatie), en alleen met `--verbose` ook naar stderr. Het standaardfilter is `warn` voor
  bibliotheken en `info` voor MailPilot (`debug` met `--verbose`); `MAILPILOT_LOG` vervangt het
  filter. stdout wordt nooit gebruikt.
- Geheimen staan uitsluitend in de sleutelbos (`keyring`), als `<account>/imap-password`,
  `<account>/smtp-password` en `<account>/gmail-refresh-token` onder de service `MailPilot`. Met `MAILPILOT_HOME` krijgt de service een
  afwijkende naam, zodat test- en ontwikkelprofielen de echte wachtwoorden niet raken.
- Wachtwoorden worden bij elke verbinding uit de sleutelbos gelezen en niet door MailPilot
  gecachet; in het geheugen zitten ze in `SecretString`.

## 9. Vertrouwensgrenzen in het kort

| Grens | Behandeling |
|---|---|
| Mailserver of Gmail-API → MailPilot | Onbetrouwbaar: saneren, HTML naar tekst, TLS met certificaatcontrole (IMAP/SMTP optioneel vastgepind met `ca_file`) |
| AI-client ↔ MCP-server | Onbetrouwbaar in beide richtingen: strikte parameters, privacyprofiel, geen tools met direct gevolg |
| Agent-shell of script ↔ CLI (`Interface::Cli`) | Niet vertrouwd: kan niet goedkeuren; privacyprofiel bij lezen en lijsten (met de gaten uit §4) |
| Processen ↔ database | Consistentie via transacties en compare-and-swap. **Geen grens tegen processen van dezelfde gebruiker.** |
| Gebruiker ↔ vertrouwde interface | Echte terminal, geen agentomgeving, bevestigingscode, volledige voorvertoning |
| AI-client ↔ AI-dienst | Buiten bereik van MailPilot; alleen te beperken door minder terug te geven |

De belangrijkste beperking, **[ZELFDE-GEBRUIKER]**: alles van MailPilot is bereikbaar voor het
gebruikersaccount waaronder ook de AI-agent draait. De goedkeuringsstroom beschermt tegen een AI die
alleen de MCP-tools gebruikt, niet tegen code die als dezelfde gebruiker draait. Zie
[SECURITY_ARCHITECTURE.md](SECURITY_ARCHITECTURE.md) §8 en §9.

## 10. MCP-server

- Gebouwd op de officiële Rust-SDK `rmcp` (ADR 0006), transport stdio.
- stdout draagt uitsluitend het protocol; logging gaat naar het logbestand (en met `--verbose` naar
  stderr).
- De tools zijn dunne adapters: parameters parsen en begrenzen, `MailService` aanroepen met
  `Interface::Mcp`, het resultaat als gestructureerde JSON teruggeven en de aanroep auditen.
- De server geeft instructies mee over het gedrag dat van de AI-client wordt verwacht.

Alle tools: [MCP_TOOLS.md](MCP_TOOLS.md).

## 11. Koppeling met AI-clients

`mailpilot install claude|codex` raadt geen configuratie-indeling: het roept de eigen opdrachten van
de clients aan (`claude mcp add`, `codex mcp add`), toont de opdracht vooraf, vraagt bevestiging en
maakt een back-up van het configuratiebestand van de client. Zie
[CLAUDE_CODE_SETUP.md](CLAUDE_CODE_SETUP.md) en [CODEX_SETUP.md](CODEX_SETUP.md).

## 12. Testen

| Soort | Waar |
|---|---|
| Unit tests per module | in de bronbestanden (`#[cfg(test)]`) |
| Vijandige scenario's op kern en opslag | `crates/mailpilot-core/tests/adversarial.rs`, `crates/mailpilot-storage/tests/adversarial.rs` |
| Stroom door de applicatielaag met een nagebootste provider | `crates/mailpilot-app/tests/service_flow.rs` |
| Privacy en goedkeuring onder vijandige omstandigheden (applicatielaag) | `crates/mailpilot-app/tests/adversarial_service.rs` |
| MCP-protocol | `crates/mailpilot-mcp/tests/protocol.rs` |
| Privacy en goedkeuring via de MCP-tools | `crates/mailpilot-mcp/tests/adversarial_mcp.rs` |
| IMAP tegen een lokale TLS-testserver | `crates/mailpilot-imap/tests/imap_server.rs` — slaat de protocolcontroles over op een machine waar TLS naar localhost wordt onderschept (zie [TROUBLESHOOTING.md](TROUBLESHOOTING.md)); volledig op Linux/CI |
| Gmail tegen een lokale nagebootste API | `crates/mailpilot-gmail/tests/mock_api.rs` |
| Dashboard met een testterminal (ratatui `TestBackend`) | `crates/mailpilot-tui/tests/render.rs` |
| Linux (WSL) | `scripts/linux-check.ps1` |

Niet door tests gedekt: echte mailservers, Google, echte AI-clients en een echte terminal.

Tests gebruiken tijdelijke mappen of opslag in het geheugen en horen het echte profiel nooit te raken; zet bij handmatig proberen altijd `MAILPILOT_HOME`. De
actuele testresultaten staan in [../PROJECT_STATUS.md](../PROJECT_STATUS.md); dit document noemt
bewust geen aantallen.
