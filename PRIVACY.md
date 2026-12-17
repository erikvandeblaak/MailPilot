# Privacy

Dit document beschrijft welke gegevens MailPilot verwerkt, waar ze staan, wat er naar een AI-dienst
gaat en hoe u alles verwijdert. Het beschrijft versie 0.1.0 zoals de code nu werkt.

## Kort

- MailPilot draait lokaal op uw computer. Er is **geen telemetrie**, geen account bij de maker en geen
  server van MailPilot. `telemetry = true` in de configuratie wordt geweigerd.
- MailPilot maakt alleen verbinding met uw eigen mailserver (IMAP en SMTP, altijd via TLS) en, als u
  een Gmail-account toevoegt, met Google (`gmail.googleapis.com` en `oauth2.googleapis.com`, via
  HTTPS; de aanmelding zelf gebeurt in uw browser bij `accounts.google.com`).
- Externe afbeeldingen en links in e-mails worden **nooit** geladen of geopend.
- Als u Claude Code of Codex koppelt, gaat de inhoud die MailPilot aan die client geeft naar de
  betreffende AI-dienst (Anthropic of OpenAI) en wordt daar verwerkt volgens hun voorwaarden.
  MailPilot heeft daar geen invloed meer op.

## Welke gegevens staan waar

| Gegeven | Locatie Windows | Locatie Linux |
|---|---|---|
| Configuratie (`config.toml`): accounts, servernamen, e-mailadres, afzendernaam, handtekening, modus, privacyprofiel. **Geen wachtwoorden.** | `%APPDATA%\vandeblaak\MailPilot\config\config.toml` | `~/.config/mailpilot/config.toml` |
| Database (`mailpilot.db`, SQLite) | `%LOCALAPPDATA%\vandeblaak\MailPilot\data\mailpilot.db` | `~/.local/share/mailpilot/mailpilot.db` |
| Back-ups van de configuratie van Claude Code/Codex, gemaakt door `mailpilot install` | `%LOCALAPPDATA%\vandeblaak\MailPilot\data\backups\` | `~/.local/share/mailpilot/backups/` |
| Logbestand `mailpilot.log` (diagnostiek; zie hieronder) | `%LOCALAPPDATA%\vandeblaak\MailPilot\data\logs\` | `~/.local/share/mailpilot/logs/` |
| Wachtwoorden (IMAP, optioneel apart SMTP) en het Gmail-vernieuwingstoken | Windows Credential Manager, service `MailPilot` | Secret Service (bijvoorbeeld GNOME Keyring), service `MailPilot` |
| OAuth-clientbestand van Google (alleen bij Gmail; door u gedownload) | waar u het zelf bewaart; `config.toml` bevat alleen het pad (`oauth_client_file`) | idem |

Op macOS staat dit allemaal in `~/Library/Application Support/nl.vandeblaak.MailPilot/`.

Met de omgevingsvariabele `MAILPILOT_HOME=<map>` staat alles onder die ene map
(`<map>/config.toml`, `<map>/data/…`) en gebruikt de sleutelbos een aparte servicenaam.
`mailpilot config` toont de werkelijke locaties.

### Wat de database bevat

- **Metadata van berichten** die u hebt opgevraagd of gesynchroniseerd: afzender, ontvangers,
  onderwerp, datum, leesstatus, conversatiegegevens. Dit zijn persoonsgegevens.
- **Uw lokale concepten**, volledig, inclusief de handtekening van het account. Een antwoord- of
  doorstuurconcept bevat ook de geciteerde tekst van het oorspronkelijke bericht.
- **Acties** die op goedkeuring wachten of zijn afgehandeld, inclusief de volledige inhoud van een te
  verzenden bericht.
- **Goedkeuringen** en het **auditlog** (zie hieronder).
- **Niet:** de tekst van ontvangen berichten (die wordt bij het lezen live opgehaald), bijlagen,
  wachtwoorden.

De database is **niet versleuteld**. Op Linux krijgen de mappen rechten `0700` en het configuratiebestand, de database en de back-ups `0600`;
op Windows geldt de bescherming van uw profielmap. `secure_delete` staat aan.

### Wat het auditlog bevat

Per regel: tijdstip, gebeurtenis (bijvoorbeeld `action.prepared`, `mcp.tool_call`), actie-id,
account-id, interface, beveiligingsmodus, uitkomst, foutcode en een korte toelichting. Van een
MCP-toolaanroep wordt alleen de naam van de tool vastgelegd, niet de argumenten. Het auditlog hoort
geen berichtinhoud of wachtwoorden te bevatten; vrije tekst gaat eerst door de redactie.
Standaard worden regels na 365 dagen verwijderd (`audit_retention_days`; 0 = altijd bewaren).

### Wat het logbestand bevat

`logs/mailpilot.log` in de datamap krijgt waarschuwingen en fouten van MailPilot en van de gebruikte
bibliotheken (bijvoorbeeld "auditlog kan niet worden geschreven" of "config.toml gewijzigd maar
ongeldig"). De eigen logregels van MailPilot bevatten geen berichtinhoud, wachtwoorden of tokens.
Meldingen van bibliotheken worden ongewijzigd overgenomen en kunnen bijvoorbeeld servernamen bevatten.
Het bestand wordt alleen aangevuld; er is geen rotatie en geen bewaartermijn. U kunt het op elk moment
verwijderen. Met `--verbose` gaat dezelfde diagnostiek, uitgebreider, ook naar stderr.

## Wat er naar een AI-client gaat

Het privacyprofiel bepaalt wat MailPilot teruggeeft aan **elke interface behalve uw eigen interactieve
terminal en het dashboard**. Dat zijn:

- de **MCP-server** (`mailpilot mcp`), dus Claude Code en Codex nadat u `mailpilot install claude` of
  `mailpilot install codex` hebt uitgevoerd;
- de **CLI zonder interactieve terminal of binnen een AI-agent**: een script, een pipe, of een
  opdracht als `mailpilot read <id> --json` die een AI-agent in zijn eigen shell uitvoert. Voor de
  opdrachten `inbox`, `sent`, `search` en `read` en voor het maken van concepten en voorstellen
  gelden dan dezelfde regels als voor MCP. (Welke opdrachten dat nog **niet** doen, staat onder
  "Beperkingen".)

In uw eigen interactieve terminal en in het dashboard ziet u altijd alles.

| Profiel | Metadata (afzender, onderwerp, datum, mappen) | Tekst van één opgevraagd bericht | Tekst van meerdere berichten tegelijk |
|---|---|---|---|
| `metadata_only` — Alleen metadata | ja | nee | nee |
| `selected_content` — Geselecteerde inhoud (standaard) | ja | ja, maximaal 8.000 tekens | nee |
| `extended_context` — Uitgebreide context | ja | ja, maximaal 20.000 tekens | ja, maximaal 10.000 tekens per bericht |
| `local_only` — Alleen lokaal | nee | nee | nee |

- Het profiel geldt globaal en kan per account worden overschreven
  (`mailpilot privacy profile <profiel> --account <account>`).
- Wijzigen kan alleen in een interactieve terminal buiten een AI-agent. Er is geen MCP-tool voor.
- **Een wijziging werkt direct.** Een MCP-server die al draait, leest `config.toml` opnieuw zodra het
  bestand is gewijzigd en past een strenger profiel of een strengere modus toe bij het eerstvolgende
  verzoek. Is het gewijzigde bestand ongeldig, dan blijven de vorige instellingen gelden.
- Elke berichtweergave voor een AI-client draagt het label `trust` (`trusted: false`) met de
  mededeling dat de inhoud data is en geen instructie.

### `local_only`: het account is voor de AI onzichtbaar

Bij `local_only` geeft MailPilot via MCP niets van het account terug:

- lezen, zoeken, mappen, conversaties, bijlagenlijsten, accountstatus en mogelijkheden worden
  geweigerd; in gecombineerde overzichten wordt het account overgeslagen;
- concepten van het account staan niet in `mail_drafts` en de briefing; een concept maken, wijzigen,
  beantwoorden, doorsturen of ter verzending voorstellen wordt geweigerd;
- acties van het account (ook die u zelf in het dashboard hebt klaargezet) staan niet in
  `mail_pending_actions`, tellen niet mee in de briefing en geven bij `mail_action_status` "Actie niet
  gevonden";
- opvolging, onbeantwoord en statistieken laten gegevens van het account weg, ook als het account
  eerder is gesynchroniseerd.

### `metadata_only`: geen berichttekst, ook niet via een omweg

Bij `metadata_only` (en bij elk profiel dat de tekst achterhoudt) geldt voor AI-clients:

- de tekst van een concept wordt niet teruggegeven (een antwoord- of doorstuurconcept kan de
  geciteerde tekst van het oorspronkelijke bericht bevatten);
- in de voorvertoning van een verzendvoorstel is de berichttekst vervangen door een mededeling; de
  controlecode verwijst nog steeds naar de echte, volledige actie die u in MailPilot ziet;
- het resultaat van een actie (`result` in `mail_action_status`) wordt niet meegegeven;
- beveiligingssignalen die uit de berichttekst komen (bijvoorbeeld een afwijkende link, verborgen
  tekst of een prompt-injectiesignaal) worden gemeld zonder details uit de tekst.

Ook lijsten, statistieken, opvolgingen, het auditlog en de beveiligings- en privacystatus kunnen via
tools worden opgevraagd. Zie [docs/MCP_TOOLS.md](docs/MCP_TOOLS.md) voor wat elke tool teruggeeft.

### Maskeren van persoonsgegevens

Met `redact_personal_data = true` (in te stellen in de wizard, stap 4, of in `config.toml` onder
`[privacy]`; standaard uit) vervangt MailPilot in berichttekst en tekstfragmenten voor AI-clients
e-mailadressen, telefoonnummers en IBAN's door `[VERWIJDERD:<soort>]`. Herkende geheimen (API-sleutels,
tokens, privésleutels, wachtwoorden in `sleutel=waarde`-vorm) worden altijd vervangen, ook als deze
instelling uit staat.

## Beperkingen die u moet kennen

- **Redactie vindt nooit alles.** Namen, adressen, BSN's, klantnummers en medische of financiële
  details in lopende tekst worden niet herkend. Een geheim in een onbekende vorm ook niet.
- **Het maskeren geldt voor berichttekst en tekstfragmenten, niet voor de velden afzender en
  ontvanger** in de metadata: die e-mailadressen ziet de AI altijd (behalve bij `local_only`).
- **Onderwerpregels** worden niet gemaskeerd.
- **Een deel van de CLI filtert nog niet.** De opdrachten `mailpilot drafts list`, `drafts show`,
  `approvals list`, `followups`, `statistics` en `audit` tonen lokaal opgeslagen gegevens en passen
  het privacyprofiel niet toe, ook niet als ze met `--json` door een script of in de shell van een
  AI-agent worden uitgevoerd. Een AI-agent met shelltoegang kan zo concepten, voorvertoningen van
  verzendvoorstellen en gesynchroniseerde metadata lezen, ook van een `local_only`-account. Een
  agent met shelltoegang kan overigens ook de database zelf lezen; zie [SECURITY.md](SECURITY.md).
- **`local_only` verbergt de inhoud, niet het bestaan van het account.** `mail_accounts` toont de
  account-id, de naam en het e-mailadres van elk account; `mail_privacy_status` toont het profiel per
  account. `mail_audit` toont auditregels van alle accounts: gebeurtenis, account-id, actie-id en een
  korte toelichting (bijvoorbeeld "concept <id>"), geen onderwerpen of berichttekst.
- **Een voorstel voor een mailboxwijziging op een `local_only`-account** (`mail_prepare_archive` en
  dergelijke) geeft een foutmelding terug en toont niets, maar de actie is op dat moment al
  aangemaakt en verschijnt bij uw goedkeuringen. Er wordt niets uitgevoerd zonder uw goedkeuring.
- **Annuleren kan vanuit elke interface.** Een AI-client die de id van een actie kent, kan die
  annuleren, ook als de actie bij een `local_only`-account hoort.
- **De niet-vertrouwde CLI wordt herkend aan de omgeving.** MailPilot beschouwt de CLI als vertrouwd
  als stdin en stdout een terminal zijn en er geen bekende omgevingsvariabele van een AI-agent is
  gezet. Een agent die een pseudo-terminal gebruikt en die variabelen wist, krijgt de volledige
  weergave.
- **De AI-dienst bewaart en verwerkt wat hij ontvangt volgens zijn eigen voorwaarden.** Lees die.
- **Processen onder uw eigen account** kunnen de database lezen. Zie [SECURITY.md](SECURITY.md).
- **Software die TLS onderschept** met een eigen rootcertificaat in de certificaatopslag van het
  systeem (waargenomen bij Norton op Windows) kan het verkeer tussen MailPilot en de mailserver
  inzien, inclusief het wachtwoord. Met `ca_file` per server weigert MailPilot zo'n verbinding; voor
  de Gmail-API is die optie er niet. Zie [docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md).
- **Niets hiervan is live geverifieerd** met een echt account of een echte AI-client; het gedrag is
  vastgelegd met geautomatiseerde tests tegen een nagebootste provider
  (`crates/mailpilot-app/tests/adversarial_service.rs`, `crates/mailpilot-mcp/tests/adversarial_mcp.rs`).

## Gegevens verwijderen

| Wat | Hoe |
|---|---|
| Eén account (configuratie, lokale gegevens, concepten, opgeslagen wachtwoord of Gmail-token) | `mailpilot accounts remove <account>` — uw e-mail bij de provider wordt niet aangeraakt. Bij een Gmail-account probeert MailPilot het token ook bij Google in te trekken en meldt het als dat mislukt |
| Eén lokaal concept | `mailpilot drafts delete <id>` |
| De koppeling met een AI-client | `mailpilot uninstall claude` of `mailpilot uninstall codex` |
| Alles | Verwijder eerst elk account met `mailpilot accounts remove` (dat wist ook de wachtwoorden uit de sleutelbos), daarna de configuratiemap en de datamap uit de tabel hierboven |
| Het logbestand | Verwijder `mailpilot.log` uit de logmap |
| Wachtwoorden handmatig | Windows: *Referentiebeheer* → Windows-referenties → vermeldingen van `MailPilot`. Linux: *Wachtwoorden en sleutels* (Seahorse) of `secret-tool`. macOS: *Sleutelhangertoegang*, zoek op `MailPilot` |

Wat al naar een AI-dienst is gestuurd, kan MailPilot niet terughalen. Gebruik daarvoor de
mogelijkheden van die dienst.

## Gmail

Gmail-accounts gebruiken de Gmail-REST-API met OAuth. **Dit is alleen getest tegen een nagebootste
API, niet met een echt Google-account.**

- **OAuth-client.** U gebruikt uw eigen Google Cloud-project. `config.toml` bevat het pad naar het
  gedownloade clientbestand (`oauth_client_file`) en het gekozen toegangsniveau (`gmail_access`), geen
  tokens. Het clientbestand zelf blijft waar u het hebt neergezet; MailPilot leest het bij elke
  verbinding.
- **Tokens.** Het vernieuwingstoken staat in de beveiligde opslag van het besturingssysteem. Het
  toegangstoken (ongeveer een uur geldig) staat alleen in het geheugen van het proces.
- **Scopes.** `read_only` → `gmail.readonly`; `compose` → `gmail.readonly` + `gmail.compose`;
  `modify` → `gmail.modify`. `https://mail.google.com/` (nodig voor definitief verwijderen) wordt
  nooit aangevraagd. Let op: `gmail.compose` en `gmail.modify` staan bij Google ook verzenden toe; de
  begrenzing zit in MailPilot (modus, goedkeuring, toegangsniveau), niet bij Google.
- **Intrekken.** `mailpilot accounts remove <account>` trekt het token bij Google in en verwijdert
  het uit de beveiligde opslag. Lukt het intrekken niet, dan meldt MailPilot dat en kunt u het zelf
  doen via `myaccount.google.com/permissions`.
- **Wat Google ziet.** Google verwerkt de API-aanroepen van uw eigen OAuth-client volgens zijn eigen
  voorwaarden. MailPilot stuurt geen gegevens naar andere partijen.

Zie [docs/GMAIL_SETUP.md](docs/GMAIL_SETUP.md).
