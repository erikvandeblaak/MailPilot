# MailPilot — Bronnen

Stand: 2026-11-29. Dit bestand legt vast op welke bronnen de ontwerpbeslissingen van MailPilot rusten, en wat nog **niet** is geverifieerd.

Leeswijzer:

- Alle bronnen zijn geraadpleegd op **2026-11-29**. De kolom "Geraadpleegd" staat er per rij bij, zodat een latere bijwerking per bron zichtbaar blijft.
- "Versie" is de versie of revisie van de bron zelf. Waar een pagina geen versie of datum toont, staat dat er.
- De onderliggende onderzoeksrapporten zijn in het Engels geschreven en zijn geen onderdeel van deze repository. Dit bestand is de blijvende samenvatting ervan.
- Een deel van de bronnen is gelezen via een samenvattende ophaaltool en niet als ruwe tekst. Dat staat per groep vermeld en komt terug onder [Nog te verifiëren](#nog-te-verifiëren).
- Dit bestand beweert niets over testresultaten van MailPilot zelf.

## 1. Model Context Protocol (specificatie)

Gelezen als ruwe Markdown.

| Titel | URL | Geraadpleegd | Versie | Beslissing die erop steunt |
|---|---|---|---|---|
| Versioning | https://modelcontextprotocol.io/specification/versioning | 2026-11-29 | huidige revisie 2026-07-28 | ADR 0006: twee tijdperken ondersteunen (stateless 2026-07-28 en legacy `initialize`) |
| schema.ts | https://raw.githubusercontent.com/modelcontextprotocol/modelcontextprotocol/main/schema/2026-07-28/schema.ts | 2026-11-29 | 2026-07-28 | ADR 0006: `isError` voor toolfouten; alle vier annotatiehints expliciet zetten |
| Versioning and Compatibility | https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning | 2026-11-29 | 2026-07-28 | ADR 0006: geen sessiestatus tussen toolaanroepen; expliciete account- en bericht-id's als argument |
| Overview (base protocol, `_meta`) | https://modelcontextprotocol.io/specification/2026-07-28/basic/index | 2026-11-29 | 2026-07-28 | ADR 0006: stdio-server haalt credentials niet via HTTP-autorisatie |
| Discovery | https://modelcontextprotocol.io/specification/2026-07-28/server/discover | 2026-11-29 | 2026-07-28 | ADR 0006: `server/discover` wordt door rmcp afgehandeld |
| Key Changes | https://modelcontextprotocol.io/specification/2026-07-28/changelog | 2026-11-29 | 2026-07-28 | ADR 0006: logging via protocol is deprecated, dus loggen naar stderr |
| Lifecycle (legacy) | https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle | 2026-11-29 | 2025-11-25 | ADR 0006: legacy-clients blijven werken |
| Tools | https://modelcontextprotocol.io/specification/2026-07-28/server/tools | 2026-11-29 | 2026-07-28 | ADR 0006: vaste, deterministische toollijst; invoer valideren; uitvoer saneren (THREAT_MODEL D1, D12, D13) |
| Cancellation | https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/cancellation | 2026-11-29 | 2026-07-28 | ADR 0006: annulering stopt werk, maar een goedgekeurde verzending wordt niet "half" herhaald (THREAT_MODEL D9) |
| stdio transport | https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio | 2026-11-29 | 2026-07-28 | ADR 0006: stdout uitsluitend protocol, logs naar stderr, afsluiten bij EOF op stdin |

## 2. Rust-SDK `rmcp`

Gelezen uit de crates.io-API, de `main`-branch van de repository en een lokale proefbuild (Windows 11, rustc/cargo 1.100.0). De proefserver is getest met handgeschreven JSON-RPC, niet met een echte Claude Code- of Codex-sessie.

| Titel | URL | Geraadpleegd | Versie | Beslissing die erop steunt |
|---|---|---|---|---|
| crates.io-API, rmcp | https://crates.io/api/v1/crates/rmcp | 2026-11-29 | rmcp 3.12.0 (2026-11-26) | ADR 0006: rmcp 3.x als MCP-SDK |
| rust-sdk, repository-API | https://api.github.com/repos/modelcontextprotocol/rust-sdk | 2026-11-29 | tag `rmcp-v3.12.0`, niet gearchiveerd | ADR 0006: actief onderhouden, officiële organisatie |
| rust-sdk, workspace-manifest | https://raw.githubusercontent.com/modelcontextprotocol/rust-sdk/main/Cargo.toml | 2026-11-29 | 3.12.0, MSRV 1.88, editie 2024 | ADR 0001 en 0006: MSRV past binnen de workspace |
| rust-sdk, README | https://github.com/modelcontextprotocol/rust-sdk/blob/main/README.md | 2026-11-29 | main (3.12.0) | ADR 0006: dual-era zonder eigen code; `CallToolResult::error` voor toolfouten |
| rmcp, Cargo.toml | https://raw.githubusercontent.com/modelcontextprotocol/rust-sdk/main/crates/rmcp/Cargo.toml | 2026-11-29 | 3.12.0 | ADR 0006: feature `transport-io` expliciet aanzetten; ADR 0003: standaardfeature `chrono` uitzetten |
| rmcp-macros, broncommentaar | https://raw.githubusercontent.com/modelcontextprotocol/rust-sdk/main/crates/rmcp-macros/src/lib.rs | 2026-11-29 | 3.12.0 | ADR 0006: `#[tool]`-annotaties |
| Voorbeeld `calculator_stdio.rs` | https://raw.githubusercontent.com/modelcontextprotocol/rust-sdk/main/examples/servers/src/calculator_stdio.rs | 2026-11-29 | main | ADR 0006: `tracing` naar stderr, zonder ANSI |
| Voorbeeld-manifest servers | https://raw.githubusercontent.com/modelcontextprotocol/rust-sdk/main/examples/servers/Cargo.toml | 2026-11-29 | main | ADR 0006: featureset voor een stdio-server |

## 3. Claude Code en Codex

Claude Code-pagina's zijn als Markdown gelezen. De Codex-pagina's zijn bereikt via een permanente redirect van `developers.openai.com/codex/*` naar `learn.chatgpt.com/docs/*`; de tabel met `codex mcp`-subcommando's komt uit een samengevatte HTML-pagina.

| Titel | URL | Geraadpleegd | Versie | Beslissing die erop steunt |
|---|---|---|---|---|
| Connect Claude Code to tools via MCP | https://code.claude.com/docs/en/mcp | 2026-11-29 | pagina noemt Claude Code t/m v2.1.327 | ADR 0004 en 0006: Claude Code start de MCP-server als stdio-kindproces; snel starten; snel stoppen bij EOF |
| Configure permissions (Claude Code) | https://code.claude.com/docs/en/permissions | 2026-11-29 | idem | SECURITY_ARCHITECTURE §9: `ask`/`deny`-regels voor `mcp__mailpilot__*` |
| Environment variables (Claude Code) | https://code.claude.com/docs/en/env-vars | 2026-11-29 | idem | ADR 0006: uitvoerlimieten (25.000 tokens / 50.000 tekens) bepalen paginering |
| Model Context Protocol (Codex) | https://developers.openai.com/codex/mcp → https://learn.chatgpt.com/docs/extend/mcp?surface=cli | 2026-11-29 | geen versie op de pagina | ADR 0006: Codex ondersteunt stdio-servers; `instructions` kort en zelfstandig houden |
| Configuration reference (Codex) | https://developers.openai.com/codex/config-reference → https://learn.chatgpt.com/docs/config-file/config-reference | 2026-11-29 | geen versie | SECURITY_ARCHITECTURE §9: `default_tools_approval_mode = "writes"`; opstarttijd onder 10 s |
| Command line options (`codex mcp`) | https://developers.openai.com/codex/cli/reference → https://learn.chatgpt.com/docs/developer-commands?surface=cli | 2026-11-29 | geen versie | Installatie-instructies (gepland) |
| Custom instructions with AGENTS.md | https://developers.openai.com/codex/guides/agents-md → https://learn.chatgpt.com/docs/agent-configuration/agents-md | 2026-11-29 | geen versie | Geen beslissing; achtergrond |
| Advanced configuration (Codex) | https://learn.chatgpt.com/docs/config-file/config-advanced | 2026-11-29 | geen versie | Geen beslissing; achtergrond |
| Windows sandbox (Codex) | https://learn.chatgpt.com/docs/windows/windows-sandbox | 2026-11-29 | geen versie | SECURITY_ARCHITECTURE §9: Codex-sandbox als verharding |
| openai/codex, `codex-rs/Cargo.toml` | https://raw.githubusercontent.com/openai/codex/main/codex-rs/Cargo.toml | 2026-11-29 | main; pint rmcp `=3.6.0` | ADR 0006: open vraag welke revisie Codex onderhandelt |

## 4. Gmail-API en Google OAuth

De Google-pagina's zijn gelezen via een samenvattende ophaaltool; alleen het discovery-document en de crates.io-metadata zijn rechtstreeks als JSON gelezen. De pagina's toonden geen datum van laatste wijziging.

| Titel | URL | Geraadpleegd | Versie | Beslissing die erop steunt |
|---|---|---|---|---|
| OAuth 2.0 for iOS & Desktop Apps | https://developers.google.com/identity/protocols/oauth2/native-app | 2026-11-29 | geen datum | ADR 0007: loopback-redirect op 127.0.0.1, PKCE S256, `state`; geen incrementele autorisatie |
| Using OAuth 2.0 to Access Google APIs | https://developers.google.com/identity/protocols/oauth2 | 2026-11-29 | geen datum | ADR 0007: regels voor verlopen van refresh-tokens; client secret is niet vertrouwelijk |
| Using OAuth 2.0 for Web Server Applications | https://developers.google.com/identity/protocols/oauth2/web-server | 2026-11-29 | geen datum | ADR 0007: `access_type`/`prompt` zijn alleen daar gedocumenteerd |
| RFC 8252, OAuth 2.0 for Native Apps | https://www.rfc-editor.org/rfc/rfc8252.txt | 2026-11-29 | BCP 212 | ADR 0007: systeembrowser, loopback-IP in plaats van `localhost`, willekeurige poort |
| RFC 7636, PKCE | https://www.rfc-editor.org/rfc/rfc7636.txt | 2026-11-29 | RFC | ADR 0007: `code_verifier` van 32 willekeurige bytes, S256 |
| Choose Gmail API scopes | https://developers.google.com/workspace/gmail/api/auth/scopes | 2026-11-29 | geen datum | ADR 0007: scopes per modus; `mail.google.com` niet aanvragen |
| Gmail API discovery document | https://gmail.googleapis.com/$discovery/rest?version=v1 | 2026-11-29 | revisie 20261116 | ADR 0007: welke scope per methode volstaat |
| Gmail API usage limits | https://developers.google.com/workspace/gmail/api/reference/quota | 2026-11-29 | geen datum | ADR 0007: 6.000 quota-eenheden per minuut per gebruiker; synchronisatie begrenzen |
| Usage tiers and quotas for Google Workspace APIs and MCP servers | https://developers.google.com/workspace/guides/quota-usage-tiers | 2026-11-29 | tiers ingevoerd 2026-11-24 | ADR 0007: open risico per 2027-02-01 |
| Google Workspace standardized model for agent tools and APIs | https://developers.google.com/workspace/tools-safety | 2026-11-29 | geen datum | ADR 0007: open risico per 2027-02-01 |
| Resolve errors (Gmail API) | https://developers.google.com/workspace/gmail/api/guides/handle-errors | 2026-11-29 | geen datum | ADR 0007: backoff; "een 200 garandeert geen verzending" (THREAT_MODEL D9) |
| Batching requests | https://developers.google.com/workspace/gmail/api/guides/batch | 2026-11-29 | geen datum | Geen beslissing; achtergrond |
| Synchronize clients with Gmail | https://developers.google.com/workspace/gmail/api/guides/sync | 2026-11-29 | geen datum | ADR 0007: History-API met volledige synchronisatie als terugval |
| Searching for messages | https://developers.google.com/workspace/gmail/api/guides/filtering | 2026-11-29 | geen datum | Zoeksyntaxis wordt vertaald, niet doorgegeven (`MessageQuery` in `mailpilot-core/src/model.rs`) |
| Gmail REST reference v1 | https://developers.google.com/workspace/gmail/api/reference/rest/v1/ | 2026-11-29 | v1 | ADR 0007: REST rechtstreeks via reqwest |
| Manage App Audience | https://support.google.com/cloud/answer/15549945 | 2026-11-29 | geen datum | ADR 0007: Personal mode kent geen 7-dagenverloop |
| Get started with the Google Auth Platform | https://support.google.com/cloud/answer/15544987 | 2026-11-29 | geen datum | ADR 0007: Personal mode |
| Manage OAuth Clients | https://support.google.com/cloud/answer/15549257 | 2026-11-29 | geen datum | ADR 0007: secret is eenmalig te downloaden; ongebruikte clients verdwijnen na 6 maanden; vinkje "AI-powered agent" |
| When is verification not needed | https://support.google.com/cloud/answer/13464323 | 2026-11-29 | geen datum | ADR 0007: geen verificatie nodig in Personal mode |
| Restricted scopes | https://support.google.com/cloud/answer/13464325 | 2026-11-29 | geen datum | ADR 0007: eigen Cloud-project per gebruiker in plaats van een gedeelde client-id |
| OAuth App Verification overview | https://support.google.com/cloud/answer/13463073 | 2026-11-29 | geen datum | idem |
| Security Assessment (CASA) | https://support.google.com/cloud/answer/13465431 | 2026-11-29 | geen datum | idem |
| Configure the OAuth consent screen | https://developers.google.com/workspace/guides/configure-oauth-consent | 2026-11-29 | geen datum | Installatie-instructies (gepland) |
| Create access credentials | https://developers.google.com/workspace/guides/create-credentials | 2026-11-29 | geen datum | Installatie-instructies (gepland) |
| Gmail API Python quickstart | https://developers.google.com/workspace/gmail/api/quickstart/python | 2026-11-29 | geen datum | Installatie-instructies (gepland) |
| Use the Google Workspace CLI | https://developers.google.com/workspace/guides/workspace-cli | 2026-11-29 | geen datum | ADR 0007: aanwijzing dat Personal mode voor persoonlijke accounts bedoeld is |
| crates.io-API (oauth2, yup-oauth2, google-gmail1, reqwest) | https://crates.io/api/v1/crates/ | 2026-11-29 | oauth2 5.0.0, yup-oauth2 12.1.2, google-gmail1 7.0.0+20251215, reqwest 0.13.5 | ADR 0007: OAuth zelf schrijven; geen gegenereerde Gmail-crate |
| docs.rs, oauth2 | https://docs.rs/oauth2/5.0.0/oauth2/ | 2026-11-29 | 5.0.0 | ADR 0007: `oauth2` heeft geen loopback-listener en hangt aan reqwest 0.12 |

## 5. Protagonist (IMAP/SMTP)

De kennisbankpagina's zijn gelezen via een HTML-naar-tekst-samenvatter.

| Titel | URL | Geraadpleegd | Versie | Beslissing die erop steunt |
|---|---|---|---|---|
| Protagonist, homepage | https://www.protagonist.nl/ | 2026-11-29 | geen | ADR 0005: achtergrond |
| Kennisbank, overzicht | https://www.protagonist.nl/support/kb | 2026-11-29 | geen | idem |
| E-mailadres server instellingen achterhalen | https://protagonist.nl/support/kb/e-mail/e-mail-adres-server-instellingen-achterhalen | 2026-11-29 | bijgewerkt 24 nov 2020 | ADR 0005: hostnaam per klant uit het control panel, nooit hard gecodeerd |
| E-mailaccount instellen op een Windows PC | https://protagonist.nl/support/kb/e-mail/e-mail-account-instellen-op-een-windows-pc | 2026-11-29 | bijgewerkt 24 nov 2020 | ADR 0005: IMAP 993 SSL/TLS, SMTP 587 STARTTLS |
| E-mailaccount instellen op een Apple PC | https://protagonist.nl/support/kb/e-mail/e-mail-account-instellen-op-een-apple-pc | 2026-11-29 | bijgewerkt 24 nov 2020 | ADR 0005: gebruikersnaam is het volledige e-mailadres |
| E-mailaccount instellen op een iPhone/iPad | https://protagonist.nl/support/kb/e-mail/mailaccount-configureren-op-iphone | 2026-11-29 | datum niet vastgelegd | ADR 0005: `jan.regelpaneel.com` is slechts een voorbeeld; het advies "zonder SSL" wordt genegeerd |
| E-mailaccount instellen op een Android telefoon | https://protagonist.nl/support/kb/e-mail/e-mail-account-instellen-op-een-android-telefoon | 2026-11-29 | datum niet vastgelegd | ADR 0005: het advies om STARTTLS uit te zetten wordt genegeerd; TLS is verplicht |
| Outlook pad van hoofdmap instellen | https://protagonist.nl/support/kb/e-mail/outlook-pad-van-hoofdmap-instellen | 2026-11-29 | datum niet vastgelegd | ADR 0005: namespace-prefix `INBOX`; scheidingsteken tijdens runtime uitlezen |
| Mailbox opschonen via de webmail | https://protagonist.nl/support/kb/e-mail/e-mail-box-opschonen-via-de-webmail | 2026-11-29 | datum niet vastgelegd | Geen beslissing; quotum is onbekend |
| E-mailaccount wachtwoord wijzigen | https://protagonist.nl/support/kb/e-mail/wachtwoord-e-mailadres-aanpassen | 2026-11-29 | datum niet vastgelegd | ADR 0005: gewoon mailboxwachtwoord, bewaard in de OS-sleutelbos |
| E-mailadres aanmaken | https://protagonist.nl/support/kb/e-mail/e-mailadres-aanmaken-2 | 2026-11-29 | datum niet vastgelegd | Geen beslissing |
| E-mail aflevering problemen | https://protagonist.nl/support/kb/e-mail/mail-leveringsproblemen | 2026-11-29 | datum niet vastgelegd | Geen beslissing; verzendlimieten onbekend |
| E-mail instellingen van externe providers | https://protagonist.nl/support/kb/e-mail/mailinstellingen-externe-providers | 2026-11-29 | bijgewerkt 26 nov 2020 | Geen beslissing |
| Thunderbird autoconfig voor protagonist.nl | https://autoconfig.thunderbird.net/v1.1/protagonist.nl | 2026-11-29 | HTTP 404 | ADR 0005: geen automatische configuratie; de gebruiker vult de hostnaam in |

## 6. Rust-crates

Versie, publicatiedatum, MSRV en licentie komen uit de crates.io-API (`https://crates.io/api/v1/crates/<naam>`); adviezen uit RustSec. De kolom "Versie" toont de nieuwste versie op 2026-11-29. Wat MailPilot werkelijk gebruikt staat in `Cargo.lock`.

| Titel | URL | Geraadpleegd | Versie | Beslissing die erop steunt |
|---|---|---|---|---|
| async-imap | https://crates.io/crates/async-imap, https://github.com/chatmail/async-imap | 2026-11-29 | 0.12.0 (2026-09-30), MSRV 1.88 | ADR 0001 en 0005: IMAP-client, met `runtime-tokio`, achter een eigen trait |
| imap (jonhoo) | https://crates.io/crates/imap, https://github.com/jonhoo/rust-imap | 2026-11-29 | 2.4.1 stabiel; 3.0.0-alpha.15 | ADR 0005: afgewezen (zoekt onderhouders, blokkerend) |
| imap-next, imap-codec | https://crates.io/crates/imap-next, https://crates.io/crates/imap-codec, https://github.com/duesee/imap-next | 2026-11-29 | 0.3.4; 2.0.0-alpha.10 | ADR 0005: afgewezen (pre-release, te laag niveau) |
| imap-client, io-imap | https://crates.io/crates/imap-client, https://crates.io/crates/io-imap, https://github.com/pimalaya/imap-client | 2026-11-29 | 0.3.1; 0.12.0 | ADR 0005: afgewezen (verhuisd, jong, niet beoordeeld) |
| imap-proto | https://github.com/djc/imap-proto | 2026-11-29 | 0.17.0 | ADR 0005: SPECIAL-USE-attributen beschikbaar |
| lettre | https://crates.io/crates/lettre, https://github.com/lettre/lettre, https://rustsec.org/packages/lettre.html | 2026-12-14 | 0.11.26, MSRV 1.85 | ADR 0001 en 0005: SMTP; ondergrens 0.11.26 vanwege RUSTSEC-2026-0560 t/m -0565 en RUSTSEC-2026-0665 t/m -0669 |
| mail-send | https://crates.io/crates/mail-send | 2026-11-29 | 0.7.0 | ADR 0005: alternatief, niet gekozen |
| mail-parser | https://crates.io/crates/mail-parser, https://github.com/stalwartlabs/mail-parser | 2026-11-29 | 1.0.2 (2026-11-23), MSRV 1.98 | MIME-parsing in `mailpilot-imap`; de code gebruikt 0.11.9, zie Afwijkingen |
| mail-builder | https://crates.io/crates/mail-builder, https://github.com/stalwartlabs/mail-builder | 2026-11-29 | 2.0.1 (2026-11-02) | MIME-opbouw in `mailpilot-imap`; ondergrens 2.0.1 vanwege header-injectiefixes |
| mailparse | https://crates.io/crates/mailparse | 2026-11-29 | 0.19.0 | Terugvaloptie voor parsing |
| html2text | https://crates.io/crates/html2text, https://github.com/jugglerchris/rust-html2text | 2026-11-29 | 0.17.4 (2026-10-18) | THREAT_MODEL D12: HTML wordt tekst, nooit gerenderd |
| ammonia | https://rustsec.org/packages/ammonia.html | 2026-11-29 | 4.2.5 | Niet nodig: MailPilot rendert geen HTML |
| keyring en stores | https://crates.io/crates/keyring, https://github.com/open-source-cooperative/keyring-rs, https://github.com/open-source-cooperative/keyring-core, https://github.com/open-source-cooperative/zbus-secret-service-keyring-store | 2026-11-29 | keyring 4.2.0; keyring-core 1.1.0 | SECURITY_ARCHITECTURE §6: OS-sleutelbos, geen terugval naar platte tekst |
| ratatui, crossterm | https://crates.io/crates/ratatui, https://crates.io/crates/ratatui-crossterm, https://crates.io/crates/crossterm, https://github.com/ratatui/ratatui | 2026-11-29 | 0.30.2; 0.1.2; 0.29.0 | ADR 0001: TUI |
| rusqlite, libsqlite3-sys | https://crates.io/crates/rusqlite, https://crates.io/crates/libsqlite3-sys, https://github.com/rusqlite/rusqlite, https://rustsec.org/packages/libsqlite3-sys.html | 2026-11-29 | 0.43.0; 0.40.0 | ADR 0003: rusqlite `bundled`; voorbij RUSTSEC-2026-0459 |
| rusqlite_migration, refinery | https://crates.io/crates/rusqlite_migration, https://github.com/cljoly/rusqlite_migration | 2026-11-29 | 2.9.0; 0.10.0 | ADR 0003: niet gebruikt; eigen migraties op `PRAGMA user_version` |
| secrecy, zeroize | https://crates.io/crates/secrecy, https://crates.io/crates/zeroize | 2026-11-29 | 0.10.3; 1.9.2 | SECURITY_ARCHITECTURE §6: geheimen in het geheugen |
| clap | https://crates.io/crates/clap | 2026-11-29 | 4.6.10 | ADR 0001: CLI |
| directories, dirs | https://crates.io/crates/directories, https://crates.io/crates/dirs | 2026-11-29 | 6.0.0; 7.0.0 | ADR 0001: `directories` voor config- en datamap |
| tokio | https://crates.io/crates/tokio, https://rustsec.org/advisories/RUSTSEC-2026-0384.html, https://rustsec.org/advisories/RUSTSEC-2026-0386.html | 2026-11-29 | 1.54.1 | Ondergrens 1.54.1 |
| tracing, tracing-subscriber | https://crates.io/crates/tracing, https://rustsec.org/advisories/RUSTSEC-2025-0055.html | 2026-11-29 | 0.1.44; 0.3.23 | Logging naar stderr; ondergrens tracing-subscriber 0.3.20 |
| unicode-security, idna | https://crates.io/crates/unicode-security, https://github.com/unicode-rs/unicode-security, https://rustsec.org/advisories/RUSTSEC-2024-0421.html | 2026-11-29 | 0.1.3; 1.1.0 | THREAT_MODEL D14: homograafcontrole (gepland) |
| url | https://crates.io/crates/url, https://rustsec.org/advisories/RUSTSEC-2026-0592.html | 2026-11-29 | 2.5.9 | Ondergrens 2.5.9 bij het parsen van links uit mail |
| sha2, uuid | https://crates.io/crates/sha2, https://crates.io/crates/uuid | 2026-11-29 | 0.11.2; 1.29.3 | Actiehash en auditketen; actie-id's en nonces |
| chrono | https://crates.io/crates/chrono, https://rustsec.org/advisories/RUSTSEC-2026-0543.html | 2026-11-29 | 0.4.45; advies van 2026-11-17 | ADR 0003: geen chrono in eigen code |
| time | https://crates.io/crates/time, https://rustsec.org/advisories/RUSTSEC-2026-0009.html | 2026-11-29 | 0.3.55 | ADR 0003: overwogen alternatief |
| jiff | https://crates.io/crates/jiff | 2026-11-29 | 1.0.3 (2026-11-24) | ADR 0003: gekozen tijdbibliotheek |
| rustls en verwante crates | https://crates.io/crates/rustls, https://rustsec.org/packages/rustls.html, https://rustsec.org/packages/rustls-webpki.html, https://rustsec.org/packages/webpki-roots.html, https://crates.io/crates/tokio-rustls, https://crates.io/crates/rustls-platform-verifier, https://github.com/rustls/rustls-platform-verifier | 2026-11-29 | rustls 0.23.46; tokio-rustls 0.26.6; rustls-platform-verifier 0.7.1; webpki-roots 1.0.12 | THREAT_MODEL D2 en D21: TLS via rustls met de certificaatopslag van het OS; één cryptoprovider |
| reqwest | https://crates.io/crates/reqwest | 2026-11-29 | 0.13.5 (2026-09-08) | ADR 0007: reqwest 0.13 voor Gmail |
| cargo-deny, cargo-audit | https://crates.io/crates/cargo-deny, https://crates.io/crates/cargo-audit | 2026-11-29 | 0.22.2; 0.23.0 | THREAT_MODEL D20: controle van de toeleveringsketen (gepland) |

## 7. Eigen werk van dezelfde auteur (AgentShield)

Lokale bestanden in het zusterproject, geen webbronnen.

| Titel | Locatie | Geraadpleegd | Versie | Beslissing die erop steunt |
|---|---|---|---|---|
| AgentShield ADR 0003, Local IPC over named pipes / Unix sockets with a mutual HMAC handshake | `AgentShield/docs/adr/0003-ipc-named-pipes-hmac.md` | 2026-11-29 | 2026-11-24 | ADR 0004: IPC met HMAC beschermt niet tegen processen van dezelfde gebruiker |
| AgentShield ADR 0004, SQLite audit log with a tamper-evident hash chain | `AgentShield/docs/adr/0004-sqlite-hash-chain.md` | 2026-11-29 | 2026-11-24 | ADR 0002 en 0003: ontwerp van de auditketen en de migraties |
| AgentShield Threat Model | `AgentShield/docs/THREAT_MODEL.md` | 2026-11-29 | 0.1.0 (2026-11-24) | Opzet van THREAT_MODEL.md; de beperking [ZELFDE-GEBRUIKER] |
| AgentShield Security Architecture | `AgentShield/docs/SECURITY_ARCHITECTURE.md` | 2026-11-29 | 0.1.0 | ADR 0002: redactie vóór opslag; veilig installatiepatroon |
| AgentShield Policy reference | `AgentShield/docs/POLICIES.md` | 2026-11-29 | `schema_version = 1` | SECURITY_ARCHITECTURE §9: voorbeeldbeleid |

## Afwijkingen van de onderzoeksrapporten

- Het crate-onderzoek adviseerde `time` 0.3 boven `jiff`, omdat rusqlite alleen een feature voor `jiff ^0.2` heeft. De beslissing is toch **jiff 1.0**. Dat botst niet: de opslaglaag bewaart tijdstippen als milliseconden in een `INTEGER`-kolom en gebruikt de jiff-feature van rusqlite niet. Zie ADR 0003.
- Het crate-onderzoek adviseerde `rusqlite_migration`. De code gebruikt eigen, voorwaarts-alleen migraties op `PRAGMA user_version` (`mailpilot-storage/src/schema.rs`), naar het patroon van AgentShield.
- Het crate-onderzoek adviseerde `mail-parser` 1.0.2 (MSRV 1.98). `mailpilot-imap/Cargo.toml` gebruikt bewust **0.11.9**: versie 1.0 vereist Rust 1.98, terwijl de workspace `rust-version = "1.89"` declareert. De 0.11-lijn heeft een stabiele API en is volwassen. Het onderzoek noemt een fix in 1.0.2 voor adressen met een gequoot lokaal deel; of 0.11.9 die heeft, is niet nagegaan. Overstappen naar 1.x kan zodra de `rust-version` van de workspace naar 1.98 of hoger gaat.
- Het crate-onderzoek liet de keuze tussen de cryptoproviders `aws-lc-rs` en `ring` open. De code gebruikt overal **`ring`**.
- Het Gmail-onderzoek noemde `oauth2` 5.0.0 als optie. De beslissing is een eigen OAuth-implementatie, vanwege de koppeling van `oauth2` aan reqwest 0.12. Zie ADR 0007.

## Nog te verifiëren

Alles hieronder is in de rapporten als onbevestigd gemarkeerd. Geen van deze punten mag in gebruikersdocumentatie als feit worden gepresenteerd voordat het is nagelopen.

### MCP, rmcp, Claude Code en Codex

1. Welke MCP-revisie Codex onderhandelt en of Codex `server/discover` stuurt. Codex pint rmcp `=3.6.0`; wat die versie standaard onderhandelt is niet nagegaan.
2. Hoe Codex omgaat met `structuredContent` en `outputSchema`.
3. Hoe Claude Code omgaat met `structuredContent` en `outputSchema`; de termen komen in de gelezen pagina's niet voor.
4. Of Claude Code op Windows een `cmd /c`-wrapper nodig heeft voor `npx`-servers. Niet relevant voor een native `.exe`, maar niet bevestigd.
5. Windows-specifieke MCP-aanwijzingen voor Codex (aanhalingstekens in paden, `.cmd`-shims, het pad `%USERPROFILE%\.codex\config.toml`).
6. De exacte tekst van de `codex mcp`-subcommando's; controleren met `codex mcp --help`.
7. De standaardwaarde van `enabled` in `[mcp_servers.<naam>]` van Codex.
8. rmcp-annulering: of een lopende tool-future automatisch wordt afgebroken bij `notifications/cancelled`; de `on_cancelled`-hook is niet lokaal gecompileerd.
9. De inhoud van de migratiegids voor rmcp 3.x (discussie 969).
10. Het README-voorbeeld met `#[tool_router(server_handler)]` in één blok is niet gecompileerd; de variant met twee blokken wel.
11. De docs.rs-pagina's van rmcp 3.12.0 zijn niet geopend.
12. De proefserver is niet getest met een echte `claude mcp add`- of `codex mcp add`-sessie.
13. Of elk clientmodel goed omgaat met het schema `"type": ["integer", "null"]` dat rmcp voor `Option<u32>` genereert.

### Gmail en Google OAuth

14. Of het token-endpoint van Google verzoeken van een Desktop-client zonder `client_secret` echt accepteert. De pagina zegt "Optional"; ouder gedrag vereiste het geheim.
15. Het effect van `access_type=offline` in de flow voor geïnstalleerde apps.
16. Het effect van `prompt=consent` op het endpoint voor geïnstalleerde apps (afgeleid, niet gedocumenteerd).
17. De gevoeligheidsklasse van de nieuwe fijnmazige Gmail-scopes (`gmail.messages.readonly`, `gmail.drafts`, `gmail.send.self` en andere), en het bestaan van `gmail.modify.restricted`.
18. Of een puur lokale desktopclient met restricted scopes bij publieke distributie is vrijgesteld van CASA, en wat CASA kost.
19. **Of de Google-eis van 2027-02-01 op MailPilot van toepassing is**: de definitie van "AI agent or similar access tool", de geldigheid voor consumentenaccounts en persoonlijke projecten, en de handhaving.
20. De exacte batch-URL van Gmail (`https://gmail.googleapis.com/batch/gmail/v1` is afgeleid).
21. Het gedrag van de `Retry-After`-header; Google noemt geen jitter of maximum voor backoff.
22. Of Personal mode beschikbaar is voor consumentenaccounts (@gmail.com), en de exacte labels in de "API Library".
23. De structuur van het gedownloade Desktop-client-JSON, de body `{"id": ...}` van `drafts.send`, en archiveren als het verwijderen van het label `INBOX`.
24. De exacte API-namen in `oauth2` 5.0.0 voor clients zonder geheim, en PKCE-ondersteuning in `yup-oauth2`.
25. Of External + "In production" (ongeverifieerd) is vrijgesteld van het 7-dagenverloop.
26. Overige oorzaken van `invalid_grant` (hergebruikte code, afwijkende `redirect_uri`, klokafwijking) komen uit algemene OAuth-kennis.
27. Alle Google-pagina's zijn gelezen via een samenvattende tool; citaten zijn korte fragmenten uit die samenvatting.

### Protagonist

28. De werkelijke IMAP- en SMTP-hostnamen (per klant, alleen in het control panel).
29. Beschikbaarheid van SMTP op poort 465.
30. De SASL-mechanismen (PLAIN of LOGIN).
31. Ondersteuning van IMAP IDLE.
32. Verzendlimieten (per uur, per dag, aantal ontvangers, berichtgrootte).
33. Het werkelijke quotum per abonnement.
34. Tweestapsverificatie of app-wachtwoorden voor mailboxen.
35. De IMAP-serversoftware en het hiërarchiescheidingsteken.
36. Op welke naam het TLS-certificaat is uitgegeven (vermoedelijk de toegewezen servernaam, niet `mail.<klantdomein>`).
37. De twee belangrijkste kennisbankpagina's moeten handmatig worden herlezen voordat ze in gebruikersdocumentatie worden geciteerd.

### Crates en platform

38. async-imap: of CHANGEDSINCE via de querystring van `uid_fetch` werkt, en hoe de APPENDUID na `append()` te verkrijgen is.
39. keyring op Linux Mint: dat gnome-keyring de standaard Secret Service-provider is en bij inloggen wordt ontgrendeld; de exacte foutvariant zonder D-Bus-sessie; het gedrag bij aanroep vanuit een tokio-runtime-thread.
40. ratatui 0.30: het re-exportpad `ratatui::crossterm`, het inschakelen van `event-stream`, en of `init()` muisvastlegging of bracketed paste aanzet.
41. rustls-platform-verifier 0.7: het returntype van `with_platform_verifier()`.
42. De exacte functienamen in `unicode-security` en de API-details van `secrecy` 0.10.
43. De adviezen RUSTSEC-2026-0044 t/m -0048 voor `aws-lc-sys`: getroffen en gepatchte versies zijn niet gelezen. `cargo audit` draaien op de echte lockfile.
44. De adviezen uit 2020 voor `directories` en `dirs` zijn niet herlezen.
45. De formulering van de rustls-paniek bij gemengde cryptoproviders.
46. Dat `html2text` geen netwerktoegang heeft, is afgeleid uit de afhankelijkhedenlijst, niet uit een uitspraak van de auteur.
47. Of de licentie Unicode-3.0 in de toegestane lijst van `cargo-deny` nodig is.
48. De featurenamen voor tokio, time, uuid en clap in het onderzoeksvoorstel zijn niet opnieuw gecontroleerd.

### MailPilot zelf

49. Of de paden uit `mailpilot-app/src/paths.rs` op Windows 11 en Linux Mint werkelijk uitkomen zoals het commentaar daar zegt; de padpatronen in SECURITY_ARCHITECTURE §9 zijn daarvan afgeleid en niet getest.
50. (Vervallen: de MCP-tools bestaan en staan in MCP_TOOLS.md.) Nog te verifiëren: het gedrag van de tools in een echte Claude Code- en Codex-sessie.
51. Of AgentShield aanroepen van de PowerShell-tool van Claude Code op dezelfde manier normaliseert als Bash-aanroepen.
52. Of `mail-parser` 0.11.9 grenzen stelt aan diepte en aantal MIME-delen, en of de adresfix uit 1.0.2 erin zit.
53. (Beantwoord: het client secret blijft in het door de gebruiker gedownloade JSON-bestand; `config.toml` bevat alleen het pad, `oauth_client_file`.) Nog te verifiëren: de hele Gmail-koppeling tegen een echt Google-account; zij is alleen tegen een nagebootste API getest.
