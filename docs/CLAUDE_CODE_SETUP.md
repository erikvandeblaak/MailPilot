# MailPilot koppelen aan Claude Code

Na deze stappen kan Claude Code de 36 MailPilot-tools gebruiken. Claude Code start MailPilot zelf als
MCP-server (`mailpilot mcp`) wanneer dat nodig is; er draait geen achtergronddienst.

## Voorwaarden

- MailPilot is geïnstalleerd en `mailpilot doctor` meldt geen fouten.
- Claude Code is geïnstalleerd en de opdracht `claude` staat in uw `PATH`.
- U hebt ten minste één account toegevoegd (`mailpilot setup` of `mailpilot accounts add`).
- `mailpilot` staat op zijn definitieve plek: het volledige pad wordt in de configuratie van Claude
  Code vastgelegd.

## Automatisch koppelen

Open uw **eigen terminal** (niet binnen Claude Code) en typ:

```
mailpilot install claude
```

Wat er gebeurt:

1. MailPilot zoekt `claude` in uw `PATH` en toont de versie.
2. Als er al een koppeling met de naam `mailpilot` bestaat, vraagt MailPilot of die vervangen moet
   worden.
3. MailPilot toont de opdracht die het gaat uitvoeren en welk bestand daardoor wijzigt, en vraagt
   **Doorgaan? [j/N]**.
4. MailPilot maakt een back-up van `~/.claude.json` in de map `backups` van de MailPilot-datamap.
5. MailPilot voert de opdracht uit en controleert het resultaat met `claude mcp get mailpilot`.

De opdracht die wordt uitgevoerd:

```
claude mcp add --scope user mailpilot -- <volledig pad naar mailpilot> mcp
```

`--scope user` betekent dat de koppeling voor al uw projecten geldt. Als de omgevingsvariabele
`MAILPILOT_HOME` is ingesteld, wordt die meegegeven:

```
claude mcp add --scope user -e MAILPILOT_HOME=<map> mailpilot -- <volledig pad naar mailpilot> mcp
```

`mailpilot install claude` werkt alleen in een interactieve terminal buiten een AI-agent. Vraagt u
Claude Code om deze opdracht uit te voeren, dan weigert MailPilot.

## Handmatig koppelen

Wilt u de opdracht liever zelf geven? Gebruik het volledige pad naar het programma.

Windows (PowerShell):

```powershell
claude mcp add --scope user mailpilot -- "C:\Users\<u>\AppData\Local\Programs\MailPilot\mailpilot.exe" mcp
```

Linux:

```bash
claude mcp add --scope user mailpilot -- "$HOME/.local/bin/mailpilot" mcp
```

Alles na `--` is de opdracht waarmee Claude Code de server start. Wilt u de koppeling alleen voor het
huidige project, laat dan `--scope user` weg (de standaard is `local`).

## Controleren

In uw terminal:

```
claude mcp list
claude mcp get mailpilot
```

`claude mcp list` toont alle servers met hun status; `mailpilot` hoort als verbonden te verschijnen.
Bij een fout toont `claude mcp get mailpilot` de details.

In Claude Code:

```
/mcp
```

toont de verbindingsstatus en het aantal tools, en biedt **Reconnect** als de server is gestopt.

Vanuit MailPilot:

```
mailpilot doctor
```

De regel **Claude Code MCP** is `[OK]` als de koppeling geregistreerd is, `[WAARSCHUWING]` als ze
ontbreekt en `[NIET GETEST]` als `claude` niet in het `PATH` staat.

## Eerste gebruik

Start Claude Code en vraag bijvoorbeeld:

> Goedemorgen, neem mijn inbox met me door.

Claude Code vraagt de eerste keer toestemming om een MailPilot-tool te gebruiken. De tools heten
`mcp__mailpilot__<naam>`, bijvoorbeeld `mcp__mailpilot__mail_briefing_data`.

Als Claude Code iets voorstelt dat gevolgen heeft (verzenden, archiveren), keurt u dat goed in uw
eigen terminal:

```
mailpilot approvals
```

Zie [USER_GUIDE.md](USER_GUIDE.md) §4.

## Rechten in Claude Code (optioneel)

Met de eigen rechtenregels van Claude Code kunt u bepalen voor welke tools Claude Code vraagt. Een
voorbeeld voor `settings.json` dat leestools toestaat en bij voorstellen altijd vraagt:

```json
{
  "permissions": {
    "allow": [
      "mcp__mailpilot__mail_inbox",
      "mcp__mailpilot__mail_unread",
      "mcp__mailpilot__mail_search",
      "mcp__mailpilot__mail_read",
      "mcp__mailpilot__mail_briefing_data"
    ],
    "ask": ["mcp__mailpilot__mail_prepare_*"]
  }
}
```

Dit is een samenstelling op basis van de gedocumenteerde regelsyntaxis van Claude Code en is **niet
met MailPilot getest**. Het is een tweede laag; de bescherming van MailPilot zelf (modus en
goedkeuring) hangt er niet van af.

Voor meer afscherming (voorkomen dat de agent via de shell bij de database of de
goedkeuringsinterface van MailPilot komt): zie [SECURITY_ARCHITECTURE.md](SECURITY_ARCHITECTURE.md) §9
over AgentShield.

## Koppeling verwijderen

```
mailpilot uninstall claude
```

of handmatig:

```
claude mcp remove --scope user mailpilot
```

## Problemen

| Verschijnsel | Wat te doen |
|---|---|
| `Claude Code is niet gevonden in PATH.` | Installeer Claude Code of open een nieuwe terminal zodat `claude` gevonden wordt. |
| `De koppeling met Claude Code installeren is geweigerd: MailPilot draait binnen een AI-agent …` | Voer de opdracht uit in een eigen terminal, niet via Claude Code. |
| `Claude Code meldt een fout: …` | De tekst erachter komt van `claude mcp add`. Probeer de handmatige opdracht. |
| `mailpilot` staat op "Failed to connect" in `claude mcp list` | Controleer of het pad nog klopt (`claude mcp get mailpilot`) en of `mailpilot mcp` start. Na het verplaatsen van het programma: `mailpilot install claude` opnieuw uitvoeren. |
| Tools geven `configuration_error` | Voer `mailpilot doctor` uit; waarschijnlijk is `config.toml` ongeldig. |
| Claude Code ziet een ander profiel dan u in de terminal | De koppeling is gemaakt met of zonder `MAILPILOT_HOME`. Controleer met `claude mcp get mailpilot` en koppel opnieuw. |

Meer in [TROUBLESHOOTING.md](TROUBLESHOOTING.md).

## Kanttekening

De koppeling is gebouwd op de gedocumenteerde opdrachten van Claude Code (`claude mcp add`,
`claude mcp get`, `claude mcp remove`). Welke punten over het samenspel nog niet zijn nagelopen,
staat in [SOURCES.md](SOURCES.md) onder "Nog te verifiëren".
