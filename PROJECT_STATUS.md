# MailPilot — projectstatus

_Laatst bijgewerkt: 2026-12-03_

Legenda: **G** = geïmplementeerd · **AT** = geautomatiseerd getest · **HT** = handmatig getest ·
**LV** = live geverifieerd (echte provider of echte client) · **NV** = nog niet geverifieerd

**Weinig live geverifieerd:** alleen wat onder "Live verificatie" staat (inloggen op een echte
IMAP/SMTP-mailbox, de Claude Desktop-extensie op Linux Mint, de inbox lezen in een gesprek). Er is geen
verbinding gemaakt met een echt Gmail-account, MailPilot is niet in een echte Claude Code- of
Codex-sessie als MCP-server gebruikt, er is niets live voorgesteld, goedgekeurd of verzonden, en het
dashboard is niet in een echte interactieve terminal bediend. Alles hieronder met "AT" is getest tegen
nagebootste servers, een nagebootste provider of een testterminal.

## Live verificatie (2026-12-14, Linux Mint)

- `mailpilot accounts test` tegen een echte IMAP/SMTP-mailbox (Dovecot op DirectAdmin, IMAP 993 TLS;
  Exim, SMTP 465 TLS): IMAP-login **OK**, SMTP-login **OK** (niets verzonden). Wachtwoord in GNOME Keyring.
- Claude Desktop-extensie (`.mcpb`) geïnstalleerd en gestart; zie de rij Claude Desktop hieronder.
- Inbox lezen via een gesprek in Claude Desktop (extensie, Draft-modus): **OK** volgens de gebruiker.
- Nog niet live: zoeken en concepten via een gesprek systematisch nagelopen, voorstellen en goedkeuren (`mailpilot approvals`), verzenden.

## Overzicht

| Onderdeel | Status | Waar |
|---|---|---|
| Domeinmodel, account-gebonden ids, validatie (header-injectie, exacte adressen) | G, AT | `crates/mailpilot-core` |
| Securitymodi, privacyprofielen, centrale policy | G, AT | `mailpilot-core/src/policy.rs` |
| Approval engine (hash, binding aan getoonde inhoud, single-use, expiry, state machine) | G, AT | `mailpilot-core/src/approval.rs` |
| Sanitisatie + `visible()` voor goedkeuringsschermen | G, AT | `mailpilot-core/src/sanitize.rs` |
| Prompt-injectie- en phishingsignalen (signalering, geen grens) | G, AT | `mailpilot-core/src/{injection,phishing}.rs` |
| Redactie secrets / persoonsgegevens | G, AT | `mailpilot-core/src/redact.rs` |
| SQLite-opslag (WAL, CAS-overgangen, hash-chain audit, cache, crash-recovery) | G, AT | `crates/mailpilot-storage` |
| Config (strikt TOML, geen secrets), paden (`MAILPILOT_HOME`), keyring v4 | G, AT; keyring HT (Windows Credential Manager beschikbaar volgens doctor) | `crates/mailpilot-app` |
| Applicatieservice (policy/privacy/audit centraal), analyse (briefing, statistiek, opvolging, opruimen, stijl) | G, AT (mock-provider) | `mailpilot-app/src/{service,analysis}.rs` |
| Privacyprofiel voor elke niet-vertrouwde interface (MCP én niet-interactieve CLI) bij lezen, lijsten, zoeken, conversaties, concepten maken/wijzigen en voorstellen | G, AT (`adversarial_service.rs`, `adversarial_mcp.rs`) | `service.rs` (`ai_gate`, `content_policy`, `action_view_for`) |
| Configuratiewijzigingen van een ander proces direct overnemen (`refresh_config`) | G, AT | `service.rs` |
| IMAP-provider (async-imap, TLS/STARTTLS, MOVE/UIDPLUS, UIDVALIDITY-controle) | G, AT tegen lokale TLS-testserver (volledig op Linux/CI; op deze Windows-machine grotendeels overgeslagen, zie hieronder) — **LV: nee** | `crates/mailpilot-imap/src/imap.rs` |
| `ca_file` per `[accounts.x.imap]`/`[accounts.x.smtp]` (alleen die CA vertrouwd; hostnaamcontrole blijft aan) | G, AT (IMAP: `untrusted_certificate_is_rejected`, `intercepted_tls_is_refused_for_pinned_server`) — **LV: nee** | `mailpilot-imap/src/tls.rs`, `smtp.rs` |
| SMTP-verzending (lettre 0.11.26, uitkomstclassificatie, geen auto-retry) | G, AT (unit) — **LV: nee** | `mailpilot-imap/src/smtp.rs` |
| MIME parse/build (CRLF, geen Bcc-header bij verzenden, wel in de conceptkopie van `drafts push`, threading) | G, AT | `mailpilot-imap/src/mime.rs` |
| Gmail-provider (REST-API, lezen, zoeken, conversaties, labels, archiveren, prullenbak, verzenden) | G, AT **alleen tegen een lokale nagebootste API** (`tests/mock_api.rs`) — **LV: nee** | `crates/mailpilot-gmail/src/{api,provider}.rs` |
| Gmail-OAuth (loopback op 127.0.0.1, PKCE S256, `state`) en `mailpilot accounts add-gmail` | G; AT alleen voor PKCE, de autorisatie-URL en het ontleden van de redirect (unit). De volledige browserstroom, token-uitwisseling en intrekken bij Google: **NV** | `mailpilot-gmail/src/oauth.rs`, `mailpilot-cli/src/setup.rs` |
| MCP-server (rmcp 3.12, 36 tools, stdio) | G, AT (protocoltests + vijandige scenario's) — Claude Code/Codex live: **NV** | `crates/mailpilot-mcp` |
| Claude Desktop-extensie Windows (`.mcpb`, `manifest.windows.json`, `package.ps1` + workflow Release) | G; AT: manifest in `mcpb_manifest_matches_server`; `package.ps1`-stap niet uitgevoerd (geen Windows-machine in deze sessie): **NV** | `packaging/mcpb/manifest.windows.json`, `scripts/windows/package.ps1`, `docs/HANDLEIDING_COLLEGAS_WINDOWS.md` |
| macOS 12+ (universeel `.pkg` + `.mcpb`, niet door Apple ondertekend) | G; AT op een Mac van GitHub (workflow macOS, 2026-12-17): clippy, alle tests, sleutelhanger, `--selftest` en `--selftest-ui` in WKWebView, pakket installeren, beide architecturen starten, account toevoegen, de extensie leest het wachtwoord zonder vraag, een ander programma niet, app openen, "Goedkeuren in terminal", verwijderen — **NV:** Gatekeeper bij een gedownload bestand, Claude Desktop op een Mac, een echte mailbox, macOS 12–14 | `packaging/macos/`, `scripts/macos/`, `.github/workflows/macos.yml`, `docs/HANDLEIDING_COLLEGAS_MACOS.md` |
| Claude Desktop-extensie Linux (`.mcpb`, manifest 0.3, binary) | G; AT: `mcpb_manifest_matches_server` (toollijst, startopdracht, versie, geen env/user_config); HT: release-binary beantwoordt `initialize` + `tools/list` op Linux Mint (2026-12-14) — **LV 2026-12-14:** geïnstalleerd in Claude Desktop 19.9903.1 (Linux Mint), server gestart, `initialize` + `tools/list` beantwoord (`~/.config/Claude/logs/mcp-server-MailPilot.log`); inbox lezen in een gesprek: **LV** (gebruiker); goedkeuren/verzenden: **NV** | `packaging/mcpb/`, `scripts/linux/package-mcpb.sh`, `docs/CLAUDE_DESKTOP_SETUP.md` |
| Dashboard buiten een vertrouwde terminal gebruikt `Interface::Cli` (privacyprofiel geldt, service weigert goedkeuren/afwijzen/instellingen) en is alleen-lezen (geen schrijven, beantwoorden, doorsturen, voorstellen) | G, AT (`untrusted_dashboard_uses_untrusted_interface_and_privacy_profile`, `untrusted_dashboard_is_read_only`) | `mailpilot-tui/src/app.rs` (`App::iface`), `service.rs` (`pending_for`) |
| CLI (alle commando's, `--json`, exitcodes, wizard, doctor, install claude/codex) | G, AT (deels), HT (help/version/doctor/mcp/goedkeuring-weigering) | `crates/mailpilot-cli` |
| Vertrouwde goedkeuring (TTY + agent-detectie + bevestigingscode) | G, AT, HT (weigering binnen Claude Code geverifieerd) | `mailpilot-cli/src/{term,approvals}.rs`, TUI |
| Terminaldashboard (ratatui 0.30, modals, compact/ASCII) | G, AT (TestBackend) — interactief in echte terminal: **NV** | `crates/mailpilot-tui` |
| Logbestand `<data>/logs/mailpilot.log` | G; niet apart getest | `mailpilot-cli/src/main.rs` (`init_logging`) |
| Automatiseringsregels (Automation Mode) | **gepland**; de modus gedraagt zich nu als Approval | — |
| Concepten opslaan bij de provider (`mailpilot drafts push <id>`, alleen met `allow_provider_drafts = true`) | G, AT: beleid in `service_flow.rs` (`provider_drafts_*`), privacyprofiel (`local_only` geweigerd voor niet-vertrouwde interfaces), IMAP APPEND naar Concepten en nooit iets verwijderen bij opnieuw pushen in `imap_server.rs`, Gmail alleen `POST /drafts` in `mock_api.rs` — **alleen tegen nagebootste servers; LV: nee**, niet geverifieerd dat Thunderbird of een andere client het concept toont. Geen MCP-tool | `service.rs`, `mailpilot-imap/src/imap.rs`, `mailpilot-cli/src/cmd.rs` |

## Testresultaten

Gemeten op 2026-12-18 (`drafts push` samengevoegd met macOS en de Claude Desktop-extensie):

| Opdracht | Windows 11 | WSL Ubuntu 24.04 |
|---|---|---|
| `cargo test --workspace --no-fail-fast` | **325 geslaagd, 0 gefaald, 1 genegeerd** (sleutelbostest, vraagt een ontgrendelde sleutelbos) | **325 geslaagd, 0 gefaald, 1 genegeerd** |
| `cargo clippy --workspace --all-targets -- -D warnings` | schoon | schoon |
| `cargo deny check` (cargo-deny 0.22.1) | advisories ok, bans ok, licenses ok, sources ok (gemeten 2026-11-29) | — |
| `cargo fmt --all -- --check` | schoon | schoon |

Bij deze meting is niet vastgesteld of Norton op Windows de TLS-verbinding van de IMAP-protocoltests
onderschepte (dan stoppen die tests vroeg); in WSL zijn ze volledig uitgevoerd (zie de kanttekening
hieronder).

Verdeling van de 325 tests op Windows (2026-12-18): app 19 (+1 genegeerd) + 8 (`adversarial_service`) +
37 (`service_flow`), cli 7, core 64 + 22 (`adversarial`), gmail 8 + 9 (`mock_api`), gui 45 + 7
(`config`), imap 23 + 12 (`imap_server`), mcp 9 (`adversarial_mcp`) + 8 (`protocol`), storage 23 + 10
(`adversarial`), tui 2 + 12 (`render`).

**Kanttekening bij het Windows-cijfer.** Op deze ontwikkelmachine onderschept Norton ook
TLS-verbindingen naar localhost. De protocoltests in `crates/mailpilot-imap/tests/imap_server.rs`
detecteren dat en slaan hun inhoud dan over met de melding "TLS-interceptie gedetecteerd … protocoltest
overgeslagen op deze machine". Ze tellen wel als geslaagd. Op deze machine bewijzen die tests dus
alleen dat een onderschepte verbinding wordt geweigerd; het IMAP-protocolgedrag (lezen, zoeken,
verplaatsen, kopie in Verzonden) wordt volledig getest op Linux/CI.

De CI-workflows (`.github/workflows/ci.yml`, `release.yml`) staan in de repository; er is nog geen
run van gezien of vastgelegd.

## Onafhankelijke reviews (Fable-agents)

1. Securityreview core/storage: 11 defecten, alle opgelost en bewezen met tests (`crates/*/tests/adversarial.rs`).
2. Documentatie-agents: 15 + 13 inconsistenties code↔ontwerp gemeld; opgelost o.a. handtekening nu
   onderdeel van het goedgekeurde concept (stond eerst ná goedkeuring), Local Only ook voor
   cache-gebaseerde MCP-tools, geen geciteerde berichttekst via concepten bij Metadata Only,
   `CODEX_HOME` blokkeert niet meer, beleidscontrole vóór uitvoering, afzender = account.
3. Tweede securityreview (privacy): opgelost met tests in
   `crates/mailpilot-app/tests/adversarial_service.rs` en `crates/mailpilot-mcp/tests/adversarial_mcp.rs`:
   privacyprofiel ook voor de niet-interactieve CLI bij lezen; Local Only-accounts verborgen in de
   MCP-tools voor acties, concepten, opvolging, statistieken en briefing; Metadata Only houdt
   berichttekst ook in actievoorvertoningen achter; een draaiende MCP-server neemt wijzigingen in
   `config.toml` direct over. Ook opgelost, maar **zonder aparte test**: één open verzendvoorstel per
   concept (`prepare_send`), de BCC-weigering bij Gmail, en de bevestigingscode in de CLI zonder
   modulo-afwijking (de bestaande test controleert alleen de vorm van de code).

## Belangrijke bevinding op deze machine

**Norton Web/Mail Shield onderschept TLS-verbindingen** (ook naar localhost) en vervangt het
servercertificaat door een eigen certificaat. MailPilot weigert dit bij servers met `ca_file`
(pinning). Bij gewone verbindingen (OS-truststore) vertrouwt Windows het Norton-rootcertificaat,
waardoor Norton het IMAP/SMTP-verkeer (inclusief wachtwoord) kan inzien. De Gmail-API-verbinding
gebruikt altijd de OS-truststore en heeft geen `ca_file`. Zie `docs/TROUBLESHOOTING.md`.

## Openstaand (volgorde)

1. Live verificatie met het echte Protagonist-account (vereist: servernaam uit klantenpaneel + wachtwoord, lokaal ingevoerd door de gebruiker).
2. Live verificatie van Gmail met een eigen Google Cloud-project (`mailpilot accounts add-gmail`): OAuth-stroom, lezen, verzenden, intrekken.
3. Live verificatie in Claude Code en Codex (`mailpilot install claude|codex`).
4. TUI in een echte terminal bekijken (Windows Terminal + Linux); screenshots.
5. Automatiseringsregels, providerconcepten via een interface, bijlagen opslaan, BCC bij Gmail.

## Bekende beperkingen

- Een AI-agent onder hetzelfde OS-account met shelltoegang kan in principe de database wijzigen of een pseudo-terminal gebruiken. Aanbevolen: AgentShield-regels (`docs/SECURITY_ARCHITECTURE.md`).
- **Privacyprofiel en CLI.** Alle CLI-opdrachten die e-mail of lokaal opgeslagen gegevens tonen (`inbox`, `sent`, `search`, `read`, `drafts list|show`, `approvals list`, `followups`, `statistics`, `audit`) passen het privacyprofiel toe zodra de CLI niet-interactief of binnen een AI-agent draait (tests `untrusted_cli_*` in `service_flow.rs`). De herkenning van een agent-omgeving is een signaal, geen grens: een agent die zijn omgevingsvariabelen wist en een pseudo-terminal opent, wordt als mens gezien (zie de eerste beperking).
- `mail_privacy_status` noemt ook de account-id van een Local Only-account (met het label 'Alleen lokaal'), zodat de AI-client kan uitleggen waarom dat account ontbreekt; adres en berichten blijven verborgen. Het auditlog bevat concept- en actie-id's.
- Gmail: BCC wordt geweigerd bij het voorstellen van een verzending. Na de toestemming controleert `accounts add-gmail` dat het aangemelde Google-account het opgegeven adres is (anders wordt de autorisatie ingetrokken); dat is alleen tegen de nagebootste API getest.
- IMAP-zoeken met niet-ASCII-tekst: lokaal filter op de 500 nieuwste berichten.
- Internationale (SMTPUTF8) e-mailadressen worden voor verzending niet ondersteund.
- Labels alleen bij Gmail; bij IMAP worden labelacties al bij het voorstellen geweigerd.
- Bijlagen worden niet doorgestuurd en niet opgeslagen (alleen metadata en risicosignalen).
- `[application] theme` en `[sync] max_concurrent_requests` staan in de configuratie maar worden door de code niet gelezen (gereserveerd).


## Laatste ronde (na documentatiereview)

Opgelost: privacyfiltering centraal voor elke niet-vertrouwde interface (`*_for(iface)` in
`mailpilot-app/src/service.rs`, gebruikt door CLI én MCP) — ook `drafts`, `followups`,
`statistics`, `audit` en `approvals list --json`; `prepare_mailbox` en `cancel` respecteren
'Alleen lokaal'; `mail_accounts` en `mail_audit` tonen geen Local Only-accounts meer; TUI-code
met rejection sampling; `add-gmail` kan bestaande Gmail-accounts opnieuw autoriseren en
controleert dat het aangemelde Google-account overeenkomt; `[logging] level` wordt gebruikt en
`redact_secrets = false` geweigerd; nieuw `mailpilot drafts push <id>` (providerconcept volgens
`allow_provider_drafts`). Nog open: `max_concurrent_requests` is gereserveerd; Gmail-HTTPS
gebruikt altijd de OS-truststore (geen pinning mogelijk → TLS-interceptie door antivirus blijft
daar onopgemerkt).

## Repository en installatieprogramma's (2026-11-29)

- GitHub: `https://github.com/erikvandeblaak/MailPilot` — **privé** (bewuste keuze van de eigenaar).
- CI op GitHub (run #1, commit df5e600): cargo deny ✓, gitleaks "No leaks detected" ✓,
  `rust (ubuntu-24.04)` ✓ en `rust (windows-latest)` ✓ (fmt, clippy, tests, release build); op de
  Windows-runner (zonder TLS-interceptie) draaiden ook de IMAP-protocoltests volledig. CI #4 en #5 ✓.
- Release-proefrun (`workflow_dispatch`, run #2, commit 933470f) ✓: CI, Windows-pakket (zip +
  setup.exe, NSIS 3.13 via Chocolatey vastgepind), Linux-pakket (tar.gz + .deb), SHA256SUMS
  gecontroleerd. Proefrun #1 faalde terecht: windows-latest bevat geen NSIS meer.
- Onafhankelijke review van de installers: 5 defecten gevonden en opgelost (PATH ruw in het register
  i.p.v. via .NET dat %VAR% uitvouwt en het type wijzigt; 'al in PATH' niet meer geclaimd; cmdkey
  op Nederlandstalige Windows; zichtbare fouten bij gegevensverwijdering; bureaubladsnelkoppeling
  alleen als zelf gemaakt). Maintainer van het .deb: `Erik van de Blaak <erik@vandeblaak.com>`. Open:
  geen manpage. Alle GitHub Actions zijn vastgepind op commit-SHA.
- Windows: `mailpilot-<versie>-setup.exe` (NSIS, per gebruiker). HT op Windows 11: installeren
  met/zonder PATH, herinstallatie, pad met spaties/haakjes, stil verwijderen (alles weg, PATH
  exact hersteld, gegevens bewaard), gegevensverwijderscript (PS 5.1 en 7). Grafische schermen
  niet geautomatiseerd getest; installer niet ondertekend (SmartScreen-waarschuwing mogelijk).
- Linux: `mailpilot_<versie>_amd64.deb` (Linux Mint 22+, libc6 ≥ 2.39). Getest met dpkg in een
  aparte root in WSL (installeren, binary, MCP, verwijderen). Niet getest op een echte Mint-desktop.

## Grafische app (MailPilot Desktop), 2026-11-29

- Ontwerp: `docs/GUI_DESIGN.md` en ADR 0008 (Tauri 2.13; gefaseerd; versie 2 na onafhankelijke review).
- Fase 0 (spike) klaar: crate `mailpilot-gui` met navigatieslot, strikte CSP, `mailview`-schema met
  sandbox-CSP-header, capabilities per venster, omgevingscontrole (agent/WebView2/WebKit/GTK) en
  een zelftest. Alle 14 metingen geslaagd op Windows 11 (WebView2 158) en WSL Ubuntu 24.04 (WebKitGTK
  2.52 via WSLg). Niet gemeten op een echte Mint-desktop.
- Gedeelde code: bevestigingscode in `mailpilot-core::approval`, agentdetectie in
  `mailpilot-app::environment`.
- Fase 1 (lees-app) klaar: accounts, mappen, lijst, zoeken, leesvenster (platte tekst + signalen),
  wachtrij met herkomst en "Goedkeuren in terminal", Claude-activiteit in gewoon Nederlands, live
  bijwerken. UI-zelftest (`--selftest-ui`, fictieve gegevens): 14/14 op Windows en Linux.
- Fase 2a (schrijven) klaar: nieuw bericht, antwoorden, doorsturen, concepten, voorstellen voor
  verzenden/archiveren/prullenbak/ongelezen, voorstel intrekken. UI-zelftest 20/20 op Windows en
  Linux; de nagebootste server ontvangt niets zonder goedkeuring.
- Onafhankelijke beveiligingsreview van fase 0–2a: geen kritieke bevindingen; zes belangrijke
  bevindingen opgelost en getest (o.a. beperkte modus echt alleen-lezen, sync per interface,
  herkomstlabels, zichtbare BCC, ruimere omgevingscontrole, geen terugval bij "Goedkeuren in
  terminal"). UI-zelftest: 23/23 vertrouwd en 18/18 beperkt, op Windows en Linux.
- De app zit in beide installatieprogramma's (Windows-onderdeel, Linux-pakket mailpilot-gui).
- Fase 2b (goedkeuren in de app) klaar, met uitdrukkelijke toestemming van de eigenaar: apart
  goedkeuringsvenster, code/hash/pogingen in een Rust-sessie, max. 3 pogingen, eenmalig. UI-zelftest
  28/28 (vertrouwd, precies 1 mail verzonden na goedkeuring) en 21/21 (beperkt, niets verzonden) op
  Windows en Linux.
- 2026-11-30: links in het geopende bericht (lijst met het echte domein en waarschuwingen; openen in
  de eigen browser pas na bevestiging, alleen een link die Rust in dat bericht vond; GUI_DESIGN
  § 10h) en één exemplaar van de app (een tweede start uit het Startmenu haalt het open venster naar
  voren; § 5.6), na een onafhankelijke review (geen kritieke bevindingen; de belangrijke, een
  traag te maken linkzoeker, is opgelost). UI-zelftest 39/39 vertrouwd en 24/24 beperkt,
  beveiligingszelftest 14/14, op Windows 11 en WSL Ubuntu 24.04; de echte browserstart is niet in
  een zelftest gemeten.
- 2026-12-03: account bewerken en verwijderen in de app (⚙ per account; GUI_DESIGN § 10i), na een
  onafhankelijke review (geen beveiligingslek; twee belangrijke bevindingen opgelost en getest).
  Gevonden en opgelost: *Sluiten* in het account- en goedkeuringsvenster werkte niet, omdat WebView2
  `window.close()` negeert. UI-zelftest 44/44 vertrouwd en 25/25 beperkt, beveiligingszelftest
  geslaagd, op Windows 11. De UI-zelftest is deze ronde niet onder WSLg herhaald; de Rust-tests,
  clippy en fmt wel.
