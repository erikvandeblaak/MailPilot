# MailPilot met Claude op een Mac — handleiding voor collega's

Met MailPilot kan de Claude-app (Claude Desktop) uw e-mail lezen, samenvatten en antwoorden
klaarzetten. **Claude verstuurt of verwijdert nooit zelf iets**: alles wat de mailbox verandert, keurt
u eerst zelf goed in MailPilot, met een code van 4 letters.

U krijgt twee bestanden. Ze werken op Macs met een Apple-chip (M1 en nieuwer) én met een Intel-chip,
vanaf macOS 12:

| Bestand | Wat het is |
|---|---|
| `mailpilot-<versie>-macos-universal.pkg` | het programma MailPilot (app en terminalprogramma) |
| `mailpilot-<versie>-macos-universal.mcpb` | de koppeling met Claude Desktop |

Gebruik altijd twee bestanden met **hetzelfde versienummer**.

> **Status:** de pakketten worden automatisch gebouwd, geïnstalleerd en gestart op een Mac van GitHub.
> Nog niet getest: de waarschuwingen van macOS bij een gedownload bestand, Claude Desktop op een Mac en
> een echte mailbox. De teksten op uw scherm kunnen dus iets afwijken. Meld problemen bij Erik.

## 1. MailPilot installeren

De bestanden zijn niet door Apple goedgekeurd (dat vraagt een betaald Apple-ontwikkelaarsaccount).
macOS houdt het installatiebestand daarom de eerste keer tegen. Doe dit alleen met het bestand dat u
van Erik kreeg:

1. Dubbelklik op `mailpilot-<versie>-macos-universal.pkg`. macOS meldt dat het bestand niet kan worden
   geopend of gecontroleerd. Klik **Gereed** (niet "Verplaats naar prullenmand").
2. Open **Systeeminstellingen → Privacy en beveiliging** en scrol naar beneden tot u de naam van het
   bestand ziet. Klik **Open toch** en bevestig met uw wachtwoord of Touch ID.
   (Op macOS 14 en ouder kan het ook zo: klik met Control ingedrukt op het bestand → **Open**.)
3. Volg de stappen van het installatieprogramma. Er is een beheerderswachtwoord van de Mac nodig.

MailPilot staat daarna in de map **Programma's**.

## 2. Uw mailbox toevoegen

**Met de app (makkelijkst):** Programma's → **MailPilot** → **＋ Account toevoegen**. Vul in:

| Veld | Waarde |
|---|---|
| E-mailadres | uwnaam@careervalue.nl |
| Wachtwoord | uw mailwachtwoord |
| IMAP-server | `mail.careervalue.nl` |
| Uw naam | uw voor- en achternaam, zoals ontvangers die zien |

Klik daarna op **Meer instellingen** en pas deze vier vakjes aan; de rest laat u staan:

| Veld | Waarde |
|---|---|
| Account-id | `careervalue` (in plaats van `protagonist`) |
| Weergavenaam | CareerValue |
| SMTP-server | `smtp.careervalue.nl` |
| SMTP-poort | **465** (de beveiliging springt dan vanzelf op SSL/TLS) |

Klik op **Toevoegen en testen**. Er wordt niets verzonden.

**Of in de terminal:** open een **nieuw** venster van de app **Terminal** (niet binnen Claude) en plak,
met uw eigen adres en naam:

```bash
mailpilot accounts add --id careervalue --email uwnaam@careervalue.nl \
  --display-name CareerValue --sender-name "Uw Naam" \
  --imap-host mail.careervalue.nl --imap-port 993 --imap-security tls \
  --smtp-host smtp.careervalue.nl --smtp-port 465 --smtp-security tls \
  --username uwnaam@careervalue.nl --signature=
```

Daarna vraagt MailPilot twee keer uw mailwachtwoord. U ziet niets terwijl u typt; dat is normaal. Het
wachtwoord gaat naar de sleutelhanger van macOS, nooit naar een bestand.

- `--signature` is uw handtekening onder e-mails, **niet** uw mailwachtwoord. `--signature=` (niets na
  het `=`) betekent: geen handtekening.
- Typ uw wachtwoord **nooit** in een chat met Claude of een andere AI.

Controleer de verbinding (er wordt niets verzonden):

```bash
mailpilot accounts test careervalue
```

MailPilot start in de modus **draft**: Claude kan lezen en concepten maken, maar niets verzenden of
in de mailbox wijzigen. Controleer dat met `mailpilot security`.

### macOS vraagt om toegang tot de sleutelhanger

De app (`mailpilot-gui`, getoond als **MailPilot**) en het programma achter Claude en de Terminal
(`mailpilot`) zijn voor macOS twee programma's. Wie het wachtwoord niet zelf heeft opgeslagen, moet
toestemming krijgen. Voegde u de mailbox toe met de app, dan vraagt macOS dat dus zodra Claude of de
Terminal uw mail leest; voegde u haar toe in de Terminal, dan vraagt macOS het bij de app.

Controleer dat de melding over **MailPilot** of **mailpilot** gaat, typ het **inlogwachtwoord van uw
Mac** (niet uw mailwachtwoord) en klik **Sta altijd toe** (Engels: *Always Allow*). Met alleen "Sta toe" komt de vraag steeds
terug. Na elke update van MailPilot vraagt macOS het opnieuw; dat is normaal. Vraagt macOS het op een
ander moment, voor een programma dat u niet kent, kies dan **Weiger**.

## 3. De koppeling met Claude Desktop installeren

1. Open Claude Desktop → linksonder uw naam → **Settings** → **Extensions**.
   (Niet de pagina **Plugins**: die accepteert dit bestand niet.)
2. **Advanced settings → Install Extension…** en kies `mailpilot-<versie>-macos-universal.mcpb`.
3. Controleer dat er **MailPilot** staat en bevestig.
4. Start een nieuw gesprek en vraag: *"Welke accounts heeft MailPilot? Neem mijn inbox met me door."*

## 4. Goedkeuren

Vraagt u Claude een mail te versturen of te archiveren, dan zet Claude dat klaar als **voorstel**. Er
gebeurt nog niets. U keurt goed op één van deze manieren:

- **App:** MailPilot → **Wacht op goedkeuring** → **Bekijken en goedkeuren…** → typ de code.
- **Terminal:** `mailpilot approvals` in de app Terminal.

Verzenden kan pas na de modus **approval** (`mailpilot security mode approval`); in **draft** weigert
MailPilot alles wat de mailbox verandert.

## Bijwerken en verwijderen

- **Bijwerken:** sluit Claude Desktop en MailPilot, installeer de nieuwe `.pkg` en daarna de nieuwe
  `.mcpb`.
- **Verwijderen:** verwijder de extensie in Claude Desktop (Settings → Extensions) en voer in de app
  Terminal uit:

  ```bash
  sudo rm -rf /Applications/MailPilot.app /etc/paths.d/mailpilot
  sudo pkgutil --forget nl.vandeblaak.mailpilot.pkg
  ```

  Uw instellingen en concepten blijven staan in `~/Library/Application Support/nl.vandeblaak.MailPilot`;
  wilt u die ook kwijt, verwijder dan die map. Opgeslagen wachtwoorden verwijdert u in de app
  **Sleutelhangertoegang**: zoek op `MailPilot`. Uw mail op de server blijft altijd staan.

## Hulp

`mailpilot doctor` in de Terminal controleert alles en zegt wat er mis is. Stuur die uitvoer naar
Erik; die bevat geen wachtwoorden. Zegt de Terminal `command not found`, open dan een nieuw venster.
