# ADR 0006 — MCP-server met rmcp 3.x, voor beide protocoltijdperken

- Status: aanvaard
- Datum: 2026-11-29

## Context

MailPilot biedt zijn functies aan AI-clients aan via het Model Context Protocol, als stdio-server die door Claude Code of Codex wordt gestart.

Het protocol is in 2026 ingrijpend gewijzigd. De huidige revisie, **2026-07-28**, is **stateless**: de handshake `initialize` / `notifications/initialized` is verdwenen, elk verzoek draagt zijn protocolversie en clientmogelijkheden in `_meta`, en servers moeten `server/discover` ondersteunen. Oudere revisies (2025-11-25 en eerder, "legacy") gebruiken de handshake nog. Volgens de specificatie mislukt een legacy-client tegen een server die alleen modern is, en omgekeerd.

Wat de clients doen:

- **Claude Code** gebruikt vanaf v2.1.274 standaard een runtime die 2026-07-28 ondersteunt en vraagt stdio-servers of zij de nieuwe revisie kennen.
- **Codex** documenteert niet welke revisie het onderhandelt. De documentatie spreekt van instructies "returned during initialization", en de broncode pint rmcp 3.6.0. Dit is niet geverifieerd.

Voor stdio gelden harde regels: op stdout mag uitsluitend een geldig MCP-bericht staan; loggen mag naar stderr; de server hoort snel te stoppen als stdin sluit.

Overwogen alternatieven:

- **Het protocol zelf schrijven** (JSON-RPC over stdio). Haalbaar, maar dan moeten beide tijdperken, de schema's en de foutcodes zelf worden bijgehouden.
- **Alleen modern of alleen legacy ondersteunen.** Sluit een van de twee doelclients mogelijk uit.
- **Een HTTP-transport.** Opent een luisterende poort, in strijd met ADR 0004.

## Beslissing

1. **`rmcp` 3.x**, de officiële Rust-SDK (onderzocht: 3.12.0 van 2026-11-26, MSRV 1.88, editie 2024). Features: `server`, `macros`, `transport-io`, `schemars`. De standaardfeatures gaan uit, zodat `chrono` niet meekomt (ADR 0003); `transport-io` staat niet in de standaardset en is nodig voor stdio.
2. **Beide tijdperken, zonder eigen code.** rmcp bedient uit hetzelfde programma zowel een legacy-client die met `initialize` opent als een moderne client met `_meta`. Volgens het onderzoeksrapport is dat in een lokale proef met 3.12.0 voor beide gevallen waargenomen; die proef is voor dit document niet herhaald.
3. **stdout is uitsluitend protocol.** In MCP-modus geen `println!`, geen voortgangsbalk, geen TUI. Logs gaan via `tracing` naar stderr, zonder ANSI-kleuren. De TUI en de MCP-server draaien nooit in hetzelfde proces.
4. **Geen toestand tussen aanroepen.** Elke tool krijgt uitdrukkelijke verwijzingen mee (account-id, bericht-id); de server onthoudt geen "huidig account". Dat volgt uit de stateless revisie en voorkomt accountverwisseling.
5. **Fouten die de AI kan herstellen zijn toolresultaten** met `isError: true` en een Nederlandse uitleg (`CallToolResult::error`). Een protocolfout (`McpError`) is alleen voor misvormde verzoeken.
6. **Gestructureerde uitvoer als object** (`Json<T>` met een struct), zodat zowel `structuredContent` als een tekstkopie wordt geleverd en legacy-clients het schema houden.
7. **Alle vier de annotaties staan uitdrukkelijk op elke tool** (`readOnlyHint`, `destructiveHint`, `idempotentHint`, `openWorldHint`). De standaardwaarden zijn pessimistisch, en clients gebruiken ze: Claude Code voor parallelle uitvoering, Codex voor de goedkeuringsmodus `writes`.
8. **Begrensde uitvoer met paginering**, onder de grenzen van Claude Code (25.000 tokens, 50.000 tekens). De pagina is hoogstens 200 items (`MAX_PAGE`); tekst is begrensd per privacyprofiel.
9. **Een vaste toollijst**, in vaste volgorde, die niet per verbinding of per modus verandert. Een tool die in de huidige modus niet mag, geeft een weigering met uitleg in plaats van te verdwijnen.
10. **Snel starten en snel stoppen**: opstarten ruim binnen de 10 seconden van Codex; afsluiten bij EOF op stdin (Claude Code op Windows beëindigt de procesboom na ongeveer 300 ms).
11. **Er is geen tool om goed te keuren, en geen tool om modus of privacyprofiel te wijzigen** (ADR 0004).
12. **Alles wat teruggaat is gesaneerd** (`mailpilot-core/src/sanitize.rs`); mailinhoud wordt als data met vertrouwensmetadata geleverd, niet als instructie.

## Gevolgen

Positief

- Werkt met de moderne Claude Code en met legacy-clients zonder eigen protocolcode.
- De officiële SDK volgt de specificatie; schema's worden uit de Rust-types afgeleid.
- Geen sessietoestand betekent geen toestand die tussen aanroepen kan worden vergiftigd.
- Uitdrukkelijke annotaties geven de permissiesystemen van de clients iets om op te sturen.

Negatief

- rmcp verandert snel: vijf versies in vijf weken. Dat vraagt geregeld bijwerken en hertesten.
- rmcp brengt tokio, schemars en proc-macro's mee: een flinke afhankelijkhedenboom in het proces dat het dichtst bij de AI staat.
- Elke aanroep moet alle context meedragen, wat tools breedsprakiger maakt.
- Loggen naar stderr is afhankelijk van wat de client daarmee doet; hij mag het negeren.

Restrisico

- **Annotaties zijn hints.** De specificatie zegt dat clients ze als onbetrouwbaar moeten beschouwen, en een client kan ze negeren. De veiligheid van MailPilot mag er nooit van afhangen; die zit in beleid en goedkeuring.
- **Eén regel naar stdout breekt de verbinding.** Een afhankelijkheid die bij een fout naar stdout schrijft, is genoeg. Dit moet met een test worden bewaakt.
- **Alles wat de server teruggeeft, gaat naar de AI-provider** (THREAT_MODEL D24).
- De beschrijvingen van de tools en de `instructions` van de server worden deel van de prompt van het model; ze moeten kort en feitelijk zijn.
- Niet geverifieerd, zie SOURCES.md: welke revisie Codex onderhandelt; hoe Claude Code en Codex omgaan met `structuredContent` en `outputSchema`; of rmcp een lopende tool afbreekt bij annulering; of modellen het schema `["integer", "null"]` voor optionele velden goed verwerken. De proef is gedaan met handgeschreven JSON-RPC, niet met een echte Claude Code- of Codex-sessie.
- Als een toolaanroep wordt geannuleerd terwijl een `PendingAction` al is geschreven, blijft dat voorstel staan tot het verloopt of wordt geannuleerd. Dat is ongevaarlijk maar kan verwarren.
- `mailpilot-mcp` bestaat op 2026-11-29 nog niet; alles hierboven is ontwerp.
