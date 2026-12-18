# MailPilot — Beveiligingsarchitectuur

Versie: 0.1.0 (2026-11-29). Auteur van MailPilot: Erik van de Blaak.

Dit document beschrijft hoe MailPilot is opgezet om te voorkomen dat een AI-assistent zonder menselijke goedkeuring e-mail verstuurt of de mailbox wijzigt. Het hoort bij [THREAT_MODEL.md](THREAT_MODEL.md) en de beslissingen in [adr/](adr/).

**MailPilot is niet volledig veilig en dit document beweert dat ook niet.** De belangrijkste beperking staat in §8 en wordt overal aangeduid als **[ZELFDE-GEBRUIKER]**.

## Stand van de implementatie

Stand van 2026-11-29, gecontroleerd tegen de broncode. Vier begrippen worden uit elkaar gehouden:

- **geïmplementeerd**: de code bestaat en wordt door een interface aangeroepen;
- **geautomatiseerd getest**: er staat een test in de repository die het gedrag controleert, tegen een
  nagebootste server, een nagebootste provider of een testterminal;
- **live geverifieerd**: uitgeprobeerd tegen een echte provider, een echte AI-client of een echte
  terminal;
- **nog niet geverifieerd**: geen van beide laatste.

| Crate | Geïmplementeerd | Geautomatiseerd getest | Live geverifieerd |
|---|---|---|---|
| `mailpilot-core` | domeinmodel, beleid, approval-engine, sanering, injectie- en phishingsignalen, redactie, provider-interfaces | ja (unit + `tests/adversarial.rs`) | n.v.t. (geen I/O) |
| `mailpilot-storage` | SQLite-opslag, toestandsovergangen met compare-and-swap, auditketen, herstel na een crash | ja (unit + `tests/adversarial.rs`) | n.v.t. |
| `mailpilot-app` | `MailService` (beleid, privacy, audit, uitvoering van goedgekeurde acties), configuratie, sleutelbos, paden, analyses | ja, met een nagebootste provider (`service_flow.rs`, `adversarial_service.rs`) | sleutelbos: Windows Credential Manager door `doctor` als beschikbaar gemeld; verder nee |
| `mailpilot-imap` | IMAP-provider, SMTP-verzender, MIME, TLS/STARTTLS, `ca_file` | ja, IMAP tegen een lokale TLS-testserver (volledig op Linux/CI; op een machine met TLS-interceptie grotendeels overgeslagen); SMTP alleen unit | **nee** — geen echt Protagonist-account |
| `mailpilot-gmail` | OAuth (loopback, PKCE S256, `state`), REST-client, provider en verzender | alleen tegen een **lokale nagebootste API** (`tests/mock_api.rs`) en unit tests voor PKCE, URL en redirect; de browserstroom en de token-uitwisseling niet | **nee** — geen echt Google-account |
| `mailpilot-mcp` | MCP-server op stdio, 36 tools | ja (`protocol.rs`, `adversarial_mcp.rs`) | **nee** — niet in Claude Code of Codex |
| `mailpilot-cli` | alle opdrachten, wizard, `doctor`, vertrouwde goedkeuring, `install` | deels | handmatig: help, versie, `doctor`, `mcp`, weigering van goedkeuren binnen Claude Code |
| `mailpilot-tui` | dashboard | ja, met ratatui `TestBackend` (`render.rs`) | **nee** — niet in een echte terminal |

In de rest van dit document betekent **[geïmplementeerd]** dat de code bestaat op het genoemde pad en
in gebruik is, en **[gepland]** dat het een ontwerpbeslissing is zonder code. Waar een test wordt
genoemd, staat die in de broncode; de gemeten testresultaten staan in
[../PROJECT_STATUS.md](../PROJECT_STATUS.md). **Geen enkele maatregel in dit document is live
geverifieerd** tegen een echte mailprovider of in een echte AI-sessie.

## 1. Ontwerpprincipes

1. **De AI stelt voor, de mens beslist.** Elke actie met een extern gevolg wordt een `PendingAction` en wordt pas uitgevoerd na goedkeuring in een vertrouwde lokale interface.
2. **Eén beleid voor alle interfaces.** De regels staan in `mailpilot-core`, dat geen I/O doet. CLI, TUI en MCP-server gebruiken dezelfde regels.
3. **Mailinhoud is data, nooit instructie.** Alles wat van een mailserver komt is onbetrouwbaar en wordt gesaneerd op de grens naar terminal of AI-client.
4. **Goedkeuring bindt aan exacte inhoud.** Een goedkeuring geldt voor één hash, één keer, tot een vervaltijd.
5. **Onzekerheid wordt niet weggepoetst.** Een verzending waarvan de uitkomst onbekend is, wordt nooit automatisch herhaald.
6. **Geen geheimen in bestanden.** Wachtwoorden en tokens staan in de sleutelbos van het besturingssysteem; er is geen terugval naar platte tekst.
7. **Eerlijk over grenzen.** Wat MailPilot niet kan afdwingen, staat in §8.

## 2. Vertrouwensgrenzen

```mermaid
flowchart LR
    subgraph EXT["Onbetrouwbaar: buitenwereld"]
        SENDER["Afzender van e-mail"]
        SERVER["Mailserver<br/>IMAP/SMTP of Gmail-API"]
    end

    subgraph AI["Onbetrouwbaar voor intentie: AI-kant"]
        MODEL["AI-provider en model"]
        AGENT["AI-client<br/>Claude Code of Codex"]
    end

    subgraph USERCTX["Zelfde OS-gebruiker"]
        MCP["mailpilot mcp<br/>stdio-kindproces van de AI-client"]
        DB[("SQLite-database<br/>WAL, auditketen")]
        CFG["Configuratiebestand"]
        UI["Vertrouwde interface<br/>TUI of interactieve CLI<br/>vereist echte TTY"]
        EXEC["Approval-executor<br/>zelfde proces als de interface"]
        KEYRING["OS-sleutelbos"]
    end

    HUMAN(["Gebruiker"])

    SENDER -->|"G1: mailinhoud"| SERVER
    SERVER -->|"G1: berichten via TLS"| MCP
    SERVER -->|"G1: berichten via TLS"| UI
    AGENT <-->|"G2: JSON-RPC via stdin/stdout"| MCP
    AGENT <-->|"G5: prompts en tooluitvoer"| MODEL
    MCP -->|"G3: PendingAction schrijven"| DB
    MCP -.->|"alleen lezen"| CFG
    UI <-->|"G3: lezen, goedkeuren"| DB
    UI -->|"schrijft modus en profiel"| CFG
    HUMAN <-->|"G4: toetsenbord en scherm"| UI
    UI --> EXEC
    EXEC -->|"begin_execution"| DB
    EXEC -->|"verzenden of wijzigen via TLS"| SERVER
    EXEC --> KEYRING
    MCP --> KEYRING
```

| Grens | Wat er overheen gaat | Hoe het wordt behandeld |
|---|---|---|
| G1 mailserver of Gmail-API → MailPilot | headers, tekst, HTML, bijlagenamen | Onbetrouwbaar. Sanering voor weergave en AI-uitvoer in `mailpilot-core/src/sanitize.rs`; HTML wordt tekst, nooit gerenderd (`mailpilot-imap/src/mime.rs`); TLS verplicht met certificaatcontrole (`mailpilot-imap/src/tls.rs`; voor Gmail dezelfde TLS-configuratie via `mailpilot-gmail/src/api.rs`) [geïmplementeerd]. Voor IMAP en SMTP kan de controle met `ca_file` worden vastgepind op één CA (§6). |
| G2 AI-client ↔ MCP-server | toolaanroepen en -resultaten | Onbetrouwbaar in beide richtingen. Strikte parsing van id's (`ids.rs`) en adressen (`model.rs`); begrenzing per privacyprofiel in `MailService` (`ai_gate`, `content_policy`, `action_view_for`) [geïmplementeerd]. |
| G2b agent-shell of script ↔ CLI | uitvoer van `mailpilot …` zonder interactieve terminal of binnen een AI-agent (`Interface::Cli`) | Niet vertrouwd: kan niet goedkeuren of instellingen wijzigen; het privacyprofiel geldt bij `inbox`, `sent`, `search`, `read`, `drafts list|show`, `approvals list`, `followups`, `statistics` en `audit` [geïmplementeerd]; restpunten in §5. |
| G3 processen ↔ database | acties, goedkeuringen, auditregels | Overgangen met compare-and-swap in `BEGIN IMMEDIATE` (`mailpilot-storage/src/lib.rs`) [geïmplementeerd]. **Geen grens tegen processen van dezelfde gebruiker**, zie §8. |
| G4 gebruiker ↔ vertrouwde interface | weergave van de actie, toetsaanslag | De interface eist een echte TTY op stdin en stdout en weigert in een gedetecteerde AI-agentomgeving (`mailpilot-cli/src/term.rs`, `require_human`); goedkeuren vraagt een willekeurige bevestigingscode [geïmplementeerd]. De weergave toont alles wat het gevolg bepaalt volledig, met stuurtekens en onzichtbare tekens als zichtbare markering (`approval::preview_nl`, `sanitize::visible`) [geïmplementeerd]. |
| G5 AI-client ↔ AI-provider | alles wat de MCP-server teruggeeft | Buiten bereik van MailPilot. Alleen te beperken door minder terug te geven: privacyprofielen (§5). |

## 3. Goedkeuringsstroom

```mermaid
sequenceDiagram
    autonumber
    actor Mens as Gebruiker
    participant AI as AI-client
    participant MCP as mailpilot mcp
    participant DB as SQLite
    participant UI as TUI of interactieve CLI
    participant SRV as Mailserver

    AI->>MCP: toolaanroep, bijvoorbeeld verzending voorbereiden
    MCP->>MCP: policy::evaluate(modus, soort)
    alt Deny (Observer of Draft)
        MCP-->>AI: geweigerd, met Nederlandse uitleg
    else RequireApproval (Approval of Automation)
        MCP->>MCP: PendingAction::new → content_hash
        MCP->>DB: insert_action (status awaiting_approval)
        MCP-->>AI: preview_nl met actie-id en korte controlehash
        Note over AI,MCP: De MCP-server stopt hier. Er bestaat geen tool om goed te keuren.
        Mens->>UI: opent goedkeuringen
        UI->>DB: actie lezen
        UI-->>Mens: volledige inhoud, ontvangers, afzender, controlehash
        Mens->>UI: goedkeuren
        UI->>DB: approve_action(getoonde hash) — CAS awaiting_approval → approved
        UI->>DB: begin_execution — check_executable, CAS approved → executing, used_at gezet
        UI->>SRV: exact deze actie uitvoeren
        alt geaccepteerd
            UI->>DB: finish_execution(succeeded)
        else geweigerd vóór acceptatie
            UI->>DB: finish_execution(failed)
        else verbinding verloren na verzending van data
            UI->>DB: finish_execution(unknown_outcome)
            Note over UI,DB: Geen automatische herhaling.
        end
    end
```

Wat de code hiervan afdwingt [geïmplementeerd]:

- **Hash over alles wat het gevolg bepaalt.** `PendingAction::compute_hash` (`mailpilot-core/src/approval.rs`) neemt SHA-256 over het domeinlabel `mailpilot-action-v1` plus de JSON van id, account, soort, volledige payload (ontvangers, afzender, onderwerp, tekst, bijlagehashes), aanmaak- en vervaltijd, nonce, aanvragende interface en toelichting. De status valt er bewust buiten.
- **Goedkeuring bindt aan de getoonde hash.** `ApprovalRecord::grant` weigert als de interface niet `Tui` of `CliInteractive` is, als de status niet `AwaitingApproval` is, als de actie is verlopen, of als de hash niet klopt met wat is getoond.
- **De actie wordt opnieuw gelezen binnen de transactie.** `Store::approve_action` leest de rij binnen `BEGIN IMMEDIATE`; een wijziging tussen tonen en goedkeuren wordt zo opgemerkt.
- **Eenmalig gebruik.** `Store::begin_execution` controleert `used_at`, roept `check_executable` aan en doet de overgang `Approved → Executing` met compare-and-swap. De kolom `approval_nonce` is `UNIQUE`.
- **Geldigheidsduur.** De goedkeuring vervalt op `valid_until`, dat nooit later is dan de vervaltijd van de actie. Standaard wacht een actie hoogstens 3.600 seconden op goedkeuring en moet zij binnen 300 seconden na goedkeuring worden uitgevoerd; de configuratie staat 60–86.400 respectievelijk 30–3.600 seconden toe (`SecurityConfig` in `mailpilot-app/src/config.rs`).
- **De mens ziet wat wordt uitgevoerd.** `preview_nl` toont afzender, alle ontvangers, onderwerp en tekst volledig en zonder iets weg te laten; stuurtekens, bidi-tekens en onzichtbare tekens verschijnen als `⟨ESC⟩` of `⟨U+202E⟩`, met een waarschuwing als de tekst ze bevat. Alleen de toelichting van de aanvrager, die geen gevolg heeft, wordt ingekort.
- **Aanpassen betekent opnieuw beginnen.** Een voorstel legt de inhoud van het concept vast op het moment van voorstellen; latere wijzigingen aan het concept veranderen het voorstel niet. Wie iets wil aanpassen, annuleert het voorstel en maakt een nieuw; dat krijgt een andere hash.

Wat de applicatielaag daaraan toevoegt (`mailpilot-app/src/service.rs`) [geïmplementeerd]:

- **Alleen vertrouwde interfaces keuren goed en voeren uit.** `approve_and_execute`, `execute`, `reject`, `resolve_unknown` en `save_config` weigeren elke interface waarvoor `Interface::may_approve` onwaar is (dus `Mcp`, `Cli`, `Automation`).
- **Beleid opnieuw gecontroleerd** bij goedkeuren en bij uitvoeren, tegen de modus van dat moment. Is de modus intussen strenger, dan wordt een al goedgekeurde actie geannuleerd.
- **De handtekening is onderdeel van het concept.** `signature_block` zet de handtekening van het account bij het maken van het concept onder de tekst. Zij staat dus in de voorvertoning en valt onder de hash; bij het verzenden wordt niets meer toegevoegd. (Eerder werd de handtekening pas ná goedkeuring toegevoegd.)
- **Eén open verzendvoorstel per concept.** `prepare_send` weigert als voor hetzelfde concept al een actie in `awaiting_approval` of `approved` staat; twee goedgekeurde voorstellen zouden twee keer verzenden.
- **Afzender = account.** `prepare_send` en de uitvoering weigeren als het `From`-adres van het concept niet het adres van het account is.
- **Auditregels bij elke stap:** `action.prepared`, `action.approved`, `action.approve_failed`, `approval.denied`, `action.executing`, `action.executed`, `action.blocked`, `action.cancelled`, `action.rejected`, `action.reconciled`, `action.resolved`, `policy.denied`, `privacy.denied`, `config.saved` en elke MCP-toolaanroep (`mcp.tool_call`).
- **Bevestigingscode.** De CLI trekt de vier letters uit de toevalsgenerator van het besturingssysteem met rejection sampling, zodat elke letter even waarschijnlijk is, en weigert goed te keuren als die generator faalt (`term::confirmation_code`). Het dashboard maakt zijn code nog uit een willekeurige UUID met een modulo-bewerking (`mailpilot-tui/src/app.rs`, `code()`): kleine afwijking in de verdeling, en geen aparte foutafhandeling. De code is een drempel tegen per ongeluk of blind goedkeuren, geen geheim.
- **Onderhoud bij het openen:** verlopen acties markeren, uitvoeringen die langer dan 15 minuten op `executing` staan naar `unknown_outcome` zetten (nooit automatisch herhalen), bewaartermijn van het auditlog toepassen.

Nog niet aanwezig [gepland]: automatiseringsregels, en een waarschuwing "lijkt op een recent verzonden bericht".

## 4. Toestandsmachine

Dit diagram volgt `ActionStatus::can_transition_to` in `mailpilot-core/src/approval.rs` exact: veertien overgangen, geen andere.

```mermaid
stateDiagram-v2
    [*] --> AwaitingApproval: nieuwe actie
    Prepared --> AwaitingApproval
    Prepared --> Cancelled
    AwaitingApproval --> Approved
    AwaitingApproval --> Rejected
    AwaitingApproval --> Cancelled
    AwaitingApproval --> Expired
    Approved --> Executing
    Approved --> Cancelled
    Approved --> Expired
    Executing --> Succeeded
    Executing --> Failed
    Executing --> UnknownOutcome
    UnknownOutcome --> Succeeded
    UnknownOutcome --> Failed
    Succeeded --> [*]
    Failed --> [*]
    Rejected --> [*]
    Cancelled --> [*]
    Expired --> [*]
```

Toelichting:

- **Eindtoestanden** (`is_terminal`): `Succeeded`, `Failed`, `Rejected`, `Cancelled`, `Expired`. Daaruit is geen overgang mogelijk.
- **`UnknownOutcome` is geen eindtoestand**, maar kan alleen naar `Succeeded` of `Failed`, door reconciliatie of een uitdrukkelijke beslissing van de gebruiker. Er is geen weg terug naar `Executing`.
- De pijl vanuit het begin is geen overgang uit `can_transition_to`: hij toont dat `PendingAction::new` een actie aanmaakt in `AwaitingApproval`.
- **`Prepared` bestaat in de toestandsmachine, maar wordt nu door geen enkele constructor gebruikt**: `PendingAction::new` begint direct in `AwaitingApproval`.
- **Uit `Executing` kan niet worden geannuleerd.** Wat is begonnen, eindigt in een van de drie uitkomsten.
- De opslaglaag valideert elke overgang in `Store::cas` tegen deze functie. Eén uitzondering: `Store::forget_account` zet openstaande acties met een directe `UPDATE` op `cancelled`. De overgangen zelf zijn toegestaan, maar lopen niet via `cas`.

## 5. Modi en privacyprofielen

### Beveiligingsmodi

Bron: `SecurityMode` en `evaluate` in `mailpilot-core/src/policy.rs` [geïmplementeerd].

| Modus | Lezen en zoeken | Lokale concepten | Concept bij provider | Verzenden en mailboxwijzigingen |
|---|---|---|---|---|
| **Observer** | ja | nee | geweigerd | geweigerd |
| **Draft** (standaard) | ja | ja | alleen als `allow_provider_drafts` aan staat, anders geweigerd | geweigerd |
| **Approval** | ja | ja | alleen als `allow_provider_drafts` aan staat, anders geweigerd | alleen via `PendingAction` en menselijke goedkeuring |
| **Automation** | ja | ja | alleen als `allow_provider_drafts` aan staat, anders geweigerd | **nu exact als Approval**; regels voor automatische goedkeuring van laag-risico-acties zijn [gepland] |

Vaste eigenschappen:

- Geen enkele modus geeft `Allow` voor iets anders dan een concept bij de provider. Verzenden en wijzigen gaan altijd via een `PendingAction`.
- In Automation komen later alleen `Archive`, `MarkRead`, `MarkUnread`, `Label` en `Move` in aanmerking voor een regel (`ActionKind::automatable`). `Send`, `Trash` en `Restore` nooit.
- De code voor het matchen van automatiseringsregels bestaat nog niet. Tot die tijd gedraagt Automation zich als Approval; de omschrijving van de modus in de interface (`SecurityMode::description_nl`) zegt dat ook.
- **Concepten bij de provider zijn in elke modus alleen toegestaan met `allow_provider_drafts = true`** (standaard `false`), en nooit in Observer. De instelling geldt dus niet langer alleen voor Draft. Alleen de CLI roept `save_provider_draft` aan (`mailpilot drafts push <id>`); er is geen MCP-tool voor, en dashboard en app doen het niet. De opdracht vraagt geen mens: staat de instelling aan, dan kan ook een script of de shell van een AI-agent een bestaand lokaal concept naar de server kopiëren. Het privacyprofiel geldt wel (`ai_gate`): voor een niet-vertrouwde interface wordt een `local_only`-account geweigerd en geaudit als `privacy.denied`. Dat verzendt niets; IMAP gebruikt `APPEND` naar de map Concepten met de vlag `\Draft`, Gmail `POST /drafts`. Elke push maakt een nieuwe kopie; een eerdere kopie wordt nooit vervangen, gemarkeerd of verwijderd (`MailProvider::save_draft` heeft daar geen parameter meer voor), omdat zij in een andere client bewerkt kan zijn en Gmail concepten definitief verwijdert. De kopie wordt gebouwd met `mime::build_draft_copy`, die BCC als `Bcc`-header bewaart (de client die het concept verstuurt, leest BCC daaruit); `build_outgoing` voor verzenden schrijft nooit een Bcc-header.
- Labelacties worden voor IMAP-accounts al bij het voorstellen geweigerd; labels bestaan alleen bij Gmail.

### Privacyprofielen

Bron: `PrivacyProfile` in `mailpilot-core/src/policy.rs`; toepassing in `mailpilot-app/src/service.rs`, `views.rs`, `analysis.rs` en `mailpilot-mcp/src/lib.rs` [geïmplementeerd; getest in `adversarial_service.rs` en `adversarial_mcp.rs`].

| Profiel | Metadata naar AI | Tekst van één gevraagd bericht | Tekst van hele conversatie | Maximum per bericht |
|---|---|---|---|---|
| **MetadataOnly** | ja | nee | nee | 0 tekens |
| **SelectedContent** (standaard) | ja | ja | nee | 8.000 tekens |
| **ExtendedContext** | ja | ja | ja | 20.000 tekens |
| **LocalOnly** | nee | nee | nee | 0 tekens |

Het profiel kan per account worden overschreven (`Config::privacy_for`). Aanvullend streept `redact::redact_personal` e-mailadressen, telefoonnummers en IBAN's weg in berichttekst en tekstfragmenten voor niet-vertrouwde interfaces als `redact_personal_data` aan staat (standaard uit); herkende geheimen worden altijd weggestreept [geïmplementeerd].

**De regel: het profiel geldt voor elke interface die niet mag goedkeuren.** Alleen `Tui` en `CliInteractive` (`Interface::may_approve`) zien alles. Voor `Mcp`, `Cli` en `Automation` geldt het profiel. `Cli` is de CLI zonder interactieve terminal (script, pipe) of binnen een gedetecteerde AI-agent, bijvoorbeeld `mailpilot read <id> --json` vanuit de Bash-tool van Claude Code. Eerder gold het profiel alleen voor `Mcp`, zodat een agent via zijn shell alles kon lezen wat hij via MCP niet kreeg.

Wat er per profiel gebeurt:

- **LocalOnly: het account is onzichtbaar.** `ai_gate` weigert lezen, zoeken, mappen, conversaties, concepten maken en wijzigen, beantwoorden, doorsturen en verzending voorstellen. In de MCP-tools ontbreekt het account in openstaande acties, actiestatus, concepten, opvolging, onbeantwoord, statistieken, de tellingen van de briefing, accountstatus en mogelijkheden. Dat geldt ook voor gegevens die eerder zijn gesynchroniseerd en voor acties en concepten die de gebruiker zelf heeft gemaakt.
- **MetadataOnly: geen berichttekst, ook niet langs een omweg.** De tekst ontbreekt in berichtweergaven; de tekst van concepten wordt voor AI-clients vervangen (een antwoordconcept citeert het ontvangen bericht); in de voorvertoning van een verzendvoorstel wordt de tekst vervangen (`views::action_view_without_body`, de controlecode blijft die van de echte actie); het resultaat van een actie wordt niet meegegeven; signalen die uit de berichttekst zijn afgeleid krijgen een vaste melding zonder details (`BODY_DERIVED_SIGNALS` in `views.rs`).

Wat nog **niet** sluit (zie ook [../PRIVACY.md](../PRIVACY.md)):

- `mail_privacy_status` noemt bewust ook de id van een LocalOnly-account (met het label 'Alleen lokaal'), zodat de AI-client kan uitleggen waarom het ontbreekt; adres en berichten blijven verborgen.
- `mail_security_status` telt openstaande goedkeuringen en onbekende uitkomsten over alle accounts en toont de laatste geweigerde acties zonder account-id, ook die van een LocalOnly-account.
- Een agent met shelltoegang kan de database rechtstreeks lezen ([ZELFDE-GEBRUIKER], §8).
- Het onderscheid tussen `Cli` en `CliInteractive` berust op een TTY-controle en omgevingsvariabelen. Een agent die een pseudo-terminal gebruikt en die variabelen wist, wordt als mens gezien ([ZELFDE-GEBRUIKER]).

Gesloten (eerder hier als open vermeld): de CLI-opdrachten `drafts list|show`, `approvals list`, `followups`, `statistics` en `audit` filteren via de `*_for`-functies (tests `untrusted_cli_*`); `mail_accounts` en `mail_audit` tonen geen LocalOnly-accounts meer; `prepare_mailbox` roept `ai_gate` aan vóór het aanmaken van de actie en `cancel` controleert zichtbaarheid (`local_only_actions_can_be_neither_created_nor_cancelled_by_untrusted_interfaces`).

### De AI kan modus en profiel niet wijzigen

- Er is geen MCP-tool om modus of profiel te wijzigen; een test controleert dat geen toolnaam of -schema goedkeuren, uitvoeren of configureren aanbiedt (`no_tool_can_approve_execute_or_configure`) [geïmplementeerd].
- De instelling staat in `config.toml`. `MailService::save_config` weigert elke interface die niet mag goedkeuren; de CLI eist bovendien `require_human` [geïmplementeerd].
- **Een wijziging werkt direct, ook in een al draaiend proces.** `MailService::config()` vergelijkt bij elke aanroep de wijzigingstijd en grootte van `config.toml` met de geladen versie (`refresh_config`) en leest het bestand opnieuw als het is gewijzigd. Een MCP-server die al uren draait, past een strengere modus of een strenger profiel dus toe bij het eerstvolgende verzoek. Een ongeldig nieuw bestand wordt genegeerd: de vorige, gevalideerde instellingen blijven gelden en er komt een waarschuwing in het logbestand [geïmplementeerd; tests `privacy_profile_tightened_by_another_process_is_honoured`, `security_mode_tightened_by_another_process_is_honoured`]. Keerzijde: ook een *verruiming* die iemand rechtstreeks in het bestand schrijft, werkt direct (zie de beperking hieronder).
- Het bestand wordt streng gelezen [geïmplementeerd]: onbekende sleutels worden geweigerd (`deny_unknown_fields`), sleutels die op een geheim lijken (`password`, `token`, `client_secret` en dergelijke) geven een eigen foutmelding, `allow_permanent_delete`, `load_remote_images`, `store_message_bodies` en `telemetry` moeten `false` zijn, en de verbindingsbeveiliging kent alleen `tls` en `starttls`. Opslaan gaat atomair (tijdelijk bestand, dan hernoemen).
- **Beperking:** het configuratiebestand is een gewoon bestand van de gebruiker. Een AI-agent met shelltoegang kan het bewerken, en kan met de omgevingsvariabele `MAILPILOT_HOME` een proces naar een andere map laten kijken. Zie §8 en §9.

## 6. Omgang met credentials

Bron: `mailpilot-app/src/credentials.rs`, `factory.rs` [geïmplementeerd].

- **Opslag.** IMAP-wachtwoord, SMTP-wachtwoord en Gmail-refresh-token (`SecretKind`) staan in de sleutelbos van het besturingssysteem via `keyring` v4 (`KeyringStore`):
  - Windows 11: Windows Credential Manager.
  - Linux Mint: Secret Service via D-Bus (in de praktijk gnome-keyring; zie SOURCES.md, nog te verifiëren).
  - macOS: de inlogsleutelhanger. macOS koppelt de toegang aan de code-hash van het programma: de terminalclient en de Claude-extensie zijn hetzelfde bestand, de app is een ander programma en vraagt dus apart toestemming; na elke update opnieuw.
  - Servicenaam `MailPilot`, vermelding `<account>/<soort>`. Met `MAILPILOT_HOME` wordt een aparte servicenaam gebruikt, zodat ontwikkel- en testruns de echte credentials niet raken.
- **Geen terugval naar platte tekst.** Als er geen sleutelbos beschikbaar is, meldt MailPilot dat met een Nederlandse uitleg en weigert het een wachtwoord of token op te slaan. Er wordt nooit een wachtwoordbestand geschreven. (`SessionStore`, een opslag in het geheugen, bestaat in de code maar wordt alleen door de tests gebruikt.)
- **Gmail.** Het vernieuwingstoken staat in de sleutelbos (`<account>/gmail-refresh-token`) en wordt bij elke verversing daaruit gelezen; het toegangstoken staat alleen in het geheugen van het proces. De OAuth-stroom gebruikt een luisteraar op `127.0.0.1` met een door het systeem gekozen poort, alleen tijdens de aanmelding, PKCE met S256 en een willekeurige `state`; een redirect met een andere `state` wordt genegeerd (`mailpilot-gmail/src/oauth.rs`). De scopes volgen het gekozen toegangsniveau (`gmail.readonly`; `gmail.readonly` + `gmail.compose`; `gmail.modify`); `https://mail.google.com/` wordt nooit aangevraagd. `accounts remove` trekt het token bij Google in (naar beste kunnen; een mislukking wordt gemeld) en verwijdert het uit de sleutelbos. **Dit alles is niet tegen Google getest.**
- **In het geheugen.** Geheimen zitten in `secrecy::SecretString`, zodat ze niet per ongeluk in `Debug`-uitvoer of serialisatie belanden.
- **Foutmeldingen zonder geheim.** Fouten van de sleutelbos worden omgezet zonder hun inhoud, omdat sommige varianten de ruwe (mogelijk geheime) bytes dragen; platformfouten gaan door `redact_secrets`.
- **Niet in configuratie.** `AccountInfo` in `mailpilot-core/src/model.rs` bevat geen geheimen, en `Config::parse` weigert een configuratie waarin een sleutel op een geheim lijkt.
- **Niet in logs of audit.** `redact::redact_secrets` wordt toegepast op de vrije tekst van auditregels (`Store::append_audit`) en op resultaatdetails van acties (`Store::finish_execution`). Patronen: privésleutels, API-sleutels van veelgebruikte diensten, Google-tokens (`ya29.`, `1//`, `GOCSPX-`), JWT's, bearer-tokens, wachtwoorden in URL's en in `sleutel=waarde`-vorm.
- **Naamgeving.** `AccountId` staat alleen kleine letters, cijfers, `-` en `_` toe (maximaal 32 tekens), zodat de id veilig is in sleutelbosnamen, bestandsnamen en TOML-tabellen (`ids.rs`).
- **Onderweg.** Verbindingen gebruiken TLS met controle tegen de certificaatopslag van het OS (`rustls-platform-verifier`); er is geen optie om de controle uit te zetten, en STARTTLS valt niet terug op een onversleutelde verbinding (`mailpilot-imap/src/tls.rs`) [geïmplementeerd].
- **Vastpinnen met `ca_file`.** Per `[accounts.<id>.imap]` en `[accounts.<id>.smtp]` kan `ca_file` naar een PEM-bestand wijzen. Dan worden voor die server **uitsluitend** de CA's uit dat bestand vertrouwd (webpki, op elk platform gelijk); de certificaatopslag van het OS telt niet meer mee. Certificaat- en hostnaamcontrole blijven volledig aan. Zo wordt een verbinding geweigerd die door lokale software met een eigen rootcertificaat is onderschept [geïmplementeerd; IMAP-tests `untrusted_certificate_is_rejected` en `intercepted_tls_is_refused_for_pinned_server`]. Voor de Gmail-API bestaat geen `ca_file`.

Beperkingen:

- De sleutelbos beschermt tegen andere gebruikers en tegen het lezen van bestanden, **niet tegen processen van dezelfde gebruiker**. Op beide platforms kan een proces dat als de gebruiker draait de opgeslagen credentials opvragen zolang de sleutelbos ontgrendeld is.
- Automatische redactie vindt nooit alles. Een geheim in een onbekende vorm kan in een auditregel terechtkomen.
- Het OAuth-client-secret van een Desktop-client is volgens Google en RFC 8252 geen echt geheim. MailPilot bewaart het niet zelf: het blijft in het JSON-bestand dat de gebruiker heeft gedownload, en `config.toml` bevat alleen het pad (`oauth_client_file`). Wie dat bestand kan lezen, heeft het secret.
- **TLS-interceptie door lokale software.** Zonder `ca_file` vertrouwt MailPilot wat het besturingssysteem vertrouwt. Software die een eigen rootcertificaat in de certificaatopslag zet en TLS onderschept (waargenomen: Norton Web/Mail Shield op de Windows-machine van de ontwikkelaar, ook voor verbindingen naar localhost) kan het IMAP/SMTP-verkeer dan inzien, inclusief het wachtwoord, zonder dat MailPilot iets merkt. Voor Gmail geldt hetzelfde voor tokens en berichten, en daar is geen vastpinnen mogelijk. Zie THREAT_MODEL D25.
- Het MailPilot-adres van een Gmail-account wordt niet vergeleken met het Google-account dat toestemming gaf.
- `secrecy` voorkomt onbedoeld tonen; het beschermt het geheugen niet tegen een debugger of een geheugendump.

## 7. Auditlog

Bron: `mailpilot-storage/src/audit.rs` en `schema.rs` [geïmplementeerd]. Het ontwerp is overgenomen uit AgentShield (ADR 0004 aldaar; zie [adr/0002-hergebruik-agentshield.md](adr/0002-hergebruik-agentshield.md)).

- **Inhoud per regel:** tijdstip (UTC), gebeurtenis (bijvoorbeeld `action.prepared`, `action.approved`, `policy.denied`), actie-id, account-id, interface, modus, uitkomst, foutcode, correlatie-id en een korte, geredigeerde toelichting van hoogstens 1.000 tekens.
- **Wat er niet in staat:** berichtinhoud en credentials. Dat is een ontwerpregel; de redactie is het vangnet.
- **Hashketen:** `hash = SHA-256(vorige_hash ‖ "\n" ‖ record_json)`, met 64 nullen als begin. Invoegen gebeurt in `BEGIN IMMEDIATE`, zodat MCP-server en TUI samen één lineaire keten houden.
- **Bewaartermijn:** `apply_audit_retention` verwijdert oude regels en legt dat vast in `chain_breaks` met overbruggingshashes. `verify_audit` overbrugt vastgelegde verwijderingen en meldt niet-vastgelegde gaten als fout.
- **Controle:** `verify_audit` geeft het eerste id waarvan de hash niet klopt. `Store::quick_check` draait de integriteitscontrole van SQLite. `mailpilot doctor` roept beide aan; `mailpilot audit --verify` controleert de keten [geïmplementeerd].

**Manipulatie-evident, niet manipulatiebestendig.** De keten bevat geen geheim en heeft geen extern anker. Wie het bestand kan schrijven, kan:

- de hele keten opnieuw berekenen;
- de nieuwste regels afkappen zonder dat het opvalt (er is geen opgeslagen eindhash buiten de database);
- een `chain_breaks`-rij vervalsen om een verwijdering te legitimeren.

De keten vindt dus toevallige corruptie en naïeve bewerkingen, en levert geen bewijs tegen een doelbewuste aanvaller met dezelfde rechten. De database is niet versleuteld.

De opslaglaag schrijft niet vanzelf een auditregel bij een toestandsovergang; dat doet `MailService` bij elke stap (zie §3). Code die de opslaglaag rechtstreeks zou aanroepen, laat dus geen spoor na. Lukt het schrijven van een auditregel niet, dan gaat de handeling door en komt er een foutregel in het logbestand.

Naast het auditlog bestaat een **logbestand** voor diagnostiek: `<datamap>/logs/mailpilot.log` (`mailpilot-cli/src/main.rs`, `init_logging`). Het krijgt waarschuwingen en fouten van MailPilot en van de gebruikte bibliotheken; op stderr verschijnt diagnostiek alleen met `--verbose`. Het bestand wordt alleen aangevuld (geen rotatie), heeft geen hash-keten en is geen bewijsmiddel. De eigen logregels van MailPilot bevatten geen berichtinhoud of geheimen; meldingen van bibliotheken worden ongewijzigd overgenomen.

## 8. Beperkingen

### [ZELFDE-GEBRUIKER]

> Alles van MailPilot — het programma, de configuratie, de database, de sleutelbosvermeldingen — is leesbaar en schrijfbaar voor het gebruikersaccount waaronder ook de AI-agent draait. Een AI-agent met shelltoegang onder dat account kan in principe:
>
> 1. **de database rechtstreeks bewerken**: een actie op `approved` zetten en een `approvals`-rij invoegen met `interface = 'tui'` en een passende hash, of na goedkeuring `action_json`, `content_hash` en `approved_hash` samen aanpassen;
> 2. **de vertrouwde interface besturen via een pseudo-terminal**, zodat de TTY-controle slaagt en de agent zelf "goedkeurt";
> 3. **de sleutelbos uitlezen** en met de credentials buiten MailPilot om mail versturen;
> 4. **het configuratiebestand bewerken** om modus of privacyprofiel te verruimen;
> 5. **het auditlog herschrijven**.
>
> De goedkeuringsstroom beschermt tegen een AI die alleen de MCP-tools gebruikt, en tegen fouten en races. Het is geen beveiligingsgrens tegen code die als dezelfde gebruiker draait.

Dit is een bewuste keuze, geen vergissing: zie [adr/0004-geen-daemon-approval-via-gedeelde-database.md](adr/0004-geen-daemon-approval-via-gedeelde-database.md). Een daemon met IPC en HMAC zou hier niets aan veranderen, zoals AgentShield ADR 0003 vaststelt.

### Overige beperkingen

- **De controles op hash en interface zijn consistentiecontroles, geen cryptografische.** Er is geen sleutel die de MCP-server niet kent. `get_approval_in` weigert een goedkeuring met een onbekende interfacewaarde; een aanvaller schrijft dan eenvoudig `tui`.
- **De TTY-eis en de agent-detectie** [geïmplementeerd] houden een AI-client tegen die MailPilot met omgeleide invoer of vanuit zijn eigen shell aanroept. Ze houden geen pseudo-terminal tegen, en de detectie berust op omgevingsvariabelen die een proces kan wissen. Hetzelfde onderscheid bepaalt of de CLI onder het privacyprofiel valt.
- **Het privacyprofiel sluit niet overal.** Zie §5: `mail_privacy_status` en `mail_security_status` laten iets over LocalOnly-accounts zien, en een agent met shelltoegang kan de database rechtstreeks lezen.
- **TLS-interceptie** door software met een rootcertificaat in de certificaatopslag wordt alleen opgemerkt bij servers met `ca_file` (§6).
- **Geen homograafcontrole.** Uitgaande adressen moeten uit afdrukbare ASCII bestaan, dus een domein met niet-Latijnse letters kan alleen in punycode (`xn--…`) voorkomen en is dan als zodanig zichtbaar. Lookalikes binnen ASCII (`rn` tegenover `m`, `l` tegenover `1`, een ander topleveldomein) worden niet herkend.
- **De preview is tekst.** De MCP-server geeft dezelfde preview aan de AI-client; of die hem volledig en ongewijzigd aan de gebruiker toont, bepaalt MailPilot niet. Alleen het scherm van de vertrouwde interface telt als "getoond".
- **Injectiedetectie is een signaal, geen grens** (`injection.rs` zegt dat zelf). De reguliere expressies missen aanvallen en geven soms vals alarm.
- **Redactie is onvolledig** per definitie.
- **De metadatacache bevat persoonsgegevens**: afzenders, ontvangers, onderwerpen. Ontvangen berichtteksten worden niet opgeslagen; eigen concepten wel. De database is niet versleuteld; `secure_delete` staat aan.
- **Wat naar de AI-client gaat, gaat naar de AI-provider.** MailPilot heeft daar geen zeggenschap meer over.
- **Geen ondertekende binaries.** De repository bevat `deny.toml` (cargo-deny) en CI-workflows voor fmt, clippy, tests, cargo-deny en een geheimenscan (`.github/workflows/`), en de release-workflow maakt `SHA256SUMS.txt`. `cargo deny check` slaagt lokaal; van de workflows is nog geen run vastgelegd. Zie THREAT_MODEL D20.
- **Bijna niets is live geverifieerd**: alleen inloggen op een echte IMAP/SMTP-mailbox en de inbox lezen via de Claude Desktop-extensie (Linux Mint) zijn live getest. Niet live: goedkeuren en verzenden, Gmail, Claude Code/Codex, het dashboard in een echte terminal.

## 9. Verharding met AgentShield

MailPilot kan [ZELFDE-GEBRUIKER] niet zelf oplossen. De aanbevolen aanvulling is **AgentShield** van dezelfde auteur: PreToolUse-hooks voor Claude Code die per toolaanroep `deny` of `ask` teruggeven. Daarmee wordt een poging van de agent om buiten de MCP-tools om bij MailPilot te komen geweigerd voordat de opdracht draait.

### Wat de regels moeten bereiken

| Doel | Waarom |
|---|---|
| Weiger shellopdrachten (Bash en PowerShell) die `mailpilot approvals` of `mailpilot dashboard` starten | Dit zijn de vertrouwde interfaces. De agent hoort ze nooit te starten, ook niet via een pseudo-terminal. |
| Weiger lezen en schrijven van de datamap en de database van MailPilot | Voorkomt het rechtstreeks bewerken van acties, goedkeuringen en auditlog, en het lezen van de metadatacache. |
| Weiger schrijven naar het configuratiebestand van MailPilot | Voorkomt het verruimen van modus of profiel. |
| Weiger hulpprogramma's die de sleutelbos uitlezen | Voorkomt het ophalen van mailwachtwoorden en tokens. |

### Voorbeeldbeleid (bedoeling)

Onderstaand fragment gebruikt de beleidsindeling van AgentShield (`schema_version = 1`, zie `docs/POLICIES.md` in AgentShield). **Het is een illustratie van de bedoeling en is niet getest.** De paden volgen `mailpilot-app/src/paths.rs`; wie `MAILPILOT_HOME` gebruikt, moet die map zelf toevoegen. Controleer de werking met `agentshield command analyze` voordat u erop vertrouwt.

```toml
schema_version = 1
name = "mailpilot-bescherming"

[[rules]]
id = "mailpilot-geen-vertrouwde-interface"
name = "Agent mag de goedkeuringsinterface van MailPilot niet starten"
hard = true
[rules.match]
event_types = ["shell.exec"]
programs = ["mailpilot"]
command_contains = ["approvals", "dashboard"]
[rules.effect]
action = "deny"
severity = "critical"
reason = "Goedkeuren in MailPilot is voorbehouden aan de gebruiker"
suggestion = "Open MailPilot zelf in een eigen terminal."

[[rules]]
id = "mailpilot-data-afgeschermd"
name = "Agent mag de data en configuratie van MailPilot niet lezen of schrijven"
hard = true
[rules.match]
event_types = ["file.read", "file.write", "file.edit", "file.search", "shell.exec"]
path_globs = [
  "**/AppData/*/vandeblaak/MailPilot/**",  # Windows: config (Roaming) en data (Local)
  "**/.local/share/mailpilot/**",          # Linux: database en logs
  "**/.config/mailpilot/**",               # Linux: config.toml
  "**/Library/Application Support/nl.vandeblaak.MailPilot/**",  # macOS: alles
  "**/mailpilot.db*",                      # ook de -wal en -shm bestanden
]
[rules.effect]
action = "deny"
severity = "critical"
reason = "De database en configuratie van MailPilot zijn voorbehouden aan MailPilot en de gebruiker"

[[rules]]
id = "mailpilot-sleutelbos-afgeschermd"
name = "Agent mag de sleutelbos niet uitlezen"
hard = true
[rules.match]
event_types = ["shell.exec"]
programs = ["secret-tool", "cmdkey", "vaultcmd"]
[rules.effect]
action = "deny"
severity = "critical"
reason = "Opgeslagen credentials zijn voorbehouden aan de gebruiker"
```

Kanttekeningen bij dit voorbeeld:

- Een strengere variant weigert **elke** rechtstreekse aanroep van `mailpilot` door de agent (laat `command_contains` weg). De MCP-server wordt door Claude Code zelf gestart, niet via de Bash-tool, en wordt daardoor niet geraakt.
- Overweeg ook een regel die shellopdrachten weigert waarin `MAILPILOT_HOME` wordt gezet.
- De lijst programma's voor de sleutelbos is niet volledig. PowerShell-modules en eigen scripts kunnen hetzelfde bereiken.
- Of AgentShield de PowerShell-tool op dezelfde manier als `shell.exec` behandelt, staat in SOURCES.md onder "Nog te verifiëren".

### Wat AgentShield niet oplost

AgentShield zegt het zelf in zijn dreigingsmodel: het is een vangrail, geen sandbox, en het is zelf ook kwetsbaar voor processen van dezelfde gebruiker. Concreet:

- Het ziet alleen **gedeclareerde** toolaanroepen die door een hook gaan. Een opdracht die zijn doel verbergt (een script dat pas tijdens het draaien een pad samenstelt, een symbolische koppeling) wordt gemist; de padvergelijking is lexicaal.
- Bij een time-out of crash van de hook laat Claude Code de aanroep standaard door (fail-open), tenzij de hooks met `--fail-closed` zijn geïnstalleerd.
- Het bewaakt alleen Claude Code. **Codex wordt niet bewaakt.**

### Codex

Voor Codex is er geen AgentShield-ondersteuning. Gebruik de eigen middelen van Codex:

- de sandbox (op Windows onder `[windows]` in `config.toml`) zodat de agent niet bij de datamap van MailPilot kan;
- de goedkeuringsinstellingen van Codex voor shellopdrachten;
- `default_tools_approval_mode = "writes"` onder `[mcp_servers.mailpilot]`, zodat Codex vraagt bij tools die niet als alleen-lezen zijn gemarkeerd.

### Claude Code zonder AgentShield

De ingebouwde rechten van Claude Code helpen ook, als tweede laag en niet als vervanging:

- `ask`-regels voor de voorbereidende tools `mcp__mailpilot__mail_prepare_*`, `mail_draft`, `mail_update_draft`, `mail_reply` en `mail_forward`;
- `deny`-regels voor Bash-opdrachten die `mailpilot` aanroepen en voor lezen in de datamap.

## 10. Bestanden en gegevens

Locaties volgens `mailpilot-app/src/paths.rs` [geïmplementeerd].

| Wat | Windows | Linux | Bevat |
|---|---|---|---|
| Configuratie | `%APPDATA%\vandeblaak\MailPilot\config\config.toml` | `~/.config/mailpilot/config.toml` | accounts zonder geheimen, modus, privacyprofiel |
| Database | `%LOCALAPPDATA%\vandeblaak\MailPilot\data\mailpilot.db` | `~/.local/share/mailpilot/mailpilot.db` | concepten, acties, goedkeuringen, auditlog, metadatacache, synchronisatiestand |
| Logs | `%LOCALAPPDATA%\vandeblaak\MailPilot\data\logs\mailpilot.log` | `~/.local/share/mailpilot/logs/mailpilot.log` | diagnostiek: waarschuwingen en fouten; geen berichtinhoud of geheimen in de eigen regels van MailPilot |
| Credentials | Windows Credential Manager | Secret Service | IMAP- en SMTP-wachtwoorden, Gmail-vernieuwingstoken |
| OAuth-clientbestand (Gmail) | waar de gebruiker het bewaart; pad in `config.toml` | idem | client-id en client secret van de eigen Google Cloud-client |

- **macOS:** configuratie, database en logs staan samen in `~/Library/Application Support/nl.vandeblaak.MailPilot/`; wachtwoorden in de inlogsleutelhanger.
- Met `MAILPILOT_HOME=<map>` staat alles onder die ene map (`<map>/config.toml`, `<map>/data/…`).
- **Linux en macOS:** mappen krijgen rechten `0700`, het configuratiebestand `0600`.
- **Windows:** MailPilot zet zelf geen toegangsrechten; de bescherming is die van de profielmap van de gebruiker.
- De database is niet versleuteld; WAL-modus en `secure_delete` staan aan.

## 11. Gaten: gedicht en open

### Gedicht sinds de eerste versie van dit document

Elk punt hieronder is in de code opgelost. De kolom Test noemt de geautomatiseerde test die het gedrag bewaakt, of zegt dat die er niet is. Geen ervan is live geverifieerd.

| Gat | Oplossing | Test |
|---|---|---|
| Applicatieservices, executor, MCP-server, TUI en IMAP-provider bestonden nog niet | geïmplementeerd | zie "Stand van de implementatie" |
| CLI-opdrachten `drafts list|show`, `approvals list`, `followups`, `statistics`, `audit` pasten het privacyprofiel niet toe | `*_for`-functies met `cmd::local_iface()` | `untrusted_cli_gets_the_same_privacy_as_mcp`, `untrusted_cli_followups_and_statistics_follow_the_profile`, `untrusted_cli_metadata_only_masks_draft_and_action_text` |
| Mailboxvoorstel op een LocalOnly-account maakte toch een actie; annuleren zonder zichtbaarheidscontrole | `ai_gate` vóór het aanmaken; `cancel` geeft 'niet gevonden' | `local_only_actions_can_be_neither_created_nor_cancelled_by_untrusted_interfaces` |
| `drafts push` vervangde een eerdere kopie bij de provider (IMAP `UID EXPUNGE`, Gmail overschrijven), negeerde het privacyprofiel en liet BCC weg; `drafts delete` negeerde het privacyprofiel | elke push maakt een nieuwe kopie; `ai_gate` in push en delete; `build_draft_copy` met Bcc-header | `pushing_again_adds_a_copy_and_removes_nothing`, `provider_drafts_are_created_never_overwritten_or_deleted`, `provider_drafts_follow_the_privacy_profile_for_untrusted_interfaces`, `provider_draft_keeps_bcc_recipients`, `draft_copy_keeps_bcc_as_header_and_allows_no_recipients`, `local_only_drafts_cannot_be_deleted_by_untrusted_interfaces` |
| Auditregels werden nergens geschreven | `MailService` schrijft een regel bij elke stap (§3) | `full_flow_read_draft_reject_approve_send` |
| `From` werd niet vergeleken met het adres van het account | `prepare_send` en de uitvoering weigeren een afwijkende afzender; de afzender wordt altijd uit de accountconfiguratie genomen | `approved_snapshot_is_sent_exactly_once`, `ai_flow_never_sends_and_cannot_choose_sender` |
| De modus werd bij uitvoering niet opnieuw gecontroleerd | beleid opnieuw gecontroleerd bij goedkeuren en bij uitvoeren | `switching_back_to_draft_mode_blocks_approved_execution` |
| De handtekening werd ná goedkeuring toegevoegd en viel buiten de hash | de handtekening is onderdeel van de concepttekst | `signature_is_part_of_the_approved_text` |
| Het privacyprofiel gold alleen voor MCP; de niet-interactieve CLI gaf alles terug | het profiel geldt voor elke interface die niet mag goedkeuren | `non_interactive_cli_falls_under_the_privacy_profile` |
| LocalOnly gold niet voor tools op lokaal opgeslagen gegevens (acties, concepten, opvolging, statistieken, briefing) | gefilterd in `MailService` en de MCP-server | `local_only_user_actions_are_not_visible_to_ai`, `local_only_read_tools_reveal_no_mail`, `briefing_counts_exclude_local_only_accounts`, `local_only_hides_cached_data_from_ai`, `local_only_draft_*` |
| MetadataOnly lekte berichttekst via concepten, actievoorvertoningen en signalen | tekst vervangen in concept- en actieweergaven; signalen zonder details | `metadata_only_quoted_body_does_not_leak_via_action_preview`, `metadata_only_forwarded_body_does_not_leak_via_action_preview`, `metadata_only_signals_do_not_quote_body_content` |
| Een draaiende MCP-server bleef de oude modus en het oude profiel gebruiken | `refresh_config` bij elke aanroep | `privacy_profile_tightened_by_another_process_is_honoured`, `security_mode_tightened_by_another_process_is_honoured` |
| Twee verzendvoorstellen voor hetzelfde concept konden beide worden goedgekeurd | één open verzendvoorstel per concept (`prepare_send`) | **geen aparte test gevonden** |
| Bevestigingscode in de CLI met modulo-afwijking; geen gedrag bij een falende toevalsgenerator | rejection sampling; goedkeuren geweigerd als de generator faalt | `codes_are_four_unambiguous_letters` (alleen de vorm van de code; de verdeling en het faalpad niet) |
| Windows: `.cmd`-bestanden van AI-clients werden zonder vaste quoting gestart | `cmd /d /s /c` met aanhalingstekens; argumenten met tekens die `cmd.exe` interpreteert worden geweigerd | `cmd_safety` (de tekencontrole; het starten zelf niet) |
| Geen `cargo-deny`, geen CI | `deny.toml` en CI-workflows in de repository; `cargo deny check` slaagt lokaal | — (nog geen CI-run vastgelegd) |
| Geen manier om TLS-interceptie door lokale software te weren | `ca_file` per IMAP/SMTP-server | `intercepted_tls_is_refused_for_pinned_server` |

### Open

| Gat | Zie |
|---|---|
| Geen bescherming tegen processen van dezelfde gebruiker | §8; THREAT_MODEL D22 |
| Bijna niets is live geverifieerd (alleen inloggen IMAP/SMTP en inbox lezen via Claude Desktop op Linux Mint); niet: goedkeuren, verzenden, Gmail, Claude Code/Codex, dashboard in een echte terminal | Stand van de implementatie |
| `mail_privacy_status` noemt de id van LocalOnly-accounts (bewust); `mail_security_status` telt en toont geweigerde acties over alle accounts | §5 |
| Bevestigingscode van het dashboard zonder rejection sampling | §3 |
| TLS-interceptie wordt zonder `ca_file` niet opgemerkt; voor Gmail is er geen `ca_file` | §6; THREAT_MODEL D25 |
| Gmail: geen BCC; het adres wordt niet vergeleken met het Google-account; alleen tegen een nagebootste API getest | [GMAIL_SETUP.md](GMAIL_SETUP.md) |
| Automatiseringsregels bestaan niet; Automation gedraagt zich als Approval | §5 |
| Geen homograafcontrole op uitgaande domeinen (voor inkomende afzenders is er een signaal) | §8; THREAT_MODEL D14 |
| Geen ondertekende binaries | THREAT_MODEL D20 |
| Afkappen van het einde van het auditlog is niet te detecteren | §7; THREAT_MODEL D23 |
