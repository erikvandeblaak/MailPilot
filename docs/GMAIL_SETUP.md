# Gmail koppelen

> **Status: geïmplementeerd, niet live geverifieerd.** De Gmail-koppeling zit in MailPilot 0.1.0
> (crate `mailpilot-gmail`, opdracht `mailpilot accounts add-gmail`).
>
> | | |
> |---|---|
> | Geïmplementeerd | OAuth met loopback en PKCE, lezen, zoeken, conversaties, labels, archiveren, prullenbak, herstellen, verzenden |
> | Geautomatiseerd getest | De REST-client en de provider tegen een **lokale nagebootste API** (`crates/mailpilot-gmail/tests/mock_api.rs`); PKCE, de autorisatie-URL en het ontleden van de redirect met unit tests |
> | Niet getest | De volledige aanmelding in de browser, de token-uitwisseling met Google en het intrekken van een token |
> | Live geverifieerd | **Nee.** MailPilot heeft nog nooit verbinding gemaakt met een echt Google-account |
>
> De stappen in de Google Cloud Console hieronder zijn op 2026-11-29 onderzocht via een samenvattende
> tool; namen van knoppen en menu's kunnen afwijken. De stappen in MailPilot zelf volgen de code. Reken
> erop dat de eerste echte koppeling nog iets aan het licht kan brengen.

## Waarom dit bewerkelijker is dan IMAP

MailPilot benadert Gmail via de Gmail-REST-API met OAuth 2.0, niet via IMAP met een wachtwoord.
Bijna alle bruikbare Gmail-scopes zijn door Google als *restricted* aangemerkt. Een gedeelde
OAuth-client van MailPilot zou verificatie door Google en waarschijnlijk een jaarlijkse
beveiligingsbeoordeling vragen. Daarom: **u maakt uw eigen Google Cloud-project** met een eigen
OAuth-client van het type *Desktop app*. MailPilot levert geen client-id mee
([adr/0007-gmail-oauth-personal-mode.md](adr/0007-gmail-oauth-personal-mode.md)).

- U bent eigenaar van de client en het quotum en kunt de toegang zelf intrekken in uw Google-account.
- De eerste installatie kost een paar minuten in de Google Cloud Console.

## Overzicht

| Onderdeel | Hoe het werkt |
|---|---|
| Toegang | Gmail-REST-API (`gmail.googleapis.com`), rechtstreeks via HTTPS |
| Inloggen | OAuth 2.0 in uw systeembrowser, met een tijdelijke luisteraar op `127.0.0.1` (willekeurige poort), PKCE (S256) en een willekeurige `state` die wordt gecontroleerd |
| Opslag van het token | het vernieuwingstoken in de beveiligde opslag van uw besturingssysteem; het toegangstoken alleen in het geheugen |
| In `config.toml` | `provider = "gmail"`, `oauth_client_file` (pad naar het JSON-bestand) en `gmail_access`; geen tokens |
| Definitief verwijderen | nooit; de scope `https://mail.google.com/` wordt niet aangevraagd |

## Stap 1 — Google Cloud-project en OAuth-client

Kies één van de twee routes.

### Route A — Personal mode (aanbevolen voor één eigen mailbox)

Het Google Auth Platform kent sinds 2026 een *Personal mode*: beperkt tot het Google-account dat het
project aanmaakt, zonder verificatie, zonder waarschuwingsscherm voor niet-geverifieerde apps en
**zonder het verlopen van het token na zeven dagen**.

1. Log in met het Google-account waarvan MailPilot de mail gaat lezen en open
   `https://console.cloud.google.com/auth/overview/personal`.
2. Kies bij "Personal mode project" een bestaand project of **Create a new project**.
3. Kies als applicatietype **Desktop app**.
4. Er is een optioneel vinkje **"Use this client for an AI-powered agent"**. Die keuze is later niet
   te wijzigen. Wat hier de juiste keuze is voor MailPilot, is **niet onderzocht en niet getest**.
5. Accepteer de voorwaarden en klik **Continue**.
6. Klik in het venster "OAuth client created" op **Download JSON**. Het volledige client secret is na
   het sluiten van dit venster niet meer in te zien. Bewaar het bestand op een vaste plek, buiten
   mappen die u deelt of in versiebeheer zet.
7. Controleer dat de **Gmail API** is ingeschakeld. Personal mode schakelt de kern-API's doorgaans
   automatisch in, maar niet altijd; schakel zo nodig "Gmail API" in via de API Library.

Kanttekeningen:

- De keuze voor Personal mode is **per project onomkeerbaar**.
- Alleen het account dat het project aanmaakte kan toestemming geven; andere accounts krijgen de
  fout `client_user_mismatch`. Een tweede Gmail-account vraagt een tweede project, of route B.
- Of Personal mode beschikbaar is voor gewone `@gmail.com`-accounts, is **niet bevestigd**.
- Bij een account van een Google Workspace-organisatie kan een beheerder restricted scopes hebben
  beperkt.

### Route B — External (als Personal mode niet kan)

1. Maak of kies een project op `https://console.cloud.google.com/`.
2. Schakel de Gmail API in: **APIs & Services → Library → Gmail API → Enable**.
3. Ga naar **Google Auth platform → Branding** en klik zo nodig op **Get Started**.
4. **App Information**: vul een app-naam en een ondersteunings-e-mailadres in → **Next**.
5. **Audience**: kies **External** → **Next**.
6. **Contact Information**: vul een e-mailadres in → **Next**.
7. **Finish**: ga akkoord met het gebruikersgegevensbeleid → **Continue** → **Create**.
8. **Audience → Test users → Add users**: voeg het Gmail-adres toe → **Save**.
9. **Data Access → Add or Remove Scopes**: voeg de Gmail-scopes toe die bij uw toegangsniveau horen
   (zie stap 2) → **Save**.
10. **Google Auth platform → Clients → Create Client**: applicatietype **Desktop app**, een naam →
    **Create**.
11. Download het JSON-bestand direct; daarna toont Google alleen nog de laatste vier tekens van het
    secret.

Nadelen van route B:

- In de status **Testing** verloopt het token **zeven dagen** na de toestemming. MailPilot meldt dan
  `Google weigerde de autorisatie (invalid_grant).` en u moet het account opnieuw koppelen (zie
  "Opnieuw autoriseren"). Dat is elke week.
- Met **Publish app** (status "In production") zonder verificatie ziet u een waarschuwingsscherm voor
  een niet-geverifieerde app en geldt een limiet van 100 gebruikers over de levensduur van het
  project. Of het zevendagenverloop dan vervalt, is niet letterlijk door Google bevestigd.

### Het gedownloade JSON-bestand

- MailPilot accepteert alleen een bestand met de sleutel `"installed"` (een client van het type
  *Desktop app*) en een client-id die eindigt op `.apps.googleusercontent.com`. Een client van het type
  *Web application* geeft `Dit is geen OAuth-client van het type 'Desktop app'.`
- Het bestand bevat het client-id en het client secret van **uw eigen** OAuth-client, geen
  gebruikerstokens. Volgens Google en RFC 8252 geldt het secret van een Desktop-client niet als
  vertrouwelijk, maar behandel het toch zorgvuldig.
- MailPilot kopieert het bestand niet. In `config.toml` staat alleen het volledige pad
  (`oauth_client_file`). **Verplaats of verwijder het bestand daarna niet**: MailPilot leest het bij
  het opbouwen van elke Gmail-verbinding.
- Zet het secret zelf nooit in `config.toml`: MailPilot weigert een configuratie met sleutels als
  `client_secret` of `token`.
- De `.gitignore` van MailPilot sluit `client_secret*.json` uit.

## Stap 2 — kies een toegangsniveau

MailPilot vraagt bij het koppelen om één van drie niveaus. Kies het laagste dat u nodig hebt.

| Keuze | `gmail_access` | Scope(s) bij Google | Wat MailPilot ermee kan |
|---|---|---|---|
| 1 | `read_only` | `gmail.readonly` | lezen, zoeken, conversaties, mappen/labels tonen |
| 2 | `compose` | `gmail.readonly` + `gmail.compose` | hetzelfde als 1, plus concepten bij Gmail opslaan — maar die functie wordt in deze versie door geen enkele interface aangeroepen. In de praktijk doet dit niveau nu niets extra's |
| 3 | `modify` | `gmail.modify` | ook verzenden, archiveren, prullenbak, herstellen, verplaatsen, gelezen/ongelezen en labels — elk alleen als voorstel dat u goedkeurt |

Welk niveau past bij welke beveiligingsmodus:

| Beveiligingsmodus | Wat de modus toelaat | Minimaal benodigd niveau | Wat de wizard als "(aanbevolen)" markeert |
|---|---|---|---|
| `observer` | alleen lezen | `read_only` | `read_only` |
| `draft` | lezen en lokale concepten (die staan alleen in MailPilot) | `read_only` | `compose` |
| `approval`, `automation` | verzenden en mailboxwijzigingen na goedkeuring | `modify` | `modify` |

Goed om te weten:

- **Lokale concepten werken met elk niveau**; ze staan in de database van MailPilot, niet bij Gmail.
- **De scope is ruimer dan de modus doet vermoeden.** `gmail.compose` en `gmail.modify` staan bij
  Google ook verzenden toe. De begrenzing zit in MailPilot (toegangsniveau, modus en goedkeuring),
  niet bij Google.
- **Modus en niveau worden niet aan elkaar gekoppeld.** Staat de modus op `approval` terwijl het
  account `read_only` of `compose` heeft, dan kunt u een voorstel wel maken en goedkeuren, maar de
  uitvoering mislukt met `Niet verzonden. Verzenden vereist het Gmail-toegangsniveau 'volledig
  beheer'.` of `<Handeling> vereist meer Gmail-rechten dan bij het autoriseren zijn gegeven (…).` Er
  wordt dan niets verzonden of gewijzigd.
- Een ander niveau kiezen betekent opnieuw toestemming geven: Google ondersteunt voor desktop-apps
  geen stapsgewijze uitbreiding van scopes.

## Stap 3 — het account toevoegen in MailPilot

Open **uw eigen terminal** (niet binnen Claude Code of Codex; de opdracht weigert daar) en typ:

```
mailpilot accounts add-gmail --client-file <pad naar het gedownloade JSON-bestand>
```

Zonder `--client-file` vraagt MailPilot om het pad. De wizard (`mailpilot setup`, stap 2) doet
hetzelfde.

MailPilot vraagt daarna:

1. **Account-id (korte naam)** — standaard `gmail`. Alleen kleine letters, cijfers, `-` en `_`.
2. **Gmail-adres** — het adres van de mailbox.
3. **Keuze** — het toegangsniveau `1`, `2` of `3` (zie stap 2).

Dan opent MailPilot de aanmeldpagina van Google in uw standaardbrowser en toont dezelfde link in de
terminal, voor het geval de browser niet opent. Meld u aan, controleer de gevraagde toegang en geef
toestemming. U hebt daarvoor **vijf minuten**. De browser toont daarna "Aanmelding gelukt. U kunt dit
venster sluiten en terugkeren naar MailPilot."

MailPilot bewaart het vernieuwingstoken in de beveiligde opslag, schrijft het account naar
`config.toml`, test de verbinding en meldt:

```
Verbinding met Gmail testen ... OK
✓ Gmail-account 'gmail' toegevoegd (lezen, concepten, verzenden en ordenen (gmail.modify)).
```

Het resultaat in `config.toml` ziet er ongeveer zo uit:

```toml
[accounts.gmail]
provider = "gmail"
display_name = "Gmail"
email = "u@example.com"
enabled = true
oauth_client_file = "<volledig pad naar het JSON-bestand>"
gmail_access = "modify"
```

Op Windows kan het pad in de vorm `\\?\C:\…` zijn opgeslagen. Een afzendernaam of handtekening stelt
`add-gmail` niet in. U kunt `sender_name = "…"` en `signature = "…"` zelf aan deze sectie toevoegen. Secties `[accounts.gmail.imap]` of `.smtp` horen bij
een Gmail-account niet thuis en worden geweigerd.

Controleer daarna:

```
mailpilot doctor            # regel "<id> Gmail": verbinding OK en het toegangsniveau
mailpilot accounts test gmail
mailpilot inbox --account gmail
```

`accounts test` toont bij een Gmail-account de regel `Verbinding met <id> (IMAP) ...`; bedoeld is de
verbinding met de Gmail-API.

## Opnieuw autoriseren of het niveau wijzigen

`accounts add-gmail` weigert een account-id die al bestaat, en één e-mailadres kan maar bij één
account horen. Opnieuw toestemming geven (na `invalid_grant`, of voor een ander toegangsniveau) gaat
daarom in deze versie zo:

```
mailpilot accounts remove gmail
mailpilot accounts add-gmail --client-file <pad>
```

Let op: `accounts remove` verwijdert ook de lokale concepten en de gesynchroniseerde gegevens van dat
account en annuleert openstaande acties. Uw e-mail bij Google blijft staan. (De foutmeldingen van
MailPilot zeggen alleen "Autoriseer opnieuw met 'mailpilot accounts add-gmail'"; het verwijderen
vooraf noemen ze niet.)

## Hoe Gmail-begrippen in MailPilot terugkomen

| In MailPilot | Bij Gmail |
|---|---|
| Mappen | de systeemlabels Inbox, Verzonden, Concepten, Prullenbak, Spam en Met ster, plus uw eigen labels |
| Archiveren | het label INBOX verwijderen |
| Naar prullenbak | `messages.trash`. MailPilot verwijdert nooit definitief; Gmail leegt de prullenbak zelf na 30 dagen |
| Herstellen | `messages.untrash` |
| Verplaatsen naar een map | het doellabel toevoegen en INBOX verwijderen |
| Labels wijzigen | labels toevoegen of verwijderen, op naam of id. De labels TRASH en SPAM kunnen zo niet worden gezet |
| Conversatie | de conversatie van Gmail zelf (geen `mailpilot sync` nodig) |
| Zoeken | een Gmail-zoekopdracht; uw zoektekst wordt als één letterlijke term doorgegeven, Gmail-operatoren in de tekst werken dus niet |
| Verzenden | `messages.send` met het volledige bericht; Gmail zet zelf een kopie in Verzonden |

## Beperkingen

- **Niet live geverifieerd.** Zie de statustabel bovenaan.
- **Geen BCC.** De Gmail-API leidt de ontvangers af uit de headers van het bericht en MailPilot
  schrijft bij verzenden nooit een Bcc-header (alleen in een conceptkopie van `drafts push`, die
  Gmail zelf verstuurt). Een verzendvoorstel voor een concept met BCC-ontvangers wordt
  daarom al bij het voorstellen geweigerd: `BCC wordt bij Gmail-accounts in deze versie niet
  ondersteund. Verwijder de BCC-ontvangers of zet ze in CC.` Een concept met BCC kunt u wel opslaan.
- **Het adres wordt niet gecontroleerd.** MailPilot geeft het ingevoerde Gmail-adres als hint mee aan
  de aanmeldpagina, maar controleert niet of u toestemming gaf met datzelfde Google-account. Geeft u
  toestemming met een ander account, dan leest en verzendt MailPilot via dát account onder de naam
  van het ingevoerde adres. Controleer dit zelf bij de aanmelding.
- **Verzenden wordt nooit herhaald.** Lezen en mailboxwijzigingen worden bij een tijdelijke fout
  (HTTP 429, 5xx, snelheidslimiet) hoogstens drie keer opnieuw geprobeerd. Een verzending niet: bij
  een serverfout (5xx) of een verbroken verbinding krijgt de actie de status "Onbekende uitkomst" en
  gebruikt u `mailpilot approvals resolve <actie-id>`, dat het bericht in Verzonden opzoekt.
- **Geen `ca_file` voor Gmail.** De verbinding met Google gebruikt de certificaatopslag van het
  besturingssysteem. Software die TLS onderschept met een eigen rootcertificaat (zie
  [TROUBLESHOOTING.md](TROUBLESHOOTING.md)) kan dit verkeer, inclusief tokens, inzien.
- **Bijlagen** worden niet opgeslagen of meegestuurd, net als bij IMAP.
- Het privacyprofiel geldt voor Gmail-accounts precies zoals voor IMAP-accounts.

## Foutmeldingen

De meest voorkomende staan in [TROUBLESHOOTING.md](TROUBLESHOOTING.md#gmail).

## Onderhoud en bekende risico's

- Google verwijdert OAuth-clients die zes maanden niet zijn gebruikt (met een waarschuwing per
  e-mail vooraf).
- Een token kan vervallen na zes maanden zonder gebruik, bij een wachtwoordwijziging, of bij meer dan
  100 tokens per client.
- **Google-voorwaarden per 2027-02-01.** Volgens het onderzoek gaat Google eisen dat AI-agents of
  vergelijkbare hulpmiddelen die Workspace-gegevens benaderen de MCP-servers of CLI van Google
  gebruiken; rechtstreekse REST-toegang blijft dan beperkt tot de quota van de Standard Tier, met
  handhaving vanaf 2027-04-01. Of MailPilot daaronder valt, is niet beoordeeld. Dit is een erkend
  open risico; het kan betekenen dat de Gmail-koppeling er anders gaat uitzien of vervalt.

## Toegang intrekken

`mailpilot accounts remove <account>` trekt het token bij Google in en verwijdert het uit de
beveiligde opslag. Lukt het intrekken niet (geen netwerk, token al verlopen), dan meldt MailPilot dat;
trek de toegang dan zelf in via `https://myaccount.google.com/permissions`.

Bronnen: [SOURCES.md](SOURCES.md) §4 en "Nog te verifiëren".
