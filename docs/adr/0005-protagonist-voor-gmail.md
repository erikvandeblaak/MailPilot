# ADR 0005 — Eerst Protagonist (IMAP/SMTP), daarna Gmail

- Status: aanvaard
- Datum: 2026-11-29

## Context

MailPilot moet twee soorten mailbackends ondersteunen: een mailbox bij de Nederlandse hostingprovider Protagonist via IMAP en SMTP, en Gmail. Beide tegelijk bouwen betekent twee onaffe providers. De vraag is welke eerst.

Wat het onderzoek opleverde (SOURCES.md §4 en §5):

**Protagonist**

- Protagonist publiceert **geen vaste hostnamen**. De servernaam wordt per klant toegekend en staat in het control panel onder "Mailserver instellingen". `jan.regelpaneel.com` in de kennisbank is uitdrukkelijk een voorbeeld.
- Gedocumenteerd: IMAP op poort **993 met SSL/TLS**, SMTP op poort **587 met STARTTLS**, gebruikersnaam is het volledige e-mailadres, het wachtwoord is dat van de mailbox.
- Er is geen autoconfiguratie (geen vermelding in de Thunderbird-database).
- Twee oudere kennisbankartikelen raden aan SSL of STARTTLS uit te zetten.
- Niet gedocumenteerd: IDLE, verzendlimieten, quotum, SASL-mechanismen, serversoftware.

**Gmail**

- Vraagt OAuth met een eigen Google Cloud-project van de gebruiker (ADR 0007), restricted scopes, en een eigen REST-client.
- Vanaf 2027-02-01 geldt een Google-eis voor AI-agents die Workspace-gegevens benaderen. Of die op MailPilot van toepassing is, is niet duidelijk.

Overwogen alternatieven:

- **Gmail eerst.** Meer opzetwerk voordat er één bericht gelezen is, en een open vraag bij Google die de planning kan raken.
- **Gmail via IMAP.** Vraagt de scope `https://mail.google.com/`, de ruimste die er is en de enige waarmee definitief verwijderen kan. Dat botst met het uitgangspunt van minimale rechten.

## Beslissing

1. **De IMAP/SMTP-provider wordt eerst gebouwd**, in `mailpilot-imap`, met Protagonist als eerste doel. `mailpilot-gmail` volgt later.
2. **De hostnaam wordt nooit hard gecodeerd of geraden.** De gebruiker neemt hem over uit het control panel. MailPilot vult alleen de poorten vooraf in: 993 voor IMAP met TLS, 587 voor SMTP met STARTTLS.
3. **TLS is verplicht.** De configuratie kent alleen `tls` en `starttls`; er bestaat geen waarde voor een onversleutelde verbinding en geen optie om certificaatcontrole uit te zetten. Certificaten worden gecontroleerd tegen de opslag van het besturingssysteem. Het verouderde advies in de kennisbank wordt genegeerd.
4. **Een certificaat dat niet bij de hostnaam past, geeft een duidelijke fout** met de aanwijzing de servernaam uit het control panel te gebruiken. Nooit een stille omzeiling.
5. **Mogelijkheden van de server worden tijdens het verbinden vastgesteld** (IDLE, MOVE, UIDPLUS, SPECIAL-USE, NAMESPACE) en niet aangenomen. `ProviderCapabilities` in `mailpilot-core` meldt eerlijk wat ontbreekt.
6. **Bibliotheken**: `async-imap` 0.12 met tokio, achter een eigen trait zodat het vervangbaar is; `lettre` **minimaal 0.11.24**, omdat die versie zes adviezen van 2026-11-18 verhelpt, waaronder RUSTSEC-2026-0561 (commando-injectie bij `send_raw`).
7. **Het wachtwoord staat in de sleutelbos** van het besturingssysteem.
8. **De provider-interface in de kern is vanaf het begin op beide backends ontworpen**: `ProviderKind::Gmail` en `ProviderKind::ImapSmtp`, bericht-id's in beide vormen, labels en mappen.

## Gevolgen

Positief

- Het hele pad van lezen tot goedgekeurd verzenden is te bouwen en te testen zonder afhankelijkheid van Google.
- De IMAP/SMTP-provider is generiek en werkt in beginsel ook bij andere hosters met dezelfde standaarden.
- Eenvoudige authenticatie: geen OAuth, geen Cloud-project, geen verlopen tokens.
- De open vraag over de Google-eis van 2027 blokkeert de eerste versie niet.
- De goedkeuringsstroom wordt eerst beproefd op het eenvoudigste verzendpad.

Negatief

- Gmail-gebruikers moeten wachten.
- IMAP is een omvangrijk protocol met veel verschillen tussen servers; de provider moet tegen een echte Protagonist-mailbox worden beproefd.
- Conversaties bestaan in IMAP niet als zodanig en moeten uit headers worden afgeleid.
- Na `APPEND` geeft `async-imap` het toegekende UID niet terug; een kopie in "Verzonden" terugvinden vraagt een extra zoekopdracht.
- De gebruiker moet zelf een hostnaam opzoeken en overtypen.

Restrisico

- **Een mailboxwachtwoord geeft volledige toegang**: lezen, verzenden en definitief verwijderen. Anders dan bij OAuth is er aan de kant van de server geen beperking per modus. Dat MailPilot niet definitief verwijdert, is uitsluitend een eigenschap van MailPilot.
- Protagonist documenteert geen tweestapsverificatie of app-wachtwoorden voor mailboxen.
- De documentatie van Protagonist dateert van 2020 en is gelezen via een samenvattende tool. Poorten en beveiliging kunnen per server afwijken.
- Onbekend zijn: de werkelijke hostnamen, beschikbaarheid van poort 465, de SASL-mechanismen, IDLE, verzendlimieten, quotum, serversoftware, het scheidingsteken van mappen en de naam op het certificaat. Zie SOURCES.md, "Nog te verifiëren".
- Wie in de configuratie een verkeerde hostnaam invult (of laat invullen) waarvoor een geldig certificaat bestaat, stuurt het wachtwoord naar die server (THREAT_MODEL D21).
- `async-imap` brengt `chrono` mee, waarvoor een RustSec-advies geldt (ADR 0003).
- Op 2026-11-29 bevat `mailpilot-imap` TLS-, MIME- en UTF-7-code, maar nog geen werkende provider; er is nog niets tegen een echte server beproefd.
