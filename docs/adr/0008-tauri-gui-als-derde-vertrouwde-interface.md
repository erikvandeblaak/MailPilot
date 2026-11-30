# ADR 0008 — Grafische app met Tauri, gefaseerd naar derde vertrouwde interface

- Status: **aanvaard** (2026-11-29; de eigenaar liet de keuze aan de ontwikkelaar), na
  onafhankelijke review van de eerste versie
- Datum: 2026-11-29
- Uitwerking: [GUI_DESIGN.md](../GUI_DESIGN.md)

## Context

De eigenaar wil naast de terminalclient een grafische e-mailapp. Daarin moet zichtbaar zijn wat
Claude Code via MCP doet. Uiteindelijk moet hij daar ook goedkeuren. Nu mogen alleen `Interface::Tui`
en `Interface::CliInteractive` goedkeuren.

Een webview brengt nieuw aanvalsoppervlak mee:
- onbetrouwbare HTML;
- besturing van buitenaf, onder meer met `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` met
  `--remote-debugging-port`, of met WebView2-beleid in HKCU;
- geen TTY-eis zoals bij het dashboard.

## Beslissing

1. **Een crate `mailpilot-gui`** met Tauri 2.13:
   - de voorkant is gewone HTML/CSS/JS, zonder npm;
   - plugins: `notification` (gepland), en sinds 2026-11-30 `single-instance` zonder vensterrechten
     (GUI_DESIGN § 5.6: eigen code zonder `unsafe` kan het open venster niet naar voren halen);
   - geen isolatiepatroon (het helpt hier niet; vensterrechten wel).
2. **`Interface::Gui` en `Interface::GuiUntrusted`**, eenmalig in Rust gekozen vóór er een webview
   bestaat. `Gui` alleen bij een schone omgeving: geen agent-variabelen, geen variabelen of
   beleidssleutels die de webview bestuurbaar maken, en geen agent-ouderproces (dat laatste is een
   heuristiek). In alle andere gevallen `GuiUntrusted`: alleen-lezen, privacyprofiel geldt.
3. **`trusted_view()` los van `may_approve()`.** `Gui` ziet alles vanaf fase 1, maar mag pas goedkeuren
   vanaf fase 2b.
4. **E-mailinhoud komt nooit in de app-pagina.**
   - Standaard: platte tekst.
   - Op verzoek: HTML, door ammonia gesaneerd en zonder `href`, geserveerd via een eigen schema
     `mailview` met een eigen CSP-header (`sandbox`, `default-src 'none'`). Dit wordt getoond in
     een `iframe sandbox`, **nooit** met `allow-scripts` of `allow-same-origin` (Tauri GHSA-57fm-592m-34r7).
5. **Commando's per venster** met `AppManifest::commands` en capabilities:
   - `main` krijgt geen `core:window:*` of `core:webview:*`;
   - alleen Rust maakt het `approval`-venster;
   - een test vergelijkt de drie lijsten.
6. **Goedkeuren in de app (fase 2b):**
   - code, hash en pogingen leven in een sessie in Rust;
   - `approve` neemt alleen de code aan;
   - hash-binding, eenmalig gebruik en CAS werken zoals in ADR 0004;
   - maximaal 3 pogingen, minstens 1 s na tonen;
   - het venster opent nooit vanzelf.
7. **Fasering:** spike (0) → lees-app (1) → schrijven met goedkeuren in de terminal (2a) →
   **onafhankelijke beveiligingsreview** → goedkeuren in de app (2b) → afronding (3). CLAUDE.md
   verandert pas bij 2b.
8. **Geen daemon en geen IPC met de MCP-server** (ADR 0004 blijft geldig).

## Gevolgen

- **Nieuwe afhankelijkheden:** `tauri`/`wry` (Linux: `webkit2gtk-4.1`) en `ammonia`; `cargo deny`
  moet ze goedkeuren.
- **Restrisico:**
  - het automatiseringsoppervlak is breder dan bij het dashboard. Een proces van dezelfde gebruiker
    kan de app in een schone omgeving starten en via UI Automation of AT-SPI bedienen. Dit is
    **geen grens**, net zo min als bij het dashboard. Optionele versterking: Windows Hello/polkit
    (fase 4);
  - WebView2-beleid in HKCU is alleen detecteerbaar, niet te voorkomen;
  - lekken in de webview-engine: beperkt door platte tekst als standaard en een frame zonder
    script.
- Het Linux-terminalpakket blijft vrij van WebKit.

## Overwogen alternatieven

- **egui/Slint (native):** geen webview-aanvalsoppervlak, maar zwakkere HTML-weergave en
  toegankelijkheid. Tauri gekozen.
- **App blijvend alleen-lezen, goedkeuren alleen in de terminal:** dit is de terugvaloptie als de
  review voor fase 2b niet slaagt.
- **HTML direct in de app-DOM, of via `srcdoc`:** afgewezen.
  - Direct in de DOM: één saneringsfout geeft code met IPC-toegang.
  - Via `srcdoc`: het frame erft de strenge app-CSP, waardoor opmaak niet werkt.
- **Isolatiepatroon van Tauri:** afgewezen. Het beschermt tegen onbetrouwbare voorkant-pakketten,
  die er niet zijn, en houdt een gecompromitteerd hoofdvenster niet tegen.
