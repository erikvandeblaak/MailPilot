# Beveiligingsbeleid

MailPilot geeft een AI-assistent toegang tot e-mail. Dat is gevoelig; dit document zegt eerlijk wat
MailPilot wel en niet beschermt. De uitgebreide versie staat in
[docs/SECURITY_ARCHITECTURE.md](docs/SECURITY_ARCHITECTURE.md) en
[docs/THREAT_MODEL.md](docs/THREAT_MODEL.md).

**MailPilot is niet volledig veilig en beweert dat ook niet.**

## Ondersteunde versies

| Versie | Status |
|---|---|
| 0.1.0 (ongepubliceerd, in ontwikkeling) | ontvangt beveiligingsfixes |

## Een kwetsbaarheid melden

- Meld een kwetsbaarheid **vertrouwelijk**, bij voorkeur via GitHub: tabblad **Security** →
  **Report a vulnerability** (https://github.com/erikvandeblaak/MailPilot/security/advisories/new).
  Alleen u en de auteur zien die melding. Kan dat niet, gebruik dan de contactgegevens op
  https://www.vandeblaak.com. Open geen openbaar issue met details waarmee het probleem te misbruiken
  is.
- Vermeld: de versie (`mailpilot version`), het besturingssysteem, de stappen om het probleem te
  reproduceren en wat een aanvaller ermee kan.
- Stuur **nooit** echte wachtwoorden, tokens, e-mailinhoud of uw `mailpilot.db` mee. Gebruik fictieve
  gegevens. De uitvoer van `mailpilot doctor --json` bevat geen geheimen, maar wel servernamen en
  account-id's; controleer die voor u ze deelt.
- Er is geen beloningsprogramma en geen toegezegde reactietermijn. MailPilot is een project van één
  persoon.

## Wat MailPilot beschermt

Deze eigenschappen staan in de code en worden door tests bewaakt (zie `crates/*/tests/`):

- **Geen MCP-tool kan verzenden, wijzigen, goedkeuren of de modus veranderen.** De tools
  `mail_prepare_*` maken alleen een voorstel (`PendingAction`). Goedkeuren kan alleen in de
  interactieve CLI en in het dashboard, beide alleen in een eigen terminal buiten een AI-agent.
- **Goedkeuren vereist een mens aan een terminal.** `mailpilot approvals review`, het wijzigen van de
  beveiligingsmodus of het privacyprofiel, het instellen van wachtwoorden, accounts toevoegen of
  verwijderen en `install`/`uninstall` worden geweigerd als stdin of stdout geen terminal is, of als
  een van de omgevingsvariabelen `CLAUDECODE`, `AI_AGENT`, `CLAUDE_CODE_SESSION_ID`,
  `CLAUDE_CODE_ENTRYPOINT` of een variabele die met `CODEX_` begint (behalve `CODEX_HOME`) aanwezig is. Goedkeuren vraagt
  daarnaast om het overtypen van een willekeurige code van vier letters.
- **Een goedkeuring geldt voor exact één inhoud, één keer, tot een vervaltijd.** De actie heeft een
  SHA-256-hash over alles wat het gevolg bepaalt; een wijziging maakt de goedkeuring ongeldig.
- **Het goedkeuringsscherm verbergt niets.** Afzender, alle ontvangers, onderwerp en tekst worden
  volledig getoond; stuurtekens en onzichtbare tekens verschijnen als zichtbare markering.
- **De afzender volgt altijd uit het account**, nooit uit wat een AI opgeeft.
- **Berichten van het ene account kunnen niet via het andere worden behandeld**; id's zijn aan een
  account gebonden.
- **Geen definitief verwijderen.** "Verwijderen" is verplaatsen naar de prullenbak.
- **Geen automatisch opnieuw verzenden.** Een onzekere verzending krijgt de status "Onbekende
  uitkomst" en wacht op uw beslissing.
- **Wachtwoorden staan in de beveiligde opslag van het besturingssysteem** (Windows Credential
  Manager, Secret Service op Linux). Er is geen terugval naar platte tekst, en `config.toml` wordt
  geweigerd als er een sleutel in staat die op een geheim lijkt.
- **Verbindingen gebruiken altijd TLS** met certificaatcontrole tegen de certificaatopslag van het
  besturingssysteem. STARTTLS valt niet terug op een onversleutelde verbinding; de controle is niet
  uit te zetten. Met `ca_file` per IMAP- of SMTP-server vertrouwt MailPilot alleen de opgegeven CA.
- **Het privacyprofiel geldt voor elke niet-vertrouwde interface**: de MCP-server en de CLI wanneer
  die niet in uw eigen interactieve terminal draait (bij alle opdrachten die e-mail of lokaal
  opgeslagen gegevens tonen, en bij `drafts push` en `drafts delete`). Een
  account met `local_only` is voor MCP-tools onzichtbaar; bij `metadata_only` gaat er geen
  berichttekst mee, ook niet via concepten, voorvertoningen of signalen. De uitzonderingen staan in
  [PRIVACY.md](PRIVACY.md).
- **E-mailinhoud wordt gesaneerd** voordat hij een terminal of AI-client bereikt: terminal-escapes,
  stuurtekens, tekens die de leesrichting omdraaien en onzichtbare tekens worden verwijderd. HTML
  wordt tekst en wordt nooit gerenderd; externe afbeeldingen en links worden nooit geladen.
- **Signalen** voor phishing, verborgen tekst en prompt-injectie worden bij een bericht getoond.
- **Auditlog met hash-keten**: voorbereide, goedgekeurde, uitgevoerde en geweigerde acties en elke
  MCP-toolaanroep (alleen de naam, geen argumenten) worden vastgelegd.

## Wat MailPilot niet beschermt

- **[ZELFDE-GEBRUIKER] Processen onder uw eigen account.** Programma, configuratie, database en
  sleutelbosvermeldingen zijn bereikbaar voor uw gebruikersaccount, en dus ook voor een AI-agent met
  shelltoegang onder dat account. Zo'n agent kan in principe de database rechtstreeks bewerken, de
  goedkeuringsinterface via een pseudo-terminal bedienen, de sleutelbos uitlezen, `config.toml`
  aanpassen of het auditlog herschrijven. De controle op een terminal en op omgevingsvariabelen is
  een extra drempel, **geen beveiligingsgrens**. De goedkeuringsstroom beschermt tegen een AI die
  alleen de MCP-tools gebruikt, en tegen fouten en races.
  Aanbevolen aanvulling: AgentShield-regels voor Claude Code en de sandbox van Codex, zie
  [docs/SECURITY_ARCHITECTURE.md](docs/SECURITY_ARCHITECTURE.md) §9.
- **Het auditlog is manipulatie-zichtbaar, niet manipulatie-bestendig.** Wie het bestand kan
  schrijven, kan de keten opnieuw berekenen of het einde afkappen.
- **De database is niet versleuteld.** Ze bevat metadata (afzenders, ontvangers, onderwerpen), uw
  eigen concepten, acties en het auditlog.
- **Prompt-injectiedetectie is een hulpmiddel, geen garantie.** De reguliere expressies missen
  aanvallen en geven soms vals alarm. Hetzelfde geldt voor phishingsignalen: geen signaal betekent
  niet dat een bericht veilig is.
- **Wat de AI-client te zien krijgt, gaat naar de AI-provider.** Daar heeft MailPilot geen
  zeggenschap meer over. Zie [PRIVACY.md](PRIVACY.md).
- **Redactie is onvolledig.** Een geheim in een onbekende vorm wordt niet herkend.
- **Lookalike-adressen** (bijvoorbeeld `rn` tegenover `m`) worden niet herkend. Lees ontvangers op
  het goedkeuringsscherm zelf na.
- **De AI-client kan een voorstel anders samenvatten dan het is.** Alleen wat `mailpilot approvals`
  toont, telt.
- **Binaries zijn niet ondertekend.** `cargo-deny` (`deny.toml`) en CI-workflows staan in de
  repository; `cargo deny check` slaagt lokaal, van de workflows is nog geen run vastgelegd.
- **Software die TLS onderschept** met een eigen rootcertificaat in de certificaatopslag van het
  systeem (waargenomen: Norton op Windows) kan het verkeer met de mailserver inzien, inclusief het
  wachtwoord. MailPilot merkt dat alleen bij servers met `ca_file`; voor de Gmail-API bestaat die
  optie niet. Zie [docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md).
- **Een paar MCP-tools zeggen iets over `local_only`-accounts**: `mail_privacy_status` noemt de
  account-id, `mail_security_status` telt en toont geweigerde acties over alle accounts. Zie
  [PRIVACY.md](PRIVACY.md).
- **Bijna niets is live geverifieerd.** De eigenschappen hierboven worden door geautomatiseerde tests
  bewaakt tegen nagebootste servers. Live getest is alleen: inloggen op een echte IMAP/SMTP-mailbox en
  de inbox lezen via de Claude Desktop-extensie (Linux Mint). Goedkeuren en verzenden zijn niet live
  getest, MailPilot is niet gebruikt met een echt Gmail-account of in een echte Claude Code- of
  Codex-sessie, en het dashboard niet in een echte terminal. De Gmail-koppeling is alleen tegen een
  nagebootste API getest.

## Praktische adviezen

1. Voer `mailpilot approvals` altijd uit in een eigen terminalvenster, niet in een terminal die de
   AI-agent bestuurt.
2. Laat de modus op `draft` staan zolang u niet wilt dat er iets verzonden kan worden.
3. Lees op het goedkeuringsscherm de ontvangers en de volledige tekst; let op markeringen zoals
   `⟨U+202E⟩`.
4. Controleer af en toe `mailpilot security` en `mailpilot audit --verify`.
5. Geef de AI-agent geen bredere shellrechten dan nodig.
