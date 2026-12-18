# MailPilot — gebruikershandleiding

Deze handleiding is voor wie MailPilot voor het eerst gebruikt. Ze beschrijft alle opdrachten van
versie 0.1.0 en loopt de goedkeuringsstroom stap voor stap door.

MailPilot is geïnstalleerd als de opdracht `mailpilot` werkt in uw terminal. Zo niet: zie
[INSTALLATION_WINDOWS.md](INSTALLATION_WINDOWS.md) of [INSTALLATION_LINUX.md](INSTALLATION_LINUX.md).

> **Nog niet live geverifieerd.** Deze handleiding volgt de code. MailPilot is getest met
> geautomatiseerde tests tegen nagebootste servers, maar nog niet met een echt Protagonist- of
> Gmail-account, niet in een echte Claude Code- of Codex-sessie, en het dashboard nog niet in een
> echte terminal. Zie [../PROJECT_STATUS.md](../PROJECT_STATUS.md).

## 1. Begrippen

| Begrip | Betekenis |
|---|---|
| **Account** | Een mailbox die u aan MailPilot hebt gekoppeld: een IMAP/SMTP-account of een Gmail-account. Elk account heeft een korte id, bijvoorbeeld `protagonist` of `gmail`. |
| **Bericht-id** | De lange code die in lijsten onder elk bericht staat. Die geeft u mee aan `mailpilot read`. |
| **Concept** | Een bericht in voorbereiding. Concepten staan alleen lokaal in MailPilot. |
| **Actie** | Een voorstel om iets te doen dat gevolgen heeft buiten MailPilot: verzenden, archiveren, verplaatsen, markeren. |
| **Goedkeuren** | U bekijkt een actie en bevestigt haar. Pas dan voert MailPilot haar uit. |
| **Beveiligingsmodus** | Bepaalt wat er überhaupt voorbereid mag worden. Standaard `draft`. |
| **Privacyprofiel** | Bepaalt wat een AI-assistent van uw e-mail te zien krijgt. Standaard `selected_content`. |
| **MCP** | De manier waarop Claude Code en Codex met MailPilot praten. |

Twee soorten terminal zijn belangrijk:

- **Uw eigen terminal**: een venster dat u zelf opent en bedient. Alleen hier kunt u goedkeuren,
  instellingen wijzigen en wachtwoorden invoeren.
- **De terminal van een AI-agent**: opdrachten die Claude Code of Codex zelf uitvoert. MailPilot
  herkent dat en weigert daar alles wat alleen een mens mag doen. Bovendien geldt daar (en in elk
  script of elke pipe) het privacyprofiel voor `inbox`, `sent`, `search` en `read`, net als voor de
  MCP-tools. Zie §8.

## 2. Eerste keer instellen

Open uw eigen terminal en typ:

```
mailpilot setup
```

De wizard laat zien waar uw gegevens komen te staan en of de beveiligde opslag voor wachtwoorden
beschikbaar is. Daarna volgen zeven stappen. Bij elke stap antwoordt u `j` (ja) of drukt u op Enter
om over te slaan. U kunt de wizard later opnieuw uitvoeren.

1. **IMAP/SMTP-account toevoegen.** MailPilot vraagt een account-id, uw e-mailadres, een
   weergavenaam, uw afzendernaam, de IMAP-server, poort en beveiliging, de SMTP-server, poort en
   beveiliging, de gebruikersnaam en een handtekening van één regel. Daarna typt u het wachtwoord
   twee keer; het is niet zichtbaar terwijl u typt. Zie [PROTAGONIST_SETUP.md](PROTAGONIST_SETUP.md).
2. **Gmail-account toevoegen.** MailPilot vraagt het pad naar het OAuth-clientbestand van uw eigen
   Google Cloud-project, een account-id, uw Gmail-adres en een toegangsniveau, en opent daarna de
   aanmeldpagina van Google in uw browser. Bereid dit voor met [GMAIL_SETUP.md](GMAIL_SETUP.md).
3. **Beveiligingsmodus kiezen.** Zie §7.
4. **Privacyprofiel kiezen**, en of telefoonnummers, e-mailadressen en IBAN's gemaskeerd moeten
   worden in wat de AI te zien krijgt. Zie §8.
5. **Claude Code verbinden.** Zie [CLAUDE_CODE_SETUP.md](CLAUDE_CODE_SETUP.md).
6. **Codex verbinden.** Zie [CODEX_SETUP.md](CODEX_SETUP.md).
7. **Verbindingen testen.**

Controleer daarna alles met:

```
mailpilot doctor
```

## 3. Alle opdrachten

Algemene opties, bij elke opdracht te gebruiken:

| Optie | Betekenis |
|---|---|
| `--json` | machineleesbare uitvoer, zonder geheimen |
| `--no-color` | geen kleuren (de omgevingsvariabele `NO_COLOR` werkt ook) |
| `-v`, `--verbose` | uitgebreidere diagnostiek, ook op stderr (zonder deze optie gaat diagnostiek alleen naar het logbestand, zie §9) |
| `--help` | uitleg bij een opdracht, bijvoorbeeld `mailpilot drafts --help` |
| `--version` | versienummer |

Opdrachten met **[mens]** werken alleen in uw eigen interactieve terminal.

### Instellen en controleren

| Opdracht | Wat het doet |
|---|---|
| `mailpilot setup` **[mens]** | de installatiewizard |
| `mailpilot doctor` | diagnose van configuratie, database, auditlog, beveiligde opslag, per account de IMAP- en SMTP-verbinding of (bij Gmail) de autorisatie en de verbinding met de Gmail-API, de koppelingen met Claude Code en Codex, terminal, modus en profiel |
| `mailpilot config` | toont de bestandslocaties en de configuratie (bevat geen wachtwoorden) |
| `mailpilot version` | versie-informatie |

`doctor` meldt een onderdeel alleen als `[OK]` wanneer het echt is gecontroleerd. Andere uitkomsten
zijn `[WAARSCHUWING]`, `[FOUT]` en `[NIET GETEST]`.

### Accounts

| Opdracht | Wat het doet |
|---|---|
| `mailpilot accounts` of `mailpilot accounts list` | toont de accounts |
| `mailpilot accounts add` **[mens]** | voegt een IMAP/SMTP-account toe |
| `mailpilot accounts add-gmail [--client-file <pad>]` **[mens]** | voegt een Gmail-account toe via OAuth met uw eigen Google Cloud-client; zonder `--client-file` vraagt MailPilot om het pad. Zie [GMAIL_SETUP.md](GMAIL_SETUP.md) |
| `mailpilot accounts test [account]` | test IMAP en SMTP (verbinding, TLS, inloggen) of de verbinding met de Gmail-API, zonder e-mail te versturen; zonder account: alle accounts |
| `mailpilot accounts password <account>` **[mens]** | stelt het wachtwoord in, met verborgen invoer |
| `mailpilot accounts password <account> --smtp` **[mens]** | stelt een apart SMTP-wachtwoord in; zonder apart SMTP-wachtwoord gebruikt MailPilot het IMAP-wachtwoord |
| `mailpilot accounts remove <account>` **[mens]** | verwijdert het account uit MailPilot: configuratie, lokale gegevens, concepten en het opgeslagen wachtwoord of token. Bij een Gmail-account wordt het token ook bij Google ingetrokken; lukt dat niet, dan meldt MailPilot dat. Uw e-mail bij de provider blijft staan. |

De opdrachten `accounts password` zijn voor IMAP/SMTP-accounts; een Gmail-account heeft geen
wachtwoord in MailPilot.

**In de app** kunt u een account ook bewerken of verwijderen: klik op het tandwiel ⚙ naast het
account. Het e-mailadres, de servers, de gebruikersnaam, het wachtwoord, uw naam, de weergavenaam en
de handtekening zijn aan te passen; de account-id niet. Een leeg wachtwoordveld houdt het huidige
wachtwoord. Wijzigt u het adres of de ontvangstserver, dan waarschuwt de app eerst: de lokale kopie
van dat account wordt geleegd en opnieuw opgehaald, en verzendvoorstellen die nog met het oude adres
klaarstaan, worden bij goedkeuren geweigerd. Bij een Gmail-account zijn alleen uw naam, de
weergavenaam en de handtekening aan te passen. Instellingen die alleen in `config.toml` staan
(`ca_file`, mapnamen, een privacyprofiel per account) blijven behouden; `ca_file` alleen zolang de
server hetzelfde blijft. Verwijderen in de app doet hetzelfde als `mailpilot accounts remove`.

#### Alleen uw eigen CA vertrouwen: `ca_file`

Standaard controleert MailPilot het certificaat van de mailserver tegen de certificaatopslag van uw
besturingssysteem. Met `ca_file` vertrouwt MailPilot voor die ene server **alleen** de CA-certificaten
uit het opgegeven PEM-bestand; de certificaatopslag van het systeem telt dan niet meer mee. De
controle van het certificaat en van de servernaam blijft volledig aan. Dat is bedoeld voor:

- een zelf gehoste mailserver met een eigen CA;
- een computer waarop andere software (bijvoorbeeld antivirus) TLS-verbindingen onderschept: met
  `ca_file` weigert MailPilot zo'n onderschepte verbinding in plaats van haar stil te accepteren. Zie
  [TROUBLESHOOTING.md](TROUBLESHOOTING.md).

De optie staat per server in `config.toml` en wordt niet door de wizard gevraagd:

```toml
[accounts.protagonist.imap]
host = "mail.example.nl"
port = 993
security = "tls"
username = "u@example.nl"
ca_file = "C:/Users/u/certs/mail-ca.pem"

[accounts.protagonist.smtp]
host = "mail.example.nl"
port = 587
security = "starttls"
username = "u@example.nl"
ca_file = "C:/Users/u/certs/mail-ca.pem"
```

Het bestand bevat het CA-certificaat (of de CA-keten) waarmee het servercertificaat is ondertekend, in
PEM-vorm. Of een los servercertificaat (zonder CA) als `ca_file` werkt, is niet getest. Vernieuwt uw
provider van CA, dan mislukt de verbinding tot u het bestand bijwerkt. Voor Gmail-accounts bestaat
deze optie niet. `ca_file` is getest tegen een lokale testserver, niet tegen een echte provider.

### Lezen en zoeken

| Opdracht | Wat het doet |
|---|---|
| `mailpilot inbox` | nieuwste berichten van alle accounts samen |
| `mailpilot sent` | recent verzonden berichten |
| `mailpilot search <zoektekst>` | zoekt berichten |
| `mailpilot read <id>` | toont één bericht |
| `mailpilot read <id> --risk` | toont ook de volledige risicoanalyse |

Opties bij `inbox`, `sent` en `search`:

| Optie | Betekenis |
|---|---|
| `--account <account>` | alleen dit account |
| `--limit <n>` | maximaal aantal berichten (standaard 25, hoogstens 200) |
| `--unread` | alleen ongelezen |

Extra opties bij `search`:

| Optie | Betekenis |
|---|---|
| `--from <afzender>` | alleen berichten van deze afzender |
| `--folder <map>` | `inbox`, `sent`, `drafts`, `trash`, `archive`, `junk` of een mapnaam |

Voorbeelden:

```
mailpilot inbox --unread --limit 10
mailpilot search factuur --from boekhouder --folder inbox
mailpilot read <id> --risk
```

In een lijst staat per bericht: een bolletje als het ongelezen is, datum of tijd, account, afzender,
een paperclip bij bijlagen en het onderwerp. Op de regel eronder staat de bericht-id.

Draait de opdracht niet in uw eigen interactieve terminal (script, pipe, of de shell van een
AI-agent), dan geldt het privacyprofiel: een `local_only`-account wordt geweigerd of overgeslagen en
bij `metadata_only` ontbreekt de berichttekst.

`mailpilot read` toont afzender, ontvangers, datum, account, map, bijlagen (naam, type, grootte) en de
tekst. HTML-berichten worden als platte tekst getoond. Als het Reply-To-adres afwijkt van de
afzender, staat dat erbij. Bij beveiligingssignalen verschijnt een waarschuwing; `--risk` toont de
details. Externe afbeeldingen en links worden nooit geladen.

### Concepten

| Opdracht | Wat het doet |
|---|---|
| `mailpilot drafts` of `mailpilot drafts list [--account <account>]` | toont de lokale concepten |
| `mailpilot drafts show <id>` | toont één concept |
| `mailpilot drafts new --account <account> --to <adres>... --subject <onderwerp> [--body <tekst>]` | maakt een concept |
| `mailpilot drafts delete <id>` | verwijdert een lokaal concept |
| `mailpilot drafts send <id>` | stelt voor het concept te verzenden; daarna goedkeuren met `mailpilot approvals` |
| `mailpilot drafts push <id>` | zet een kopie van het concept in de map Concepten op de server (alleen als `allow_provider_drafts` aan staat) |

Zonder `--body` vraagt `drafts new` de tekst interactief: typ uw bericht en sluit af met een regel
met alleen een punt (`.`).

```
mailpilot drafts new --account protagonist --to jan@example.nl --subject "Afspraak donderdag"
```

De handtekening van het account (`signature` in `config.toml`) wordt bij het maken van een concept
onder de tekst gezet, na een regel met `-- `. Zij is daarmee gewoon onderdeel van het concept: u ziet
haar in `drafts show` en in het goedkeuringsscherm, en bij het verzenden wordt er niets meer
toegevoegd. Bij een antwoord staat de handtekening boven het citaat.

`drafts send` verzendt **niet**. Het maakt een actie die u daarna goedkeurt (§4). Dat werkt alleen in
de modus `approval` of `automation`.

- Per concept kan maar **één** verzendvoorstel tegelijk openstaan. Een tweede poging geeft
  `Voor dit concept wacht al een verzendvoorstel op goedkeuring.` Annuleer het eerste als u het wilt
  vervangen.
- Bij een **Gmail-account** wordt een concept met BCC-ontvangers geweigerd
  (`BCC wordt bij Gmail-accounts in deze versie niet ondersteund.`).

#### Concept naar de server: `drafts push`

Concepten staan standaard alleen in MailPilot. Wilt u een concept ook in een andere mailclient zien,
bijvoorbeeld Thunderbird, dan zet `mailpilot drafts push <id>` een kopie in de map Concepten op de
server. Er wordt niets verzonden. Dit staat standaard uit; zet het zelf aan in `config.toml`:

```toml
[security]
allow_provider_drafts = true
```

- Het werkt in de modi `draft`, `approval` en `automation`, niet in `observer`. Staat de instelling
  uit, dan zegt MailPilot `Concepten worden alleen lokaal opgeslagen. Opslaan bij de provider staat
  uit in de instellingen (allow_provider_drafts).`
- MailPilot vindt de map Concepten via de server of aan de naam (`Drafts`, `Concepten`). Lukt dat
  niet, stel haar dan in onder `[accounts.<id>.folders] drafts = "..."`.
- Elke push zet een **nieuwe** kopie in Concepten. MailPilot vervangt of verwijdert nooit een eerdere
  kopie: u kunt die in de andere mailclient hebben aangepast, en bij Gmail is een verwijderd concept
  meteen definitief weg. Pusht u hetzelfde concept opnieuw, dan meldt MailPilot dat de vorige kopie
  nog in de map staat; verwijder die zo nodig zelf in uw mailclient.
- BCC-ontvangers staan in de kopie als `Bcc`-regel, zodat de mailclient die het concept later
  verstuurt ze ook bereikt. Een concept zonder ontvanger wordt ook opgeslagen (zonder `To`).
- Het concept is platte tekst, met de handtekening van het account als tekst. Een HTML-handtekening
  met logo of foto voegt MailPilot niet toe, en een mailclient als Thunderbird zet zijn eigen
  handtekening niet onder een concept dat al bestaat.
- De opdracht vraagt geen bevestiging. Staat de instelling aan, dan kan ook een script of de shell van
  een AI-assistent hem uitvoeren. Er is geen MCP-tool voor. Het privacyprofiel geldt wel: buiten uw
  eigen interactieve terminal wordt een concept van een account met `local_only` geweigerd.
- Met `--json` krijgt u `provider_id` (de id van de nieuwe kopie) en `earlier_copy_left`.
- Alleen getest tegen een nagebootste IMAP-server en een nagebootste Gmail-API; niet met een echte
  server, een echt Google-account of een echte Thunderbird.

Draait de opdracht niet in uw eigen interactieve terminal, dan passen `drafts list` en
`drafts show` het privacyprofiel toe, net als `inbox` en `read`; zie [../PRIVACY.md](../PRIVACY.md).

### Overzicht en analyse

| Opdracht | Wat het doet |
|---|---|
| `mailpilot sync [--account <account>]` | haalt de gegevens (afzender, onderwerp, datum; geen berichttekst) van de nieuwste berichten in Inbox en Verzonden op en bewaart die lokaal |
| `mailpilot followups [--account <account>]` | verzonden berichten waarop geen antwoord is waargenomen |
| `mailpilot statistics [--account <account>] [--days <n>]` | ontvangen en verzonden per dag (standaard 14 dagen), berichten per account, concepten, openstaande acties, drukste dag |

`followups` en `statistics` rekenen op de lokaal gesynchroniseerde gegevens. Voer eerst
`mailpilot sync` uit voor actuele uitkomsten. Een ontbrekend antwoord in MailPilot bewijst niet dat er
niet via een ander kanaal is gereageerd.

`followups`, `statistics`, `approvals list` en `audit` tonen lokaal opgeslagen gegevens. Draaien ze
niet in uw eigen interactieve terminal (script, shell van een AI-agent), dan passen ze het
privacyprofiel toe.

### Beveiliging en privacy

| Opdracht | Wat het doet |
|---|---|
| `mailpilot security` of `mailpilot security status` | modus, wachtwoordopslag, openstaande goedkeuringen, auditlog, recent geblokkeerde verzoeken, beperkingen |
| `mailpilot security mode <modus>` **[mens]** | wijzigt de modus: `observer`, `draft`, `approval` of `automation` |
| `mailpilot privacy` of `mailpilot privacy status` | het actieve privacyprofiel, per account |
| `mailpilot privacy profile <profiel> [--account <account>]` **[mens]** | wijzigt het profiel: `metadata_only`, `selected_content`, `extended_context` of `local_only` |
| `mailpilot audit [--limit <n>] [--verify]` | toont het auditlog (standaard 30 regels); `--verify` controleert de hash-keten |

### Goedkeuren

| Opdracht | Wat het doet |
|---|---|
| `mailpilot approvals` | in uw eigen terminal: begint met beoordelen; anders: toont alleen de lijst |
| `mailpilot approvals list` | toont openstaande acties |
| `mailpilot approvals review` **[mens]** | beoordeelt openstaande acties één voor één |
| `mailpilot approvals cancel <actie-id>` | annuleert een actie |
| `mailpilot approvals resolve <actie-id>` **[mens]** | legt de uitkomst vast van een actie met onbekende uitkomst |

### AI-koppelingen

| Opdracht | Wat het doet |
|---|---|
| `mailpilot install claude` **[mens]** | koppelt MailPilot aan Claude Code |
| `mailpilot install codex` **[mens]** | koppelt MailPilot aan Codex |
| `mailpilot uninstall claude` **[mens]** | verwijdert de koppeling met Claude Code |
| `mailpilot uninstall codex` **[mens]** | verwijdert de koppeling met Codex |
| `mailpilot mcp` | start de MCP-server op stdio. Deze opdracht typt u niet zelf; Claude Code en Codex starten haar. |

### Dashboard

| Opdracht | Wat het doet |
|---|---|
| `mailpilot dashboard` | het terminaldashboard |
| `mailpilot` (zonder opdracht) | opent in een interactieve terminal het dashboard; anders een korte aanwijzing |

Het dashboard is geïmplementeerd en met een testterminal getest, maar **nog niet in een echte
terminal bediend**. Reken op ruwe kanten en val bij twijfel terug op de subcommando's uit deze
handleiding. Er zijn daarom ook nog geen screenshots.

**Schermen** (toetsen `1` tot en met `8`): Dashboard, Inbox, Concepten, Goedkeuringen, Opvolging,
Statistieken, Security, Instellingen.

**Sneltoetsen.** Deze lijst volgt de code; in het dashboard zelf toont `?` de actuele lijst.

| Toets | Functie |
|---|---|
| `1`–`8` | direct naar een scherm |
| `Tab` | wisselen tussen navigatie en inhoud |
| `Enter` | openen |
| `Esc` | terug |
| `/` | zoeken |
| `:` of `Ctrl+P` | opdrachtpalet |
| `?` | help |
| `S` | synchroniseren |
| `Ctrl+F` | accountfilter wisselen |
| `N` | nieuw concept |
| `R` / `Shift+R` | antwoord / allen antwoorden voorbereiden |
| `F` | doorsturen voorbereiden |
| `A` | archiveren voorbereiden |
| `D` | naar prullenbak voorbereiden |
| `L` / `U` | gelezen / ongelezen voorbereiden |
| `G` / `W` / `X` | goedkeuren / afwijzen / annuleren (scherm Goedkeuringen) |
| `Ctrl+S` / `Ctrl+V` | concept opslaan / verzending voorbereiden (editor) |
| `Q` | afsluiten |

Ook in het dashboard worden acties met gevolgen eerst voorbereid en pas na uw goedkeuring met een
bevestigingscode uitgevoerd. Goedkeuren en instellingen wijzigen kan alleen als het dashboard in een
interactieve terminal buiten een AI-agent draait.

## 4. De goedkeuringsstroom, stap voor stap

Dit is het hart van MailPilot: een AI-assistent kan iets voorstellen, maar alleen u kunt het laten
gebeuren.

### Voorwaarde

De beveiligingsmodus moet `approval` zijn (of `automation`, dat nu hetzelfde doet). In de
standaardmodus `draft` worden voorstellen geweigerd. Wijzigen doet u in uw eigen terminal:

```
mailpilot security mode approval
```

### Stap 1 — er ontstaat een voorstel

U vraagt in Claude Code bijvoorbeeld: *"Zet een antwoord klaar voor Jan en stel voor het te
verzenden."* De assistent maakt een concept en daarna een actie. Of u doet het zelf:

```
mailpilot drafts send <concept-id>
```

De assistent hoort nu te zeggen dat het bericht **klaarstaat voor goedkeuring**. Er is nog niets
verzonden.

### Stap 2 — open uw eigen terminal

Niet de terminal waarin de AI-agent werkt, maar een venster dat u zelf opent.

```
mailpilot approvals
```

MailPilot weigert dit als de opdracht niet in een interactieve terminal draait, of als hij een
AI-agentomgeving herkent.

### Stap 3 — lees de actie

MailPilot toont elke actie volledig:

```
━━━ Actie 1 van 1 ━━━
ACTIE WACHT OP GOEDKEURING

Actie:      E-mail verzenden
Account:    protagonist
Actie-ID:   …
Controle:   …
Verloopt:   …
Van:        …
Aan:        …
CC:         Geen
BCC:        Geen
…
```

Lees vooral:

- **Van** en **Aan/CC/BCC**: klopt de afzender, en zijn dit precies de ontvangers die u bedoelt?
- **Onderwerp en tekst**: de tekst wordt volledig getoond, niets wordt ingekort.
- **Markeringen** zoals `⟨ESC⟩` of `⟨U+202E⟩`: dat zijn onzichtbare of misleidende tekens die
  zichtbaar zijn gemaakt. Een gewoon bericht bevat ze niet. Wijs bij twijfel af.
- **Controle**: een korte code. Dezelfde code staat in wat de AI-assistent u liet zien
  (`check_code`); zo ziet u dat het om hetzelfde voorstel gaat.

### Stap 4 — kies

```
Keuze [g]oedkeuren  [a]fwijzen  [o]verslaan  [s]toppen:
```

| Toets | Gevolg |
|---|---|
| `g` | goedkeuren (zie stap 5) |
| `a` | afwijzen; de actie wordt niet uitgevoerd |
| `o` | overslaan; de actie blijft wachten |
| `s` | stoppen met beoordelen |

### Stap 5 — typ de bevestigingscode

Na `g` toont MailPilot een willekeurige code van vier letters:

```
Typ ter bevestiging de code KRTM :
```

Typ de code over en druk op Enter. Bij een verkeerde code wordt niet goedgekeurd en kunt u opnieuw
kiezen.

### Stap 6 — het resultaat

MailPilot voert de actie direct uit en meldt het resultaat:

| Melding | Betekenis |
|---|---|
| **Uitgevoerd** | gelukt. Bij verzenden staat het Message-ID erbij; het concept is verwijderd en er is een kopie in Verzonden geplaatst (als dat mislukt, staat dat erbij). |
| **Mislukt** | niet uitgevoerd; de reden staat erbij. |
| **Onbekende uitkomst** | de verbinding viel weg op een moment waarop niet vast te stellen is of het bericht is verzonden. MailPilot verzendt **niet** automatisch opnieuw. Zie stap 7. |

### Stap 7 — bij een onbekende uitkomst

```
mailpilot approvals list
mailpilot approvals resolve <actie-id>
```

MailPilot zoekt het bericht eerst in de map Verzonden. Wordt het gevonden, dan is de actie daarmee
afgehandeld. Zo niet, dan vraagt MailPilot het aan u:

```
Is het bericht aangekomen? [v]erzonden / [n]iet verzonden / [o]verslaan:
```

Controleer bij de ontvanger of in uw webmail voordat u antwoordt.

### Goed om te weten

- De bevestigingscode komt van de toevalsgenerator van het besturingssysteem. Is die niet
  beschikbaar, dan weigert `mailpilot approvals` goed te keuren.
- Een actie wacht standaard hoogstens **één uur** op goedkeuring en verloopt daarna.
- Een goedkeuring geldt voor **exact de getoonde inhoud** en maar **één keer**.
- Wilt u iets aanpassen? Annuleer of wijs af, pas het concept aan en maak een nieuw voorstel.
- Als u de modus intussen hebt teruggezet naar `draft` of `observer`, kan een openstaande actie niet
  meer worden goedgekeurd of uitgevoerd.
- Eén actie bevat alleen berichten van één account.
- Annuleren kan altijd, ook door de AI-assistent: dat maakt de situatie alleen veiliger.
- Wat u goedkeurt is precies wat verzonden wordt, inclusief de handtekening. Past de AI-assistent het
  concept aan nadat het voorstel is gemaakt, dan verandert het voorstel niet mee.

## 5. Werken met Claude Code of Codex

Na het koppelen typt u in de AI-client gewoon wat u wilt:

- "Goedemorgen, neem mijn inbox met me door."
- "Welke berichten heb ik nog niet beantwoord?"
- "Vat het laatste bericht van de boekhouder samen. Is er iets verdachts aan?"
- "Zet een antwoord klaar waarin ik de afspraak bevestig."
- "Welke nieuwsbrieven kunnen weg? Stel voor om ze te archiveren."

De assistent kan lezen, zoeken, samenvatten, concepten maken en acties voorstellen. De assistent kan
**niet** verzenden, goedkeuren, definitief verwijderen, instellingen wijzigen of wachtwoorden zien.
Alle tools staan in [MCP_TOOLS.md](MCP_TOOLS.md).

Behandel een samenvatting van de assistent als een hulpmiddel: bij twijfel leest u het bericht zelf
met `mailpilot read <id>`.

## 6. Beveiligingssignalen

Bij het lezen van een bericht controleert MailPilot op bekende kenmerken van misleiding, onder meer:

- een Reply-To-adres op een ander domein dan de afzender;
- een afzendernaam die een ander adres toont dan het werkelijke adres;
- een afzenderdomein met gemengde tekensets of punycode (mogelijk nagebootst);
- een mislukte SPF-, DKIM- of DMARC-controle volgens de headers (MailPilot kan niet nagaan wie die
  header heeft toegevoegd);
- links waarvan de zichtbare tekst afwijkt van het doel, of met een `@` in het adres;
- verzoeken om inloggegevens of betalingen, en dreigend of urgent taalgebruik;
- bijlagen die uitvoerbaar zijn, macro's kunnen bevatten, een dubbele extensie hebben of een archief
  zijn;
- verborgen tekst in de HTML;
- tekst die een instructie aan een AI lijkt te zijn (prompt-injectie);
- terminal-besturingsreeksen en tekens die de leesrichting omdraaien (die worden verwijderd).

Dit zijn **signalen, geen oordelen**. Geen signaal betekent niet dat een bericht veilig is, en een
signaal betekent niet dat het kwaadaardig is. MailPilot opent nooit een link.

## 7. Beveiligingsmodi

| Modus | Wat kan |
|---|---|
| `observer` | Alleen lezen, zoeken en analyseren. Geen concepten, geen voorstellen. |
| `draft` (standaard) | Lezen en lokale concepten maken. Geen verzending of mailboxwijzigingen. |
| `approval` | Verzenden en mailboxwijzigingen als voorstel, uitgevoerd na uw goedkeuring. |
| `automation` | Bedoeld als Approval plus vooraf goedgekeurde, begrensde regels. Die regels zijn **gepland**; nu werkt deze modus exact als `approval`. |

Begin met `draft`. Schakel naar `approval` wanneer u wilt dat er iets verzonden of opgeruimd kan
worden, en gerust weer terug.

## 8. Privacyprofielen

| Profiel | De AI-assistent ziet |
|---|---|
| `metadata_only` | afzender, onderwerp, datum en leesstatus |
| `selected_content` (standaard) | ook de tekst van een bericht dat expliciet wordt opgevraagd |
| `extended_context` | ook de tekst van volledige conversaties |
| `local_only` | niets van dit account: geen berichten, concepten of acties |

Het profiel geldt voor alles behalve uw eigen interactieve terminal en het dashboard:

- voor de MCP-tools van Claude Code en Codex;
- voor de CLI zodra die in een script, een pipe of de shell van een AI-agent draait, bij alle opdrachten die e-mail
  of lokaal opgeslagen gegevens tonen (`inbox`, `sent`, `search`, `read`, `drafts`, `approvals list`,
  `followups`, `statistics` en `audit`).

In uw eigen terminal ziet u altijd alles.

**Een wijziging werkt direct.** Wijzigt u de beveiligingsmodus of het privacyprofiel terwijl Claude
Code of Codex al met MailPilot verbonden is, dan hoeft u de AI-client niet opnieuw te starten: de
draaiende MCP-server leest `config.toml` opnieuw bij het eerstvolgende verzoek. Dat geldt ook als u
het bestand met een teksteditor aanpast. Bevat het bestand dan een fout, dan negeert de draaiende
server de wijziging en blijven de vorige instellingen gelden (er komt een regel in het logbestand);
een nieuw gestarte `mailpilot`-opdracht geeft de foutmelding wel.

Lees [../PRIVACY.md](../PRIVACY.md) voor de details en de beperkingen.

## 9. Waar staan mijn gegevens?

```
mailpilot config
```

toont de locaties van het configuratiebestand, de database en de logmap. Wachtwoorden en het
Gmail-token staan in de beveiligde opslag van uw besturingssysteem, nooit in een bestand van
MailPilot.

In de logmap staat `mailpilot.log` met waarschuwingen en fouten (geen berichtinhoud of wachtwoorden in
de eigen meldingen van MailPilot). Het bestand wordt alleen aangevuld; u kunt het weggooien. Met
`--verbose` verschijnt uitgebreidere diagnostiek ook op stderr. De omgevingsvariabele `MAILPILOT_LOG`
(bijvoorbeeld `MAILPILOT_LOG=debug`) bepaalt het detailniveau; de instelling `[logging] level` in
`config.toml` wordt in deze versie niet gelezen.

`config.toml` kunt u met een teksteditor aanpassen, bijvoorbeeld voor een handtekening, afwijkende
mapnamen of `ca_file`. Een draaiende MCP-server neemt de wijziging direct over (zie §8). MailPilot leest het bestand streng: een onbekende sleutel of een typefout geeft een
foutmelding in plaats van stilzwijgend te worden genegeerd, en een wachtwoord in het bestand wordt
geweigerd.

## 10. Hulp

- `mailpilot <opdracht> --help`
- `mailpilot doctor`
- [TROUBLESHOOTING.md](TROUBLESHOOTING.md)
