# MailPilot — problemen oplossen

De meldingen in dit document zijn overgenomen uit de broncode van versie 0.1.0. Tekst tussen
`<haken>` verschilt per situatie.

## Eerst dit

```
mailpilot doctor
```

`doctor` controleert configuratie, database, auditlog, beveiligde opslag, per account de IMAP- en
SMTP-verbinding of (bij Gmail) de autorisatie en de verbinding met de Gmail-API, de koppelingen met
Claude Code en Codex, de terminal, de modus en het profiel. Elke regel heeft één van deze uitkomsten:

| Uitkomst | Betekenis |
|---|---|
| `[OK]` | gecontroleerd en in orde |
| `[WAARSCHUWING]` | werkt, maar verdient aandacht |
| `[FOUT]` | werkt niet; de reden staat erbij |
| `[NIET GETEST]` | niet gecontroleerd (bijvoorbeeld account uitgeschakeld, client niet gevonden) |

Diagnostiek gaat naar het logbestand `mailpilot.log` in de logmap (`mailpilot config` toont de
locatie; Windows: `%LOCALAPPDATA%\vandeblaak\MailPilot\data\logs\`, Linux:
`~/.local/share/mailpilot/logs/`, macOS:
`~/Library/Application Support/nl.vandeblaak.MailPilot/logs/`). Op stderr verschijnt diagnostiek alleen met `--verbose`, en dan
uitgebreider. Met de omgevingsvariabele `MAILPILOT_LOG` (bijvoorbeeld `MAILPILOT_LOG=debug`) stelt u
het detailniveau zelf in. De instelling `[logging] level` in `config.toml` wordt niet gelezen.

> De meldingen hieronder komen uit de broncode. De situaties zelf zijn niet met een echt mailaccount of
> een echte AI-client nagespeeld.

## Hoe een foutmelding eruitziet

```
Fout: <wat er misging>

Mogelijke oorzaak:
<technische oorzaak, als die bekend is>

Wat kunt u doen?
- <aanwijzing>
- <aanwijzing>
```

### Exitcodes

| Code | Soort fout |
|---|---|
| 0 | gelukt |
| 1 | provider-, database- of interne fout |
| 2 | ongeldige invoer |
| 3 | configuratiefout |
| 4 | inloggen, autorisatie of beveiligde opslag |
| 5 | netwerk of TLS |
| 6 | geblokkeerd door het beveiligingsbeleid |
| 7 | onzeker resultaat |
| 8 | niet gevonden |
| 9 | niet ondersteund |

Via MCP komen dezelfde fouten terug met een code in het veld `error`: `invalid_input`,
`configuration_error`, `authentication_failed`, `not_authorized`, `credential_store_error`,
`network_error`, `tls_error`, `policy_violation`, `uncertain_outcome`, `not_found`, `not_supported`,
`provider_error`, `database_error`, `internal_error`.

## "… is geweigerd" en "… vereist een interactieve terminal"

| Melding | Oorzaak en oplossing |
|---|---|
| `<Handeling> is geweigerd: MailPilot draait binnen een AI-agent (omgevingsvariabele <NAAM>).` | U (of de AI-agent) voert een opdracht uit die alleen een mens mag doen, in een omgeving waarin `CLAUDECODE`, `AI_AGENT`, `CLAUDE_CODE_SESSION_ID`, `CLAUDE_CODE_ENTRYPOINT` of een variabele die met `CODEX_` begint is gezet. Open zelf een terminal buiten Claude Code en Codex en voer de opdracht daar uit. |
| `<Handeling> vereist een interactieve terminal.` | De invoer of uitvoer is omgeleid (script, pipe). Voer de opdracht uit in een gewone terminal. |

Dit geldt voor `setup`, `accounts add|add-gmail|remove|password`, `security mode`, `privacy profile`,
`approvals review|resolve`, `install` en `uninstall`.

Bijzondere gevallen:

- **Een terminal die vanuit Claude Code of Codex is gestart** (bijvoorbeeld de ingebouwde terminal
  van een editor die door de agent is geopend) kan de variabelen hebben geërfd. Open een nieuw
  terminalvenster vanuit het besturingssysteem.
- **`CODEX_HOME`** is een gebruikersinstelling van Codex en telt **niet** als agentomgeving; elke
  andere variabele die met `CODEX_` begint wel.
- `mailpilot doctor` meldt dit als `[WAARSCHUWING] AI-agentomgeving: gedetecteerd (<NAAM>): goedkeuren
  is hier geblokkeerd`.

## Beveiligingsmodus en beleid

| Melding | Oplossing |
|---|---|
| `MailPilot staat in Observer Mode: er worden geen wijzigingen voorbereid of uitgevoerd.` | Kies een ruimere modus: `mailpilot security mode draft` of `approval`. |
| `MailPilot staat in Observer Mode: concepten maken is uitgeschakeld.` | Idem. |
| `'<actie>' is niet toegestaan in Draft Mode. De gebruiker kan Approval Mode inschakelen in MailPilot zelf.` | `mailpilot security mode approval` in uw eigen terminal. |
| `Instellingen kunnen alleen in de lokale MailPilot-interface worden gewijzigd.` | De wijziging kwam niet van een vertrouwde interface. Gebruik uw eigen terminal. |
| `Kies observer, draft, approval of automation.` | Typefout in de modusnaam. |
| `Kies metadata_only, selected_content, extended_context of local_only.` | Typefout in de profielnaam. |

## Privacyprofiel: "Alleen lokaal" en achtergehouden tekst

Het privacyprofiel geldt voor MCP-tools **en** voor de CLI wanneer die niet in uw eigen interactieve
terminal draait (script, pipe, of de shell van een AI-agent).

| Melding of verschijnsel | Oorzaak en oplossing |
|---|---|
| `Account '<id>' staat op het privacyprofiel 'Alleen lokaal'. Er wordt geen e-mailinformatie met AI-clients gedeeld.` | Het account staat op `local_only` en de aanvraag komt van een AI-client of van de niet-interactieve CLI. Zo ingesteld. Wijzigen in uw eigen terminal: `mailpilot privacy profile <profiel> --account <id>`. |
| `Account '<id>' staat op het privacyprofiel 'Alleen lokaal'.` | Idem, bij `mail_account_status`, `mail_capabilities` en `mail_statistics`. |
| `Alle accounts staan op 'Alleen lokaal'.` | `mail_statistics` zonder account, terwijl geen enkel account zichtbaar is voor AI-clients. |
| `Dit account is niet zichtbaar voor deze interface.` | Een voorstel voor een `local_only`-account vanuit een AI-client. Let op: bij mailboxvoorstellen (archiveren, verplaatsen, …) is de actie dan toch aangemaakt; u ziet haar in `mailpilot approvals` en kunt haar afwijzen. |
| `Actie niet gevonden.` bij `mail_action_status`, terwijl de actie bestaat | De actie hoort bij een `local_only`-account en is voor de AI-client verborgen. |
| De AI-client ziet een account niet in de inbox, bij concepten, opvolging of statistieken | Het account staat op `local_only`. Het staat wel in `mail_accounts` en `mail_privacy_status`. |
| `mailpilot read <id>` of `mailpilot inbox --account <id>` wordt geweigerd terwijl u het zelf typt | De opdracht draait niet in een interactieve terminal (uitvoer omgeleid naar een bestand of pipe) of in een terminal die variabelen van een AI-agent heeft geërfd. Dan geldt het privacyprofiel. Voer de opdracht zonder omleiding uit in een eigen terminal. |
| `mailpilot read <id> --json > bestand` levert geen of een ingekorte `body` | Idem: door de omleiding is de CLI niet interactief en geldt het profiel. `metadata_only` houdt de tekst achter (`body_withheld` noemt de reden); `selected_content` kort in tot 8.000 tekens en `extended_context` tot 20.000 (`body_truncated` is dan `true`). Dit geldt ook voor `mailpilot read <id> \| less`. |
| `(Niet gedeeld: het concept kan de inhoud van een ontvangen bericht bevatten en het privacyprofiel staat dat niet toe.)` als `body` van een concept | De AI-client mag de berichttekst van dit account niet zien. Het concept zelf is volledig opgeslagen; bekijk het met `mailpilot drafts show <id>`. |
| `(Berichttekst niet gedeeld: het privacyprofiel staat dit niet toe. De gebruiker ziet de volledige tekst in MailPilot.)` in de voorvertoning van een verzendvoorstel | Idem. In `mailpilot approvals` ziet u de volledige tekst; de controlecode is dezelfde. |
| `Signaal gevonden in de berichtinhoud (details niet gedeeld vanwege het privacyprofiel).` | Een beveiligingssignaal uit de berichttekst, zonder details omdat de tekst wordt achtergehouden. Bekijk het bericht zelf met `mailpilot read <id> --risk`. |
| Een gewijzigd profiel of gewijzigde modus lijkt niet te werken in een lopende AI-sessie | De draaiende MCP-server neemt een wijziging over bij het eerstvolgende verzoek, tenzij `config.toml` daarna ongeldig is: dan blijven de oude instellingen gelden en staat in `mailpilot.log` de regel `config.toml gewijzigd maar ongeldig; vorige instellingen blijven actief`. Controleer met `mailpilot config`. |

## Goedkeuren

| Melding | Oorzaak en oplossing |
|---|---|
| `Er wachten geen acties op goedkeuring.` | Er is niets voorbereid, of de actie is verlopen (standaard na één uur). Laat de actie opnieuw voorbereiden. |
| `Code onjuist; niet goedgekeurd.` | De bevestigingscode is verkeerd overgetypt. Kies opnieuw `g`. |
| `Deze actie is verlopen en kan niet meer worden goedgekeurd.` | Laat de actie opnieuw voorbereiden. |
| `De inhoud van de actie is gewijzigd sinds deze werd getoond. Goedkeuring geweigerd.` | De opgeslagen actie komt niet overeen met wat u zag. Keur niet goed; annuleer de actie en onderzoek het (`mailpilot audit --verify`). |
| `De actie is gewijzigd na goedkeuring. Uitvoering geblokkeerd; de goedkeuring is vervallen.` | Idem. |
| `De goedkeuring is verlopen. Keur de actie opnieuw goed.` | Tussen goedkeuren en uitvoeren zat te veel tijd (standaard 300 seconden). |
| `Deze goedkeuring is al gebruikt.` | Een goedkeuring geldt één keer. |
| `Actie <id> is intussen <status>.` | Een ander proces heeft de actie al afgehandeld of geannuleerd. |
| `<reden> Goedkeuren is daarom niet mogelijk.` | De modus is sinds het voorbereiden strenger gemaakt. |
| `<reden> De goedgekeurde actie is geannuleerd.` | Idem, vastgesteld bij het uitvoeren. |
| `Goedkeuren kan alleen in de vertrouwde lokale MailPilot-interface.` | Goedkeuren kan niet via MCP of een niet-interactieve aanroep. |
| `Ongeldige actie-id.` | Kopieer de id uit `mailpilot approvals list`. |
| `Deze actie heeft geen onbekende uitkomst.` | `approvals resolve` is alleen voor acties met de status "Onbekende uitkomst". |

## Verzenden

| Melding | Oorzaak en oplossing |
|---|---|
| `Het concept heeft nog geen ontvangers.` | Voeg ontvangers toe aan het concept. |
| `Voor dit concept wacht al een verzendvoorstel op goedkeuring. Annuleer dat eerst als u het wilt vervangen.` | Per concept kan één verzendvoorstel openstaan. Keur het bestaande goed of annuleer het (`mailpilot approvals cancel <actie-id>`) en maak daarna een nieuw voorstel. |
| `BCC wordt bij Gmail-accounts in deze versie niet ondersteund. Verwijder de BCC-ontvangers of zet ze in CC.` | Zie [GMAIL_SETUP.md](GMAIL_SETUP.md), "Beperkingen". |
| `De afzender van het concept komt niet overeen met het account. Verzending geblokkeerd.` | Het e-mailadres van het account is gewijzigd nadat het concept is gemaakt. Maak het concept opnieuw. |
| `Niet verzonden. <reden>` | De SMTP-server of de Gmail-API heeft het bericht geweigerd; de reden komt van de server. |
| `Niet verzonden. Verzenden vereist het Gmail-toegangsniveau 'volledig beheer'.` | Het Gmail-account is gekoppeld met `read_only` of `compose`. Koppel het opnieuw met niveau 3 (`modify`); zie [GMAIL_SETUP.md](GMAIL_SETUP.md). |
| `Uitkomst onbekend: <reden> … MailPilot verzendt niet automatisch opnieuw.` | De verbinding viel weg op een onzeker moment. Controleer bij de ontvanger of in uw webmail en gebruik `mailpilot approvals resolve <actie-id>`. Verzend niet zomaar opnieuw. |
| `Verzonden. …` gevolgd door `Let op: kopie in 'Verzonden' opslaan mislukt: …` | Het bericht is verzonden, maar staat niet in de map Verzonden. Stel zo nodig de map in onder `[accounts.<id>.folders]` (`sent = "…"`). |

## Verbinding en inloggen

| Melding | Oorzaak en oplossing |
|---|---|
| `Kan geen verbinding maken met <server>.` | Geen netwerk, verkeerde servernaam of poort, of de server reageert niet binnen de ingestelde tijd (`[sync] timeout_seconds`, standaard 30). Controleer de instellingen met `mailpilot config`. |
| `Beveiligde verbinding met <server> mislukt.` | TLS-fout. De servernaam komt niet exact overeen met het certificaat, of poort en beveiliging passen niet bij elkaar (993 ↔ `tls`, 587 ↔ `starttls`). Bij Protagonist: gebruik de servernaam uit het klantenpaneel. |
| Oorzaak `de server weigert STARTTLS; MailPilot maakt geen onbeveiligde verbinding` | De server biedt geen STARTTLS op deze poort. MailPilot valt niet terug op een onversleutelde verbinding. Controleer poort en beveiliging. |
| `Inloggen bij <server> is geweigerd.` | Verkeerde gebruikersnaam of wachtwoord. De gebruikersnaam is meestal het volledige e-mailadres. Opnieuw instellen: `mailpilot accounts password <account>`. |
| `Inloggen bij SMTP-server <server> is geweigerd.` | Idem voor SMTP. Heeft SMTP een eigen wachtwoord: `mailpilot accounts password <account> --smtp`. |
| `Er is geen IMAP-wachtwoord opgeslagen voor account '<id>'.` | `mailpilot accounts password <id>`. |
| `Verbinding met <server> verbroken.` | Tijdelijk netwerkprobleem; probeer het opnieuw. |
| `<server> reageert niet binnen de ingestelde tijd.` | Trage of onbereikbare server. Verhoog zo nodig `timeout_seconds` onder `[sync]` (5–300). |
| `De IMAP-server weigerde de opdracht: <tekst>` | De tekst komt van de server. |
| `CA-bestand <pad> kan niet worden gelezen` / `is ongeldig` / `bevat geen certificaten.` | Het bestand achter `ca_file` klopt niet: het moet een leesbaar PEM-bestand met ten minste één certificaat zijn. Laat `ca_file` weg als u de certificaatopslag van het systeem wilt gebruiken. |
| `Beveiligde verbinding met <server> mislukt.` bij een server **met** `ca_file` | Het certificaat dat MailPilot te zien krijgt, is niet ondertekend door de CA in uw bestand. Mogelijke oorzaken: de provider is van CA gewisseld (werk het bestand bij), het bestand bevat de verkeerde CA, of **de verbinding wordt onderschept** (zie hieronder). |

MailPilot heeft geen optie om de certificaatcontrole uit te zetten of onversleuteld te verbinden.

## Antivirus of andere software die TLS onderschept (Norton en vergelijkbaar)

**Wat er is waargenomen.** Op de Windows-machine van de ontwikkelaar onderschept Norton (Web
Shield/Mail Shield) TLS-verbindingen, ook naar `localhost`. Norton beëindigt de verbinding zelf,
leest het verkeer en zet een nieuwe verbinding op naar de echte server. Naar MailPilot toe presenteert
Norton een eigen certificaat voor dezelfde servernaam, ondertekend door een Norton-rootcertificaat dat
bij de installatie in de Windows-certificaatopslag is gezet. Andere antiviruspakketten en zakelijke
proxy's met "HTTPS-inspectie" of "e-mailscanning" werken vergelijkbaar.

**Wat dat betekent.**

| Situatie | Gedrag van MailPilot |
|---|---|
| Server zonder `ca_file` (standaard) | MailPilot controleert tegen de certificaatopslag van het systeem. Die vertrouwt het rootcertificaat van de antivirus, dus de verbinding **slaagt** en MailPilot merkt niets. De antivirus kan het IMAP/SMTP-verkeer inzien, inclusief het wachtwoord en de berichten. |
| Server met `ca_file` | MailPilot vertrouwt alleen de CA uit het bestand. Het certificaat van de antivirus is daar niet mee ondertekend, dus de verbinding wordt **geweigerd** met `Beveiligde verbinding met <server> mislukt.` |
| Gmail-account | De verbinding met Google gebruikt altijd de certificaatopslag van het systeem; `ca_file` bestaat daar niet. Onderschepping wordt niet opgemerkt. |

Dit is geen fout in de TLS-controle: het besturingssysteem is verteld die CA te vertrouwen. Of u de
antivirus dat vertrouwen wilt geven, is uw eigen afweging.

**Hoe u het herkent.**

- U hebt `ca_file` ingesteld met de juiste CA van uw provider en de verbinding mislukt met een
  TLS-fout, terwijl het zonder `ca_file` wel lukt.
- Bekijk het certificaat dat uw computer voor de mailserver te zien krijgt, bijvoorbeeld met
  `openssl s_client -connect <server>:993` (IMAP) als u OpenSSL hebt. Noemt de uitgever (*issuer*) uw
  antivirus in plaats van een publieke CA, dan wordt de verbinding onderschept.

**Wat u kunt doen.**

1. **Onderschepping uitzetten voor e-mail.** Schakel in de antivirus het scannen van versleutelde
   e-mailverbindingen uit, of zonder de servernaam en poorten 993 en 587 daarvan uit. De namen van die
   instellingen verschillen per product en versie en zijn voor MailPilot niet nagegaan.
2. **`ca_file` instellen**, zodat MailPilot een onderschepte verbinding weigert in plaats van haar te
   accepteren. Zie [USER_GUIDE.md](USER_GUIDE.md), "Alleen uw eigen CA vertrouwen". Haal het
   CA-certificaat op via een weg die niet zelf onderschept wordt (bijvoorbeeld bij de provider of de
   uitgevende CA, op een andere computer). Zolang de onderschepping aanstaat, werkt het account dan
   **niet**; dat is de bedoeling.
3. Niets doen en accepteren dat de antivirus meeleest.

**Bij het ontwikkelen.** De IMAP-protocoltests (`crates/mailpilot-imap/tests/imap_server.rs`) starten
een lokale TLS-server met een eigen test-CA. Op een machine waar TLS naar localhost wordt onderschept,
detecteren ze dat en slaan ze de protocolcontroles over met de melding `LET OP: TLS-interceptie
gedetecteerd (bijv. antivirus 'Mail Shield'); protocoltest overgeslagen op deze machine.` De tests
tellen dan wel als geslaagd. De test `intercepted_tls_is_refused_for_pinned_server` controleert in dat
geval juist dat de onderschepte verbinding wordt geweigerd. Het volledige protocolgedrag wordt op
Linux/CI getest (`pwsh scripts/linux-check.ps1`).

## Beveiligde opslag (wachtwoorden)

| Melding | Oorzaak en oplossing |
|---|---|
| `Er is geen beveiligde opslag voor wachtwoorden beschikbaar.` | Windows: controleer Credential Manager. Linux: installeer en start een Secret Service (bijvoorbeeld gnome-keyring) en log opnieuw in. Zie [INSTALLATION_LINUX.md](INSTALLATION_LINUX.md). |
| `Geen toegang tot de beveiligde opslag (vergrendeld of geweigerd).` | Ontgrendel uw sleutelbos (macOS: sleutelhanger). |
| `De beveiligde opslag is niet beschikbaar: <reden>` | MailPilot slaat wachtwoorden nooit onversleuteld op; los eerst de opslag op. |
| `De beveiligde opslag meldt een fout: <tekst>` | Voer `mailpilot doctor` uit. macOS: vraagt het systeem of `mailpilot` de sleutelhanger mag gebruiken, kies **Sta altijd toe**. |
| `Het opgeslagen gegeven is onleesbaar.` | Stel het wachtwoord opnieuw in. |
| `De wachtwoorden komen niet overeen.` | De twee invoeren verschillen. |
| `Een leeg wachtwoord wordt niet opgeslagen.` | Typ een wachtwoord. |
| `Geannuleerd.` | U drukte op Esc of Ctrl+C tijdens de wachtwoordinvoer. |
| In `accounts list`: `(geen wachtwoord opgeslagen)` | `mailpilot accounts password <account>`. Komt ook voor als u met een ander profiel (`MAILPILOT_HOME`) werkt: elk profiel heeft eigen vermeldingen in de sleutelbos. |

## Configuratie

| Melding | Oorzaak en oplossing |
|---|---|
| `Het configuratiebestand is ongeldig: <detail>` | Typefout, onbekende sleutel of verkeerde waarde in `config.toml`. Het detail noemt de regel. MailPilot negeert onbekende sleutels bewust niet. |
| `Het configuratiebestand bevat de sleutel '<naam>'. Wachtwoorden en tokens horen niet in config.toml.` | Verwijder de regel en stel het wachtwoord in met `mailpilot accounts password <account>`. |
| `MailPilot heeft geen telemetrie; 'telemetry' moet false zijn.` | Zet `telemetry = false`. |
| `Definitief verwijderen wordt niet ondersteund; 'allow_permanent_delete' moet false zijn.` | Zet de waarde terug op `false`. |
| `'load_remote_images' en 'store_message_bodies' worden in deze versie niet ondersteund en moeten false zijn.` | Idem. |
| `'pending_action_ttl_seconds' moet tussen 60 en 86400 liggen.` (en vergelijkbaar voor `approval_timeout_seconds` 30–3600, `max_concurrent_requests` 1–16, `timeout_seconds` 5–300) | Pas de waarde aan. |
| `Account '<id>' mist de sectie [imap].` / `[smtp]` | Een IMAP/SMTP-account heeft beide secties nodig. |
| `Account '<id>': ongeldige imap-host '<waarde>'.` | Alleen letters, cijfers, punten en streepjes; geen `imap://` of poort in de naam. |
| `Het e-mailadres <adres> is aan meer dan één account gekoppeld.` | Elk adres mag bij één account horen. |
| `Account '<id>' bestaat al.` / `bestaat niet.` / `is uitgeschakeld.` | Bekijk de accounts met `mailpilot accounts`. Een uitgeschakeld account heeft `enabled = false`. |
| `Kan de gebruikersmap niet bepalen.` | Stel `MAILPILOT_HOME` in op een map waar MailPilot zijn gegevens mag bewaren. |
| `Kies tls of starttls. Onbeveiligde verbindingen worden niet ondersteund.` | Alleen `tls` en `starttls` bestaan. |

`mailpilot config` toont de locatie van het bestand en de huidige inhoud.

## Berichten, mappen en zoeken

| Melding | Oorzaak en oplossing |
|---|---|
| `Geen berichten.` | De lijst is leeg; controleer filters (`--unread`, `--account`, `--folder`). |
| `Waarschuwing: <account>: <reden>` onder een lijst | Dat account kon niet gelezen worden; de andere wel. |
| `Bericht niet gevonden (mogelijk verplaatst of verwijderd).` | De bericht-id is verouderd. Vraag de lijst opnieuw op. |
| `Het bericht is niet meer op deze plek beschikbaar (map gewijzigd).` | Idem; de map op de server is veranderd. |
| `Ongeldige IMAP-berichtverwijzing.` | De bericht-id is onvolledig overgenomen. Kopieer hem volledig uit de lijst. |
| `Map '<naam>' bestaat niet.` | Gebruik `inbox`, `sent`, `drafts`, `trash`, `archive`, `junk` of de exacte mapnaam. |
| `Deze account heeft geen map voor '<rol>'.` | MailPilot herkent de map niet. Stel hem in onder `[accounts.<id>.folders]` in `config.toml`. |
| `Deze account heeft geen archiefmap.` | `archive = "<mapnaam>"` onder `[accounts.<id>.folders]`. |
| `Geen prullenbak gevonden; MailPilot verwijdert nooit definitief.` | `trash = "<mapnaam>"` onder `[accounts.<id>.folders]`. |
| `Bericht <id> staat niet in de prullenbak.` | Herstellen kan alleen voor berichten in de prullenbak. |
| `Labels worden bij IMAP-accounts niet ondersteund; gebruik verplaatsen naar een map.` | Een labelvoorstel voor een IMAP-account wordt direct geweigerd; er ontstaat geen actie. Labels bestaan alleen bij Gmail. |
| `Zoeken op afzender ondersteunt alleen gewone (ASCII-)tekens.` | Zoek op het e-mailadres of een deel zonder accenten. |
| `Bericht is te groot om veilig te verwerken (meer dan 50 MB).` | Bekijk het bericht in uw webmail. |
| `Het bericht kan niet worden gelezen (ongeldige MIME-structuur).` | Het bericht is beschadigd of afwijkend opgebouwd. |
| `Geen berichten van deze conversatie gevonden.` | Voer `mailpilot sync` uit; conversaties worden bij IMAP uit lokale gegevens opgebouwd. |
| `Eén actie mag alleen berichten van één account bevatten.` | Splits de actie per account. |
| `Te veel berichten in één actie (maximaal 500).` | Splits de actie. |
| Zoeken met accenten of andere niet-ASCII-tekens vindt weinig | Zulke zoekteksten worden lokaal gefilterd over de 500 nieuwste berichten van de map. |

## Concepten

| Melding | Oorzaak en oplossing |
|---|---|
| `Concept '<id>' bestaat niet.` | Bekijk de id's met `mailpilot drafts`. Na verzending wordt het concept verwijderd. |
| `Geef de tekst op met --body.` | `drafts new` zonder `--body` werkt alleen in een interactieve terminal. |
| `Het oorspronkelijke bericht heeft geen geldig afzenderadres om op te antwoorden.` | Maak een nieuw concept en vul de ontvanger zelf in. |
| `Onderwerp is te lang.` / `Berichttekst is te lang.` | Kort in. Via MCP is de tekst begrensd op 100.000 tekens. |

## Opvolging en statistieken lijken leeg of verouderd

`followups`, `statistics` en de MCP-tools `mail_followups`, `mail_unanswered` en `mail_statistics`
werken op lokaal gesynchroniseerde gegevens. Voer uit:

```
mailpilot sync
```

`sync` haalt per account de nieuwste berichten van Inbox en Verzonden op (standaard tot ongeveer
500 per map, `[sync] initial_messages`).

## Database en auditlog

| Melding | Oorzaak en oplossing |
|---|---|
| `Databasefout: <detail>` | Controleer schijfruimte en rechten op de datamap; voer `mailpilot doctor` uit. |
| `doctor`: `SQLite-database [FOUT]` | De integriteitscontrole van SQLite meldt een probleem. Maak een kopie van `mailpilot.db` voordat u iets probeert. |
| `Hash-keten beschadigd vanaf regel <n>.` | Het auditlog is gewijzigd of beschadigd. Dat kan corruptie zijn of een bewerking buiten MailPilot om. Het auditlog is manipulatie-zichtbaar, niet manipulatie-bestendig. |
| `Databaseslot is beschadigd.` | Start de opdracht opnieuw. |

## Claude Code en Codex

| Verschijnsel | Oplossing |
|---|---|
| `<Client> is niet gevonden in PATH.` | Installeer de client of open een nieuwe terminal. |
| `<Client> meldt een fout: <tekst>` | De tekst komt van `claude mcp add` of `codex mcp add`. Probeer de handmatige opdracht uit [CLAUDE_CODE_SETUP.md](CLAUDE_CODE_SETUP.md) of [CODEX_SETUP.md](CODEX_SETUP.md). |
| `De AI-client reageert niet binnen 60 seconden.` | De client hangt of wacht op invoer. Probeer de handmatige opdracht. |
| `Pad of argument bevat tekens die via cmd.exe niet veilig zijn.` | Windows, client als `.cmd`-bestand: zet `mailpilot.exe` in een pad zonder `& \| < > ^ % " !`. |
| `De koppeling is toegevoegd maar kon niet worden geverifieerd.` | Controleer met `claude mcp get mailpilot` of `codex mcp get mailpilot`. |
| De server verbindt niet | Controleer of het vastgelegde pad nog bestaat. Test met `mailpilot doctor`. Na verplaatsen: opnieuw `mailpilot install …`. |
| De AI-client ziet andere accounts dan u | Verschil in `MAILPILOT_HOME` tussen uw terminal en de koppeling. |
| De AI zegt dat iets "verzonden" is | Dat kan niet via MCP. Controleer met `mailpilot approvals list` en `mailpilot sent`. |
| Tool geeft `policy_violation` | De modus of het privacyprofiel staat het niet toe; zie hierboven. |

## Dashboard

Het terminaldashboard is geïmplementeerd en met een testterminal getest, maar nog niet in een echte
terminal bediend. Meldingen:

| Melding | Betekenis |
|---|---|
| `Het dashboard vereist een interactieve terminal.` | Start `mailpilot dashboard` in een gewone terminal. |
| `<Handeling> is hier niet toegestaan: het dashboard draait niet in een vertrouwde interactieve terminal (of binnen een AI-agent).` | Goedkeuren en instellingen wijzigen kan alleen buiten een AI-agent. |

Werkt het dashboard niet zoals verwacht, gebruik dan de subcommando's uit
[USER_GUIDE.md](USER_GUIDE.md).

## Gmail

De Gmail-koppeling is alleen tegen een nagebootste API getest; zie [GMAIL_SETUP.md](GMAIL_SETUP.md).

| Melding | Oorzaak en oplossing |
|---|---|
| `Google weigerde de autorisatie (invalid_grant).` | Het vernieuwingstoken is verlopen of ingetrokken. Meest voorkomende oorzaak: het Google Cloud-project staat in de status **Testing**, waarin tokens na **7 dagen** verlopen. Andere oorzaken: u hebt de toegang ingetrokken, het wachtwoord van het Google-account is gewijzigd, of het token is zes maanden niet gebruikt. Koppel het account opnieuw (zie de regel hieronder) en gebruik bij voorkeur een project in *Personal mode* of "In production". |
| Opnieuw koppelen lukt niet: `Account '<id>' bestaat al.` | `accounts add-gmail` overschrijft geen bestaand account. Verwijder het eerst: `mailpilot accounts remove <id>` en voeg het daarna opnieuw toe. Let op: daarmee verdwijnen ook de lokale concepten en gesynchroniseerde gegevens van dat account. |
| `Gmail-account '<id>' is nog niet geautoriseerd.` | Er staat geen token in de beveiligde opslag (bijvoorbeeld na handmatig bewerken van `config.toml`, of met een ander `MAILPILOT_HOME`). Koppel het account opnieuw. |
| `Gmail weigert de toegang (token ongeldig).` | Google gaf ook na het vernieuwen van het token HTTP 401. Koppel het account opnieuw. |
| `Gmail staat deze actie niet toe: <tekst>` | HTTP 403 van Google: de verleende scope is te smal, de Gmail API is niet ingeschakeld in uw Cloud-project, of een beheerder blokkeert de toegang. |
| `<Handeling> vereist meer Gmail-rechten dan bij het autoriseren zijn gegeven (<niveau>).` | Archiveren, prullenbak, herstellen, verplaatsen, leesstatus en labels vereisen het niveau `modify`. Koppel het account opnieuw met niveau 3. |
| `Gmail-limiet bereikt; probeer het later opnieuw.` / `Gmail reageert niet na meerdere pogingen.` | Snelheidslimiet of storing bij Google. Leesopdrachten zijn al een paar keer opnieuw geprobeerd; wacht even. |
| `Gmail is niet bereikbaar.` / `Google is niet bereikbaar.` | Geen netwerk, of de verbinding met Google mislukt. |
| `Label '<naam>' bestaat niet in Gmail.` | Gebruik de naam zoals `mail_list_folders` die toont; MailPilot maakt geen labels aan. |
| `Gebruik de prullenbakactie in plaats van het label TRASH/SPAM.` | Die labels kunnen niet via een labelactie worden gezet. |
| `OAuth-clientbestand <pad> kan niet worden gelezen` | Het bestand uit `oauth_client_file` is verplaatst of verwijderd. Zet het terug of koppel het account opnieuw met het nieuwe pad. |
| `Het OAuth-clientbestand is ongeldig.` / `Dit is geen OAuth-client van het type 'Desktop app'.` / `De client-id in het OAuth-bestand is ongeldig.` | Download in Google Cloud het JSON-bestand van een client van het type **Desktop app**. |
| `Bestand niet gevonden: <detail>` bij `accounts add-gmail` | Het opgegeven pad naar het clientbestand klopt niet. |
| `De aanmelding is niet binnen de tijd afgerond.` | De aanmelding in de browser duurde langer dan vijf minuten. Start `accounts add-gmail` opnieuw. |
| `Google meldt: access_denied` (of een andere code) | U hebt de toestemming geweigerd, of Google staat dit account niet toe voor deze client (bij route B: voeg het adres toe als testgebruiker; bij Personal mode: alleen het account dat het project aanmaakte). |
| `Google gaf geen vernieuwingstoken terug.` | Trek de toegang in via `myaccount.google.com/permissions` en probeer opnieuw. |
| `Lokale poort voor de aanmelding kan niet worden geopend: <detail>` | MailPilot kon niet luisteren op `127.0.0.1`. Controleer een lokale firewall. |
| `(De browser kon niet automatisch worden geopend.)` | Open de getoonde link zelf in een browser **op dezelfde computer**; de aanmelding eindigt op `http://127.0.0.1:<poort>`. |
| `Gmail-account '<id>' mist 'oauth_client_file' of 'gmail_access'.` | Een Gmail-account in `config.toml` heeft beide sleutels nodig. Voeg het account toe met `mailpilot accounts add-gmail`. |
| `Account '<id>' is een Gmail-account en gebruikt de Gmail API; [imap]/[smtp] zijn niet van toepassing.` | Verwijder die secties bij het Gmail-account. |
| `Intrekken bij Google mislukt (<reden>); doe dit zo nodig via myaccount.google.com/permissions.` | Bij `accounts remove`: het account is uit MailPilot verwijderd, maar het token is bij Google niet ingetrokken. Doe dat zelf. |

## Een probleem melden

Vermeld de versie (`mailpilot version`), het besturingssysteem en de volledige foutmelding. Stuur
nooit wachtwoorden, e-mailinhoud of uw database mee. Voor beveiligingsproblemen: zie
[../SECURITY.md](../SECURITY.md).
