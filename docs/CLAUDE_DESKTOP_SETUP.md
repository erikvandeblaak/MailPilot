# MailPilot koppelen aan Claude Desktop (Linux, Windows en macOS)

macOS: zie de handleiding voor collega's, [HANDLEIDING_COLLEGAS_MACOS.md](HANDLEIDING_COLLEGAS_MACOS.md).
Het pakket `mailpilot-<versie>-macos-universal.mcpb` maakt `scripts/macos/package.sh` (op een Mac) of de
workflow macOS op GitHub; het manifest is `packaging/mcpb/manifest.macos.json`.

Windows: zie ook de korte handleiding voor collega's, [HANDLEIDING_COLLEGAS_WINDOWS.md](HANDLEIDING_COLLEGAS_WINDOWS.md).
Het Windows-pakket `mailpilot-<versie>-windows-x86_64.mcpb` maakt `pwsh scripts/windows/package.ps1`
(op Windows, MSVC-toolchain) of de workflow Release op GitHub; het manifest is
`packaging/mcpb/manifest.windows.json`.

Met de extensie `mailpilot-<versie>-linux-x86_64.mcpb` kan de Claude-app (Claude Desktop) de 36
MailPilot-tools gebruiken. Claude Desktop start MailPilot zelf als MCP-server (`mailpilot mcp`);
er draait geen achtergronddienst.

**Status:** de extensie installeert en start in Claude Desktop op Linux Mint; het gebruik van de
tools in een gesprek is nog niet gecontroleerd. Zie [Wat getest is](#wat-getest-is).

## Hoe het werkt

- De extensie bevat alleen de MCP-server. Accounts, wachtwoorden en goedkeuringen blijven in uw
  gewone MailPilot-installatie. Beide gebruiken dezelfde configuratie
  (`~/.config/mailpilot/config.toml`), database (`~/.local/share/mailpilot/`) en
  sleutelbos (Secret Service, service `MailPilot`).
- Installeer daarom altijd **dezelfde versie** van MailPilot en van de extensie.
- De extensie vraagt niets: geen wachtwoord, geen instellingen. Uw wachtwoord typt u alleen in
  `mailpilot setup` of `mailpilot accounts add`, in uw eigen terminal.
- Claude kan alleen lezen, concepten maken en acties **voorstellen**. Verzenden, archiveren,
  verplaatsen en naar de prullenbak verplaatsen gebeuren pas als u zelf goedkeurt met
  `mailpilot approvals` (in uw eigen terminal) of in de MailPilot-app.

## Stap 1 — MailPilot installeren

Uit een checkout (zie [INSTALLATION_LINUX.md](INSTALLATION_LINUX.md) voor het .deb-pakket):

```bash
cargo build --release -p mailpilot-cli
scripts/linux/install.sh          # kopieert naar ~/.local/bin/mailpilot
mailpilot version
mailpilot doctor
```

## Stap 2 — Account toevoegen (in uw eigen terminal)

Open een gewone terminal, **niet** binnen Claude Code, Claude Desktop of Codex. Voorbeeld voor een
mailbox op `careervalue.nl` (IMAP 993 en SMTP 465, allebei SSL/TLS):

```bash
mailpilot accounts add --id careervalue --email naam@careervalue.nl \
  --display-name CareerValue --sender-name "Uw Naam" \
  --imap-host mail.careervalue.nl --imap-port 993 --imap-security tls \
  --smtp-host smtp.careervalue.nl --smtp-port 465 --smtp-security tls --signature ""
```

MailPilot vraagt daarna twee keer uw wachtwoord (u ziet niets terwijl u typt), slaat het op in de
sleutelbos en test IMAP en SMTP zonder iets te verzenden.

Begin met de veiligste modus en kijk eerst hoe het bevalt:

```bash
mailpilot security mode observer   # alleen lezen; later: draft of approval
```

## Stap 3 — Extensie maken

```bash
scripts/linux/package-mcpb.sh      # → dist/mailpilot-<versie>-linux-x86_64.mcpb (+ .sha256)
```

Het script bouwt de release, pakt `manifest.json`, `server/mailpilot`, `icon.png`, `LICENSE` en
`README.md` in, controleert dat het pakket een uitvoerbare `server/mailpilot` bevat en schrijft
een SHA-256-controlesom. Het bestand is niet ondertekend.

## Stap 4 — Extensie installeren in Claude Desktop

1. Open Claude Desktop → linksonder uw naam → **Settings → Extensions → Advanced settings →
   Install Extension…** (niet de pagina **Plugins**: die accepteert geen `.mcpb`).
2. Kies `dist/mailpilot-<versie>-linux-x86_64.mcpb` (of sleep het bestand in het venster).
3. Controleer de getoonde naam (MailPilot) en de toollijst en bevestig.
4. Zet de extensie aan en start een nieuw gesprek. Vraag bijvoorbeeld: "Welke accounts heeft
   MailPilot?" of "Neem mijn inbox met me door."

## Goedkeuren

Stelt Claude een verzending of mailboxwijziging voor, dan staat die klaar in de wachtrij. Keur goed
in uw eigen terminal:

```bash
mailpilot approvals
```

U ziet de volledige inhoud en typt de code van 4 letters. Zonder die stap gebeurt er niets.

## Bijwerken en verwijderen

- **Bijwerken:** installeer de nieuwe MailPilot-versie (stap 1) en daarna de nieuwe extensie met
  dezelfde versie (stap 3 en 4). Sluit Claude Desktop eerst.
- **Verwijderen:** verwijder de extensie in Claude Desktop (Instellingen → Extensions). Uw
  MailPilot-configuratie, database en wachtwoorden blijven staan; die verwijdert u met
  `scripts/linux/install.sh --uninstall`. Uw e-mail op de server wordt nooit aangeraakt.

## Problemen oplossen

| Melding | Oplossing |
|---|---|
| Claude ziet geen accounts | Voer `mailpilot accounts list` uit in uw terminal. Gebruikt u `MAILPILOT_HOME`? De extensie geeft die niet door en gebruikt altijd de standaardmappen. |
| Wachtwoordopslag niet beschikbaar | De sleutelbos (GNOME Keyring) moet draaien en ontgrendeld zijn; zie `mailpilot doctor`. |
| Extensie start niet | Bekijk de logs van Claude Desktop (`~/.config/Claude/logs/`, bestand `mcp-server-MailPilot.log` of vergelijkbaar) en `~/.local/share/mailpilot/logs/mailpilot.log`. |
| Versieverschil | Installeer MailPilot en de extensie met hetzelfde versienummer. |

## Wat getest is

| Onderdeel | Status |
|---|---|
| `manifest.json` noemt precies de tools die de server aanbiedt, start `server/mailpilot mcp`, zelfde versie als de crate, geen `env` of `user_config` | geautomatiseerde test `mcpb_manifest_matches_server` (`crates/mailpilot-mcp/tests/protocol.rs`) |
| Release-binary beantwoordt `initialize` en `tools/list` (36 tools) over stdio | handmatig, Linux Mint |
| TLS-handshake en servergroet `mail.careervalue.nl:993` en `smtp.careervalue.nl:465` (zonder inloggen) | handmatig, geldig certificaat `*.careervalue.nl` |
| Installeren en starten in Claude Desktop 19.9903.1 (Linux Mint): `initialize` + `tools/list` | live, 2026-12-14 |
| IMAP- en SMTP-login met een echte mailbox (`mailpilot accounts test`) | live, 2026-12-14 |
| Inbox lezen in een Claude-gesprek | live, 2026-12-14 (gebruiker) |
| Voorstellen goedkeuren en verzenden | **nog niet geverifieerd** |
| Windows: manifest (`manifest.windows.json`) tegen de server getest; pakket via `package.ps1` | gebouwd en getest op Windows: **nog niet** |
| macOS: manifest (`manifest.macos.json`) tegen de server; pakket gebouwd, geïnstalleerd en gestart; de extensie leest een door de terminal opgeslagen wachtwoord uit de sleutelhanger | automatisch, workflow macOS (`scripts/macos/smoke-test.sh`) |
| macOS: installeren in Claude Desktop, een gedownload bestand openen, echte mailbox | **nog niet geverifieerd** |
