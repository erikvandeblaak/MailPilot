# Ontwerp: MailPilot Desktop (grafische app met Tauri)

- Status: **aanvaard** (de eigenaar liet de keuzes aan de ontwikkelaar; zie § 12), versie 2 na
  onafhankelijke review
- Datum: 2026-11-29
- Beslissing: [ADR 0008](adr/0008-tauri-gui-als-derde-vertrouwde-interface.md)

Dit document beschrijft een grafische e-mailapp **naast** de bestaande terminalclient. De terminal,
het dashboard (`mailpilot dashboard`), de CLI en de MCP-server voor Claude Code en Codex blijven
precies zoals ze zijn.

**Versie 2.** Een onafhankelijke review van versie 1 vond twintig punten, waarvan drie kritiek:

1. WebView2 kan van buitenaf bestuurbaar worden gemaakt;
2. versie 1 legde niet vast waar de code en de hash leven;
3. HTML-weergave werkte niet met de voorgestelde CSP.

Alle punten zijn verwerkt. De belangrijkste koerswijziging: **de app is eerst alleen een lees- en
overzichtsapp; goedkeuren in de app gaat pas aan na een technisch bewijs (fase 0) en een nieuwe
review.** Tot die tijd keurt u goed in het dashboard of met `mailpilot approvals review`. De app
brengt u daar met één klik.

---

## 1. Doel

Eén venster waarin u uw e-mail leest en doorzoekt zoals in een moderne mailclient, en waarin u
**live ziet wat Claude doet**: wat het las, wat het voorstelt, en wat op uw goedkeuring wacht.
Eenvoud staat voorop: geen instellingen nodig om te beginnen, alles in het Nederlands, het
toetsenbord en de muis werken allebei.

Scenario (eindbeeld, na fase 2b):

1. In Claude Code vraagt u: "Beantwoord de mail van Jan over de offerte."
2. Claude leest via MCP en maakt een **voorstel** (`mail_prepare_send`).
3. In de app verschijnt binnen twee seconden *"1 voorstel wacht op goedkeuring"*, met een paars
   **Claude**-label in de wachtrij. Is de app gesloten, dan geeft het systeem een algemene melding
   zonder inhoud.
4. U klikt op het voorstel. Het goedkeuringsvenster toont **de volledige mail als platte tekst**.
5. U typt de code van 4 letters en klikt **Verzenden**. Of **Afwijzen**.

Tot fase 2b: bij stap 4 opent de knop *"Goedkeuren in terminal"* het dashboard direct op dat voorstel.

## 2. Wat het niet wordt

- Geen chatvenster met Claude in de app. Claude Code blijft in de terminal; de app laat zien wat
  Claude doet.
- Geen webmail, geen server, geen daemon: alles lokaal, gedeelde database (ADR 0004).
- Geen tweede kern: dezelfde `MailService`, hetzelfde beleid, privacyprofiel en auditlog.
- Geen laden van externe inhoud, geen JavaScript uit e-mails, geen definitief verwijderen.
- Geen bijlagen toevoegen in de eerste versie. Dat vraagt bestandstoegang (een `dialog`- of
  `fs`-plugin) en een eigen review.

## 3. Techniekkeuze

| Onderdeel | Keuze | Waarom |
|---|---|---|
| Raamwerk | **Tauri 2.13** (laatste stabiele versie; 3.0 is alpha) | Rust-kern blijft Rust; kleine installatie; systeemwebview |
| Webview | Windows 11: **WebView2** (zit in Windows, door Windows bijgewerkt). Linux Mint 22: **WebKitGTK 4.1** (standaardbronnen) | Geen eigen browser meeleveren |
| Voorkant | **Gewone HTML, CSS en JavaScript-modules, zonder Node.js, npm of bundler**; `withGlobalTauri` | Geen npm-supply-chain, geen buildstap, alles leesbaar |
| Bouwen | `cargo build`; de app komt in de bestaande installatieprogramma's (Tauri's bundler en tauri-cli zijn niet nodig) | Eén installatieprogramma, geen Node in CI |
| HTML-sanering | **ammonia 4** in Rust, plus een eigen filter voor `style` | Whitelist-sanering vóór de webview |
| Tauri-plugins | **`notification`** (gepland) en **`single-instance`** (2026-11-30, § 5.6), beide zonder vensterrechten | Geen `shell`, `fs`, `http`, `dialog`, `opener`. Oorspronkelijk was één instantie eigen code met een lockbestand; dat kan het open venster niet naar voren halen, en de vereiste communicatie tussen processen kan zonder `unsafe` alleen via een bibliotheek. Links worden in Rust geopend met de crate `open`, nooit vanuit de pagina (§ 10h) |
| Geen isolatiepatroon | — | Beschermt tegen onbetrouwbare npm-pakketten (die er niet zijn) en hielp niet tegen een gecompromitteerd hoofdvenster; vensterrechten doen dat wel |

Nieuwe crate: `crates/mailpilot-gui` (binary `mailpilot-gui`), vanaf fase 0.

## 4. Architectuur

```text
            Claude Code / Codex                      Gebruiker
                    │ MCP (stdio)                        │ muis/toetsenbord
                    ▼                                    ▼
          ┌──────────────────┐               ┌─────────────────────────────────┐
          │ mailpilot mcp    │               │ mailpilot-gui (Tauri)           │
          │ Interface::Mcp   │               │  venster "main"    venster      │
          │ (alleen voorstel)│               │  ┌────────────┐   "approval"    │
          └────────┬─────────┘               │  │ app-pagina │   (fase 2b)     │
                   │                         │  │ ┌────────┐ │                 │
                   │                         │  │ │mailview│ │ ← e-mail-HTML in│
                   │                         │  │ │ iframe │ │   eigen schema, │
                   │                         │  │ └────────┘ │   zonder script │
                   │                         │  └─────┬──────┘                 │
                   │                         │   IPC (allowlist per venster)   │
                   │                         │  Rust: commands → MailService   │
                   │                         │  Interface::Gui / GuiUntrusted  │
                   │                         └────────┬────────────────────────┘
                   ▼                                  ▼
            ┌──────────────────────────────────────────────────────┐
            │ SQLite (WAL): acties, goedkeuringen, auditlog, cache │  ← ADR 0004
            └──────────────────────────────────────────────────────┘
```

- **Eigen proces**, net als het dashboard; geen IPC met de MCP-server.
- **Dunne Rust-laag:** elk commando roept één `MailService`-functie aan, met de interface die bij
  het starten in Rust is vastgesteld. De voorkant bepaalt nooit de interface of de rechten.
- **Live bijwerken:**
  - één eigen, langlevende verbinding leest elke 1,5 s `PRAGMA data_version`;
  - bij een wijziging stuurt Rust na 300 ms debounce een event `db-changed` zonder inhoud;
  - de voorkant haalt dan alleen de zichtbare lijsten opnieuw op;
  - verversen schrijft niets naar de database, zodat er geen lus ontstaat.
- **Synchroniseren** met de knop *Synchroniseren* (S) en bij het openen van een map. Een
  automatisch interval komt met een configuratiesleutel in fase 3.

## 5. Beveiligingsontwerp

### 5.1 Dreigingen

| # | Dreiging | Voorbeeld |
|---|---|---|
| T1 | Kwaadaardige e-mail-HTML voert code uit in de webview | `<img onerror>`, SVG, `javascript:`, CSS-trucs |
| T2 | Code in de webview keurt zelf goed | XSS in het hoofdvenster roept `approve` aan |
| T3 | De AI-agent start de app en keurt goed | via Bash, `start`, `explorer.exe`, `xdg-open`, `gtk-launch` |
| T4 | Externe inhoud lekt dat u de mail las | trackingpixels, externe CSS |
| T5 | Wat u goedkeurt is niet wat wordt verstuurd | voorstel gewijzigd na tonen |
| T6 | Misleidende weergave | onzichtbare tekens, verborgen ontvangers |
| T7 | Navigatie naar externe sites binnen de app | link of frame-navigatie |
| T8 | Lekken in de webview-engine | WebView2/WebKitGTK |
| T9 | Webview van buitenaf bestuurbaar | `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port`, WebView2-beleid in HKCU, WebDriver/inspector-variabelen |
| T10 | Gegevens lekken via randkanalen | meldingen, webviewcache, tweede instantie met andere datamap |

### 5.2 Twee interfaces, vastgesteld bij het starten

- In `mailpilot-core::policy` komen twee nieuwe varianten: `Interface::Gui` en
  `Interface::GuiUntrusted`.
- Rust kiest er bij het starten één, **voordat er een webview bestaat**. De keuze verandert daarna
  nooit en komt nooit uit de voorkant.
- `Interface` krijgt twee aparte vragen:
  - `trusted_view()`: ziet alles, het privacyprofiel geldt niet. Geldt voor `Tui`,
    `CliInteractive` en `Gui`.
  - `may_approve()`: mag goedkeuren. Geldt voor `Tui` en `CliInteractive`, en voor `Gui` pas vanaf
    fase 2b, na de spike en de review.
- De bestaande privacychecks (`!iface.may_approve()`) gaan over op `!iface.trusted_view()`. De
  opslaglaag blijft `may_approve()` controleren.

**`Gui` alleen als alles schoon is (T3, T9).** In alle andere gevallen wordt het `GuiUntrusted`:
**alleen-lezen**. Rust weigert concepten, voorstellen en intrekken. Het privacyprofiel geldt, en een
rode balk *"Beperkte modus: …"* noemt de reden.

| Controle | Gevolg bij treffer |
|---|---|
| Agent-variabelen, dezelfde lijst als `require_human` (`CLAUDECODE`, `AI_AGENT`, `CLAUDE_CODE_SESSION_ID`, `CLAUDE_CODE_ENTRYPOINT`, `CODEX_*` behalve `CODEX_HOME`), gedeeld in `mailpilot-app::environment`. Bewust een vaste lijst en niet elke `CLAUDE_CODE_*`: gebruikers hebben instellingen als `CLAUDE_CODE_GIT_BASH_PATH` vast in hun omgeving staan, en die mogen hun eigen terminal niet blokkeren | beperkt |
| Webview-besturing: alle `WEBVIEW2_*`, `TAURI_WEBVIEW_AUTOMATION`, `WEBKIT_INSPECTOR_*`, `WEBKIT_INJECTED_BUNDLE_PATH`, de families `GTK*_MODULES` en `GIO_*MODULE*`, `GTK_PATH`, `GTK_DEBUG`, `GTK_IM_MODULE_FILE`, `LD_PRELOAD`, `LD_LIBRARY_PATH`, `LD_AUDIT`, alle `DYLD_*` (macOS) | beperkt |
| **Elke** waarde of subsleutel onder `HKCU\Software\Policies\Microsoft\Edge\WebView2` (en HKLM). Ook kanaalinstellingen kunnen een andere runtime kiezen | beperkt. Dit is alleen **detecteerbaar**, niet te voorkomen: een proces van dezelfde gebruiker kan de sleutel ook ná de controle zetten |

Een eerder voorgestelde ouderproces-heuristiek is **niet gebouwd**. Een agent omzeilt die met één
schone start, en hij zou alleen schijnzekerheid geven. Het restrisico staat in § 5.9.

### 5.3 E-mailinhoud: nooit in de app-pagina (T1, T2, T4, T7)

- **Standaard platte tekst** (`html_to_text` + `sanitize`), via `textContent`.
- **"Toon opmaak"** per bericht (niet onthouden):
  1. **Sanering in Rust met ammonia:** alleen opmaaktags. Weg zijn scripts, event-attributen,
     formulieren, frames, `object`/`embed`, `base`, `meta`, `link`, SVG, MathML, `srcset`,
     `background=`, `poster`, `ping`. Een eigen `attribute_filter` laat in `style` alleen een
     allowlist van opmaakeigenschappen door (kleur, lettertype, marges, tabellen), zonder `url(`,
     `image-set`, `@import`, `expression` of `behavior`.
  2. **Links:** ammonia verwijdert elk `href`. De linktekst blijft staan met een nummer [1], [2].
     Rust geeft daarnaast een **lijst van links** terug (tekst → echt adres, met het domein apart).
     De app toont die lijst onder het bericht met `textContent`. Een klik in de mail doet dus
     echt niets.
  3. **Afbeeldingen:** externe afbeeldingen worden nooit geladen. Ze worden een grijs vlak
     *"Externe afbeelding geblokkeerd"*. Ingesloten afbeeldingen (`cid:`) zet Rust om naar
     `data:`, na controle van het type (png/jpeg/gif/webp) en de grootte (maximaal 2 MB per stuk).
  4. **Eigen schema `mailview`:** Rust serveert het volledige document zelf via
     `register_uri_scheme_protocol` met de **response-header**
     `Content-Security-Policy: sandbox; default-src 'none'; img-src data:; style-src 'unsafe-inline'; frame-ancestors 'self'`.
     De app laadt het in `<iframe sandbox src="mailview://…">`. Een `srcdoc`-frame erft de strenge
     app-CSP en zou alle opmaak blokkeren; een eigen schema met een eigen header heeft dat
     probleem niet.
  5. **Harde invariant:** het frame krijgt **nooit** `allow-scripts` en **nooit**
     `allow-same-origin`.
     - Op Linux kan Tauri IPC uit een iframe niet onderscheiden van het venster zelf.
     - Op Windows worden initialisatiescripts ook in subframes geladen.
     - Zonder script is IPC uit het frame onmogelijk. Dat is precies het advies van Tauri's eigen
       beveiligingsmelding (GHSA-57fm-592m-34r7).
     - Een test controleert de invariant op beide platforms.
  6. **Navigatie** uit het frame wordt geblokkeerd door `frame-src` (alleen `mailview:`) en door
     de CSP van het frame. Een eind-tot-eindtest controleert dat een klik geen netwerkverzoek
     geeft.

### 5.4 Strikte app-CSP en navigatieslot (T1, T4, T7)

- CSP in `tauri.conf.json`:
  `default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:;
  connect-src ipc: http://ipc.localhost; frame-src mailview://localhost http://mailview.localhost;
  object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'`.
  Een test faalt als `dangerousDisableAssetCspModification` aan staat.
- **Navigatie:**
  - `on_navigation` staat alleen de app-oorsprongen toe, per systeem exact benoemd
    (`tauri://localhost`; op Windows `http://tauri.localhost`);
  - `on_new_window` geeft `NewWindowResponse::Deny`;
  - `on_download` geeft `false`.
- **Release-build:**
  - geen `devtools`-feature; CI controleert dat;
  - `incognito(true)` en een eigen `data_directory` onder de MailPilot-datamap, zodat er niets
    blijft staan, ook niet na een crash.

### 5.5 Commando's per venster (T2)

- `build.rs` registreert de commando's met `AppManifest::commands`. Zonder dat staat Tauri elk
  commando in elk venster toe.
- Capabilities per venster:
  - `main`: de app-commando's van § 7, plus `core:event:allow-listen`, en **niets anders uit
    `core:`**. Vooral geen `core:window:*` of `core:webview:*`: anders kon een gecompromitteerd
    hoofdvenster zelf een venster met het label `approval` maken.
  - `approval` (fase 2b): alleen `approval_open`, `approve` en `reject`, zonder core-rechten.
    Alleen Rust maakt dit venster, en het bevat geen iframes.
- **Een test vergelijkt drie lijsten:** de `invoke_handler`-lijst, de `AppManifest`-lijst en de
  capability-bestanden. Ze moeten dezelfde set zijn. `approve`/`reject` mogen alleen in `approval`
  staan, en er mag geen `core:window:*` of `core:webview:*` voorkomen.

### 5.6 Eén instantie per datamap (T3, T10)

- Gebouwd op 2026-11-30 met `tauri-plugin-single-instance` (Windows: benoemde mutex en een
  verborgen berichtvenster; Linux: een naam op de D-Bus-sessiebus). Een lockbestand kan het
  bestaande venster niet naar voren halen; de plugin wel. Een tweede start met dezelfde datamap
  brengt het bestaande venster naar voren en stopt. Argumenten en werkmap van de tweede start
  worden genegeerd: geen actie-id's, geen deep links (`main.rs`, `bring_to_front`).
- Alleen een vertrouwde, gewone start doet mee, onder de `identifier` uit `tauri.conf.json`; bij
  `MAILPILOT_HOME` volgt er een FNV-1a-hash van de (genormaliseerde) datamap op
  (`instance_identity`, unit-tests). Op Linux doet de app alleen mee als het adres van de
  sessiebus geldig is (de plugin zou anders vastlopen).
- Elke andere start (beperkt, zelftest, Linux zonder bus) krijgt een identiteit van het eigen
  proces (`….run<pid>`). Zo kan niets hem samenvoegen met de echte app: niet de plugin, en niet
  GTK, dat applicaties met dezelfde id als één behandelt (review 2026-11-30, bevinding 7). Een
  app die door een agent is gestart, houdt de mens dus niet buiten de echte app, en een
  vertrouwde start komt nooit uit bij een beperkt venster.
- **Gemeten met scratchprofielen, op Windows 11 en in WSL Ubuntu 24.04 (WSLg, echte sessiebus):**
  twee vertrouwde starts → de tweede stopt binnen 8 s met code 0 en de eerste blijft draaien;
  beperkt + beperkt, beperkt dan vertrouwd, en vertrouwd dan beperkt → beide draaien, elk met een
  eigen venster. Niet gemeten op een echte Mint-desktop.
- **macOS: zonder de plugin.** Die gebruikt daar een socket met een vaste naam in `/tmp`, die alle
  gebruikers van de Mac delen; een ander account zou de app kunnen tegenhouden. macOS zelf haalt een
  geopende app naar voren bij een tweede start vanuit Finder of het Dock (gemeten in
  `scripts/macos/smoke-test.sh`). Restrisico: start een agent de app rechtstreeks (beperkt venster),
  dan kan Finder dát venster naar voren halen; sluit het en open de app opnieuw.
- **Restrisico:** een proces van dezelfde gebruiker kan de naam eerder claimen. Dan stopt een start
  vanuit het Startmenu zonder venster, of hij draait los. Dat is hinder, geen toegang: met de naam
  krijgt het proces niets van MailPilot.

### 5.7 Goedkeuren in de app (fase 2b, pas na spike en review)

- **De goedkeuringssessie leeft in Rust**, nooit in de webview:
  `{action_id, content_hash, code, issued_at, attempts}`.
  1. `review_proposal(action_id)` (hoofdvenster) kiest het voorstel en opent het venster;
     `approval_open()` (goedkeuringsvenster) leest de actie opnieuw en legt de hash vast. Het commando maakt de
     code (de gedeelde generator `mailpilot_core::approval::confirmation_code`, al aanwezig) en
     geeft weer:
     - de actie als platte tekst (`sanitize::visible`, niets weggelaten);
     - de code;
     - de herkomst uit `requested_by`.
     De code gaat **alleen** als antwoord naar het `approval`-venster, nooit via een event.
  2. `approve(code)` neemt **alleen de code** aan. Rust:
     - controleert dat het aanroepende venster het label `approval` heeft en de goedkeuringspagina
       toont;
     - eist dat er minstens 1 s verstreken is sinds `issued_at`;
     - vergelijkt de code met `code_matches`;
     - roept `approve_and_execute` aan met **de hash uit de sessie** (de hash-binding,
       eenmalig gebruik en CAS werken zoals in ADR 0004).
  3. Bij een fout of na **3 pogingen** vervalt de sessie, met een nieuwe code. Wijzigt of verloopt
     de actie (gezien via `db-changed`), dan sluit het venster met uitleg.
- Het goedkeuringsvenster:
  - gaat **nooit vanzelf open**, alleen na een klik van u;
  - heeft `content_protected(true)`, wat schermafbeeldingen blokkeert (op Windows; op Linux niet
    verzekerd);
  - blokkeert het contextmenu, F5/Ctrl+R en Ctrl+P;
  - reageert niet op sneltoetsen van één letter.
- **Herkomst:** een voorstel van Claude krijgt een paars **Claude**-label en de vermelding
  *"voorgesteld door Claude (MCP)"*. Uw eigen voorstel krijgt *"door u"*. Die herkomst komt uit de
  database, nooit uit de voorkant.
- **Bijlagen** tonen naam en grootte, en de tekst *"inhoud niet gecontroleerd"* zolang
  `attachment_sha256` in v1 leeg is.

### 5.8 Meldingen en randkanalen (T10)

- **Meldingen** bevatten alleen algemene tekst, bijvoorbeeld *"MailPilot: 1 voorstel wacht op
  goedkeuring"*: geen adressen, geen onderwerp. In beperkte modus en voor `local_only`-accounts
  komen er geen meldingen.
- Of een klik op een melding de app opent, hangt af van het systeem. Het ontwerp gaat daar niet van
  uit.
- **Slepen en neerzetten:** de standaardafhandeling van Tauri blijft aan, zodat een losgelaten
  bestand het venster niet laat navigeren. De app luistert niet naar die events, dus er worden geen
  bestandspaden gebruikt.
- **Logging:** naar het bestaande logbestand, nooit e-mailinhoud.

### 5.9 Restrisico's, eerlijk benoemd

- **Breder automatiseringsoppervlak dan het dashboard.**
  - Het dashboard eist een echte terminal; de app kan dat niet eisen.
  - Een agent kan met één opdracht de app starten in een schone omgeving (via `explorer.exe`,
    `xdg-open`, `gtk-launch`).
  - Zo'n agent kan daarna:
    - via UI Automation (Windows) of AT-SPI (Linux) de code lezen; webviews geven tekst door aan
      schermlezers;
    - met `SendInput` of `xdotool` typen en klikken.
  - Dit is **geen grens** tegen een proces van dezelfde gebruiker, net zo min als bij het dashboard.
  - Wat de app doet om het moeilijker te maken:
    - de omgevingscontroles van § 5.2;
    - het venster opent nooit vanzelf;
    - schermafbeeldingen geblokkeerd op Windows;
    - per sessie maximaal 3 pogingen.
  - Wat niet kan:
    - de code verbergen voor toegankelijkheid zonder schermlezers te breken;
    - fysieke invoer afdwingen;
    - het beleid in HKCU voorkomen.
  - Echte versterking, als optie in fase 4: **Windows Hello / polkit** (vingerafdruk of pincode)
    vóór verzenden. Die gebruikerscontrole van het besturingssysteem is niet na te bootsen met
    toetsaanslagen.
- **T8:** lekken in de webview zelf. Beperkt door platte tekst als standaard en door een
  sandbox-frame zonder script, in een eigen schema.

## 6. Schermen

### 6.1 Hoofdvenster

```text
┌─ MailPilot ─────────────────────────────────────────────────── DRAFT MODE ● Geselecteerde inhoud ─┐
│ ┌ Accounts ──────────┐ ┌ Inbox · protagonist ─────────── 🔍 Zoeken (/) ┐ ┌ Bericht ────────────┐ │
│ │ ▾ protagonist      │ │ ● Jan de Vries        Offerte dakwerk   10:42 │ │ Van: Jan de Vries   │ │
│ │   Inbox        12  │ │   Belastingdienst ⚠   Uw aanslag 2026  09:15 │ │  <jan@example.nl>   │ │
│ │   Verzonden        │ │   Nieuwsbrief X       Weekupdate        gist. │ │ Onderwerp: Offerte  │ │
│ │   Concepten     2  │ │   …                                           │ │ ─────────────────── │ │
│ │   Archief          │ │                                               │ │ Beste Erik, … [1]   │ │
│ │ ▸ gmail            │ │                                               │ │ [Toon opmaak]       │ │
│ │                    │ │                                               │ │ Links: [1] offerte. │ │
│ │ ⏳ Goedkeuren    1  │ │                                               │ │   dakwerk.nl/…      │ │
│ │ 📝 Concepten     2  │ │                                               │ │ 📎 offerte.pdf 82kB │ │
│ └────────────────────┘ └───────────────────────────────────────────────┘ └─────────────────────┘ │
│ ┌ Claude-activiteit ─────────────────────────────────────────────────────────────────── [▾] ─┐ │
│ │ 10:44  Claude las „Offerte dakwerk"                                                         │ │
│ │ 10:45  Claude stelde een antwoord voor aan jan@example.nl   [Claude]  → [Bekijken]          │ │
│ └─────────────────────────────────────────────────────────────────────────────────────────────┘ │
│ / zoeken · S synchroniseren · ? help                                                             │
└──────────────────────────────────────────────────────────────────────────────────────────────────┘
```

- **Bovenbalk:** modus en privacyprofiel, altijd zichtbaar. In beperkte modus een rode balk met de
  reden.
- **Berichtenlijst:** gevirtualiseerd, ongelezen vet, ⚠ bij een phishing- of injectiesignaal.
- **Leesvenster:**
  - een gele balk met `security_signals` en hun Nederlandse uitleg;
  - platte tekst, of "Toon opmaak";
  - de lijst met links (echt adres, domein vet);
  - bijlagen alleen getoond, nooit geopend.
- **Claude-activiteit:** leest `mcp.tool_call`-auditregels en voorstellen, en zegt in gewone taal
  wat Claude deed. Alle tekst gaat door `sanitize` en `textContent`. Het paneel is in te klappen.
- **Sneltoetsen:** dezelfde als in het dashboard, maar niet actief in tekstvelden.
  - In fase 1 bestaan alleen `/`, S, ?, Tab, Enter en Esc.
  - "Doe-acties" (R, F, A, D, N) komen in fase 2a, en maken altijd alleen een voorstel.

### 6.2 Goedkeuringsvenster (fase 2b)

```text
┌─ Goedkeuren: e-mail verzenden ──────────────────────────────────────┐
│ [Claude] Voorgesteld door Claude (MCP) · 10:45 · verloopt over 28 m │
│ Account:   protagonist  (erik@…)                                    │
│ Aan:       jan@example.nl                                           │
│ CC:        —                                                        │
│ Onderwerp: Re: Offerte dakwerk                                      │
│ ─────────────────────────────────────────────────────────────────── │
│ Beste Jan,                                                          │
│ … (volledige tekst, scrollbaar, platte tekst) …                     │
│ Met vriendelijke groet, Erik                                        │
│ ─────────────────────────────────────────────────────────────────── │
│ Bijlagen: geen                         Inhoud-hash: 3f9a1c07…       │
│                                                                     │
│ Typ de code  K T M R  om te verzenden:  [____]      (poging 1 van 3) │
│                                                                     │
│        [ Afwijzen ]                         [ Verzenden ]           │
└─────────────────────────────────────────────────────────────────────┘
```

### 6.3 Schrijfvenster (fase 2a)

- Velden: Aan, CC, Onderwerp en een platte-teksteditor. De handtekening staat in de tekst.
- **Opslaan als concept.** **Verzenden…** maakt een voorstel met de herkomst *"door u"*. Daarna
  keurt u het goed: tot fase 2b in de terminal, daarna in het goedkeuringsvenster.

### 6.4 Vormgeving

- **Thema:** licht en donker volgen het systeem. Systeemlettertype (Segoe UI Variable, of het
  Cinnamon-standaardlettertype), geen externe lettertypen.
- **Bediening:**
  - alles werkt met het toetsenbord, met een zichtbare focus;
  - ARIA-rollen;
  - contrast volgens WCAG AA;
  - tekstgrootte met Ctrl +/-, geregeld in CSS (de zoomfunctie van de webview vraagt een
    core-recht dat `main` niet krijgt).
- **Taal:** alle teksten in het Nederlands, uit `i18n/nl.json`.

## 7. Commando's (IPC)

| Commando | Venster | `MailService` | Fase |
|---|---|---|---|
| `app_status` | main | `security_mode`, `config` | 1. Modus, profiel, beperkt + reden (alleen weergave) |
| `accounts`, `folders` | main | idem | 1 |
| `list_messages`, `search` | main | `list`, `fetch` | 1. Paginering |
| `read_message` | main | `read`, `thread` | 1. Platte tekst, signalen, links |
| `claude_activity` | main | `audit_for` (`mcp.*`, voorstellen) | 1 |
| `pending` | main | `pending_views` | 1 |
| `open_in_terminal(action_id)` | main | — | 1. Start `mailpilot approvals review` in een nieuw terminalvenster. Alleen een geldig UUID, geen vrije tekst |
| `sync` | main | `sync` | 1 |
| `drafts`, `get_draft`, `create_draft`, `update_draft` | main | idem | 2a |
| `prepare_send`, `prepare_mailbox`, `cancel` | main | idem | 2a. Alleen voorstel |
| `mailview://<id>` (schema, geen commando) | frame | `read` + ammonia | 3 |
| `open_approval(action_id)` | main | — | 2b. Rust opent of focust het venster |
| `approval_open(action_id)` | approval | `action_view_for` | 2b. Sessie, code |
| `approve(code)` | approval | `approve_and_execute` | 2b |
| `reject()` | approval | `reject` | 2b |

- Argumenttypen worden in Rust gecontroleerd. Fouten zijn `MailPilotError` met Nederlandse tekst.
- Geen `unwrap`/`expect`, geen `unsafe`.

## 8. Installatie

- **Windows:**
  - in het bestaande NSIS-installatieprogramma komt een onderdeel *"Grafische app"* (standaard
    aan), met de Startmenu-snelkoppeling **MailPilot**;
  - WebView2 zit in Windows 11. Ontbreekt het toch, dan meldt het installatieprogramma dat met een
    link, en downloadt het niets zelf.
- **Linux Mint:**
  - een apart pakket `mailpilot-gui_<versie>_amd64.deb`, met `Depends: mailpilot (= <versie>)` en
    `libwebkit2gtk-4.1-0`;
  - `.desktop` met `Terminal=false`;
  - het terminalpakket blijft vrij van WebKit.
- **CI:** de Linux-job installeert `libwebkit2gtk-4.1-dev`. Niet ondertekend, net als nu.

## 9. Testplan

| Laag | Wat |
|---|---|
| Kern | `trusted_view` en `may_approve` per interface; privacyfilters voor `GuiUntrusted`; codegenerator (al aanwezig: vorm, gelijkmatige verdeling, vergelijken) |
| Omgeving | elke variabele en elke beleidssleutel uit § 5.2 → beperkt; schone omgeving → `Gui` |
| Sanering | aanvalslijst (OWASP XSS, mXSS, `javascript:`, `data:text/html`, CSS-`url()`, `@import`, SVG, `<base>`, `<meta refresh>`, `srcset`, `background=`, trackingpixel) → geen script, geen externe URL, geen `href`; normale opmaak blijft staan (false-positive-check) |
| Commando's | zonder venster: `approve` uit `main` geweigerd; verkeerde code; 3 pogingen; < 1 s; verlopen; hash gewijzigd; dubbel goedkeuren |
| Configuratie | `invoke_handler` = `AppManifest` = capabilities; `approve` alleen in `approval`; geen `core:window:*` of `core:webview:*`; CSP aanwezig; geen `dangerousDisableAssetCspModification`; geen `devtools` |
| Eind-tot-eind | `tauri-driver` (Linux in CI met `xvfb`, Windows lokaal). **Alleen in een aparte testbuild**; de releasebuild weigert automatisering (§ 5.2). Controleert: voorstel verschijnt; frame heeft geen IPC en voert geen script uit; klik in de mail geeft geen netwerkverzoek |
| Handmatig | door de eigenaar: echte vensters op Windows 11 en Mint, schermlezer, donker thema. Geen verzonnen schermafbeeldingen |

## 10. Fasering

| Fase | Inhoud | Klaar als |
|---|---|---|
| **0 — spike** ✓ | Kale app op Windows en Mint. Bewijzen: (a) capabilities per venster en de drielijstentest; (b) sandbox-frame via `mailview` zonder IPC en zonder script; (c) CSP met nonces werkt met `withGlobalTauri` zonder bundler; (d) de omgevingscontroles; (e) `incognito` en `data_directory`; (f) navigatieslot | Elk punt aangetoond met een test of een gedocumenteerde meting, op beide systemen |
| **1 — lees-app** ✓ | `Interface::Gui`/`GuiUntrusted` met `trusted_view`; accounts, mappen, lijst, lezen (platte tekst, signalen); Claude-activiteit; wachtrij met "Goedkeuren in terminal"; live bijwerken. (De linklijst en één instantie per datamap stonden hier gepland, maar kwamen pas op 2026-11-30: § 10h en § 5.6) | U kunt mail lezen en ziet wat Claude doet; alle tests groen op Windows en Linux |
| **2a — schrijven** ✓ | Concepten, schrijfvenster, voorstellen (antwoorden, doorsturen, archiveren, prullenbak); goedkeuren nog in de terminal | Eind-tot-eind: voorstel uit de app → goedkeuren in de terminal → verzonden naar de nagebootste server |
| **2b — goedkeuren in de app** ✓ | Pas na een **onafhankelijke beveiligingsreview** van fase 0–2a: venster `approval`, sessie in Rust, `may_approve` voor `Gui`, CLAUDE.md bijgewerkt | Review zonder open kritieke of belangrijke bevindingen |
| **3 — afronding** | "Toon opmaak" (ammonia + `mailview`), sync-interval (configsleutel), ~~installatieprogramma's~~ (klaar), ~~links openen na bevestiging~~ (klaar, § 10h), ~~één instantie~~ (klaar, § 5.6), documentatie, THREAT_MODEL | Pakketten gebouwd en getest |
| **4 — optioneel** | Windows Hello / polkit vóór verzenden | — |

## 10a. Resultaten fase 0 (2026-11-29)

**Hoe gemeten.** `mailpilot-gui --selftest` (alleen in een build met de feature `selftest`) opent
echte vensters en meet in Rust:

- IPC-meldingen, met het aanroepende venster erbij;
- navigatiepogingen;
- HTTP-verzoeken naar een luisteraar op 127.0.0.1.

Een **controleframe** dat scripts en externe inhoud wél mag, moet die luisteraar bereiken; anders
is de meting ongeldig.

**Waar gemeten:**

- Windows 11, WebView2 158, in drie scenario's: gestart vanuit Claude Code, schone omgeving, en
  met `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS`;
- WSL Ubuntu 24.04 met WSLg en WebKitGTK 2.52 (4.1), in vier scenario's: agent, schoon,
  `WEBKIT_INSPECTOR_SERVER` en `GTK_MODULES`.

**Resultaat: alle 14 controles geslaagd op beide systemen.**

| Punt | Gemeten |
|---|---|
| (a) capabilities per venster | `approval_probe` vanuit `main` geweigerd door Tauri (*"not allowed on window main … allowed on: windows approval"*). Vanuit `approval` toegestaan. Andere commando's vanuit `approval` geweigerd |
| (b) sandbox-frame via `mailview` | Geen script, geen IPC, niets extern geladen (img, CSS, `url()`), geen navigatie (meta-refresh, link, `top.location`, formulier). Het controleframe bereikte de luisteraar wel |
| (c) CSP zonder bundler | IPC werkt in het hoofdvenster met `withGlobalTauri`. `fetch` en externe afbeeldingen zijn geblokkeerd |
| (d) omgevingscontroles | Agent-variabele, `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS`, `WEBKIT_INSPECTOR_SERVER` en `GTK_MODULES` geven elk *beperkte modus* met de juiste reden. Een schone omgeving geeft *vertrouwd*: dat is het restrisico van § 5.9 |
| (e) webviewgegevens | Alleen in de eigen map (`<datamap>/webview/<venster>`), niets op de standaardplaatsen |
| (f) navigatieslot | Externe navigatie geweigerd. `window.open`: op Windows geweigerd door onze hook, op Linux al geblokkeerd door WebKit (`null`) |

**Bevindingen die het ontwerp aanscherpen:**

1. **Op Linux gaat `on_navigation` ook af voor iframes.** De eerste meting blokkeerde daardoor het
   mailframe zelf, en de sandboxresultaten waren daarom ongeldig. Het navigatieslot staat nu ook
   de eigen `mailview`-oorsprong toe. Dat is veilig, omdat elk `mailview`-document een CSP
   `sandbox`-header zonder script heeft.
2. **Op Windows staan Tauri's IPC-objecten (`__TAURI_INTERNALS__`, `window.ipc`) ook in een frame
   dat scripts mag draaien.** Een aanroep bereikte Rust niet, maar dit bevestigt de harde
   invariant: nooit `allow-scripts`. Een test bewaakt dat. Op Linux ontbreken de objecten in
   frames helemaal.
3. **Op Linux deelt WebKitGTK een webcontext per gegevensmap.** Twee vensters met één map gaven in
   het tweede venster geen werkende IPC. Elk venster krijgt nu een eigen submap.

**Vastgelegd in tests** (`crates/mailpilot-gui/tests/config.rs`, draait in CI):

- de drie commandolijsten zijn gelijk;
- goedkeurcommando's staan alleen in `approval`;
- er zijn geen `core:window`-, `core:webview`- of `core:default`-rechten;
- de CSP is streng en wordt niet uitgezet;
- er is geen isolatiepatroon, geen `devtools` en geen extra plugins;
- productiepagina's gebruiken geen `allow-scripts`, `allow-same-origin`, `srcdoc`, HTML-toekenning
  of inline script.

## 10b. Resultaten fase 1 (2026-11-29)

De lees-app werkt. Wat erin zit:

- **Kern:** `Interface::Gui` en `Interface::GuiUntrusted`, met `trusted_view()` los van
  `may_approve()`. `Gui` mag nog niet goedkeuren; een test bewaakt dat.
- **Lezen:** accounts, mappen, berichtenlijst (met "Meer laden") en zoeken.
- **Leesvenster:** platte tekst, vertrouwenslabel, beveiligingssignalen, en bijlagen die alleen
  getoond worden.
- **Wachtrij** met herkomst (paars **Claude**-label of *door u*), een voorvertoning en de knop
  *Goedkeuren in terminal*. Die knop opent `mailpilot approvals review` met vaste argumenten.
- **Claude-activiteit:** de 36 MCP-tools in gewoon Nederlands; de toolnaam wordt nooit
  letterlijk overgenomen.
- **Live bijwerken:** bestandsstempel van de database en het WAL-bestand. Verversen schrijft
  niets, dus er ontstaat geen lus.
- **Bediening:** sneltoetsen, licht en donker thema, tekstgrootte, en reload, print en het
  contextmenu geblokkeerd.

**Gemeten met `--selftest-ui`.** De echte app draait tegen fictieve gegevens van de nagebootste
provider: drie berichten, waarvan één met vijandige HTML in onderwerp en tekst en één
phishingbericht, plus een voorstel van "Claude" via MCP. De metingen gebeuren in de echte webview.

**Resultaat: alle 14 controles geslaagd** op Windows 11 (WebView2) en Ubuntu 24.04 (WebKitGTK),
zowel vertrouwd als in beperkte modus. Onder meer:

- het vijandige onderwerp en de vijandige tekst verschijnen als letterlijke tekst;
- er draait geen code uit de mail en er staan geen `<img>`-elementen in lijst of leesvenster;
- het phishingsignaal wordt getoond;
- het Claude-voorstel staat met label in de wachtrij;
- de activiteit staat er in gewoon Nederlands.

De beveiligingszelftest van fase 0 slaagt nog steeds op beide systemen.

**Afwijkingen van het plan, bewust en eerlijk benoemd:**

- **Eén instantie per datamap** is nog niet gebouwd. Twee vensters op dezelfde database zijn
  veilig (WAL en vergelijken-en-vervangen), maar niet handig. Dit volgt in fase 2a.
- **Systeemmeldingen** (de `notification`-plugin) volgen in fase 2a.
- De app zit **nog niet in de installatieprogramma's**. Dat gebeurt in fase 3, zoals gepland.
- Niet getest: een echte mailserver in de app, een schermlezer, en een echte Mint-desktop (alleen
  WSLg).

## 10c. Resultaten fase 2a (2026-11-29)

**Wat erin zit:**

- **Schrijven:** een schrijfweergave voor een nieuw bericht (N), om te antwoorden (R, en allen
  antwoorden) en om door te sturen (F). Velden: Van, Aan, CC, Onderwerp en tekst; de handtekening
  staat in de tekst.
- **Concepten:** een lijst met concepten. Een concept wordt lokaal opgeslagen of verwijderd, nooit
  bij de provider.
- **Voorstellen:**
  - *Verzenden voorstellen*: het bericht gaat met de herkomst *door u* in de wachtrij;
  - archiveren (A), prullenbak (D) en als ongelezen markeren;
  - een voorstel intrekken.
- **Goedkeuren** gebeurt nog steeds in de terminal: de app maakt alleen voorstellen.
- **Rust-laag** (`drafts.rs`):
  - alleen bekende acties (`archive`, `trash`, `mark_read`, `mark_unread`);
  - 1–500 berichten per voorstel;
  - lengtegrenzen;
  - ontvangers worden gesplitst op `,` en `;`;
  - de controle zelf zit in `MailService`.
- **Herkomst:** een voorstel van een app die vanuit een agent is gestart (`GuiUntrusted`), krijgt
  het **Claude**-label.

**Gemeten met `--selftest-ui`:**

- antwoorden opent de schrijfweergave met *"Re: Offerte dakwerk"*;
- *Verzenden voorstellen* geeft 2 voorstellen in de wachtrij, met uitleg;
- archiveren geeft 3 voorstellen; intrekken brengt het terug naar 2;
- **de nagebootste server ontving niets**: geen verzending, verplaatsing of markering, ook niet bij
  het openen van berichten.

**Resultaat: 20/20 op Windows 11 en Ubuntu 24.04**, vertrouwd en beperkt.

**Bewust nog niet gebouwd:**

- systeemmeldingen;
- één instantie per datamap. Meerdere vensters zijn veilig, omdat de database WAL en
  vergelijken-en-vervangen gebruikt.

Beide volgen samen met het goedkeuringsvenster (fase 2b).

## 10d. Onafhankelijke beveiligingsreview fase 0–2a (2026-11-29)

**Geen kritieke bevindingen:**

- nergens kan `Gui` of `GuiUntrusted` goedkeuren, uitvoeren, afwijzen of instellingen wijzigen
  (gecontroleerd en gereproduceerd);
- er is geen HTML-injectie;
- vertrouwen komt nooit uit de pagina;
- de zelftestcode zit niet in de release.

Zes belangrijke bevindingen, alle opgelost en getest:

| # | Bevinding | Oplossing |
|---|---|---|
| 1 | In beperkte modus lekte berichttekst via antwoord- en doorstuurconcepten (`metadata_only`) | Beperkte modus is nu echt alleen-lezen. Rust weigert alle concepten, voorstellen en intrekken (`svc_for_changes`). Een gemaskeerde concepttekst is gemarkeerd (`body_withheld`) en kan niet worden teruggeschreven. UI-test: een directe IPC-aanroep in beperkte modus wordt geweigerd |
| 2 | Synchroniseren negeerde het privacyprofiel | `MailService::sync_for(account, iface)` slaat verborgen accounts over en weigert ze bij naam (test) |
| 3 | Voorstellen van een agent-shell (`Cli`) kregen het label "u" | `provenance()`: alleen `Tui`, `CliInteractive` en `Gui` zijn "u", MCP is "Claude", de rest is "Agent". Test over alle varianten. Het activiteitenpaneel toont ook scripts en agents |
| 4 | Een verborgen BCC uit een Claude-concept kon als "uw" mail meegaan | De schrijfweergave toont BCC (bewerkbaar), met een waarschuwing als er een BCC is. UI-test met een Claude-concept met BCC |
| 5 | De omgevingscontrole was onvolledig | Families (`GTK*_MODULES`, `GIO_*MODULE*`), `LD_*`, `WEBKIT_INJECTED_BUNDLE_PATH` en de hele WebView2-beleidssleutel. Tests, ook op valse positieven |
| 6 | "Goedkeuren in terminal" kon een geplant programma starten (opzoeken in cwd of PATH) | Alleen `mailpilot(.exe)` naast de app, met het volledige pad. `cmd.exe` via `%SystemRoot%`, `x-terminal-emulator` via `/usr/bin`. Geen terugval |

**Kleinere punten:**

- **Opgelost:**
  - elke IPC-aanroep moet van de eigen app-pagina komen, gecontroleerd in Rust (`nav::is_app_page`);
    een `mailview`-document krijgt nooit commando's (9);
  - live bijwerken ververst minstens elke 10 s, voor het geval Windows een wijziging laat meldt (10);
  - lengtegrenzen voor map, positie, zoektekst en ontvangers;
  - "Goedkeuren in terminal" opent hooguit één terminal per 2 s.
- **Bewust zo gelaten:**
  - de zelftestpagina's staan in `ui/` (7). Zonder de feature `selftest` zijn ze werkloos: de
    commando's weigeren en `mailview` geeft 404. Ze verplaatsen vraagt een tweede frontendmap;
  - `core:event:allow-listen` laat een pagina het sleep-event met bestandspaden zien (11). De app
    gebruikt dat niet, en een gecompromitteerde pagina kan met paden niets zonder bestandsrechten.

Volgens de review mag fase 2b doorgaan nu bevindingen 1–6 zijn opgelost. Voorwaarde: een test dat
het `approval`-venster alleen vanuit Rust ontstaat, en dat `approve` het vensterlabel en de
pagina-URL controleert.

## 10e. Resultaten fase 2b (2026-11-29)

De eigenaar gaf uitdrukkelijk toestemming om `Interface::Gui` te laten goedkeuren onder de
voorwaarden van § 5.2 en § 5.7. CLAUDE.md is daarop bijgewerkt.

**Wat erin zit:**

- **Kern:** `may_approve()` geldt nu ook voor `Gui`, en de opslag accepteert de herkomst `gui`.
  `GuiUntrusted` mag niet goedkeuren; een test bewaakt dat.
- **Openen:** *Bekijken en goedkeuren…* in het hoofdvenster roept `review_proposal` aan. Rust maakt
  het venster `approval`, met `content_protected` en een eigen webviewmap. Het commando is
  **async**: een venster maken vanuit een synchroon commando liep op Windows vast; de zelftest
  vond dat.
- **Goedkeuren** (`approve.rs`):
  - de sessie (actie, getoonde hash, code, pogingen) staat in Rust;
  - `approval_open` maakt de code en geeft hem alleen als antwoord aan het `approval`-venster;
  - `approve(code)` controleert het venster (label en pagina `approval.html`) en de 1 s wachttijd,
    staat hooguit 3 pogingen toe en is eenmalig;
  - daarna volgt `approve_and_execute(id, hash uit de sessie, Gui)`;
  - `reject` en `approval_status` werken op dezelfde sessie. Het venster sluit het aanbod zodra
    het voorstel elders verandert of verloopt.
- **Goedkeuringsvenster:** alleen tekst, geen frames, geen sneltoetsen van één letter; herladen,
  printen en het contextmenu zijn geblokkeerd.

**Gemeten met `--selftest-ui`, op Windows 11 en Ubuntu 24.04:**

| | Vertrouwd | Beperkt |
|---|---|---|
| Resultaat | **28/28** | **21/21** |
| Wat gecontroleerd is | Het goedkeuringsvenster opent. Een verkeerde code wordt in Rust geweigerd (`Wrong { attempt: 1 }`), de juiste geaccepteerd. De mail wordt uitgevoerd (`succeeded`) en de wachtrij krimpt. **Precies één bericht, aan de juiste ontvanger, bereikte de nagebootste server**, en verder veranderde daar niets | De knop staat uit. `review_proposal` wordt in Rust geweigerd, er is geen goedkeuringspoging, en de server ontving niets |

Unit-tests: wachttijd, juiste code (hoofdletterongevoelig) en drie onjuiste codes.

## 10f. Onafhankelijke review fase 2b (2026-11-29)

**Geen kritieke bevindingen.** Bevestigd:

- het hoofdvenster kan niet goedkeuren en de code niet verkrijgen;
- er is geen pad waarlangs iets anders wordt uitgevoerd dan wat getoond is (TOCTOU en wisselen
  van voorstel gecontroleerd);
- `GuiUntrusted` wordt overal geweigerd;
- de MCP-server en de CLI zijn niet veranderd.

Opgelost:

| # | Bevinding | Oplossing |
|---|---|---|
| 1 | Tijdens het verzenden kon het venster melden *"er is niets uitgevoerd"* | `approval_executing` in Rust: `approval_status` meldt *"Wordt uitgevoerd"*. De pagina controleert niet zolang ze bezig is |
| 2 | Geen grens over sessies heen; foute codes stonden niet in de audit | Per proces: na 5 foute codes binnen 10 min is goedkeuren in de app 5 min geblokkeerd, en elke volgende blokkade duurt twee keer zo lang. Audit-events `approval.code_failed` en `approval.locked`. Unit-tests |
| 3 | Vertrouwen werd eenmalig bepaald, terwijl het goedkeuringsvenster later een eigen webview krijgt | Bij elke goedkeuringsstap wordt de volledige controle herhaald: omgeving en WebView2-beleid |
| 4 | Het venster sloot ook vanzelf bij een mislukking | Het sluit alleen vanzelf bij `succeeded` |
| 5 | De schermafbeeldingsbeveiliging werd pas na het tonen gezet | `content_protected` staat op de builder, vóór het tonen |
| 6 | Een scrollvak kon inhoud verbergen | Er is geen intern scrollvak meer: het hele voorstel staat boven het codeveld |
| 8, 9, 10 | Sessie bleef bestaan na sluiten; Ctrl+Shift+R; verouderde teksten | De sessie wordt gewist bij het sluiten van het venster. Herladen is volledig geblokkeerd. De teksten zijn bijgewerkt |

Bewust zo gelaten: een gecompromitteerd hoofdvenster kan het goedkeuringsvenster herhaaldelijk
openen (11). Dat is hinder, maar geen gevaar: het dashboard blijft beschikbaar, en zonder de code
gebeurt er niets.

Na de oplossingen: UI-zelftest 28/28 (vertrouwd) en 21/21 (beperkt), beveiligingszelftest 14/14 op
Windows en geslaagd op Linux, 278 tests groen op beide systemen.

## 10g. Account toevoegen in de app (2026-11-29, op verzoek van de eigenaar)

- Er is een apart venster `account` (`accounts.rs`), geopend met *＋ Account toevoegen*. Het werkt
  alleen bij een schone start, en het vertrouwen wordt bij elke stap opnieuw gecontroleerd.
- Alleen dat venster mag `account_add` aanroepen (capability). Rust controleert bovendien het label
  en de pagina `account.html`. Een test bewaakt dat `account_add` alleen in `account.json` staat.
  Het hoofdvenster ziet het wachtwoord dus nooit.
- Het wachtwoord gaat in `SecretString` naar `MailService::add_imap_account`, en van daar naar de
  sleutelbos. Mislukt het opslaan van de configuratie, dan wordt het wachtwoord weer verwijderd.
  Het staat nooit in `config.toml`, de audit of een antwoord, en `AccountForm` toont het niet in
  debuguitvoer.
- `add_imap_account` vereist `may_approve`: MCP, de niet-interactieve CLI, automation en
  `GuiUntrusted` worden geweigerd (test).
- Na het opslaan volgt een test van IMAP en SMTP: verbinden en inloggen, zonder iets te
  verzenden.
- Live bijwerken bewaakt ook `config.toml`, zodat het nieuwe account meteen in het hoofdvenster
  staat.
- **Na een onafhankelijke review aangescherpt:**
  - opslaan (`account_add`) en testen (`account_test`, zonder wachtwoord) zijn aparte stappen, zodat
    het wachtwoord maar milliseconden in het proces staat in plaats van tijdens de hele
    verbindingstest;
  - het wachtwoord wordt rechtstreeks naar `SecretString` gelezen. Een verkeerd type geeft een vaste
    fout en wordt nooit herhaald (test);
  - één slot voor accountwijzigingen. De configuratie wordt vlak voor het opslaan opnieuw van schijf
    gelezen, zodat een wijziging die intussen in een terminal is gemaakt blijft staan (test). Een
    onleesbare `config.toml` wordt geweigerd en niet overschreven (test);
  - oude SMTP- en Gmail-geheimen onder dezelfde id worden gewist (test);
  - lengtegrenzen en geen onzichtbare tekens in de kern (test). Sleutelbosaanroepen draaien buiten de
    async-runtime;
  - een mislukte opruiming na een fout wordt gemeld, met een audit-event `credential.rollback`;
  - na een mislukte test kan het venster het net toegevoegde account weer verwijderen
    (`account_undo`, alleen dat account) en opnieuw beginnen.
- **Restrisico:**
  - het venster heeft geen bewijs dat er een mens bedient. Een proces van dezelfde gebruiker dat de
    app schoon start en via schermbesturing bedient, kan een account toevoegen (zie § 5.9);
  - de vrijgegeven, niet gewiste kopieën van het wachtwoord in het geheugen van de webview en van
    de IPC-laag zijn niet te voorkomen;
  - `content_protected` werkt alleen op Windows.
- **Gemeten met `--selftest-ui`:** het account wordt opgeslagen, het wachtwoord staat alleen in de
  (test)sleutelbos en niet in `config.toml`, en het verschijnt in het hoofdvenster. In beperkte
  modus wordt het venster geweigerd. Resultaat: 32/32 vertrouwd en 22/22 beperkt, op Windows en
  Linux.

## 10i. Account bewerken en verwijderen in de app (2026-12-03, op verzoek van de eigenaar)

- Het hoofdvenster toont per account een tandwiel ⚙ (alleen bij een schone start). Dat opent hetzelfde
  venster `account` in bewerkmodus: `open_account_window` met `account`. Rust onthoudt in
  `AppState.account_target` welk account dat is. Het accountvenster kan zelf nooit een ander account
  noemen: `account_update` en `account_remove` hebben geen id-parameter, en `AccountEditForm` heeft
  geen id-veld.
- Staat het venster al open voor iets anders (toevoegen of een ander account), dan weigert Rust met
  "Sluit het eerst"; niets wat de gebruiker typte gaat verloren. Gaat het venster dicht, dan vervallen
  `account_target` en `account_added`.
- `MailService::account_details` (alleen `may_approve`) geeft de instellingen zonder wachtwoord, met
  alleen of er een wachtwoord en een apart SMTP-wachtwoord is opgeslagen.
- `MailService::update_account` (alleen `may_approve`, onder hetzelfde slot als toevoegen):
  - leest `config.toml` vlak voor de wijziging opnieuw van schijf, en weigert een onleesbaar bestand;
  - de id verandert nooit. Lege velden volgen dezelfde standaarden als bij toevoegen;
  - behouden blijven: `folders`, `privacy_profile`, `enabled`, de Gmail-velden, en `ca_file` zolang
    de host van die server hetzelfde blijft (een vastgepinde CA hoort bij één server);
  - Gmail: alleen weergavenaam, naam en handtekening. Een ander adres of een wachtwoord wordt
    geweigerd;
  - een leeg wachtwoord betekent "ongewijzigd". Een nieuw wachtwoord gaat eerst naar de sleutelbos;
    mislukt daarna het opslaan van de configuratie, dan wordt het oude teruggezet (audit
    `credential.rollback`). Een ongeldige wijziging wordt geweigerd vóórdat er iets is opgeslagen
    (test);
  - verandert de mailbox (adres, IMAP-server, poort, beveiliging of gebruikersnaam), dan leegt
    `Store::reset_message_cache` de berichtencache en de synchronisatiestand van dat account, zodat
    UID's van de oude mailbox nooit als die van de nieuwe worden getoond. Concepten en voorstellen
    blijven staan. Een verzendvoorstel met het oude adres wordt bij uitvoeren geweigerd ("Afzender
    komt niet meer overeen met het account"); er gaat niets de deur uit (test);
  - na elke wijziging worden open providerverbindingen gesloten; audit `account.updated` noemt
    alleen de namen van de gewijzigde velden, nooit waarden.
- `MailService::remove_account` doet nu alles wat `mailpilot accounts remove` deed (die roept hem
  nu aan): configuratie, cache, concepten en open voorstellen weg, Gmail-toegang bij Google
  intrekken (resultaat wordt getoond), en alle geheimen uit de sleutelbos. Lukt dat laatste niet,
  dan zegt de foutmelding waar u ze zelf kunt verwijderen.
- Verwijderen vraagt in het venster een tweede klik met de naam en het adres van het account. De
  e-mail bij de provider wordt niet aangeraakt.
- Het hoofdvenster ruimt na een verwijdering of een nieuw adres zelf op: de lijst en de lezer van dat
  account verdwijnen en de mappen worden opnieuw opgehaald.
- **Gevonden en opgelost:** WebView2 negeert `window.close()` voor vensters die niet door een script
  zijn geopend. Daardoor deed *Sluiten* in het accountvenster niets, en sloot het
  goedkeuringsvenster zich na goedkeuren niet vanzelf. Het nieuwe commando `close_self` sluit alleen
  het aanroepende venster en is alleen toegestaan voor `account` en `approval` (test op de
  capabilities).
- **Na een onafhankelijke review (Fable) aangescherpt:**
  - de configuratie wordt pas ná de sleutelbosaanroepen (die op een ontgrendelvraag kunnen wachten)
    opnieuw gelezen en direct opgeslagen. Een instelling die intussen in een terminal is gewijzigd,
    blijft staan (test). Is het account zelf intussen gewijzigd of verwijderd, dan weigert
    `update_account` en zet het wachtwoord terug;
  - een aparte SMTP-gebruikersnaam (alleen via `config.toml` mogelijk) blijft staan, en de app meldt
    dat (test);
  - servernamen worden zonder hoofdlettergevoeligheid vergeleken. Een host met hoofdletters houdt
    zijn `ca_file` en telt niet als gewijzigd (test);
  - na het opslaan van de configuratie is verwijderen niet meer terug te draaien. De opruimstappen
    (cache, Google, sleutelbos) zijn daarom best effort en worden als waarschuwing gemeld in plaats
    van als fout; een mislukte opruiming krijgt een audit-event met uitkomst `failed`;
  - een nieuw wachtwoord dat door een fout niet is opgeslagen, wordt gemeld ("typ het opnieuw") in
    plaats van stil te vervallen;
  - het hoofdvenster herkent een andere mailbox aan een `mailbox_rev` (alleen een hash, geen
    servernaam). Het sluit dan een open bericht van dat account (geen sneltoetsen meer op een oud
    bericht) en haalt de mappen opnieuw op;
  - *Verbinding testen* weigert bij niet-opgeslagen wijzigingen, omdat de test de opgeslagen
    gegevens gebruikt;
  - `open_account_window` werkt alleen vanuit het hoofdvenster.
- **Restrisico:** tussen het opslaan van de configuratie en het laden ervan door de service zit geen
  transactie. Mislukt het herladen van een zojuist geschreven geldig bestand, dan wordt het
  wachtwoord teruggezet terwijl de nieuwe configuratie blijft staan. Dat vraagt een schijffout
  binnen milliseconden en is niet getest.
- **Gemeten met `--selftest-ui`:** toevoegen, sluiten, ⚙, de naam wijzigen, verwijderen met
  bevestiging, en het account verdwijnt uit het hoofdvenster. In beperkte modus is er geen ⚙ en
  weigert Rust. Resultaat op Windows: 44/44 vertrouwd en 25/25 beperkt. `--selftest` geslaagd.
  `cargo test --workspace`: 306 geslaagd op Windows en op WSL Ubuntu 24.04.

## 10h. Links openen na bevestiging (2026-11-30, beslissing D4)

- Rust haalt de links uit de getoonde platte tekst (`links.rs`; HTML-mail heeft de adressen daar
  als voetnoten door `html2text`). Alleen `http`/`https`, genormaliseerd door de `url`-crate,
  zonder dubbele, hoogstens 100 en hoogstens 2048 tekens. Spaties, aanhalingstekens, punthaken,
  besturingstekens, richtingsomkeringen (U+202A–U+202E, U+2066–U+2069) en onzichtbare tekens
  beëindigen een adres. Leestekens aan het eind van een zin horen er niet bij.
- Per link meldt Rust het echte domein (ASCII, dus `xn--…` bij een internationale naam) en vier
  waarschuwingen: tekst vóór `@`, IP-adres, internationale domeinnaam, geen `https`.
- `read_message` geeft de lijst mee en Rust onthoudt hem voor het geopende bericht
  (`AppState::open_links`). `open_link(id, index, url)` opent alleen een link die precies zo in die
  lijst staat; de pagina kan geen eigen adres laten openen (test, en in de UI-zelftest een
  vervalste aanroep). Alleen bij `Interface::Gui`; in beperkte modus geweigerd.
- De pagina toont de lijst met `textContent`, het domein vet. *Openen…* toont een bevestiging met
  het domein, het volledige adres en de waarschuwingen; *Annuleren* heeft de focus en Esc sluit.
  Zolang de bevestiging openstaat, werken andere sneltoetsen niet. In de mailtekst zelf is niets
  aanklikbaar.
- Openen: `open::that_detached` met `shellexecute-on-windows` (`ShellExecuteExW`, geen PowerShell
  of cmd); op Linux `xdg-open` met het adres als één argument. De browser laadt de pagina, niet
  MailPilot.
- **Gemeten met `--selftest-ui` (Windows 11 en WSL Ubuntu 24.04):** vertrouwd 39/39, waaronder: twee links met het echte
  domein en de waarschuwing bij `bank.example@verzamel.example`; geen `<a>` in het leesvenster; de
  bevestiging toont `verzamel.example`; de achtergrond is zolang inert; na *Annuleren* en na een te
  vroege klik is niets geopend, en na *Openen* precies die
  ene link (de zelftest legt vast in plaats van een browser te starten); een vervalste aanroep wordt
  door Rust geweigerd. Beperkt 24/24: de knop is uitgeschakeld en een directe aanroep wordt
  geweigerd. De echte browserstart is niet in de zelftest gemeten.
- **Restrisico:**
  - **bewust geaccepteerd (review 2026-11-30, bevinding 2):** de bevestiging bestaat alleen in de
    pagina. Een gecompromitteerd hoofdvenster kan `read_message` en `open_link` aanroepen en zo
    zonder bevestiging een link openen uit een willekeurig bericht dat het kan lezen; een aanvaller
    kan zo'n adres per mail sturen. Hetzelfde hoofdvenster kan al alles lezen en voorstellen doen;
    een eigen bevestiging in Rust vraagt een native dialoog (de dialoogplugin is uitgesloten). Het
    opent hooguit een webpagina in de browser, en verzenden of goedkeuren kan het daarmee niet;
  - een domein dat op een bekend domein lijkt zonder internationale tekens (`rnicrosoft.example`)
    wordt niet herkend;
  - een link in een HTML-mail waarvan de tekst een ander adres noemt dan de link zelf, wordt in de
    lijst niet als zodanig gemarkeerd (de phishingsignalen kijken daar al naar).

**Na een onafhankelijke review (2026-11-30, Fable):** geen kritieke bevindingen. Opgelost:
(1) het zoeken naar links is nu één lineaire doorloop met hoogstens 1000 kandidaten; vier
kwaadaardige invoeren van 2 MB (duizenden `)`, herhaald `http://`, bijna-treffers, ongeldige
adressen) kosten samen minder dan 0,1 s (test; vóór de fix naar schatting tot een uur);
(3) de bevestiging is echt modaal (`inert` op de achtergrond, focus terug na sluiten) en
*Openen in browser* werkt pas na 400 ms, zodat een dubbelklik niets opent (UI-zelftest);
(4) bij ingekorte tekst wordt het laatste woord, mogelijk een half adres, niet als link aangeboden
(test); (6) de datamap wordt genormaliseerd vóór de hash (test); (7) beperkte starts krijgen een
eigen identiteit (§ 5.6). (2) is bewust geaccepteerd (zie hierboven) en (5) staat bij § 5.6 en in
THREAT_MODEL D26.

## 11. Wat verandert in bestaande documenten en regels

- **CLAUDE.md (gedaan in fase 2b, met uitdrukkelijke toestemming van de eigenaar):** de regel
  over goedkeuren noemt nu ook `Interface::Gui`, onder de voorwaarden van § 5.2 en § 5.7.
- **SECURITY_ARCHITECTURE, THREAT_MODEL, ARCHITECTURE:** de app, T8–T10 en de restrisico's van
  § 5.9.
- **README:** "terminalclient met grafische app".

## 12. Beslissingen

De eigenaar vroeg om de beste keuze voor hem te maken, met als doel *"heel goed en makkelijk in
gebruik"*. Genomen op 2026-11-29:

| # | Beslissing |
|---|---|
| D1 | De app wordt de derde vertrouwde interface, **gefaseerd**: eerst alleen lezen en overzicht, goedkeuren in de app pas in fase 2b na spike en review. Formulering: *vergelijkbaar met het dashboard, met een breder automatiseringsoppervlak; geen grens tegen processen van dezelfde gebruiker* |
| D2 | Standaard platte tekst; "Toon opmaak" per bericht via het `mailview`-schema (fase 3) |
| D3 | Eén Windows-installatieprogramma met de app als onderdeel; voor Linux een apart `.deb` |
| D4 | Links: tonen (echt adres, domein vet) en kopiëren; "Openen in browser" pas in fase 3, met een bevestiging die het echte domein toont |
| D5 | Voorkant zonder Node/npm |
