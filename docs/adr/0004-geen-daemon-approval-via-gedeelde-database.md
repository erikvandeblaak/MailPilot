# ADR 0004 — Geen daemon en geen IPC in v1: goedkeuring via de gedeelde database

- Status: aanvaard
- Datum: 2026-11-29

## Context

De kern van MailPilot is dat een AI-assistent een actie mag **voorstellen**, maar dat alleen een mens haar kan **goedkeuren**, waarna precies die actie wordt uitgevoerd. Daar zijn twee partijen bij betrokken die niet in hetzelfde proces kunnen zitten:

- de **MCP-server**, die door Claude Code of Codex als kindproces wordt gestart en waarvan stdin en stdout aan het protocol toebehoren. Dit proces kan niets aan de gebruiker tonen;
- de **vertrouwde interface** (TUI of interactieve CLI), die de gebruiker zelf in een terminal start.

Die twee moeten gegevens uitwisselen. De gebruikelijke oplossing is een daemon op de achtergrond met een IPC-kanaal (named pipe of Unix-socket), waar beide op aansluiten.

AgentShield, van dezelfde auteur, heeft die oplossing gebouwd en de grenzen ervan vastgelegd in zijn ADR 0003. De wederzijdse HMAC-handshake daar bewijst precies één ding: dat de tegenpartij het tokenbestand van de gebruiker kan lezen. Onder "Negative / residual" staat: **geen bescherming tegen processen van dezelfde gebruiker**; zij lezen het token en zijn daarna volledig geautoriseerd.

Voor MailPilot is de AI-agent juist zo'n proces van dezelfde gebruiker. Een daemon met IPC zou dus:

- geen grens opleveren tussen agent en goedkeuring;
- wel een protocol, een levenscyclus (starten, stoppen, crashen, versieverschil tussen daemon en client), een tokenbestand en platformspecifieke code voor pipes en sockets toevoegen;
- een extra aanvalsoppervlak openen: een luisterend eindpunt.

Overwogen alternatieven:

- **Daemon met IPC en HMAC**, zoals AgentShield. Afgewezen om bovenstaande reden.
- **HTTP op 127.0.0.1.** Bereikbaar vanuit elk lokaal proces en, zonder zorgvuldige verdediging, vanuit webpagina's.
- **MCP-elicitation**: de AI-client vraagt de gebruiker om bevestiging. Dan beslist de client wat de gebruiker te zien krijgt; de goedkeuring loopt door het onbetrouwbare deel.
- **Scheiding door het besturingssysteem** (apart account, aparte dienst). De enige echte grens, maar vraagt beheerdersrechten en installatiewerk dat voor v1 te zwaar is.

## Beslissing

**In v1 is er geen daemon en geen IPC.** De gedeelde SQLite-database is het enige raakvlak.

1. **De MCP-server schrijft alleen voorstellen.** Na `policy::evaluate` maakt hij een `PendingAction` aan (status `AwaitingApproval`, met een hash over de volledige inhoud) en schrijft die met `Store::insert_action`. Hij heeft geen tool om goed te keuren en geeft zichzelf door als `Interface::Mcp`, waarvoor `may_approve()` onwaar is.
2. **De vertrouwde interface toont en keurt goed.** De TUI of de interactieve CLI vereist een echte TTY op stdin én stdout. Hij toont de volledige actie, en de mens keurt goed. `Store::approve_action` legt de goedkeuring vast, gebonden aan de **getoonde** hash.
3. **Hetzelfde vertrouwde proces voert uit.** Na goedkeuring roept het `Store::begin_execution` aan. Die leest de actie opnieuw, herberekent en vergelijkt de hash, controleert geldigheid en eenmalig gebruik, en doet de overgang `Approved → Executing` met vergelijken-en-vervangen in een `BEGIN IMMEDIATE`-transactie. Daarna pas gaat de actie naar de mailserver, en `finish_execution` legt de uitkomst vast.
4. **De MCP-server voert nooit zelf een actie met extern gevolg uit**, behalve wat het beleid rechtstreeks toestaat (een concept bij de provider, afhankelijk van modus en instelling).
5. **Gelijktijdigheid** wordt opgelost door SQLite: WAL-modus, 5 seconden wachttijd, elke overgang atomair.

Gevolg voor het gebruik: een goedgekeurde actie wordt alleen uitgevoerd zolang een vertrouwde interface draait. Sluit de gebruiker de TUI, dan blijven voorstellen wachten tot ze verlopen.

## Gevolgen

Positief

- **Geen luisterend eindpunt.** Geen poort, geen pipe, geen socket, geen tokenbestand; niets om te kapen of om vanaf een webpagina te bereiken.
- Geen achtergrondproces met credentials in het geheugen. Wachtwoorden worden alleen geladen in een proces dat de gebruiker zelf heeft gestart, op het moment dat het nodig is.
- Veel minder code en geen eigen protocol om te onderhouden en te versioneren.
- De database is de enige waarheid; een crash van de MCP-server of de TUI laat geen onduidelijke toestand in het geheugen achter.
- De goedkeuringslogica is te testen met twee verbindingen op één bestand, zonder procesbeheer.
- De keuze is eerlijk: er wordt geen bescherming gesuggereerd die er niet is.

Negatief

- **Geen meldingen.** De TUI moet de database peilen om nieuwe voorstellen te zien; de AI-client hoort pas bij een volgende aanroep of iets is goedgekeurd.
- **Uitvoering vraagt een open interface.** Er is geen achtergrondproces dat goedgekeurde acties afhandelt of op een later tijdstip verzendt.
- De MCP-server en de TUI kunnen verschillende programmaversies zijn die hetzelfde schema delen; een migratie door de ene kan de andere verrassen.
- Synchronisatie op de achtergrond bestaat alleen zolang een proces draait.
- Twee schrijvers op één bestand geven af en toe een wachttijd; na 5 seconden faalt een bewerking.

Restrisico

- **Een AI-agent die als dezelfde OS-gebruiker draait en shelltoegang heeft, kan deze opzet omzeilen.** Hij kan in principe:
  - de database rechtstreeks bewerken (een goedkeuringsrij invoegen met `interface = 'tui'`, de status wijzigen, na goedkeuring inhoud en hashes samen aanpassen);
  - de vertrouwde interface starten via een pseudo-terminal, zodat de TTY-controle slaagt;
  - de sleutelbos uitlezen en buiten MailPilot om mail versturen;
  - het configuratiebestand bewerken.
- De controles op hash, interface en eenmalig gebruik zijn **consistentiecontroles zonder geheim**. Ze beschermen tegen een AI die alleen zijn MCP-tools gebruikt, tegen programmeerfouten en tegen races. Ze zijn geen cryptografisch bewijs van menselijke goedkeuring.
- Een daemon had dit niet opgelost; alleen scheiding door het besturingssysteem doet dat.
- **Aanbevolen verharding** (SECURITY_ARCHITECTURE §9): AgentShield voor Claude Code, met regels die shellopdrachten weigeren die `mailpilot approvals` of `mailpilot dashboard` starten, en die lezen en schrijven van de datamap, de database en de configuratie van MailPilot weigeren. Voor Codex: de eigen sandbox- en goedkeuringsinstellingen. Ook dat zijn vangrails, geen sandbox.
- Een proces dat crasht tussen `begin_execution` en `finish_execution` laat een actie in `Executing` achter. Het herstel daarvan is nog niet gebouwd.

## Mogelijke vervolgstappen (niet gebouwd)

- Een goedkeuring ondertekenen met een sleutel die alleen na een handeling van de gebruiker beschikbaar is (bijvoorbeeld Windows Hello of een hardwaresleutel), zodat een rij in de database niet volstaat.
- De executor onder een apart OS-account laten draaien.
- De eindhash van het auditlog periodiek naar een plek buiten bereik van de agent schrijven.
