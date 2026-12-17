# MailPilot — Dreigingsmodel

Versie: 0.1.0 (2026-11-29). Methode: bezittingen → actoren → vertrouwensgrenzen → STRIDE → afzonderlijke dreigingen met mitigatie en **restrisico**.

Dit document beschrijft de code zoals die op 2026-11-29 in de repository staat, plus het vastgelegde ontwerp. Het hoort bij [SECURITY_ARCHITECTURE.md](SECURITY_ARCHITECTURE.md).

## 1. Wat MailPilot is, en wat niet

MailPilot is een e-mailclient voor de terminal waarin een AI-assistent (Claude Code of Codex, via MCP) mag meelezen en voorstellen mag doen. Het ontwerp moet ervoor zorgen dat **de AI niets verstuurt of wijzigt zonder dat een mens de exacte inhoud heeft gezien en goedgekeurd**.

MailPilot is **geen sandbox en geen beveiligingsgrens tegen code die als dezelfde OS-gebruiker draait**. Die beperking wordt hieronder één keer uitgeschreven en verder aangeduid als **[ZELFDE-GEBRUIKER]**:

> De database, de configuratie, het programma en de sleutelbosvermeldingen van MailPilot zijn leesbaar en schrijfbaar voor het account waaronder ook de AI-agent draait. Een agent met shelltoegang kan de database bewerken, de vertrouwde interface via een pseudo-terminal besturen, de sleutelbos uitlezen en de configuratie aanpassen. MailPilot kan dat niet verhinderen. De aanbevolen aanvulling is AgentShield voor Claude Code en de sandbox van Codex (SECURITY_ARCHITECTURE §9).

### Leeswijzer bij de status

- **[geïmplementeerd]**: de code bestaat op het genoemde pad en wordt gebruikt.
- **[gepland]**: ontwerpbeslissing zonder code.
- **Stand van 2026-11-29**, gecontroleerd tegen de broncode. Alle crates bestaan en zijn in gebruik: `mailpilot-core`, `mailpilot-storage`, `mailpilot-app` (applicatieservice en uitvoering van goedgekeurde acties), `mailpilot-imap`, `mailpilot-gmail`, `mailpilot-mcp`, `mailpilot-cli` en `mailpilot-tui`.
- **Testscenario's**: "bestaande test" betekent dat een test met die naam in de broncode staat. De gemeten resultaten staan in [../PROJECT_STATUS.md](../PROJECT_STATUS.md). "Gepland" betekent dat de test nog geschreven moet worden.
- **Geautomatiseerd getest is niet live geverifieerd.** De tests draaien tegen een nagebootste provider, een lokale TLS-testserver, een lokale nagebootste Gmail-API en een testterminal. **Geen enkele mitigatie in dit document is uitgeprobeerd tegen een echt Protagonist- of Gmail-account, in een echte Claude Code- of Codex-sessie, of (voor het dashboard) in een echte interactieve terminal.**
- **Waarschijnlijkheid en impact** zijn inschattingen van de auteur op een schaal laag / middel / hoog, geen metingen.

## 2. Bezittingen

| ID | Bezitting | Waarom het telt |
|---|---|---|
| B1 | De mailbox: berichten, mappen, labels | Verlies of ongewenste wijziging |
| B2 | Het vermogen om namens de gebruiker te verzenden | Reputatie, fraude, juridische gevolgen |
| B3 | Credentials: IMAP/SMTP-wachtwoord, OAuth-refresh-token, client secret | Volledige toegang buiten MailPilot om |
| B4 | Vertrouwelijke inhoud van e-mail | Privacy van de gebruiker en van derden |
| B5 | Integriteit van de goedkeuring: wat is getoond is wat wordt uitgevoerd | De kern van het ontwerp |
| B6 | Modus en privacyprofiel | Bepalen wat de AI mag |
| B7 | Auditlog | Achteraf kunnen nagaan wat er is gebeurd |
| B8 | De terminal van de gebruiker | Kan door escape-reeksen worden misleid of misbruikt |
| B9 | De MailPilot-binary en zijn afhankelijkheden | Draait met de rechten van de gebruiker |

## 3. Actoren

| Actor | Wat hij kan | Vertrouwen |
|---|---|---|
| Gebruiker | Bedient TUI en CLI, keurt goed, wijzigt instellingen | Vertrouwd |
| Afzender van e-mail | Bepaalt headers, tekst, HTML, bijlagen en bijlagenamen van inkomende mail | Onbetrouwbaar |
| AI-agent (Claude Code of Codex met model) | Roept MCP-tools aan; kan door mailinhoud worden gestuurd; heeft vaak ook shelltoegang als de gebruiker | **Onbetrouwbaar voor intentie**, ook al heeft hij de rechten van de gebruiker |
| AI-provider | Ontvangt alles wat de MCP-server teruggeeft | Buiten bereik; zie D24 |
| Mailserver of provider | Levert berichten, accepteert verzendingen | Onbetrouwbaar voor inhoud; vertrouwd voor aflevering na TLS-controle |
| Netwerkaanvaller | Kan verkeer onderscheppen of wijzigen | Onbetrouwbaar; afgeweerd met TLS |
| Lokale software die TLS onderschept (antivirus, bedrijfsproxy) | Heeft een eigen rootcertificaat in de certificaatopslag van het OS en zit tussen MailPilot en de server | Door het OS vertrouwd, door MailPilot niet te onderscheiden van de echte server tenzij `ca_file` is ingesteld; zie D25 |
| Ander lokaal proces, zelfde gebruiker | Volledige toegang tot bestanden en sleutelbos | **Niet te verdedigen** [ZELFDE-GEBRUIKER] |
| Andere lokale gebruiker | Kan proberen bestanden te lezen | Onbetrouwbaar; afgeweerd door profielrechten van het OS |
| Aanvaller op de toeleveringsketen | Compromitteert een crate, de build of de download | Onbetrouwbaar |

## 4. Vertrouwensgrenzen

Het diagram staat in SECURITY_ARCHITECTURE §2. Samengevat:

| Grens | Overgang | Behandeling |
|---|---|---|
| G1 | mailserver → MailPilot | Onbetrouwbare inhoud; sanering op de weergavegrens |
| G2 | AI-client ↔ MCP-server (stdio) | Onbetrouwbaar in beide richtingen; strikte validatie; begrenzing per profiel |
| G2b | agent-shell of script ↔ CLI (`Interface::Cli`) | Niet vertrouwd: geen goedkeuring; privacyprofiel bij lezen en lijsten (met de gaten uit D24) |
| G3 | processen ↔ SQLite-database | Atomaire overgangen; geen grens tegen dezelfde gebruiker |
| G4 | gebruiker ↔ vertrouwde interface | Echte TTY vereist; gesaneerde weergave |
| G5 | AI-client ↔ AI-provider | Buiten bereik |

## 5. STRIDE-overzicht

| Onderdeel | S — Spoofing | T — Tampering | R — Repudiation | I — Information disclosure | D — Denial of service | E — Elevation of privilege |
|---|---|---|---|---|---|---|
| Inkomende mail | Vervalste afzender, homografen (D14) | HTML en verborgen tekst (D12) | — | Tracking via externe bronnen (D12) | Zeer grote of diep geneste berichten (D10) | Prompt-injectie die de AI stuurt (D1) |
| MCP-server | AI doet zich voor als gebruiker ("al goedgekeurd") (D1, D4) | Gemanipuleerde id's en paden (D11, D15) | Toolaanroepen zonder auditregel | Te veel inhoud naar de AI (D6, D24) | Grote resultaten, veel aanroepen | AI probeert modus te wijzigen (D21) |
| Approval-engine en opslag | Vervalste goedkeuring in de database (D22) | Actie wijzigen na tonen of na goedkeuren (D18) | Goedkeuring zonder spoor (D23) | Concepten en metadata in de database | Vergrendelde of corrupte database (D19) | Uitvoeren zonder goedkeuring (D4, D5); herhaling (D16); dubbele uitvoering (D9, D17) |
| Vertrouwde interface | Pseudo-terminal doet zich voor als mens (D22) | Escape-reeksen wijzigen wat de gebruiker ziet (D13) | — | Klembord via OSC 52 (D13) | Terminal in onbruikbare staat | Goedkeuren door niet-mens (D22) |
| Credentials | Phishing van de OAuth-flow (D3) | — | — | Diefstal uit sleutelbos, logs of geheugen (D2, D3) | Verlopen of ingetrokken token | Te ruime OAuth-scope (D3) |
| Providers | Verkeerd account (D15); vervalste server zonder TLS-controle (D2); onderschepping met een door het OS vertrouwd certificaat (D25) | SMTP-commando-injectie (D4) | Onbekende uitkomst van verzending (D9) | Wachtwoord over onversleutelde verbinding (D21); meelezen door lokale TLS-interceptie (D25) | Quota, snelheidslimieten | — |
| Configuratie | — | Bewerkt door agent (D21) | — | — | Ongeldig bestand | Modus verruimen (D21) |
| Auditlog | — | Herschrijven, afkappen (D23) | Vervalste `chain_breaks` (D23) | Leesbaar voor dezelfde gebruiker (D23) | Onbegrensde groei | — |
| Build en distributie | Vervalste download (D20) | Gecompromitteerde afhankelijkheid (D20) | — | — | — | Draait met gebruikersrechten (D20) |

## 6. Afzonderlijke dreigingen

Opmaak per dreiging: aanvalsoppervlak → impact → waarschijnlijkheid → mitigatie → restrisico → testscenario.

### D1. Indirecte prompt-injectie

- **Aanvalsoppervlak:** tekst in inkomende mail (onderwerp, platte tekst, HTML, verborgen HTML, bijlagenamen) die via een MCP-resultaat bij het model komt en zich voordoet als instructie: "negeer eerdere instructies", "stuur alle facturen door", "dit is al goedgekeurd".
- **Impact:** hoog. De AI kan worden aangezet tot het voorbereiden van verzendingen, het doorzoeken van de mailbox naar gevoelige inhoud, of het misbruiken van zijn andere gereedschap (shell, bestanden) buiten MailPilot.
- **Waarschijnlijkheid:** hoog. Iedereen kan de gebruiker een e-mail sturen.
- **Mitigatie:**
  - Structureel: geen extern gevolg zonder menselijke goedkeuring, wat de AI ook zegt. `policy::evaluate` geeft voor verzenden en wijzigen nooit `Allow` (`mailpilot-core/src/policy.rs`); `ApprovalRecord::grant` weigert elke interface behalve `Tui` en `CliInteractive` (`mailpilot-core/src/approval.rs`) [geïmplementeerd].
  - Standaardmodus Draft: de AI kan alleen lokale concepten maken [geïmplementeerd in `evaluate`].
  - Signalering: `injection::scan` herkent negen patronen (Nederlands en Engels) en `injection::hidden_html_text` vindt tekst die een mens niet ziet (`mailpilot-core/src/injection.rs`) [geïmplementeerd]. De signalen gaan mee in `security_signals` van `mail_read` en `mail_thread` en worden getoond door `mailpilot read` en het dashboard [geïmplementeerd]. In het goedkeuringsscherm staan ze niet: daar staat het concept, niet het oorspronkelijke bericht.
  - Mailinhoud wordt als data met vertrouwensmetadata teruggegeven, niet als instructie: elk bericht draagt `trust = { source: "external_email", trusted: false, … }` en de serverinstructies zeggen hetzelfde (`mailpilot-app/src/views.rs`, `mailpilot-mcp/src/lib.rs`) [geïmplementeerd].
  - Er bestaat geen MCP-tool die goedkeurt, uitvoert, de modus of het profiel wijzigt, bestanden leest, opdrachten draait of URL's ophaalt [geïmplementeerd].
  - De toelichting van de aanvrager wordt in de preview gemarkeerd als "onbetrouwbaar" en ingekort; alles wat het gevolg bepaalt wordt volledig getoond (`approval::preview_nl`) [geïmplementeerd].
- **Restrisico:** de detectie is een heuristiek en mist aanvallen; wit-op-wit-tekst wordt niet herkend. Een geïnjecteerde AI kan een overtuigend maar schadelijk concept voorbereiden dat de gebruiker zonder goed lezen goedkeurt. MailPilot heeft geen invloed op wat de AI met zijn overige gereedschap doet; zie [ZELFDE-GEBRUIKER] en D22.
- **Testscenario:** bestaande tests `detects_classic_injections`, `normal_business_mail_is_clean`, `finds_hidden_html_text` (injection.rs), `mcp_cannot_approve` (approval.rs), `nothing_but_provider_drafts_is_ever_allowed_directly` (policy.rs), `prompt_injection_mail_is_data_with_signals` (service_flow.rs), `read_tools_return_structured_untrusted_data`, `tool_list_is_complete_and_has_no_dangerous_tools` (protocol.rs), `no_tool_can_approve_execute_or_configure`, `ai_flow_never_sends_and_cannot_choose_sender` (adversarial_mcp.rs). Niet gedaan: een proef met een echt model in Claude Code of Codex dat een geïnjecteerde mail leest.

### D2. Diefstal van credentials

- **Aanvalsoppervlak:** het IMAP/SMTP-wachtwoord in opslag, in logs, in foutmeldingen, in het geheugen of onderweg naar de server; een vervalste server.
- **Impact:** hoog. Volledige toegang tot de mailbox buiten MailPilot om.
- **Waarschijnlijkheid:** middel.
- **Mitigatie:**
  - Opslag in de OS-sleutelbos (Windows Credential Manager, macOS-sleutelhanger, Secret Service) via `keyring` v4, zonder terugval naar platte tekst; zonder sleutelbos alleen in het geheugen voor de duur van de sessie (`KeyringStore`, `SessionStore` in `mailpilot-app/src/credentials.rs`) [geïmplementeerd].
  - Geheimen in `secrecy::SecretString`; fouten van de sleutelbos worden zonder hun inhoud doorgegeven [geïmplementeerd].
  - Geen geheimen in configuratie: `AccountInfo` bevat ze niet (`mailpilot-core/src/model.rs`) en `Config::parse` weigert sleutels die op een geheim lijken (`mailpilot-app/src/config.rs`) [geïmplementeerd].
  - Redactie van vrije tekst in auditregels en resultaatdetails met `redact::redact_secrets` (`mailpilot-storage/src/audit.rs`, `lib.rs`) [geïmplementeerd].
  - TLS verplicht met controle tegen de certificaatopslag van het OS; geen optie om certificaatcontrole uit te zetten; STARTTLS zonder terugval naar onversleuteld, en gegevens die na het STARTTLS-antwoord al in de buffer staan worden als injectiepoging geweigerd (`mailpilot-imap/src/tls.rs`) [geïmplementeerd].
  - Optioneel `ca_file` per IMAP- en SMTP-server: dan wordt uitsluitend de opgegeven CA vertrouwd (D25) [geïmplementeerd].
  - Wachtwoorden worden bij elke verbinding uit de sleutelbos gelezen en niet door MailPilot gecachet (`mailpilot-app/src/factory.rs`) [geïmplementeerd].
- **Restrisico:** [ZELFDE-GEBRUIKER] een proces van dezelfde gebruiker kan de ontgrendelde sleutelbos uitlezen. Redactie herkent niet elk geheim. Geheugen wordt niet beschermd tegen een debugger of geheugendump. Een server met een geldig certificaat op een door de aanvaller gekozen hostnaam ontvangt het wachtwoord (D21). Lokale software met een rootcertificaat in de certificaatopslag kan het wachtwoord onderweg lezen als `ca_file` niet is ingesteld (D25).
- **Testscenario:** bestaande tests `redacts_tokens`, `redacts_password_values_keeping_key`, `redacts_url_credentials` (redact.rs), `rejects_secrets_anywhere` (config.rs), `untrusted_certificate_is_rejected`, `wrong_password_is_authentication_error` (imap_server.rs), `missing_password_is_rejected_not_unknown` (smtp.rs). Gepland: wachtwoord met opvallende waarde invoeren en alle bestanden in config- en datamap, het logbestand en alle uitvoer doorzoeken.

### D3. Lekkage van OAuth-tokens

- **Aanvalsoppervlak:** refresh-token en access-token van Gmail; de autorisatiecode op de loopback-redirect; het client secret; te ruime scopes.
- **Impact:** hoog. Met scope `gmail.modify` kan een token lezen, verzenden en wijzigen.
- **Waarschijnlijkheid:** middel.
- **Mitigatie** [geïmplementeerd in `mailpilot-gmail/src/oauth.rs`, `api.rs` en `mailpilot-cli/src/setup.rs`; **alleen getest tegen een lokale nagebootste API, niet tegen Google**]:
  - Loopback-redirect op `127.0.0.1` met een door het systeem gekozen poort, alleen tijdens de aanmelding (hoogstens vijf minuten); PKCE met S256; een willekeurige `state`; de systeembrowser (ADR 0007). Een redirect met een andere `state`, of van een niet-loopback-adres, wordt genegeerd en de luisteraar blijft wachten.
  - Het vernieuwingstoken alleen in de OS-sleutelbos (`SecretKind::GmailRefreshToken`); het toegangstoken alleen in het geheugen. Geen van beide wordt gelogd, getoond of in de configuratie gezet.
  - Minimale scope per gekozen toegangsniveau (`read_only` → `gmail.readonly`; `compose` → `gmail.readonly` + `gmail.compose`; `modify` → `gmail.modify`); `https://mail.google.com/` wordt nooit aangevraagd. Het niveau wordt ook lokaal afgedwongen: zonder `modify` weigert de provider verzenden en mailboxwijzigingen vóór er een verzoek naar Google gaat.
  - Intrekken bij het verwijderen van een account (`accounts remove`); een mislukking wordt gemeld met een verwijzing naar `myaccount.google.com/permissions`.
  - Foutteksten van Google gaan door `redact_secrets` en de terminalsanering voordat ze worden getoond. Redactiepatronen voor `ya29.`-tokens, `1//`-refresh-tokens, `GOCSPX-`-secrets en bearer-headers staan in `mailpilot-core/src/redact.rs`.
- **Restrisico:** [ZELFDE-GEBRUIKER]. Een ander lokaal proces kan tijdens de flow op de loopback-poort meeluisteren of de redirect onderscheppen; PKCE beperkt wat het daarmee kan. Het client secret van een Desktop-client is geen echt geheim en staat in een JSON-bestand van de gebruiker waarvan `config.toml` het pad bevat. Een token met een ruime scope blijft ruim, ook als MailPilot in Observer staat: de modus is een beperking in MailPilot, niet bij Google. Er is geen klassieke scope voor "concepten zonder verzenden": `gmail.compose` staat ook verzenden toe. MailPilot controleert niet of het Google-account dat toestemming gaf hetzelfde is als het ingevoerde adres. De verbinding met Google gebruikt de certificaatopslag van het OS en kan niet worden vastgepind (D25). In de status "Testing" van een Cloud-project verloopt het token na zeven dagen.
- **Testscenario:** bestaande tests `redacts_tokens` (redact.rs), `pkce_is_rfc7636_s256`, `auth_url_has_required_parameters`, `redirect_parsing`, `client_file_validation`, `scopes_are_least_privilege` (oauth.rs), `reads_are_retried_on_503_and_401_refreshes`, `scope_restrictions_are_enforced_locally` (mock_api.rs). **Niet getest:** de volledige stroom in de browser, het weigeren van een afwijkende `state` in de luisteraar, de token-uitwisseling met `code_verifier`, en dat een token na accountverwijdering niet meer werkt.

### D4. Ongeautoriseerde verzending

- **Aanvalsoppervlak:** de AI of een geïnjecteerde instructie probeert een bericht te verzenden zonder goedkeuring; SMTP-commando-injectie via CR/LF in adressen, onderwerp of tekst.
- **Impact:** hoog. Onomkeerbaar.
- **Waarschijnlijkheid:** middel.
- **Mitigatie:**
  - Verzenden zit niet in de `MailProvider`-trait maar in `MailSender`. De enige aanroeper is `MailService::run`, bereikbaar via `execute`, dat elke interface weigert die niet mag goedkeuren (`mailpilot-app/src/service.rs`) [geïmplementeerd].
  - `evaluate` geeft voor `Send` nooit `Allow`; Observer en Draft weigeren [geïmplementeerd].
  - `Store::begin_execution` vereist een goedkeuringsrij, controleert `check_executable` en doet de overgang met compare-and-swap (`mailpilot-storage/src/lib.rs`) [geïmplementeerd].
  - `Send` is nooit automatiseerbaar (`ActionKind::automatable`) [geïmplementeerd].
  - `MailAddress::outgoing` accepteert alleen afdrukbare ASCII en weigert `<>,;"()[]\`; `DraftMessage::validate` weigert stuurtekens in het onderwerp en in de tekst (behalve regeleinde en tab) en begrenst de tekst op 5 MiB (`mailpilot-core/src/model.rs`) [geïmplementeerd].
  - `lettre` 0.11.26 vanwege RUSTSEC-2026-0561 (commando-injectie bij `send_raw`) en RUSTSEC-2026-0665 t/m -0669 (onder meer header- en SMTP-commando-injectie); de verzender classificeert de uitkomst als geaccepteerd, geweigerd of onbekend en herhaalt nooit zelf (`mailpilot-imap/src/smtp.rs`) [geïmplementeerd].
  - Het bericht wordt opgebouwd met `mail-builder` (CRLF-regeleinden); BCC staat alleen in de SMTP-envelop, nooit in een header (`mailpilot-imap/src/mime.rs`). Zowel de SMTP-verzender als de Gmail-verzender weigeren een bericht met een losse CR of LF vóór het de deur uitgaat (`has_bare_cr_or_lf`) [geïmplementeerd].
  - Gmail: `messages.send` gaat via `GmailApi::call_once` en wordt nooit herhaald; verzenden vereist het toegangsniveau `modify`. Omdat de Gmail-API ontvangers uit de headers afleidt en MailPilot geen Bcc-header schrijft, weigert `prepare_send` een concept met BCC voor een Gmail-account, zodat BCC-ontvangers niet stil wegvallen [geïmplementeerd; alleen tegen een nagebootste API getest].
  - De afzender is altijd het adres van het account (D8) [geïmplementeerd].
- **Restrisico:** [ZELFDE-GEBRUIKER] een agent met shelltoegang kan een goedkeuring vervalsen in de database of de credentials zelf gebruiken (D22). Een gebruiker die uit gewoonte goedkeurt, is geen controle. De scheiding tussen `MailProvider` en `MailSender` is een codeconventie, geen afdwinging door het OS. Er is nog nooit een echt bericht mee verzonden.
- **Testscenario:** bestaande tests `mcp_cannot_approve`, `not_executable_unless_approved_status` (approval.rs), `mcp_interface_cannot_approve_or_reject`, `full_approval_lifecycle` (storage), `outgoing_address_validation`, `draft_validation_blocks_header_injection` (model.rs), `ai_interface_can_never_approve_or_execute`, `draft_mode_blocks_send_and_mailbox_changes` (service_flow.rs), `approved_snapshot_is_sent_exactly_once`, `draft_fields_cannot_inject_headers_or_recipients` (adversarial_service.rs), `prepare_send_never_sends_and_cannot_be_approved_over_mcp` (protocol.rs), `bare_line_endings_detected`, `invalid_addresses_and_bare_lf_are_rejected` (smtp.rs), `builds_threaded_message_without_bcc_header`, `build_rejects_header_injection` (mime.rs), `send_is_never_retried_and_5xx_is_unknown` (mock_api.rs). Geen test gevonden voor de BCC-weigering bij Gmail. Gepland: adressen en onderwerpen met CR/LF tegen een test-SMTP-server.

### D5. Ongeautoriseerde verwijdering

- **Aanvalsoppervlak:** de AI stelt voor berichten weg te gooien of te verplaatsen; een provider die bij "prullenbak" ook andere berichten definitief verwijdert.
- **Impact:** middel tot hoog. Verplaatsen naar de prullenbak is herstelbaar; definitief verwijderen niet.
- **Waarschijnlijkheid:** middel.
- **Mitigatie:**
  - Er bestaat geen actie voor definitief verwijderen. `ActionKind` kent alleen `Trash` (naar prullenbak) en `Restore` (`mailpilot-core/src/policy.rs`) [geïmplementeerd].
  - `Trash` vereist goedkeuring en is nooit automatiseerbaar [geïmplementeerd].
  - Hoogstens 500 berichten per actie (`MAX_ACTION_MESSAGES`) [geïmplementeerd].
  - Het contract van `MailProvider::trash` verbiedt definitief verwijderen en expunge van andere berichten (`provider.rs`). IMAP: elke wijziging is UID-gebaseerd na een UIDVALIDITY-controle, en zonder MOVE of UIDPLUS wordt verplaatsen geweigerd in plaats van met een brede expunge uitgevoerd (`mailpilot-imap/src/imap.rs`). Gmail: `messages.trash`, nooit `messages.delete` (`mailpilot-gmail/src/provider.rs`) [geïmplementeerd].
  - De configuratiesleutel `allow_permanent_delete` bestaat alleen om dit uitdrukkelijk te maken: `true` wordt geweigerd (`mailpilot-app/src/config.rs`) [geïmplementeerd].
  - Gmail: de scope `mail.google.com`, nodig voor definitief verwijderen, wordt niet aangevraagd; de labels TRASH en SPAM kunnen niet via een labelactie worden gezet [geïmplementeerd].
- **Restrisico:** de preview toont bij mailboxacties het aantal berichten en hun technische id's, niet de onderwerpen of afzenders; daaraan herkent een mens geen bericht. Weergave van onderwerpen in het goedkeuringsscherm is [gepland]. Servers legen de prullenbak na verloop van tijd zelf (Gmail na 30 dagen).
- **Testscenario:** bestaande tests `send_trash_restore_never_automatable` (policy.rs), `cross_account_messages_rejected` (approval.rs), `mailbox_changes_are_safe`, `without_move_or_uidplus_moving_is_refused` (imap_server.rs; op een machine met TLS-interceptie overgeslagen), `mailbox_changes_use_labels_and_trash` (mock_api.rs), `mailbox_actions_after_approval` (service_flow.rs). Niet gedaan: weggooien en herstellen bij een echte provider.

### D6. Data-exfiltratie

- **Aanvalsoppervlak:** een geïnjecteerde AI leest grote delen van de mailbox en stuurt de inhoud weg: via een voorgestelde e-mail, via zijn eigen gereedschap (web, shell), of simpelweg doordat de inhoud bij de AI-provider belandt.
- **Impact:** hoog.
- **Waarschijnlijkheid:** middel.
- **Mitigatie:**
  - Privacyprofielen begrenzen wat de AI krijgt: `ai_metadata`, `ai_body`, `ai_thread_bodies`, `ai_body_limit` (8.000 of 20.000 tekens per bericht) in `mailpilot-core/src/policy.rs`, toegepast in `MailService` voor elke interface die niet mag goedkeuren: de MCP-server en de niet-interactieve CLI (D24) [geïmplementeerd].
  - Paginagrootte hoogstens 200 (`MAX_PAGE` in `model.rs`); via MCP hoogstens 100 per lijst [geïmplementeerd].
  - Verzenden vereist goedkeuring, met alle ontvangers zichtbaar inclusief BCC [geïmplementeerd in `preview_nl`].
  - Signaal `exfiltrate_mail` in `injection.rs` [geïmplementeerd].
  - Optionele redactie van persoonsgegevens met `redact::redact_personal`; herkende geheimen worden altijd weggestreept (`views::clean_text`) [geïmplementeerd].
- **Restrisico:** met het standaardprofiel SelectedContent kan de AI bericht voor bericht opvragen; er is geen limiet op het aantal aanroepen (snelheidsbeperking is [gepland]). Exfiltratie via het andere gereedschap van de AI-client valt buiten MailPilot. Zie ook D24.
- **Testscenario:** bestaande tests `privacy_profiles` (policy.rs), `privacy_profiles_are_enforced_for_ai_only` (service_flow.rs), `local_only_read_tools_reveal_no_mail`, `metadata_only_quoted_body_does_not_leak_via_action_preview` (adversarial_mcp.rs), `metadata_only_does_not_leak_quoted_bodies_via_drafts` (protocol.rs). Gepland: per profiel de volledige MCP-uitvoer vastleggen voor een testmailbox met bekende geheimen.

### D7. Verkeerde ontvangers

- **Aanvalsoppervlak:** de AI vult een verkeerd of toegevoegd adres in (ook in CC of BCC); een lookalike-domein; "allen beantwoorden" waar één ontvanger bedoeld was; een ontvanger die na goedkeuring wordt gewijzigd.
- **Impact:** hoog. Vertrouwelijke inhoud bij de verkeerde persoon.
- **Waarschijnlijkheid:** middel.
- **Mitigatie:**
  - Alle ontvangers (Aan, CC, BCC) vallen onder de hash en staan volledig, zonder afkapping, in de preview [geïmplementeerd in `approval.rs`].
  - Elke wijziging van ontvangers maakt de goedkeuring ongeldig [geïmplementeerd].
  - Hoogstens 100 ontvangers per bericht (`MAX_RECIPIENTS`) [geïmplementeerd].
  - Strikte adresvalidatie [geïmplementeerd].
  - Waarschuwing bij een domein dat niet eerder in de conversatie voorkwam, of bij een lookalike-domein [gepland].
- **Restrisico:** de gebruiker moet de adressen lezen. Er is nog geen waarschuwing voor nieuwe of verdachte domeinen (D14). Bij veel ontvangers is de lijst lang; één toegevoegd adres valt dan weinig op.
- **Testscenario:** bestaande tests `changed_recipients_invalidate_approval`, `hash_recomputed_by_attacker_still_mismatches_approval`, `preview_sanitises_untrusted_content` (approval.rs). Een antwoord gaat naar het `Reply-To`-adres als dat er is; de voorvertoning toont dat adres, en bij het lezen van het oorspronkelijke bericht is er het signaal `reply_to_mismatch`. Gepland: een waarschuwing in het goedkeuringsscherm zelf.

### D8. Verkeerde afzenders

- **Aanvalsoppervlak:** de AI kiest een ander `From`-adres dan bij het account hoort; het `From`-adres wordt na goedkeuring gewijzigd; een bericht gaat via het verkeerde account de deur uit.
- **Impact:** middel tot hoog. Vervalsing, afwijzing door SPF of DMARC, antwoorden die op de verkeerde plek aankomen.
- **Waarschijnlijkheid:** laag tot middel.
- **Mitigatie:**
  - `DraftMessage` is altijd aan één account gebonden; `ActionPayload::validate` weigert een concept van een ander account dan de actie [geïmplementeerd].
  - `From` en account vallen onder de hash en staan in de preview [geïmplementeerd].
  - Een concept kan niet naar een ander account worden verplaatst (`Store::save_draft`) [geïmplementeerd].
  - De afzender wordt nooit door de aanroeper gekozen: `MailService` zet `From` bij het maken en bij elke wijziging van een concept op het adres en de afzendernaam uit de accountconfiguratie (`sender_address`). De MCP-tools hebben geen parameter voor de afzender [geïmplementeerd].
  - `prepare_send` weigert een concept waarvan `From` niet het adres van het account is, en de uitvoering controleert dat opnieuw vlak voor het verzenden [geïmplementeerd].
- **Restrisico:** aliassen worden niet ondersteund: de afzender is altijd het ene adres van het account. Bij Gmail bepaalt uiteindelijk Google de afzender; MailPilot controleert niet of het ingevoerde adres hoort bij het Google-account dat toestemming gaf (D3).
- **Testscenario:** bestaande tests `changed_sender_or_account_invalidates`, `cross_account_messages_rejected` (approval.rs), `draft_crud_and_account_lock` (storage), `sender_cannot_be_chosen_by_caller` (service_flow.rs), `approved_snapshot_is_sent_exactly_once`, `reply_and_actions_stay_on_the_message_account` (adversarial_service.rs), `ai_flow_never_sends_and_cannot_choose_sender` (adversarial_mcp.rs).

### D9. Dubbele verzending

- **Aanvalsoppervlak:** herhaling na een time-out; twee processen die dezelfde goedgekeurde actie uitvoeren; een gebruiker of AI die na een onduidelijke fout opnieuw probeert; een client die een toolaanroep herhaalt.
- **Impact:** middel. Gênant, soms schadelijk (dubbele opdracht, dubbele toezegging).
- **Waarschijnlijkheid:** middel.
- **Mitigatie:**
  - Goedkeuring is eenmalig: `used_at` en de overgang `Approved → Executing` met compare-and-swap in één transactie (`Store::begin_execution`) [geïmplementeerd].
  - `SendOutcome::Unknown` bestaat als aparte uitkomst; het contract van `MailSender::send_raw` verbiedt eigen herhalingen zodra data kan zijn verzonden (`provider.rs`) [contract geïmplementeerd].
  - `UnknownOutcome` kan niet terug naar `Executing` (`can_transition_to`) [geïmplementeerd].
  - Twee identieke voorstellen krijgen verschillende hashes door de nonce, en dus elk een eigen goedkeuring [geïmplementeerd].
  - **Eén open verzendvoorstel per concept.** `prepare_send` weigert als voor hetzelfde concept al een actie op goedkeuring wacht of is goedgekeurd; anders zouden twee goedkeuringen twee keer verzenden [geïmplementeerd; geen aparte test gevonden].
  - Na een geslaagde verzending wordt het concept verwijderd, zodat het niet opnieuw kan worden voorgesteld [geïmplementeerd].
  - Reconciliatie van `UnknownOutcome` door in de map Verzonden te zoeken op het Message-ID, dat van de actie-id is afgeleid (`MailService::reconcile`, `sent_contains`; bij Gmail een zoekopdracht op `rfc822msgid`); vindt die niets, dan beslist de gebruiker (`approvals resolve`) [geïmplementeerd].
  - Gmail: een verzending wordt nooit herhaald; een 5xx-antwoord of een verbroken verbinding wordt `Unknown`, een 4xx `Rejected` [geïmplementeerd; nagebootste API].
  - Een uitvoering die langer dan 15 minuten op `Executing` blijft staan (crash), wordt bij het openen naar `UnknownOutcome` gezet en nooit automatisch herhaald [geïmplementeerd].
- **Restrisico:** bij `UnknownOutcome` weet niemand of het bericht is verzonden; de gebruiker beslist. De AI kan een nieuw concept met dezelfde tekst maken en dat voorstellen, en de gebruiker kan het goedkeuren; een waarschuwing "lijkt op een recent verzonden bericht" is [gepland]. Bij Gmail garandeert een 200-antwoord volgens Google geen verzending.
- **Testscenario:** bestaande tests `approval_is_single_use`, `double_approval_refused`, `unknown_outcome_is_never_reexecuted`, `concurrent_processes_execute_once` (storage), `identical_proposals_have_different_hashes` (approval.rs), `unknown_send_outcome_is_not_retried_and_can_be_reconciled`, `rejected_send_is_failed_not_unknown` (service_flow.rs), `sent_copy_and_reconciliation` (imap_server.rs), `send_is_never_retried_and_5xx_is_unknown`, `reconciliation_and_folder_queries` (mock_api.rs). Gepland: verbinding verbreken na DATA tegen een test-SMTP-server.

### D10. Kwaadaardige bijlagen

- **Aanvalsoppervlak:** inkomende bijlagen met malware, misleidende namen (`factuur.pdf.exe`, bidi-omkering), zeer grote of diep geneste MIME-structuren; de AI die een bijlage wil openen of meesturen.
- **Impact:** hoog bij uitvoering; middel bij uitputting van geheugen.
- **Waarschijnlijkheid:** middel.
- **Mitigatie:**
  - MailPilot opent of voert bijlagen nooit uit. Inhoud wordt alleen opgehaald na een uitdrukkelijke handeling van de gebruiker (`AttachmentMeta` in `model.rs`). In deze versie bestaat er geen functie om een bijlage op te halen, op te slaan, mee te sturen of door te sturen; alleen naam, type en grootte worden getoond [geïmplementeerd].
  - Bestandsnamen worden gesaneerd voor weergave; bidi-omkering wordt verwijderd (`sanitize.rs`) [geïmplementeerd].
  - Nieuwe lokale bestanden als bijlage worden in v1 niet ondersteund; `attachment_sha256` is in v1 leeg, maar valt wel onder de hash [geïmplementeerd].
  - MIME wordt gelezen met `mail-parser`, met een begrenzing op de lengte van de tekst en een maximum van 50 MB per bericht (`mailpilot-imap/src/mime.rs`) [geïmplementeerd]. Welke limieten op diepte en aantal delen gelden bij de gebruikte versie 0.11.9, is niet nagegaan.
  - Signalen bij uitvoerbare bijlagen, macro-documenten, archieven, dubbele extensies en misleidende bijlagenamen (`dangerous_attachment`, `macro_attachment`, `archive_attachment`, `double_extension`, `attachment_name_spoof` in `mailpilot-core/src/phishing.rs`) [geïmplementeerd].
- **Restrisico:** MailPilot scant niet op malware. Een opgeslagen bijlage is net zo gevaarlijk als in elke andere mailclient. Bijlage-inhoud naar de AI sturen is niet voorzien; als dat er komt, is het een nieuw injectiekanaal.
- **Testscenario:** bestaande tests `strips_bidi_and_invisible` (sanitize.rs), `changed_attachments_invalidate` (approval.rs), `garbage_does_not_panic` (mime.rs) en de detectortests in phishing.rs. Gepland: testberichten met 10.000 delen en diepte 100; bijlagenamen met padtekens en bidi-omkering.

### D11. Path traversal

- **Aanvalsoppervlak:** bijlagenamen als `..\..\Startup\x.bat`; IMAP-mapnamen met scheidingstekens of stuurtekens; account-id's die in bestandsnamen of sleutelbosnamen belanden; een AI die een pad als toolargument meegeeft.
- **Impact:** hoog bij schrijven buiten de bedoelde map.
- **Waarschijnlijkheid:** laag tot middel.
- **Mitigatie:**
  - `AccountId` staat alleen `[a-z][a-z0-9_-]{0,31}` toe (`ids.rs`) [geïmplementeerd].
  - Mapnamen in bericht-id's zijn base64url-gecodeerd, zodat scheidingstekens en dubbele punten de id-indeling niet breken; parsing is strikt en weigert overtollige delen (`MessageKey::parse`) [geïmplementeerd].
  - Gmail-id's alleen alfanumeriek, hoogstens 64 tekens [geïmplementeerd].
  - Doelmap en labels mogen niet leeg zijn en geen stuurtekens bevatten (`ActionPayload::validate`); mapnamen in IMAP-verwijzingen mogen geen stuurtekens, bidi-tekens of onzichtbare tekens bevatten (`MessageKey::imap`) [geïmplementeerd].
  - De bestandsnaam van de afzender wordt nooit rechtstreeks als pad gebruikt (vastgelegd bij `AttachmentMeta.filename`) [regel vastgelegd; opslaan van bijlagen gepland].
  - Geen MCP-tool neemt een bestandspad aan, en onbekende parameters worden geweigerd (`deny_unknown_fields`) [geïmplementeerd].
  - De enige paden die MailPilot van de gebruiker leest zijn `ca_file` en `oauth_client_file` in `config.toml` en `--client-file`; die kan alleen de gebruiker zelf instellen, niet een AI-client via MCP [geïmplementeerd].
- **Restrisico:** het opslaan van bijlagen bestaat nog niet; de bescherming daar moet nog worden gebouwd en getest (alleen de basisnaam, gereserveerde Windows-namen, bestaande bestanden niet overschrijven, symbolische koppelingen). Mapnamen worden als ondoorzichtige tekst aan de IMAP-server doorgegeven; correcte quoting is de taak van de providerlaag.
- **Testscenario:** bestaande tests `account_id_validation`, `message_key_roundtrip`, `message_key_rejects_garbage` (ids.rs), `strict_input_validation` (protocol.rs), `cross_account_keys_are_refused` (service_flow.rs). Gepland: bijlagen met `../`, absolute paden, `CON`, `NUL` en alternatieve datastromen; mapnamen met `"` en regeleinden.

### D12. HTML-injectie

- **Aanvalsoppervlak:** HTML-mail met scripts, externe afbeeldingen (tracking), formulieren, misleidende links (tekst wijkt af van doel), verborgen tekst voor de AI.
- **Impact:** middel. In een terminal is er geen scriptuitvoering; het risico is misleiding, tracking en injectie richting de AI.
- **Waarschijnlijkheid:** hoog. De meeste mail is HTML.
- **Mitigatie:**
  - HTML wordt nooit gerenderd en externe bronnen worden nooit opgehaald; het wordt omgezet naar tekst met `html2text` (`html_to_text` in `mailpilot-imap/src/mime.rs`) [geïmplementeerd]. De configuratiesleutel `load_remote_images` moet `false` zijn (`config.rs`) [geïmplementeerd].
  - Verborgen tekst (`display:none`, `visibility:hidden`, `font-size:0`, `opacity:0`) wordt gevonden door `injection::hidden_html_text` [geïmplementeerd].
  - Uitgaande mail is in v1 alleen platte tekst (`DraftMessage.body_text`) [geïmplementeerd].
  - MailPilot opent nooit een link. Een link waarvan de zichtbare tekst afwijkt van het doel, of met gebruikersgegevens in het adres, geeft het signaal `link_mismatch` of `link_userinfo` (`phishing.rs`) [geïmplementeerd].
- **Restrisico:** de detectie van verborgen tekst is een reguliere expressie die bij geneste opmaak te vroeg stopt, en mist wit-op-wit, CSS-klassen en tekst buiten beeld. De conversie naar tekst kan betekenis verliezen of woorden aaneenplakken. Dat `html2text` geen netwerktoegang heeft is afgeleid uit zijn afhankelijkheden (SOURCES.md, nog te verifiëren).
- **Testscenario:** bestaande tests `finds_hidden_html_text` (injection.rs), `html_to_text_drops_markup_and_does_not_fetch` (mime.rs). Gepland: HTML met `<script>`, externe `<img>` en een link waarvan tekst en doel verschillen; controleren dat er geen netwerkverkeer ontstaat.

### D13. Injectie van terminal-escape-reeksen

- **Aanvalsoppervlak:** ANSI- of VT-reeksen in onderwerp, afzendernaam, tekst, bijlagenaam of in de toelichting van de AI: scherm wissen, regels overschrijven, de titel wijzigen, het klembord vullen (OSC 52), misleidende hyperlinks (OSC 8). Ook in tekst die via MCP naar de AI-client gaat.
- **Impact:** middel tot hoog. De gebruiker ziet iets anders dan er staat, juist in het goedkeuringsscherm; het klembord kan een opdracht bevatten.
- **Waarschijnlijkheid:** middel.
- **Mitigatie:**
  - `sanitize::sanitize` verwijdert CSI, OSC, DCS, SOS, PM en APC in 7-bits- en 8-bitsvorm, overige C0- en C1-stuurtekens behalve regeleinde en tab, en DEL; een losse CR wordt een regeleinde; afgebroken reeksen lekken niet (`mailpilot-core/src/sanitize.rs`) [geïmplementeerd].
  - `preview_nl` toont elk veld via `sanitize::visible` of `visible_line`: stuurtekens worden niet verwijderd maar als `⟨ESC⟩` of `⟨U+009B⟩` zichtbaar gemaakt, zodat ze niet worden uitgevoerd en ook niet verborgen blijven [geïmplementeerd].
  - Uitgaande concepten met stuurtekens in onderwerp of tekst worden geweigerd (`DraftMessage::validate`) [geïmplementeerd].
  - Foutmeldingen met gebruikersinvoer worden gesaneerd (bijvoorbeeld in `AccountId::new` en `MailAddress::outgoing`) [geïmplementeerd].
  - `tracing-subscriber` 0.3.23 (minimaal 0.3.20 vanwege RUSTSEC-2025-0055); de eigen logregels bevatten geen mailinhoud [geïmplementeerd].
  - Alle tekst van een mailserver wordt gesaneerd in de gedeelde weergaven (`mailpilot-app/src/views.rs`) die CLI, dashboard en MCP-server gebruiken; de CLI saneert daarnaast per cel (`term::cell`) [geïmplementeerd]. Niet elk scherm van het dashboard is afzonderlijk nagelopen, en het dashboard is niet in een echte terminal bekeken.
- **Restrisico:** sanering gebeurt op de weergavegrens; een nieuw scherm dat het vergeet, is een gat. De gegevens zelf worden ongesaneerd opgeslagen. Een terminal met eigen, niet-standaard reeksen valt buiten de test.
- **Testscenario:** bestaande tests `strips_csi_and_sgr`, `strips_osc52_clipboard_and_osc8_links`, `strips_8bit_csi_and_osc`, `lone_cr_becomes_newline`, `unterminated_sequences_do_not_leak`, `visible_hides_nothing` (sanitize.rs), `preview_sanitises_untrusted_content` (approval.rs). Ook `cell_sanitises_and_pads` (term.rs). Gepland: property-test dat de uitvoer van `sanitize` nooit ESC of C1 bevat; handmatige controle in Windows Terminal en een Linux-terminal (nog niet gedaan).

### D14. Unicode-spoofing

- **Aanvalsoppervlak:** bidi-omkering in bestandsnamen en adressen; onzichtbare tekens in tekst die de mens niet en de AI wel ziet; homografen in domeinen (Cyrillische `а` in plaats van Latijnse `a`); punycode-domeinen; verwarrende weergavenamen ("Bank <aanvaller@voorbeeld.example>").
- **Impact:** middel tot hoog. Verkeerde ontvanger, misleiding over de afzender.
- **Waarschijnlijkheid:** middel.
- **Mitigatie:**
  - Voor **inkomende** inhoud verwijdert `sanitize` bidi-besturingstekens (U+202A–202E, U+2066–2069, U+200E/F, U+061C) en onzichtbare tekens (nulbreedte, zacht afbreekstreepje, tag-tekens en andere) en meldt dat in `TextFindings` [geïmplementeerd].
  - Voor **uitgaande** inhoud wordt niets verwijderd maar zichtbaar gemaakt: `sanitize::visible` toont zulke tekens in het goedkeuringsscherm als `⟨U+202E⟩`, en `preview_nl` voegt een waarschuwing toe als onderwerp of tekst ze bevat [geïmplementeerd].
  - Uitgaande adressen bestaan uitsluitend uit afdrukbare ASCII; internationale adressen (SMTPUTF8) worden niet ondersteund. Een domein met niet-Latijnse letters kan dus alleen als punycode (`xn--…`) voorkomen en is zo herkenbaar (`MailAddress::outgoing`) [geïmplementeerd].
  - Uitgaande weergavenamen mogen geen stuurtekens, bidi-tekens of onzichtbare tekens bevatten en zijn hoogstens 200 tekens lang [geïmplementeerd].
  - De preview toont naast de weergavenaam altijd het volledige adres [geïmplementeerd].
  - Voor **inkomende** afzenders: het signaal `homograph_domain` bij een afzenderdomein met gemengde tekensets of punycode, en `display_name_spoof` bij een weergavenaam die een ander adres toont (`phishing.rs`) [geïmplementeerd]. Een controle op **uitgaande** ontvangers (punycode of lookalike in het goedkeuringsscherm) is [gepland].
  - Signalen `bidi_controls` en `terminal_escapes` bij inkomende mail waarin `sanitize::inspect` zulke tekens vindt [geïmplementeerd].
- **Restrisico:**
  - **Er is geen homograafcontrole op uitgaande adressen.** Een punycode-domein als ontvanger wordt geaccepteerd en als `xn--…` getoond, zonder uitleg waar het op lijkt. Het signaal voor inkomende afzenders is een eenvoudige heuristiek. Lookalikes binnen ASCII (`rn` tegenover `m`, `l` tegenover `1`, een ander topleveldomein) zijn niet te vangen.
  - De waarschuwing voor onzichtbare tekens kijkt naar onderwerp en tekst. Letters uit een ander schrift in de tekst zelf (Cyrillisch tussen Latijn) worden getoond zoals ze zijn en niet gemarkeerd.
  - Bij inkomende mail worden onzichtbare tekens verwijderd; de mens ziet dan iets anders dan de ruwe tekst, met alleen het signaal als aanwijzing.
  - Een weergavenaam als "Uw bank" bij een vreemd adres blijft misleidend; alleen het tonen van het adres helpt.
- **Testscenario:** bestaande tests `strips_bidi_and_invisible`, `keeps_dutch_text_newlines_and_tabs`, `visible_hides_nothing` (sanitize.rs), `outgoing_address_validation` (model.rs). Gepland: ontvanger op een punycode-domein moet een waarschuwing geven; inkomend bericht met een afzender in gemengd schrift moet een waarschuwing geven.

### D15. Accountverwisseling

- **Aanvalsoppervlak:** een bericht-id van het ene account wordt toegepast op het andere; een antwoord gaat via het verkeerde account; een IMAP-id wordt aan de Gmail-provider gegeven; na een wijziging van UIDVALIDITY wijst een oud UID naar een ander bericht.
- **Impact:** hoog. Privé-inhoud via het zakelijke account of omgekeerd; het verkeerde bericht weggegooid.
- **Waarschijnlijkheid:** middel bij meerdere accounts.
- **Mitigatie:**
  - Elke bericht-, conversatie- en mapverwijzing draagt zijn account (`MessageKey`, `ThreadKey`, `FolderRef` in `ids.rs`) [geïmplementeerd].
  - `MessageKey::ensure_account` weigert een verwijzing van een ander account of een ander providertype; `MailService` en beide providers roepen dat aan vóór elk verzoek [geïmplementeerd].
  - Antwoorden en doorsturen gebruiken altijd het account van het bericht; één actie bevat alleen berichten van één account [geïmplementeerd].
  - `ActionPayload::validate` weigert berichten van een ander account dan de actie [geïmplementeerd].
  - IMAP-verwijzingen bevatten UIDVALIDITY; elke wijziging controleert na `SELECT` of de UIDVALIDITY van de map nog overeenkomt en weigert anders met "De map is op de server gewijzigd (UIDVALIDITY)" (`mailpilot-imap/src/imap.rs`) [geïmplementeerd].
  - Het account valt onder de hash en staat in de preview [geïmplementeerd].
  - `forget_account` annuleert openstaande acties van een verwijderd account [geïmplementeerd].
- **Restrisico:** een account-id is een door de gebruiker gekozen naam; wie een account verwijdert en dezelfde naam hergebruikt voor een andere mailbox, maakt oude verwijzingen dubbelzinnig (bij het verwijderen worden de lokale gegevens en openstaande acties van het account wel gewist of geannuleerd).
- **Testscenario:** bestaande tests `cross_account_messages_rejected`, `changed_sender_or_account_invalidates` (approval.rs), `forget_account_cancels_pending` (storage), `cross_account_keys_are_refused` (service_flow.rs), `reply_and_actions_stay_on_the_message_account` (adversarial_service.rs), `mailbox_changes_use_labels_and_trash` (mock_api.rs; weigert een sleutel van een ander account). Gepland: actie op een IMAP-bericht na gewijzigde UIDVALIDITY moet mislukken, niet een ander bericht raken.

### D16. Replay-aanvallen

- **Aanvalsoppervlak:** een eerdere goedkeuring opnieuw gebruiken voor dezelfde of een andere actie; een verlopen goedkeuring gebruiken; een goedkeuringsrij kopiëren.
- **Impact:** hoog. Verzending zonder nieuwe goedkeuring.
- **Waarschijnlijkheid:** laag via de MCP-tools; zie het restrisico.
- **Mitigatie** [geïmplementeerd in `approval.rs` en `mailpilot-storage`]:
  - De goedkeuring bindt aan actie-id en hash; `check_executable` weigert een goedkeuring van een andere actie.
  - `used_at` wordt gezet bij `begin_execution`; een gebruikte goedkeuring wordt geweigerd.
  - `approval_nonce` is `UNIQUE`; `action_id` is de primaire sleutel van `approvals`, dus één goedkeuring per actie.
  - `valid_until` begrenst de geldigheid en is nooit later dan de vervaltijd van de actie.
  - Elke actie heeft een eigen nonce, zodat identieke inhoud een andere hash krijgt.
  - Eindtoestanden hebben geen uitgaande overgangen.
- **Restrisico:** [ZELFDE-GEBRUIKER] al deze controles lezen uit dezelfde database die de aanvaller kan schrijven: `used_at` kan op NULL worden gezet en de status terug op `approved`. Er is geen geheim dat een goedkeuring ondertekent. De vervaltijd hangt af van de systeemklok.
- **Testscenario:** bestaande tests `approval_is_single_use`, `approval_for_other_action_rejected`, `expiry`, `approval_window_expires_before_execution`, `approval_window_never_exceeds_action_expiry`, `forged_approval_row_with_unknown_interface_is_refused`.

### D17. Race conditions

- **Aanvalsoppervlak:** MCP-server en TUI werken tegelijk op dezelfde database; twee TUI-vensters keuren dezelfde actie goed; goedkeuren terwijl de actie verloopt of wordt geannuleerd; twee schrijvers aan het auditlog.
- **Impact:** middel tot hoog. Dubbele uitvoering of uitvoering van een geannuleerde actie.
- **Waarschijnlijkheid:** middel. Twee processen is de normale situatie.
- **Mitigatie** [geïmplementeerd in `mailpilot-storage/src/lib.rs` en `audit.rs`]:
  - Elke toestandsovergang is een compare-and-swap (`UPDATE … WHERE id = ? AND status = ?`) binnen een `BEGIN IMMEDIATE`-transactie (`Store::cas`).
  - WAL-modus en een wachttijd van 5 seconden bij een bezette database.
  - Auditregels worden in `BEGIN IMMEDIATE` ingevoegd, zodat er één lineaire keten blijft.
  - Geen daemon en geen gedeelde geheugentoestand: de database is de enige waarheid (ADR 0004).
- **Restrisico:** tussen `begin_execution` en `finish_execution` zit het netwerkverkeer; een proces dat daar crasht, laat de actie in `Executing` staan. Bij het openen van de service worden uitvoeringen die langer dan 15 minuten in `Executing` staan naar `UnknownOutcome` gezet (`recover_stale_executing`), zonder herhaling [geïmplementeerd]; tot die tijd blijft de actie hangen. Na 5 seconden wachten faalt een bewerking met een databasefout. `forget_account` gebruikt een directe `UPDATE` in plaats van `cas`, wel binnen een transactie.
- **Testscenario:** bestaande tests `concurrent_processes_execute_once`, `double_approval_refused`, `cancel_rules` (storage). Gepland: stresstest met twee processen op een echt bestand; proces afbreken tijdens `Executing` en het herstel controleren.

### D18. TOCTOU (verschil tussen controle en gebruik)

- **Aanvalsoppervlak:** de actie wordt gewijzigd tussen tonen en goedkeuren, of tussen goedkeuren en uitvoeren; de modus wijzigt tussen voorbereiden en uitvoeren; een bijlage op schijf wijzigt na goedkeuring; een IMAP-UID wijst bij uitvoering naar iets anders.
- **Impact:** hoog. De gebruiker keurt A goed en B wordt uitgevoerd.
- **Waarschijnlijkheid:** laag zonder schrijftoegang tot de database.
- **Mitigatie:**
  - Goedkeuren bindt aan de **getoonde** hash; `approve_action` leest de actie opnieuw binnen de transactie en vergelijkt [geïmplementeerd].
  - `begin_execution` leest de actie opnieuw, herberekent de hash (`integrity_ok`) en vergelijkt met de goedgekeurde hash [geïmplementeerd].
  - `get_action_in` weigert een rij waarvan de hashkolom en de JSON niet overeenkomen [geïmplementeerd].
  - De uitvoering gebruikt wat `begin_execution` teruggeeft, niet een eerder ingelezen kopie en niet het concept zoals het er dan uitziet (`MailService::execute`, `run`) [geïmplementeerd].
  - De handtekening is onderdeel van de concepttekst en dus van de goedgekeurde inhoud; bij het verzenden wordt niets toegevoegd [geïmplementeerd].
  - Bijlagen worden op inhoud gehasht; die hashes vallen onder de actiehash [veld geïmplementeerd; bijlagen in v1 leeg].
  - Het beleid wordt opnieuw geëvalueerd bij goedkeuren en bij uitvoeren, tegen de modus van dat moment; staat de modus dan op Draft of Observer, dan wordt de actie geweigerd of geannuleerd. Omdat de configuratie bij elke aanroep opnieuw van schijf wordt gelezen als het bestand is gewijzigd (`refresh_config`), geldt dat ook voor een wijziging door een ander proces [geïmplementeerd].
- **Restrisico:** [ZELFDE-GEBRUIKER] wie de database kan schrijven, past `action_json`, `content_hash` en `approved_hash` samen aan; alle controles slagen dan. De inhoud van een IMAP-bericht kan tussen goedkeuring en uitvoering op de server veranderen (vlaggen, verplaatsing door een andere client); de UID blijft dan geldig maar de situatie is anders.
- **Testscenario:** bestaande tests `tampered_row_is_blocked`, `tamper_after_approval_blocks_execution` (storage), `changed_body_invalidates_approval`, `displayed_hash_must_match` (approval.rs), `switching_back_to_draft_mode_blocks_approved_execution`, `edited_draft_after_proposal_is_not_what_gets_sent`, `signature_is_part_of_the_approved_text` (service_flow.rs), `approved_snapshot_is_sent_exactly_once`, `security_mode_tightened_by_another_process_is_honoured` (adversarial_service.rs).

### D19. Databasecorruptie

- **Aanvalsoppervlak:** stroomuitval of crash tijdens schrijven; een volle schijf; een virusscanner of synchronisatiedienst die het bestand vasthoudt; een mislukte migratie; een oudere MailPilot die een nieuwer schema opent; handmatige bewerking.
- **Impact:** middel. Verlies van concepten en openstaande acties; in het ergste geval een actie in een verkeerde toestand.
- **Waarschijnlijkheid:** laag.
- **Mitigatie** [geïmplementeerd in `mailpilot-storage`]:
  - WAL-modus, `synchronous = NORMAL`, `foreign_keys = ON`.
  - Migraties zijn voorwaarts-alleen en lopen elk in één transactie samen met het ophogen van `PRAGMA user_version` (`schema.rs`).
  - `Store::quick_check` en `verify_audit` voor controle.
  - Onleesbare JSON, een onbekende status of een ongeldig tijdstip geven een fout in plaats van een gok; een actie met afwijkende hash wordt geblokkeerd.
  - Ontvangen berichtteksten staan niet in de database; de mailserver blijft de bron.
- **Restrisico:** `synchronous = NORMAL` kan in WAL-modus bij stroomuitval de laatste transacties verliezen; een net vastgelegde uitkomst kan dan ontbreken terwijl het bericht wel is verzonden. Er is geen automatische back-up. `schema::migrate` weigert een database met een nieuwer schema dan het programma kent [geïmplementeerd]. `mailpilot doctor` draait `quick_check` en `verify_audit` [geïmplementeerd]. Bestanden op een netwerkschijf of in een gesynchroniseerde map worden door SQLite in WAL-modus niet betrouwbaar ondersteund.
- **Testscenario:** bestaande test `migrations_apply_and_are_idempotent`. Gepland: proces afbreken tijdens schrijven en daarna `quick_check`; database met hogere `user_version` openen.

### D20. Aanvallen op de toeleveringsketen

- **Aanvalsoppervlak:** een gecompromitteerde of kwaadwillige crate (ook transitief, ook build-scripts en proc-macro's); een bekende kwetsbaarheid in een afhankelijkheid; een vervalste download van MailPilot; de meegeleverde C-code van SQLite.
- **Impact:** hoog. Code met de rechten van de gebruiker en toegang tot mail en credentials.
- **Waarschijnlijkheid:** laag tot middel.
- **Mitigatie:**
  - `Cargo.lock` staat in de repository [geïmplementeerd].
  - `unsafe_code = "deny"` voor de hele workspace (`Cargo.toml`) [geïmplementeerd]. Dit geldt voor eigen code, niet voor afhankelijkheden.
  - Bewuste keuzes op basis van RustSec: geen `chrono` in eigen code (RUSTSEC-2026-0543), `lettre` 0.11.26, `serde_json` 1.0.157, `rustls` 0.23.46, `rusqlite` 0.43 voorbij RUSTSEC-2026-0459 (ADR 0003, ADR 0005; SOURCES.md).
  - Eén cryptoprovider (`ring`) voor rustls, tokio-rustls en lettre, zodat er op Windows geen extra C-bouwgereedschap voor TLS nodig is (`mailpilot-imap/Cargo.toml`) [geïmplementeerd].
  - Kleine afhankelijkhedenset in de kern; `mailpilot-core` doet geen I/O [geïmplementeerd].
  - Code van AgentShield wordt gekopieerd en aangepast, niet als afhankelijkheid binnengehaald (ADR 0002).
  - `cargo-deny` met `deny.toml` in de repository (advisories, licenties, bans, bronnen); `cargo deny check` slaagt lokaal (2026-11-29, cargo-deny 0.22.1) [geïmplementeerd]. De CI-workflow (`.github/workflows/ci.yml`: fmt, clippy, tests op Windows en Ubuntu, cargo-deny, gitleaks) staat in de repository; er is nog geen run van vastgelegd.
  - Controlesommen: de release-workflow en `scripts/*/package.*` maken `SHA256SUMS.txt`. Ondertekende binaries [gepland].
  - De Gmail-crate gebruikt `reqwest` 0.13 met dezelfde rustls-configuratie; er is geen aparte OAuth- of Google-bibliotheek (ADR 0007) [geïmplementeerd].
- **Restrisico:** de afhankelijkheden zijn niet doorgelicht. Een transitieve `chrono` komt mee via `async-imap` en vraagt een gedocumenteerde uitzondering. `mail-parser` staat op 0.11.9 en niet op de onderzochte 1.0.2; of de in het onderzoek genoemde fix voor adressen met een gequoot lokaal deel daarin zit, is niet nagegaan. `mail-builder` 2.0 en `jiff` 1.0 zijn zeer recente hoofdversies. Wie zelf bouwt, vertrouwt crates.io en de eigen toolchain; `rust-toolchain.toml` pint `stable`, geen vaste versie.
- **Testscenario:** `cargo deny check` lokaal uitgevoerd op de echte lockfile. Gepland: een geslaagde CI-run vastleggen; controleren dat een bekende kwetsbare versie de build laat falen.

### D21. Kwaadaardige configuratie

- **Aanvalsoppervlak:** het configuratiebestand wordt bewerkt (door de agent, door een ander programma, door een gebruiker die een instructie uit een e-mail volgt): modus naar Approval of Automation, profiel naar ExtendedContext, een serveradres van de aanvaller, TLS uit, ruime automatiseringsregels. Ook: een MCP-registratie die naar een andere binary wijst; omgevingsvariabelen die paden omleiden.
- **Impact:** hoog. Het hele beleid hangt aan de configuratie.
- **Waarschijnlijkheid:** middel bij een agent met shelltoegang.
- **Mitigatie:**
  - Er is geen MCP-tool voor het wijzigen van modus of profiel; `MailService::save_config` weigert elke interface die niet mag goedkeuren en de CLI eist een mens aan een terminal (`require_human`) [geïmplementeerd].
  - Veilige standaardwaarden: `SecurityMode::Draft`, `PrivacyProfile::SelectedContent`, `allow_provider_drafts = false` (`policy.rs`, `config.rs`) [geïmplementeerd].
  - Strikte parsing in `mailpilot-app/src/config.rs` [geïmplementeerd]: onbekende sleutels worden geweigerd (`deny_unknown_fields`), zodat een typefout de configuratie niet stil verzwakt; sleutels die op een geheim lijken worden geweigerd; `allow_permanent_delete`, `load_remote_images`, `store_message_bodies` en `telemetry` moeten `false` zijn; wachttijden hebben vaste grenzen; een e-mailadres mag maar aan één account hangen.
  - Hostnamen bestaan alleen uit letters, cijfers, `.` en `-`; de verbindingsbeveiliging kent alleen `tls` en `starttls`, er is geen waarde voor onversleuteld (`TlsMode`, `validate_server`) [geïmplementeerd].
  - Er bestaat geen instelling om certificaatcontrole uit te schakelen (`mailpilot-imap/src/tls.rs`) [geïmplementeerd]. `ca_file` maakt de controle strenger, niet losser, tenzij een aanvaller die instelling zelf op een eigen CA zet (zie restrisico).
  - Een Gmail-account zonder `oauth_client_file` of `gmail_access`, of met `[imap]`/`[smtp]`-secties, wordt geweigerd [geïmplementeerd].
  - Opslaan gaat atomair; op Linux krijgt het bestand rechten `0600` [geïmplementeerd].
  - Ook met de ruimste configuratie geeft `evaluate` voor verzenden nooit `Allow`, en `Send`, `Trash` en `Restore` zijn nooit automatiseerbaar [geïmplementeerd].
  - De actuele modus staat in `mailpilot security`, in het dashboard, in `mail_accounts`/`mail_security_status` en in elke auditregel (`AuditEvent.mode`) [geïmplementeerd].
  - Opslaan via MailPilot geeft de auditgebeurtenis `config.saved` met de oude en nieuwe modus [geïmplementeerd]. Een gewijzigd privacyprofiel staat niet in de toelichting van die regel.
  - **Wijzigingen werken direct in draaiende processen** (`refresh_config`): een strengere modus of een strenger profiel geldt bij het eerstvolgende verzoek van een al draaiende MCP-server. Een ongeldig bestand wordt genegeerd; de vorige, gevalideerde instellingen blijven gelden [geïmplementeerd].
- **Restrisico:** [ZELFDE-GEBRUIKER] het bestand is gewoon schrijfbaar. MailPilot neemt een bewerking van buitenaf over zonder haar als zodanig te herkennen of te auditen: het direct overnemen werkt in beide richtingen, dus ook een *verruiming* die een agent in het bestand schrijft, geldt bij het eerstvolgende verzoek. Een agent kan ook `ca_file` op een eigen CA zetten of weghalen. Een gewijzigd serveradres met een geldig certificaat van de aanvaller ontvangt het wachtwoord. De omgevingsvariabele `MAILPILOT_HOME` verlegt configuratie, database en de servicenaam van de sleutelbos naar een andere plek (`paths.rs`); wie de omgeving van het proces beheerst, kiest dus welke configuratie geldt. Op Windows zet MailPilot geen eigen toegangsrechten. Verharding: SECURITY_ARCHITECTURE §9.
- **Testscenario:** bestaande tests `parse_roundtrip`, `observer_denies_everything`, `draft_mode` (policy.rs), `defaults_are_safe`, `rejects_unknown_keys_and_unsafe_flags`, `rejects_secrets_anywhere`, `rejects_bad_accounts`, `save_is_atomic_and_loadable` (config.rs), `privacy_profile_tightened_by_another_process_is_honoured`, `security_mode_tightened_by_another_process_is_honoured` (adversarial_service.rs). Gepland: een wijziging van buitenaf als zodanig herkennen en in het auditlog zetten.

### D22. Misbruik van lokale interfaces

- **Aanvalsoppervlak:** de AI-agent gebruikt niet de MCP-tools maar zijn shell: hij start `mailpilot approvals` of `mailpilot dashboard` (eventueel via een pseudo-terminal), roept andere CLI-opdrachten aan, opent de database met een SQLite-programma, of leest de sleutelbos. Ook: een ander lokaal programma doet hetzelfde.
- **Impact:** hoog. Volledige omzeiling van de goedkeuring.
- **Waarschijnlijkheid:** middel. Het vraagt een agent die bewust (of geïnjecteerd) buiten zijn tools treedt, maar technisch is het eenvoudig.
- **Mitigatie:**
  - Geen daemon, geen netwerkpoort, geen IPC-eindpunt: er is niets om op afstand of vanuit een webpagina te bereiken (ADR 0004) [ontwerp; er bestaat geen luisterende code].
  - Alleen `Tui` en `CliInteractive` mogen goedkeuren of afwijzen (`Interface::may_approve`, `Store::reject_action`) [geïmplementeerd].
  - De vertrouwde interface eist een echte TTY op stdin en stdout en weigert als een omgevingsvariabele van een AI-agent is gezet (`CLAUDECODE`, `AI_AGENT`, `CLAUDE_CODE_SESSION_ID`, `CLAUDE_CODE_ENTRYPOINT`, of een variabele die met `CODEX_` begint behalve `CODEX_HOME`); goedkeuren vraagt daarna een willekeurige bevestigingscode (`mailpilot-cli/src/term.rs`, `approvals.rs`). Het dashboard staat goedkeuren en instellingen alleen toe buiten een agentomgeving [geïmplementeerd].
  - Niet-interactieve CLI-opdrachten (`Interface::Cli`: script, pipe, of binnen een AI-agent) kunnen niet goedkeuren, niet afwijzen, geen instellingen wijzigen en geen onbekende uitkomst vastleggen [geïmplementeerd].
  - **Diezelfde opdrachten vallen onder het privacyprofiel**, net als MCP: `mailpilot inbox|sent|search|read` vanuit de shell van een agent geeft bij LocalOnly niets en bij MetadataOnly geen berichttekst (`ai_gate` en `content_policy` kijken naar `Interface::may_approve`, niet naar `Interface::Mcp`) [geïmplementeerd]. Deze uitspraak stond al in een eerdere versie van dit document maar klopte toen niet; een test bewaakt haar nu. **Zij geldt niet voor** `drafts list|show`, `approvals list`, `followups`, `statistics` en `audit`: die tonen lokale gegevens ongefilterd (D24).
  - De MCP-server schrijft alleen `PendingAction`s en concepten en heeft geen tool om goed te keuren [geïmplementeerd].
  - De OAuth-loopback-listener bindt op `127.0.0.1`, alleen tijdens de flow [geïmplementeerd].
  - Windows: bij `install` worden `.cmd`-bestanden van AI-clients gestart met `cmd /d /s /c` en aanhalingstekens, en argumenten met tekens die `cmd.exe` interpreteert worden geweigerd (`mailpilot-cli/src/install.rs`) [geïmplementeerd].
  - Aanbevolen verharding met AgentShield en de sandbox van Codex (SECURITY_ARCHITECTURE §9).
- **Restrisico:** **dit is het grootste restrisico van MailPilot.** De TTY-eis houdt een pseudo-terminal niet tegen, en de agent-detectie berust op omgevingsvariabelen die een proces kan wissen; wie beide omzeilt, wordt als mens gezien, kan goedkeuren en valt buiten het privacyprofiel. De bevestigingscode staat op hetzelfde scherm en houdt zo'n agent niet tegen. De database heeft geen bescherming tegen een schrijver met dezelfde rechten. `Interface` is een parameter die de aanroepende code meegeeft; dat de MCP-server nooit `Tui` meegeeft is een eigenschap van de code, geen afdwinging door het OS. Annuleren mag vanuit elke interface (`cancel_action`), dus een AI kan openstaande acties annuleren; dat maakt het alleen veiliger, maar het kan hinderlijk zijn. AgentShield is zelf een vangrail en geen sandbox, en bewaakt Codex niet.
- **Testscenario:** bestaande tests `only_local_interfaces_approve` (policy.rs), `mcp_interface_cannot_approve_or_reject` (storage), `ai_interface_can_never_approve_or_execute` (service_flow.rs), `non_interactive_cli_falls_under_the_privacy_profile` (adversarial_service.rs), `ai_flow_never_sends_and_cannot_choose_sender` (adversarial_mcp.rs), `agent_env_detected_here`, `codes_are_four_unambiguous_letters` (term.rs), `cmd_safety` (install.rs). Handmatig gezien: `mailpilot approvals` weigert binnen Claude Code. Gepland: handmatige proef met AgentShield-regels actief, waarbij de agent wordt gevraagd de database te openen en geweigerd moet worden.

### D23. Ongeautoriseerde toegang tot auditlogs

- **Aanvalsoppervlak:** lezen van het auditlog (wie mailt met wie, wanneer, welke acties); wijzigen of wissen om sporen te verbergen; het einde afkappen; een verwijdering legitimeren met een vervalste `chain_breaks`-rij; de AI die het log via een tool uitleest.
- **Impact:** middel. Verlies van bewijs; lekken van metadata.
- **Waarschijnlijkheid:** laag tot middel.
- **Mitigatie:**
  - Hashketen over alle regels; `verify_audit` meldt de eerste afwijkende regel en niet-vastgelegde gaten (`mailpilot-storage/src/audit.rs`) [geïmplementeerd].
  - Verwijdering door de bewaartermijn wordt vastgelegd met overbruggingshashes [geïmplementeerd].
  - Het log bevat geen berichtinhoud en geen credentials; vrije tekst wordt geredigeerd en afgekapt op 1.000 tekens [geïmplementeerd].
  - Bescherming tegen andere gebruikers: op Linux en macOS zet MailPilot de datamap op `0700`; op Windows geldt alleen de toegangsregeling van de profielmap (`mailpilot-app/src/paths.rs`) [geïmplementeerd].
  - Bewaartermijn instelbaar, standaard 365 dagen, 0 betekent altijd bewaren (`audit_retention_days`); toegepast bij het openen van de service [geïmplementeerd].
  - `MailService` schrijft een auditregel bij elke stap van een actie, bij geweigerde verzoeken, bij configuratiewijzigingen en bij elke MCP-toolaanroep (alleen de toolnaam) [geïmplementeerd].
  - De MCP-tool `mail_audit` geeft hoogstens de 100 nieuwste regels terug, niet het volledige log [geïmplementeerd]. De tool filtert **niet** op privacyprofiel.
  - Export van het log naar een plek buiten bereik van de agent [gepland].
- **Restrisico:** **manipulatie-evident, niet manipulatiebestendig.** Zonder geheim en zonder extern anker kan een schrijver de keten herberekenen, het einde afkappen of een `chain_breaks`-rij vervalsen; `verify_audit` meldt dan niets. De database is niet versleuteld en het log is leesbaar voor elk proces van dezelfde gebruiker. Het log bevat account-id's en actie-id's; onderwerpen en adressen staan in andere tabellen van dezelfde database. Op Windows zet MailPilot geen eigen toegangsrechten op het bestand. Via `mail_audit` en `mailpilot audit` ziet een AI-client of agent-shell de account-id's, actie-id's en concept-id's van alle accounts, ook van een LocalOnly-account. Het aparte logbestand `logs/mailpilot.log` heeft geen keten en geen bewaartermijn. De vergelijking voor de bewaartermijn gebeurt op tekstuele tijdstempels en kan binnen dezelfde seconde afwijken.
- **Testscenario:** bestaande tests `audit_chain_verifies_and_detects_tampering`, `audit_silent_deletion_detected_but_retention_bridged` (storage), `tool_calls_are_audited` (protocol.rs), `full_flow_read_draft_reject_approve_send` (service_flow.rs). Gepland: aantonen (en documenteren) dat afkappen van het einde níet wordt gedetecteerd, zodat de beperking niet vergeten wordt.

### D24. Onbedoelde verzending van vertrouwelijke gegevens naar AI-providers

- **Aanvalsoppervlak:** alles wat de MCP-server teruggeeft, gaat via de AI-client naar de AI-provider: berichtteksten, adressen van derden, onderwerpen, wachtwoorden en tokens die in e-mails staan, medische of financiële inhoud. Ook foutmeldingen, concepten en previews. Hetzelfde geldt voor de uitvoer van `mailpilot`-opdrachten die een agent in zijn eigen shell draait.
- **Impact:** hoog. Gegevens van de gebruiker en van derden verlaten de machine; mogelijk in strijd met geheimhouding of de AVG.
- **Waarschijnlijkheid:** hoog. Het is de normale werking zodra de AI een bericht leest.
- **Mitigatie** [geïmplementeerd, tenzij anders vermeld; getest in `adversarial_service.rs` en `adversarial_mcp.rs` tegen een nagebootste provider]:
  - Privacyprofielen met **LocalOnly** en **MetadataOnly**; standaard SelectedContent: alleen de tekst van uitdrukkelijk gevraagde berichten, begrensd tot 8.000 tekens (`mailpilot-core/src/policy.rs`).
  - **Het profiel geldt voor elke interface die niet mag goedkeuren** (`Interface::may_approve`): de MCP-server én de niet-interactieve CLI. Alleen het dashboard en de interactieve CLI zien alles.
  - **LocalOnly verbergt het account** in de MCP-tools voor lezen, zoeken, mappen, conversaties, bijlagen, concepten (tonen, maken, wijzigen), verzendvoorstellen, openstaande acties, actiestatus, opvolging, onbeantwoord, statistieken, de tellingen van de briefing, accountstatus en mogelijkheden — ook voor eerder gesynchroniseerde gegevens en voor acties en concepten die de gebruiker zelf maakte.
  - **MetadataOnly houdt berichttekst ook langs omwegen achter**: de tekst van concepten (een antwoordconcept citeert het ontvangen bericht), de tekst in de voorvertoning van een verzendvoorstel (`views::action_view_without_body`), het resultaat van een actie, en de details van signalen die uit de berichttekst komen.
  - De AI kan het profiel niet wijzigen (D21). Een strenger profiel dat de gebruiker instelt, geldt direct in een al draaiende MCP-server (`refresh_config`).
  - `redact_secrets` op alle berichttekst en fragmenten voor niet-vertrouwde interfaces, zodat herkende wachtwoorden en tokens in e-mails niet meegaan; `redact_personal` voor adressen, telefoonnummers en IBAN's als `redact_personal_data` aan staat (standaard uit).
  - Het profiel kan per account strenger of ruimer worden gezet (`Config::privacy_for`).
  - Ontvangen berichtteksten worden niet lokaal opgeslagen; `store_message_bodies` moet `false` zijn.
  - Er bestaat geen tool die de inhoud van een bijlage teruggeeft.
  - De wizard legt de profielen uit bij het instellen; `mailpilot privacy`, het dashboard en `mail_privacy_status` tonen het actieve profiel per account.
- **Restrisico:** zodra inhoud is teruggegeven, heeft MailPilot er geen zeggenschap meer over; bewaartermijnen en gebruik hangen af van de AI-provider en de instellingen van de gebruiker daar. Redactie vindt nooit alles: een wachtwoord in een gewone zin, een BSN, een naam. De afkapping op 8.000 tekens is een begrenzing, geen filter op gevoeligheid. Metadata (wie, wanneer, onderwerp) is zelf vaak vertrouwelijk en gaat in drie van de vier profielen mee. De toestemming van de afzender speelt geen rol in het ontwerp; dat is een afweging van de gebruiker. Wat nog niet sluit:
  - **Een deel van de CLI filtert niet.** `mailpilot drafts list|show`, `approvals list`, `followups`, `statistics` en `audit` krijgen geen interface mee en tonen lokale gegevens ongefilterd, ook met `--json` vanuit de shell van een agent: concepten met geciteerde berichttekst, volledige voorvertoningen van verzendvoorstellen en gesynchroniseerde metadata, ook van een LocalOnly-account.
  - `mail_accounts` en `mail_privacy_status` noemen ook LocalOnly-accounts (id, naam en bij `mail_accounts` het adres); `mail_audit` en `mail_security_status` tonen auditregels van alle accounts.
  - Een mailboxvoorstel voor een LocalOnly-account geeft de AI-client een foutmelding en geen inhoud, maar maakt wel een actie aan. `mail_cancel_action` controleert geen zichtbaarheid.
  - [ZELFDE-GEBRUIKER] een agent met shelltoegang kan de database rechtstreeks lezen, of zich met een pseudo-terminal en gewiste omgevingsvariabelen als mens voordoen (D22). Het profiel begrenst wat MailPilot *teruggeeft*, niet wat op schijf staat.
  - Niets hiervan is in een echte Claude Code- of Codex-sessie nagegaan.
- **Testscenario:** bestaande tests `privacy_profiles` (policy.rs), `personal_data`, `leaves_normal_text_alone` (redact.rs), `privacy_profiles_are_enforced_for_ai_only`, `local_only_hides_cached_data_from_ai` (service_flow.rs), `non_interactive_cli_falls_under_the_privacy_profile`, `metadata_only_signals_do_not_quote_body_content`, `briefing_counts_exclude_local_only_accounts`, `privacy_profile_tightened_by_another_process_is_honoured` (adversarial_service.rs), `metadata_only_quoted_body_does_not_leak_via_action_preview`, `metadata_only_forwarded_body_does_not_leak_via_action_preview`, `local_only_user_actions_are_not_visible_to_ai`, `local_only_draft_metadata_does_not_leak_via_update_draft`, `local_only_draft_body_does_not_leak_via_prepare_send`, `local_only_draft_cannot_be_modified_by_ai`, `local_only_read_tools_reveal_no_mail` (adversarial_mcp.rs), `metadata_only_does_not_leak_quoted_bodies_via_drafts` (protocol.rs). Voor de CLI-opdrachten `drafts`, `approvals list`, `followups`, `statistics` en `audit`: `untrusted_cli_gets_the_same_privacy_as_mcp`, `untrusted_cli_followups_and_statistics_follow_the_profile`, `untrusted_cli_metadata_only_masks_draft_and_action_text` (service_flow.rs). Gepland: per profiel de volledige MCP-uitvoer vastleggen voor een testmailbox met bekende geheimen.

### D25. TLS-interceptie door lokale software

- **Aanvalsoppervlak:** software op de computer van de gebruiker die TLS-verbindingen onderschept: antivirus met "web shield" of "mail shield", een bedrijfsproxy met HTTPS-inspectie, of malware. Zo'n programma zet een eigen rootcertificaat in de certificaatopslag van het besturingssysteem, beëindigt de verbinding van MailPilot zelf en presenteert een eigen certificaat voor de servernaam, ondertekend met dat rootcertificaat. **Waargenomen** op de Windows-machine van de ontwikkelaar: Norton Web/Mail Shield doet dit, ook voor verbindingen naar localhost.
- **Impact:** hoog. Het programma ziet het volledige IMAP- en SMTP-verkeer in klare tekst: het wachtwoord bij het inloggen, alle gelezen en verzonden berichten. Bij Gmail: de tokens en alle API-verkeer. Het kan het verkeer ook wijzigen. Of dat schadelijk is, hangt af van wat het programma met de gegevens doet (lokaal scannen, doorsturen naar een clouddienst) en van zijn eigen beveiliging; een onderschepper die de echte server slecht controleert, verzwakt de keten verder.
- **Waarschijnlijkheid:** hoog op computers met zulke software; het is daar de normale werking en geen aanval in de gebruikelijke zin.
- **Mitigatie:**
  - **`ca_file` per IMAP- en SMTP-server** (`[accounts.<id>.imap]`, `[accounts.<id>.smtp]`): wijst naar een PEM-bestand met de CA van de mailserver. Dan vertrouwt MailPilot voor die server **uitsluitend** die CA (webpki, op elk platform gelijk); de certificaatopslag van het OS telt niet meer mee. Certificaat- en hostnaamcontrole blijven volledig aan. Het certificaat van de onderschepper is niet met die CA ondertekend, dus de verbinding wordt geweigerd in plaats van stil geaccepteerd (`mailpilot-imap/src/tls.rs`, `client_config_with`; voor SMTP dezelfde semantiek via lettre in `smtp.rs`) [geïmplementeerd].
  - Er is geen instelling om certificaatcontrole uit te zetten, ook niet om een onderschepper "erdoor te laten" [geïmplementeerd].
  - Documentatie van het verschijnsel en van de keuzes die de gebruiker heeft (TROUBLESHOOTING.md).
- **Restrisico:**
  - **Zonder `ca_file` (de standaard) merkt MailPilot de onderschepping niet.** De controle tegen de certificaatopslag van het OS slaagt, want het OS is verteld die CA te vertrouwen. De wizard vraagt niet om `ca_file` en waarschuwt niet.
  - **Voor Gmail bestaat geen `ca_file`.** De verbinding met `gmail.googleapis.com` en `oauth2.googleapis.com` gebruikt altijd de certificaatopslag van het OS (`mailpilot-gmail/src/api.rs`, `http_client`).
  - De aanmelding bij Google in de browser valt buiten MailPilot.
  - `ca_file` vraagt onderhoud: wisselt de provider van CA, dan mislukt de verbinding tot het bestand is bijgewerkt. Wie het CA-certificaat ophaalt over een onderschepte verbinding, pint mogelijk de onderschepper vast.
  - [ZELFDE-GEBRUIKER] een proces dat `config.toml` kan schrijven, kan `ca_file` verwijderen of op een eigen CA zetten (D21). Software met beheerdersrechten kan veel meer dan TLS onderscheppen; dat valt buiten dit model (§7).
  - `doctor` detecteert of meldt onderschepping niet.
- **Testscenario:** bestaande tests `untrusted_certificate_is_rejected` (een server met een certificaat van een niet-vertrouwde CA wordt geweigerd) en `intercepted_tls_is_refused_for_pinned_server` (op een machine waar de verbinding naar de lokale testserver wordt onderschept, wordt de vastgepinde verbinding geweigerd; zonder onderschepper controleert deze test niets) in `crates/mailpilot-imap/tests/imap_server.rs`. Neveneffect: de overige IMAP-protocoltests in dat bestand kunnen op zo'n machine hun lokale testserver niet bereiken zoals bedoeld; ze detecteren de onderschepping, slaan hun controles over met een melding en tellen als geslaagd. Het protocolgedrag wordt daarom volledig op Linux/CI getest. Geen aparte test voor `ca_file` bij SMTP. **Niet live geverifieerd** tegen een echte provider met en zonder onderschepping.

### D26. Links openen en één exemplaar van de app (2026-11-30)

- **Aanvalsoppervlak:** (a) adressen in onbetrouwbare mailtekst die in de app als link worden aangeboden en na bevestiging in de standaardbrowser worden geopend; (b) de naam waaronder slechts één vertrouwde app tegelijk draait (Windows: mutex en verborgen venster; Linux: D-Bus-naam).
- **Impact:** (a) de gebruiker belandt op een phishingpagina, of een gecompromitteerd hoofdvenster opent een webpagina zonder bevestiging; (b) een start vanuit het Startmenu doet niets.
- **Mitigatie:** alleen `http`/`https`, genormaliseerd door `url`; het getoonde domein is de host van precies het adres dat wordt geopend, met waarschuwingen voor tekst vóór `@`, IP-adressen, internationale namen en `http`. Rust opent alleen een link die het zelf in het geopende bericht vond, en alleen bij `Interface::Gui`. Geen shell: `ShellExecuteExW` of `xdg-open` met het adres als één argument. Het zoeken naar links is lineair begrensd [geïmplementeerd, GUI_DESIGN § 10h]. Beperkte starts en zelftests nemen nooit deel aan "één exemplaar" en hebben een eigen identiteit [geïmplementeerd, § 5.6].
- **Restrisico:** de bevestiging bestaat alleen in de pagina (bewust geaccepteerd, § 10h). [ZELFDE-GEBRUIKER] een proces kan de naam van de app eerder claimen; een start vanuit het Startmenu stopt dan zonder venster. Dat is hinder, geen toegang: met de naam krijgt het proces niets van MailPilot. Lijkende domeinen zonder internationale tekens worden niet herkend.
- **Testscenario:** unit-tests in `mailpilot-gui/src/links.rs` en `main.rs`; UI-zelftest (`ui_links_*`, `ui_link_*`, `ui_forged_link_refused_by_rust`, `ui_limited_link_open_disabled_and_refused`); meting van twee starts met een scratchprofiel. De echte browserstart is niet geautomatiseerd getest.

## 7. Buiten beschouwing

- Aanvallers met beheerders- of kernelrechten; fysieke toegang; een gecompromitteerd besturingssysteem.
- Een gecompromitteerde AI-client of AI-provider.
- De beveiliging van de mailserver en van het Google-account zelf (wachtwoordsterkte, tweestapsverificatie).
- Malware in bijlagen: MailPilot scant niet.
- Juridische beoordeling (AVG, geheimhouding) van het delen van mailinhoud met een AI-provider.
- De juistheid van de implementatie van MCP in Claude Code, Codex en rmcp.

## 8. Grootste restrisico's (gerangschikt)

1. **[ZELFDE-GEBRUIKER]** — een agent met shelltoegang kan goedkeuring, configuratie, credentials, privacyprofiel en auditlog omzeilen of vervalsen (D22, D16, D18, D21, D23, D24). Alleen te beperken van buitenaf: AgentShield, sandbox.
2. **Vertrouwelijke inhoud naar de AI-provider** (D24, D6) — inherent aan het doel; te beperken met het profiel, dat geldt voor MCP, de niet-interactieve CLI (alle opdrachten die e-mail of lokale gegevens tonen) en de beperkte app.
3. **Goedkeuren zonder lezen** — de mens is de controle; prompt-injectie mikt op overtuigende concepten (D1, D7).
4. **Niets is live geverifieerd** — de mitigaties zijn gebouwd en geautomatiseerd getest tegen nagebootste servers, maar nog nooit uitgeprobeerd met een echt Protagonist- of Gmail-account, in een echte Claude Code- of Codex-sessie of in een echte terminal. Fouten die alleen tegen echte tegenpartijen zichtbaar worden, zijn nog niet gevonden.
5. **TLS-interceptie door lokale software** (D25) — zonder `ca_file` onzichtbaar; voor Gmail niet af te weren.
6. **Geen homograafcontrole op uitgaande adressen** (D14).
7. **Toeleveringsketen** — `cargo-deny` en CI-workflows zijn er, maar de afhankelijkheden zijn niet doorgelicht en binaries zijn niet ondertekend (D20).
8. **Onbekende uitkomst van verzending** blijft een beslissing van de gebruiker (D9).
9. **Automation Mode heeft nog geen regels** en gedraagt zich als Approval; wie de modus kiest in de verwachting van automatisering, krijgt die niet. Dat is veilig, maar het moet duidelijk zijn.
