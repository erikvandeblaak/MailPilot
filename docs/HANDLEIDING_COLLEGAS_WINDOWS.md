# MailPilot met Claude op Windows — handleiding voor collega's

Met MailPilot kan de Claude-app (Claude Desktop) uw e-mail lezen, samenvatten en antwoorden
klaarzetten. **Claude verstuurt of verwijdert nooit zelf iets**: alles wat de mailbox verandert, keurt
u eerst zelf goed in MailPilot, met een code van 4 letters.

U krijgt twee bestanden:

| Bestand | Wat het is |
|---|---|
| `mailpilot-<versie>-setup.exe` | het programma MailPilot (app en terminalprogramma) |
| `mailpilot-<versie>-windows-x86_64.mcpb` | de koppeling met Claude Desktop |

Gebruik altijd twee bestanden met **hetzelfde versienummer**.

> **Status:** de Windows-extensie is gebouwd met hetzelfde manifest dat op Linux live werkt, maar is
> nog niet op een Windows-pc in Claude Desktop getest. Meld problemen bij Erik.

## 1. MailPilot installeren

1. Dubbelklik op `mailpilot-<versie>-setup.exe`.
2. Windows SmartScreen kan waarschuwen ("Windows heeft uw pc beschermd"), omdat het bestand niet
   ondertekend is. Klik **Meer informatie → Toch uitvoeren**.
3. Volg de stappen van het installatieprogramma. Laat bij de onderdelen **Toevoegen aan PATH**
   aangevinkt en klik **Installeren**. Er zijn geen beheerdersrechten nodig.

## 2. Uw mailbox toevoegen

**Met de app (makkelijkst):** Startmenu → MailPilot → **MailPilot** → **＋ Account toevoegen**. Vul in:

| Veld | Waarde |
|---|---|
| E-mailadres | uwnaam@careervalue.nl |
| Wachtwoord | uw mailwachtwoord |
| IMAP-server | `mail.careervalue.nl` (poort 993, SSL/TLS) |
| SMTP-server | `smtp.careervalue.nl` |
| SMTP-poort | **465** (de beveiliging springt dan vanzelf op SSL/TLS) |

**Of in de terminal:** open **Terminal** of **PowerShell** via het Startmenu (niet binnen Claude) en
plak, met uw eigen adres en naam:

```powershell
mailpilot accounts add --id careervalue --email uwnaam@careervalue.nl `
  --display-name CareerValue --sender-name "Uw Naam" `
  --imap-host mail.careervalue.nl --imap-port 993 --imap-security tls `
  --smtp-host smtp.careervalue.nl --smtp-port 465 --smtp-security tls `
  --username uwnaam@careervalue.nl --signature=
```

Daarna vraagt MailPilot twee keer uw mailwachtwoord. U ziet niets terwijl u typt; dat is normaal. Het
wachtwoord gaat naar Windows Referentiebeheer, nooit naar een bestand.

- `--signature` is uw handtekening onder e-mails, **niet** uw wachtwoord. `--signature=` (niets na
  het `=`) betekent: geen handtekening.
- Typ uw wachtwoord **nooit** in een chat met Claude of een andere AI.

Controleer de verbinding (er wordt niets verzonden):

```powershell
mailpilot accounts test careervalue
```

MailPilot start in de modus **draft**: Claude kan lezen en concepten maken, maar niets verzenden of
in de mailbox wijzigen. Controleer dat met:

```powershell
mailpilot security
```

## 3. De koppeling met Claude Desktop installeren

1. Open Claude Desktop → linksonder uw naam → **Settings** → **Extensions**.
   (Niet de pagina **Plugins**: die accepteert dit bestand niet.)
2. **Advanced settings → Install Extension…** en kies `mailpilot-<versie>-windows-x86_64.mcpb`.
3. Controleer dat er **MailPilot** staat en bevestig.
4. Start een nieuw gesprek en vraag: *"Welke accounts heeft MailPilot? Neem mijn inbox met me door."*

## 4. Goedkeuren

Vraagt u Claude een mail te versturen of te archiveren, dan zet Claude dat klaar als **voorstel**. Er
gebeurt nog niets. U keurt goed op één van deze manieren:

- **App:** MailPilot → **Wacht op goedkeuring** → **Bekijken en goedkeuren…** → typ de code.
- **Terminal:** `mailpilot approvals` in PowerShell.

Verzenden kan pas na de modus **approval** (`mailpilot security mode approval`); in **draft** weigert
MailPilot alles wat de mailbox verandert.

## Norton en andere virusscanners

Norton (Web Shield / Mail Shield) kan versleutelde verbindingen onderscheppen. MailPilot werkt dan
gewoon, maar Norton kan het mailverkeer, ook uw wachtwoord, inzien. Wilt u dat voorkomen, vraag Erik
om de instelling `ca_file` (MailPilot vertrouwt dan alleen de echte certificaatuitgever van
`careervalue.nl` en weigert een onderschepte verbinding). Zie `docs/TROUBLESHOOTING.md`.

## Bijwerken en verwijderen

- **Bijwerken:** sluit Claude Desktop, installeer de nieuwe `setup.exe` en daarna de nieuwe `.mcpb`.
- **Verwijderen:** verwijder de extensie in Claude Desktop (Settings → Extensions) en MailPilot via
  Windows **Instellingen → Apps**. Uw mail op de server blijft altijd staan.

## Hulp

`mailpilot doctor` in PowerShell controleert alles en zegt wat er mis is. Stuur die uitvoer naar
Erik; die bevat geen wachtwoorden.
