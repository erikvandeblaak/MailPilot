# ADR 0003 — rusqlite in plaats van SQLx, jiff in plaats van chrono

- Status: aanvaard
- Datum: 2026-11-29

## Context

MailPilot bewaart lokaal concepten, voorgestelde acties, goedkeuringen, een auditlog en een metadatacache. Twee processen schrijven tegelijk: de MCP-server en de TUI (ADR 0004). De goedkeuringsstroom vraagt atomaire overgangen met vergelijken-en-vervangen. Daarnaast is overal tijd nodig: vervaltijden, geldigheidsduur, tijdstempels in het auditlog.

### Database

- **SQLx**: asynchroon, met controle van query's tijdens het compileren. Voor een lokaal SQLite-bestand levert asynchroon niets op, want SQLite is een bibliotheek in het eigen proces en SQLx voert het werk toch op een aparte thread uit. De compileercontrole vraagt een database tijdens het bouwen of bijgehouden querymetadata.
- **rusqlite**: een dunne, synchrone laag over SQLite, met volledige zeggenschap over transacties (`BEGIN IMMEDIATE`) en pragma's. Het wordt al gebruikt in AgentShield en SecurityPassDetector van dezelfde auteur.

### Tijd

- **chrono**: RustSec heeft op 2026-11-17 het advies RUSTSEC-2026-0543 uitgebracht: "chrono is unmaintained". Aanbevolen alternatieven zijn `jiff` en `time`.
- **time** 0.3: onderhouden; rusqlite heeft er een feature voor. Het crate-onderzoek raadde `time` aan om die reden.
- **jiff** 1.0: stabiele 1.0-versie, met correcte omgang met tijdzones en een duidelijk onderscheid tussen een tijdstip (`Timestamp`) en kalendertijd.

## Beslissing

1. **`rusqlite` met de feature `bundled`**, in WAL-modus, met `foreign_keys = ON`, `synchronous = NORMAL`, `secure_delete = ON` en een wachttijd van 5 seconden bij een bezette database.
2. **Eigen migraties**, voorwaarts-alleen, op `PRAGMA user_version`, elk in één transactie (`mailpilot-storage/src/schema.rs`). Dit is het patroon van AgentShield; `rusqlite_migration` wordt niet gebruikt.
3. **Toestandsovergangen als vergelijken-en-vervangen** binnen `BEGIN IMMEDIATE` (`Store::cas`).
4. **`jiff` voor alle tijd in eigen code.** Geen `chrono` in eigen code.
5. **Tijdstippen in de database als gehele milliseconden sinds de epoch** (`INTEGER`); het auditlog gebruikt daarnaast de tekstvorm van `jiff::Timestamp` in UTC. De jiff-feature van rusqlite wordt niet gebruikt, zodat de versies van rusqlite en jiff niet aan elkaar hangen.
6. **Databasewerk blijft synchroon**; asynchrone aanroepers gebruiken een eigen thread of `spawn_blocking`.

## Gevolgen

Positief

- Eén databasebibliotheek in alle projecten van de auteur; kennis en patronen zijn overdraagbaar (ADR 0002).
- Volledige zeggenschap over transactiegedrag, wat de goedkeuringsstroom nodig heeft.
- `bundled` geeft op Windows en Linux dezelfde SQLite-versie, onafhankelijk van wat het systeem meelevert. rusqlite 0.43 gebruikt libsqlite3-sys 0.40 en ligt daarmee voorbij RUSTSEC-2026-0459.
- Geen asynchrone runtime nodig in de opslaglaag; `mailpilot-storage` hangt niet van tokio af.
- Geen ononderhouden tijdbibliotheek in eigen code.

Negatief

- Geen controle van SQL tijdens het compileren; fouten in query's komen pas in tests aan het licht.
- `bundled` compileert C-code en vraagt dus een C-compiler bij het bouwen (MSVC-bouwgereedschap op Windows, gcc of clang op Linux Mint).
- Synchroon databasewerk mag de TUI-lus en de asynchrone MCP-server niet blokkeren; dat vraagt discipline bij de aanroeper.
- jiff 1.0 is jong. Er is minder ervaring mee dan met chrono of time.
- De beslissing wijkt af van het advies in het onderzoek (`time`); zie SOURCES.md.

Restrisico

- **`chrono` komt toch mee als transitieve afhankelijkheid**: `async-imap` hangt ervan af, en `rmcp` heeft het als standaardfeature. Voor rmcp moeten de standaardfeatures uit; voor async-imap is een gedocumenteerde uitzondering in `cargo-deny` nodig tot die crate chrono loslaat. Die configuratie bestaat nog niet.
- `synchronous = NORMAL` kan in WAL-modus bij stroomuitval de laatste transacties verliezen. De database blijft consistent, maar een net vastgelegde uitkomst kan ontbreken.
- De migratiecode controleert niet of een database een nieuwer schema heeft dan het programma kent.
- De bewaartermijn van het auditlog vergelijkt tijdstempels als tekst; door wisselende precisie van de fractie kan dat binnen dezelfde seconde afwijken.
- De database is niet versleuteld en heeft geen bescherming tegen een schrijver met dezelfde rechten (ADR 0004).
- SQLite in WAL-modus werkt niet betrouwbaar op een netwerkschijf of in een gesynchroniseerde map.
