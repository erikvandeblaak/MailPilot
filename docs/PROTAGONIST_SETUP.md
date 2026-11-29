# Een Protagonist-mailbox koppelen

Deze handleiding koppelt een mailbox bij Protagonist aan MailPilot via IMAP (lezen) en SMTP
(verzenden). Dezelfde stappen werken voor andere IMAP/SMTP-providers, met hun eigen instellingen.

## Wat u nodig hebt

| Gegeven | Waarde | Waar u het vindt |
|---|---|---|
| E-mailadres | uw volledige adres | — |
| Wachtwoord | het wachtwoord van de mailbox | — |
| Servernaam | **per klant verschillend** | klantenpaneel van Protagonist: **Domeinen → Mailserver instellingen** |
| IMAP | poort **993**, **SSL/TLS** | door Protagonist gedocumenteerd |
| SMTP | poort **587**, **STARTTLS** | door Protagonist gedocumenteerd |
| Gebruikersnaam | uw **volledige e-mailadres** | door Protagonist gedocumenteerd |

**Let op de servernaam.** De servernaam die in de kennisbank van Protagonist als voorbeeld staat, is
alleen een voorbeeld. Neem de naam over uit uw eigen klantenpaneel. MailPilot controleert het
TLS-certificaat van de server; met een servernaam die niet bij het certificaat hoort, weigert
MailPilot de verbinding.

## Stap voor stap

Open uw **eigen terminal** (niet binnen Claude Code of Codex) en typ:

```
mailpilot accounts add
```

(Of kies stap 1 in `mailpilot setup`; dat is dezelfde procedure.)

MailPilot stelt de volgende vragen. Tussen vierkante haken staat de standaardwaarde; druk op Enter
om die over te nemen.

| Vraag | Wat u invult |
|---|---|
| `Account-id (korte naam) [protagonist]` | Enter, of een eigen korte naam (kleine letters, cijfers, `-`, `_`) |
| `E-mailadres` | uw volledige e-mailadres |
| `Weergavenaam in MailPilot [Protagonist]` | Enter, of een eigen naam |
| `Afzendernaam (zoals ontvangers die zien)` | bijvoorbeeld uw voor- en achternaam |
| `IMAP-server (bijv. uit het klantenpaneel)` | de servernaam uit **Domeinen → Mailserver instellingen** |
| `IMAP-poort [993]` | Enter |
| `IMAP-beveiliging (tls/starttls) [tls]` | Enter |
| `SMTP-server [<de IMAP-server>]` | Enter als de SMTP-server dezelfde naam heeft; anders de naam uit het klantenpaneel |
| `SMTP-poort [587]` | Enter |
| `SMTP-beveiliging (tls/starttls) [starttls]` | Enter |
| `Gebruikersnaam [<uw e-mailadres>]` | Enter |
| `Handtekening (één regel, leeg = geen; …)` | optioneel |
| `IMAP-wachtwoord` en `Herhaal` | het wachtwoord van de mailbox; u ziet niets terwijl u typt |

Daarna slaat MailPilot het account op en test de verbinding:

```
✓ Account 'protagonist' opgeslagen.
Verbinding met protagonist (IMAP) ... OK
Verbinding met protagonist (SMTP, zonder te verzenden) ... OK
```

De SMTP-test maakt verbinding, start TLS en logt in. Er wordt geen e-mail verzonden.

### Alles in één opdracht

U kunt alle antwoorden vooraf meegeven. Dan typt u alleen nog uw wachtwoord (twee keer, verborgen):

```powershell
mailpilot accounts add --id protagonist --email naam@uwdomein.example `
  --display-name Protagonist --sender-name "Uw Naam" `
  --imap-host servernaam-uit-uw-klantenpaneel.example --imap-port 993 --imap-security tls `
  --smtp-port 587 --smtp-security starttls --signature ""
```

Ook zo werkt het alleen in uw eigen terminal, niet vanuit een AI-assistent. Een wachtwoord kan nooit
als optie worden meegegeven.

## Controleren

```
mailpilot doctor
mailpilot inbox --account protagonist
```

## Waar de gegevens terechtkomen

- De accountinstellingen staan in `config.toml` onder `[accounts.protagonist]`, zonder wachtwoord.
- Het wachtwoord staat in de beveiligde opslag van uw besturingssysteem (Windows Credential Manager
  of de Secret Service op Linux). MailPilot schrijft het nooit naar een bestand.

Zo ziet het account er in `config.toml` uit (de servernaam is hier een fictief voorbeeld):

```toml
[accounts.protagonist]
provider = "imap_smtp"
display_name = "Protagonist"
email = "u@uwdomein.example"
sender_name = "Uw Naam"
enabled = true

[accounts.protagonist.imap]
host = "servernaam-uit-uw-klantenpaneel.example"
port = 993
security = "tls"
username = "u@uwdomein.example"

[accounts.protagonist.smtp]
host = "servernaam-uit-uw-klantenpaneel.example"
port = 587
security = "starttls"
username = "u@uwdomein.example"
```

## Later aanpassen

| Wat | Hoe |
|---|---|
| Wachtwoord wijzigen | `mailpilot accounts password protagonist` |
| Apart SMTP-wachtwoord | `mailpilot accounts password protagonist --smtp` |
| Verbinding opnieuw testen | `mailpilot accounts test protagonist` |
| Handtekening (ook meerregelig) | `signature = "…"` onder `[accounts.protagonist]` in `config.toml` |
| Afwijkende mapnamen | zie hieronder |
| Account verwijderen | `mailpilot accounts remove protagonist` |

### Mappen voor Verzonden, Prullenbak, Archief

MailPilot herkent de speciale mappen aan de kenmerken die de server meegeeft, of anders aan gangbare
namen (bijvoorbeeld `Sent`, `Verzonden`, `Trash`, `Prullenbak`, `Archive`, `Archief`). Herkent
MailPilot een map niet, dan meldt het dat, bijvoorbeeld *"Deze account heeft geen archiefmap."* Stel
de map dan zelf in:

```toml
[accounts.protagonist.folders]
sent = "Sent"
trash = "Trash"
archive = "Archive"
drafts = "Drafts"
junk = "Junk"
```

Gebruik de mapnamen zoals uw mailbox ze kent; een AI-client kan ze opvragen met `mail_list_folders`.

## Wat niet is geverifieerd

Deze punten over Protagonist zijn bij het schrijven **niet** nagegaan (zie
[SOURCES.md](SOURCES.md), "Nog te verifiëren"). Ze worden hier daarom niet als feit gepresenteerd:

- of SMTP ook op poort 465 beschikbaar is;
- verzendlimieten (per uur, per dag, aantal ontvangers, berichtgrootte);
- of er tweestapsverificatie of app-wachtwoorden voor mailboxen bestaan;
- of het TLS-certificaat ook geldig is voor `mail.<uwdomein>`. Gebruik daarom de servernaam uit het
  klantenpaneel.

## Problemen

| Melding | Wat te doen |
|---|---|
| `Inloggen bij <server> is geweigerd.` | Controleer dat de gebruikersnaam het volledige e-mailadres is en stel het wachtwoord opnieuw in. |
| `Kan geen verbinding maken met <server>.` | Controleer de servernaam, de poort en uw internetverbinding. |
| Een TLS- of certificaatfout | De servernaam komt niet overeen met het certificaat, of poort en beveiliging passen niet bij elkaar (993 hoort bij `tls`, 587 bij `starttls`). |

Meer in [TROUBLESHOOTING.md](TROUBLESHOOTING.md).
