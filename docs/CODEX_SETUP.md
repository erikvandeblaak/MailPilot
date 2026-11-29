# MailPilot koppelen aan Codex

Na deze stappen kan OpenAI Codex de 36 MailPilot-tools gebruiken. Codex start MailPilot zelf als
MCP-server (`mailpilot mcp`) wanneer dat nodig is; er draait geen achtergronddienst.

## Voorwaarden

- MailPilot is geïnstalleerd en `mailpilot doctor` meldt geen fouten.
- Codex is geïnstalleerd en de opdracht `codex` staat in uw `PATH`.
- U hebt ten minste één account toegevoegd (`mailpilot setup` of `mailpilot accounts add`).
- `mailpilot` staat op zijn definitieve plek: het volledige pad wordt in de configuratie van Codex
  vastgelegd.

## Automatisch koppelen

Open uw **eigen terminal** (niet binnen Codex) en typ:

```
mailpilot install codex
```

Wat er gebeurt:

1. MailPilot zoekt `codex` in uw `PATH` en toont de versie.
2. Als er al een koppeling met de naam `mailpilot` bestaat, vraagt MailPilot of die vervangen moet
   worden.
3. MailPilot toont de opdracht die het gaat uitvoeren en welk bestand daardoor wijzigt, en vraagt
   **Doorgaan? [j/N]**.
4. MailPilot maakt een back-up van `~/.codex/config.toml` (of `config.toml` in `CODEX_HOME`) in de
   map `backups` van de MailPilot-datamap.
5. MailPilot voert de opdracht uit en controleert het resultaat met `codex mcp get mailpilot`.

De opdracht die wordt uitgevoerd:

```
codex mcp add mailpilot -- <volledig pad naar mailpilot> mcp
```

Als de omgevingsvariabele `MAILPILOT_HOME` is ingesteld, wordt die meegegeven:

```
codex mcp add mailpilot --env MAILPILOT_HOME=<map> -- <volledig pad naar mailpilot> mcp
```

`mailpilot install codex` werkt alleen in een interactieve terminal buiten een AI-agent. MailPilot
beschouwt elke omgevingsvariabele die met `CODEX_` begint als teken dat het binnen Codex draait, en
weigert dan. De enige uitzondering is `CODEX_HOME`: dat is een instelling van de gebruiker en
blokkeert niets.

## Handmatig koppelen

Met de opdracht van Codex zelf, met het volledige pad naar het programma.

Windows (PowerShell):

```powershell
codex mcp add mailpilot -- "C:\Users\<u>\AppData\Local\Programs\MailPilot\mailpilot.exe" mcp
```

Linux:

```bash
codex mcp add mailpilot -- "$HOME/.local/bin/mailpilot" mcp
```

Of rechtstreeks in `~/.codex/config.toml` (op Windows `%USERPROFILE%\.codex\config.toml`):

```toml
[mcp_servers.mailpilot]
command = 'C:\Users\<u>\AppData\Local\Programs\MailPilot\mailpilot.exe'
args = ["mcp"]
```

Enkele aanhalingstekens voorkomen dat backslashes in een Windows-pad als escape-tekens worden
gelezen. Op Linux:

```toml
[mcp_servers.mailpilot]
command = "/home/<u>/.local/bin/mailpilot"
args = ["mcp"]
```

Optionele sleutels uit de documentatie van Codex die hier nuttig kunnen zijn:

| Sleutel | Betekenis |
|---|---|
| `startup_timeout_sec` | hoe lang Codex wacht op het starten van de server (standaard 10) |
| `tool_timeout_sec` | hoe lang een toolaanroep mag duren (standaard 60); een aanroep die verbinding maakt met een trage mailserver kan langer nodig hebben |
| `default_tools_approval_mode = "writes"` | Codex vraagt dan toestemming bij tools die niet als alleen-lezen zijn gemarkeerd (concepten en voorstellen) |

Het handmatige TOML-fragment en deze sleutels zijn samengesteld uit de documentatie van Codex en zijn
**niet met MailPilot getest**. Controleer de actuele opties met `codex mcp --help`.

## Controleren

In uw terminal:

```
codex mcp list
codex mcp get mailpilot
```

`codex mcp list` toont de geconfigureerde MCP-servers; `mailpilot` hoort in de lijst te staan.

In Codex:

```
/mcp
```

toont de actieve MCP-servers.

Vanuit MailPilot:

```
mailpilot doctor
```

De regel **Codex MCP** is `[OK]` als de koppeling geregistreerd is, `[WAARSCHUWING]` als ze ontbreekt
en `[NIET GETEST]` als `codex` niet in het `PATH` staat.

## Eerste gebruik

Start Codex en vraag bijvoorbeeld:

> Goedemorgen, neem mijn inbox met me door.

Als Codex iets voorstelt dat gevolgen heeft (verzenden, archiveren), keurt u dat goed in uw eigen
terminal:

```
mailpilot approvals
```

Zie [USER_GUIDE.md](USER_GUIDE.md) §4.

## AGENTS.md

Codex leest `AGENTS.md`. Wilt u dat Codex zich ook buiten deze repository aan de gedragsregels voor
MailPilot houdt, neem dan het gedeelte "MailPilot als MCP-server gebruiken" uit
[../AGENTS.md](../AGENTS.md) over in uw eigen globale `~/.codex/AGENTS.md`. De server geeft dezelfde
regels ook zelf mee als MCP-instructies.

## Afscherming

Voor Codex is er geen AgentShield-ondersteuning. Gebruik de eigen middelen van Codex zodat de agent
niet via de shell bij de database, de configuratie of de goedkeuringsinterface van MailPilot kan: de
sandbox en de goedkeuringsinstellingen voor shellopdrachten. Zie
[SECURITY_ARCHITECTURE.md](SECURITY_ARCHITECTURE.md) §9.

## Koppeling verwijderen

```
mailpilot uninstall codex
```

of handmatig:

```
codex mcp remove mailpilot
```

## Problemen

| Verschijnsel | Wat te doen |
|---|---|
| `Codex is niet gevonden in PATH.` | Installeer Codex of open een nieuwe terminal zodat `codex` gevonden wordt. |
| `De koppeling met Codex installeren is geweigerd: MailPilot draait binnen een AI-agent (omgevingsvariabele CODEX_…).` | Voer de opdracht uit in een eigen terminal zonder `CODEX_`-variabelen, of koppel handmatig. |
| `Codex meldt een fout: …` | De tekst erachter komt van `codex mcp add`. Probeer de handmatige opdracht. |
| `Pad of argument bevat tekens die via cmd.exe niet veilig zijn.` | Op Windows is `codex` een `.cmd`-bestand; MailPilot weigert dan paden met `& \| < > ^ % " !`. Zet `mailpilot.exe` in een map zonder zulke tekens. |
| De server start niet binnen de tijd | Verhoog `startup_timeout_sec` en controleer of `mailpilot mcp` start. |
| Tools geven `configuration_error` | Voer `mailpilot doctor` uit. |

Meer in [TROUBLESHOOTING.md](TROUBLESHOOTING.md).

## Kanttekening

De koppeling is gebouwd op de gedocumenteerde opdrachten van Codex (`codex mcp add`, `codex mcp get`,
`codex mcp remove`). De exacte tekst van die subcommando's en het gedrag van Codex op Windows zijn
niet volledig nagelopen; zie [SOURCES.md](SOURCES.md) onder "Nog te verifiëren".
