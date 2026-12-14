# ADR 0001 — Cargo-workspace met gescheiden crates

- Status: aanvaard
- Datum: 2026-11-29

## Context

MailPilot heeft drie ingangen die dezelfde regels moeten volgen: een TUI, een CLI en een MCP-server voor Claude Code en Codex. Als elke ingang zijn eigen controles schrijft, ontstaat vroeg of laat een ingang die er een vergeet. De beveiligingsregels (beleid, goedkeuring, sanering) moeten bovendien te testen zijn zonder netwerk, schijf of sleutelbos.

Daarnaast verschillen de mailbackends sterk: IMAP/SMTP met een wachtwoord tegenover de Gmail-REST-API met OAuth. De rest van het programma hoort dat verschil niet te zien.

Overwogen alternatieven:

- **Eén crate met modules.** Eenvoudiger, maar niets dwingt af dat de kern geen I/O doet, en elke wijziging hercompileert alles.
- **Een aparte daemon met clients.** Afgewezen in ADR 0004.

## Beslissing

Eén Cargo-workspace (`resolver = "3"`, editie 2024, `members = ["crates/*"]`) met ongeveer acht crates:

| Crate | Verantwoordelijkheid | Belangrijkste afhankelijkheden |
|---|---|---|
| `mailpilot-core` | domeinmodel, beleid, approval-engine, sanering, injectiesignalen, redactie, provider-interfaces. **Geen I/O.** | serde, sha2, regex, jiff, uuid |
| `mailpilot-storage` | lokale SQLite-opslag: concepten, acties, goedkeuringen, auditketen, metadatacache | rusqlite (`bundled`), WAL |
| `mailpilot-app` | configuratie, paden, credentials in de sleutelbos, applicatieservices, approval-executor | keyring v4, directories, toml, secrecy |
| `mailpilot-imap` | IMAP en SMTP | async-imap, lettre ≥ 0.11.26, rustls |
| `mailpilot-gmail` | Gmail via REST, eigen OAuth-flow (later) | reqwest 0.13 |
| `mailpilot-mcp` | MCP-server over stdio | rmcp 3.x |
| `mailpilot-tui` | terminalinterface | ratatui 0.30 |
| `mailpilot-cli` | het programma `mailpilot` | clap |

Regels:

1. **Afhankelijkheden lopen één kant op**: interfaces → `mailpilot-app` → `mailpilot-core` en `mailpilot-storage`; providers → `mailpilot-core`. De kern kent geen enkele andere MailPilot-crate.
2. **Alle interfaces gaan door de applicatielaag.** Beleid, privacyprofiel, accountscheiding en auditlogging worden daar toegepast, niet per interface.
3. **Een crate wordt pas aangemaakt als er echte code voor is.** Geen lege crates als plaatshouder.
4. **Workspace-brede lints**: `unsafe_code = "deny"`, en waarschuwingen voor `unwrap` en `expect`.
5. **Eén versie, één licentie** (Apache-2.0), `publish = false`.

## Gevolgen

Positief

- De beveiligingsregels staan op één plek en zijn te testen zonder omgeving.
- De compiler bewaakt de scheiding: `mailpilot-core` kan geen netwerk- of databasecode aanroepen omdat het die crates niet kent.
- Verzenden zit in een aparte trait (`MailSender`) naast `MailProvider`, zodat lezen en verzenden in de types gescheiden zijn.
- Een provider is te vervangen zonder de rest te raken.

Negatief

- Meer manifesten en meer plaatsen om versies gelijk te houden; de afhankelijkheden staan nu per crate en niet centraal onder `[workspace.dependencies]`.
- Wijzigingen in de kern raken alle crates.
- De MSRV van de workspace is die van de strengste afhankelijkheid. Op 2026-11-29 staat `rust-version` op 1.89.

Restrisico

- De scheiding is een bouwtijdregel, geen grens tijdens uitvoering: alle crates draaien in één proces met dezelfde rechten.
- Dat interfaces alleen via de applicatielaag gaan, is een afspraak. Een interface kan `mailpilot-storage` rechtstreeks aanroepen; alleen review voorkomt dat.
- Op 2026-11-29 bestaan `mailpilot-core` en `mailpilot-storage` volledig, `mailpilot-app` en `mailpilot-imap` gedeeltelijk, en is `mailpilot-cli` een lege `main`. Die laatste is strikt genomen in strijd met regel 3.
