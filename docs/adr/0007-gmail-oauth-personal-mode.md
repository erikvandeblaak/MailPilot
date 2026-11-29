# ADR 0007 — Gmail: eigen Cloud-project in Personal mode, eigen OAuth-flow, minimale scopes

- Status: aanvaard (uitvoering volgt na ADR 0005)
- Datum: 2026-11-29

## Context

Gmail wordt benaderd via de REST-API met OAuth 2.0. Drie vragen bepalen het ontwerp.

**Wiens OAuth-client?** Bijna alle bruikbare Gmail-scopes zijn *restricted*. Een gedeelde client-id van MailPilot zou verificatie door Google vragen, jaarlijkse herverificatie en waarschijnlijk een beveiligingsbeoordeling (CASA). Dat past niet bij een persoonlijk hulpmiddel. Het alternatief is dat de gebruiker een eigen Google Cloud-project aanmaakt.

**Welk gebruikerstype?** Bij het gebruikerstype External in de status "Testing" verloopt elk refresh-token **7 dagen** na toestemming; de gebruiker moet dan wekelijks opnieuw inloggen. Sinds 2026 kent het Google Auth Platform daarnaast een **Personal mode**: beperkt tot het Google-account dat het project aanmaakte, zonder verificatie, zonder scherm voor niet-geverifieerde apps, zonder gebruikerslimiet en **zonder het 7-dagenverloop**. De keuze is per project onomkeerbaar.

**Welke bibliotheek?** De crate `oauth2` 5.0.0 hangt aan reqwest 0.12, terwijl de huidige lijn 0.13 is; hij heeft sinds januari 2025 geen nieuwe versie gehad en biedt geen loopback-listener. `google-gmail1` en `yup-oauth2` brengen een tweede HTTP-stapel mee, en de gegenereerde API-crate loopt achter op de API.

Verdere feiten uit het onderzoek (SOURCES.md §4):

- Voor desktop-apps schrijft Google een loopback-redirect voor (`http://127.0.0.1:<poort>`), met PKCE; RFC 8252 eist de systeembrowser en raadt `localhost` af.
- Incrementele autorisatie wordt voor geïnstalleerde apps niet ondersteund.
- Het client secret van een Desktop-client geldt niet als vertrouwelijk.
- **Vanaf 2027-02-01** geldt een aanvulling op de voorwaarden van Google: AI-agents of vergelijkbare hulpmiddelen die Workspace-gegevens benaderen, moeten de MCP-servers of de CLI van Google gebruiken; wie rechtstreeks REST aanroept, blijft beperkt tot de quota van de Standard Tier. Vanaf 2027-04-01 begint de handhaving van quota en facturering. Er is geen definitie van "AI agent" gegeven en er zijn geen uitzonderingen genoemd.

## Beslissing

1. **De gebruiker gebruikt een eigen Google Cloud-project in Personal mode**, met een OAuth-client van het type "Desktop app". MailPilot levert geen gedeelde client-id mee. De terugval voor wie Personal mode niet kan gebruiken is External: in "Testing" met wekelijks opnieuw inloggen, of "In production" zonder verificatie.
2. **REST rechtstreeks met `reqwest` 0.13**, in de crate `mailpilot-gmail`. Geen gegenereerde Gmail-crate.
3. **Een eigen OAuth-flow** in plaats van een OAuth-crate:
   - een tijdelijke luisteraar op `127.0.0.1` met een door het systeem gekozen poort, alleen voor de duur van de flow;
   - PKCE met S256 en een `code_verifier` van 32 willekeurige bytes;
   - een willekeurige `state` die bij terugkomst wordt gecontroleerd;
   - de systeembrowser, nooit een ingebedde weergave;
   - drie formulierverzoeken: uitwisselen, verversen, intrekken.
4. **Minimale scopes per beveiligingsmodus**, uitsluitend klassieke, gedocumenteerde scopes:

   | Modus | Scope | Opmerking |
   |---|---|---|
   | Observer | `gmail.readonly` | lezen en zoeken |
   | Draft, alleen lokale concepten | `gmail.readonly` | concepten blijven in MailPilot |
   | Draft, met concepten bij Gmail | `gmail.readonly` + `gmail.compose` | `gmail.compose` staat ook verzenden toe |
   | Approval en Automation | `gmail.modify` | lezen, verzenden, labels, prullenbak |

   `https://mail.google.com/` wordt **nooit** aangevraagd; die scope is alleen nodig voor definitief verwijderen. De nieuwe fijnmazige scopes uit het discovery-document worden niet gebruikt zolang hun classificatie onbekend is.
5. **Een ruimere modus vraagt een nieuwe, volledige toestemming.** Omdat incrementele autorisatie ontbreekt, doorloopt de gebruiker de flow opnieuw met de complete scopeset. MailPilot controleert het veld `scope` in het antwoord, omdat de gebruiker een deel kan weigeren.
6. **Tokens staan in de sleutelbos** van het besturingssysteem. Bij het verwijderen van een account wordt het token ingetrokken.
7. **`invalid_grant` bij verversen** betekent opnieuw inloggen, met een duidelijke Nederlandse melding. Geen herhaalpogingen.
8. **De Google-eis van 2027-02-01 is een erkend open risico.** Er wordt nu niet omheen gebouwd.

## Gevolgen

Positief

- Geen verificatie, geen CASA, geen gedeeld geheim dat kan lekken of door Google kan worden ingetrokken voor alle gebruikers tegelijk.
- In Personal mode geen wekelijks opnieuw inloggen en geen waarschuwingsscherm.
- De gebruiker is eigenaar van client en quotum en kan de toegang zelf intrekken in zijn Google-account.
- Eén HTTP-stapel (reqwest met rustls), geen koppeling aan een OAuth-crate met een achterlopende afhankelijkheid.
- De scope begrenst aan de kant van Google wat een gelekt token kan: in Observer kan het token niet verzenden.

Negatief

- **De installatie is bewerkelijk**: de gebruiker moet in de Google Cloud Console een project aanmaken, een client maken en een JSON-bestand downloaden. Het secret is daarna niet meer in te zien.
- Personal mode werkt alleen voor het account dat het project aanmaakte; andere accounts krijgen `client_user_mismatch`. Een tweede Gmail-account vraagt een tweede project of de External-route.
- Zelfgeschreven OAuth-code is beveiligingsgevoelige code die zelf getest en onderhouden moet worden.
- Van modus wisselen betekent opnieuw toestemming geven.
- Het quotum is 6.000 eenheden per minuut per gebruiker; een volledig bericht ophalen kost 60. De eerste synchronisatie moet worden afgeremd.
- Google verwijdert OAuth-clients die 6 maanden niet zijn gebruikt.

Restrisico

- **Google-eis per 2027-02-01.** Als MailPilot als "AI agent or similar access tool" wordt aangemerkt, kan rechtstreekse REST-toegang worden beperkt of onder andere voorwaarden vallen. Dan moet de Gmail-provider worden herzien (bijvoorbeeld via de MCP-server van Google) of vervalt Gmail-ondersteuning. Dit is niet beoordeeld en hoort vóór die datum opnieuw te worden bekeken.
- Bij het aanmaken van de client is er een onomkeerbaar vinkje "Use this client for an AI-powered agent". Wat MailPilot-gebruikers daar moeten kiezen, is **nog niet besloten**.
- **De scope is ruimer dan de modus doet vermoeden.** Er is geen klassieke scope voor "concepten zonder verzenden", en `gmail.modify` omvat verzenden. Een token in de sleutelbos kan dus alles wat de scope toestaat, ongeacht de modus in MailPilot; een proces van dezelfde gebruiker kan het uitlezen (ADR 0004).
- Wie van Approval terugschakelt naar Observer, houdt een token met de ruime scope tot hij opnieuw toestemming geeft met de smalle. Of MailPilot dat afdwingt, is nog niet ontworpen.
- Het client secret is geen echt geheim. Waar MailPilot het bewaart, ligt nog niet vast.
- Een ander lokaal proces kan tijdens de flow proberen de redirect te onderscheppen. PKCE en `state` beperken wat het daarmee kan, maar sluiten het niet uit.
- Een refresh-token kan vervallen na 6 maanden zonder gebruik, bij een wachtwoordwijziging, of bij meer dan 100 tokens per client.
- Niet geverifieerd, zie SOURCES.md: of Personal mode beschikbaar is voor @gmail.com-accounts; of het token-endpoint een verzoek zonder `client_secret` aanvaardt; de structuur van het gedownloade JSON-bestand; de classificatie van de nieuwe scopes; of External "In production" zonder verificatie vrij is van het 7-dagenverloop. De Google-pagina's zijn gelezen via een samenvattende tool.
- `mailpilot-gmail` bestaat op 2026-11-29 nog niet; alles hierboven is ontwerp.
