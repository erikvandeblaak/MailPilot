# ADR 0002 — Hergebruik van AgentShield door kopiëren met bronvermelding

- Status: aanvaard
- Datum: 2026-11-29

## Context

AgentShield is een zusterproject van dezelfde auteur (Erik van de Blaak, Apache-2.0). Het bevat drie onderdelen die MailPilot ook nodig heeft:

1. een auditlog in SQLite met een hashketen en vastgelegde verwijderingen (AgentShield ADR 0004);
2. patronen voor het herkennen en wegstrepen van geheimen (crate `secret-detector`);
3. een veilig patroon voor het aanpassen van de configuratie van een AI-client: voorvertoning, back-up, atomair schrijven, controle achteraf.

Overwogen alternatieven:

- **AgentShield-crates als afhankelijkheid** (pad of git). Dat koppelt de releases van twee programma's, trekt code mee die MailPilot niet nodig heeft (versleutelde vingerafdrukken, entropieheuristiek, hookformaten van Claude Code), en maakt MailPilot onbouwbaar zonder de andere repository.
- **Opnieuw ontwerpen.** Dat gooit ontwerpwerk en bekende valkuilen weg.
- **Een gedeelde derde crate.** Te vroeg: er zijn pas twee gebruikers en de eisen lopen uiteen.

## Beslissing

MailPilot **kopieert en past aan, met bronvermelding**, en neemt AgentShield niet op als afhankelijkheid.

| Onderdeel | Herkomst in AgentShield | Plek in MailPilot | Stand |
|---|---|---|---|
| Hashketen voor het auditlog, `chain_breaks`, migraties op `PRAGMA user_version` | ADR 0004, crate `audit-log` | `mailpilot-storage/src/audit.rs`, `schema.rs` | geïmplementeerd |
| Redactiepatronen voor geheimen | crate `secret-detector` | `mailpilot-core/src/redact.rs` | geïmplementeerd |
| Veilig installatiepatroon voor het registreren van de MCP-server bij Claude Code en Codex | crate `adapters/claude-code` | nog te bepalen | gepland |

Afspraken:

- Elk overgenomen bestand noemt de herkomst in het modulecommentaar.
- Aanpassingen aan MailPilot zijn toegestaan en verwacht. Voorbeelden: de vervangtekst is Nederlands (`[VERWIJDERD:<soort>]`), er zijn patronen voor Google-tokens en voor `wachtwoord=` bijgekomen, en de vingerafdrukken met een sleutel zijn weggelaten.
- Verbeteringen worden niet automatisch teruggezet of overgehaald. Wie in het ene project een fout herstelt, kijkt of het andere dezelfde fout heeft.
- AgentShield blijft de **aanbevolen aanvulling tijdens gebruik** (SECURITY_ARCHITECTURE §9). Dat is iets anders dan een afhankelijkheid tijdens het bouwen.

## Gevolgen

Positief

- MailPilot bouwt zelfstandig; de afhankelijkhedenboom blijft klein.
- Bewezen ontwerp met bekende, gedocumenteerde beperkingen.
- Beide projecten kunnen los van elkaar uitkomen.
- Geen licentievraagstuk: zelfde auteur, zelfde licentie.

Negatief

- Dubbele code. Een fout in de hashketen of in een redactiepatroon moet op twee plekken worden hersteld, en niets dwingt dat af.
- De kopieën groeien uit elkaar; op termijn is "hetzelfde ontwerp" alleen nog in grote lijnen waar.

Restrisico

- **De beperkingen van het origineel komen mee.** De hashketen is manipulatie-evident en niet manipulatiebestendig: wie het bestand kan schrijven, kan de keten herberekenen of het einde afkappen. Redactie vindt nooit alles.
- Er is geen proces dat een beveiligingsfix in AgentShield naar MailPilot brengt.
- Het veilige installatiepatroon bestaat in MailPilot nog niet. Tot die tijd registreert de gebruiker de MCP-server met `claude mcp add` of `codex mcp add`.
- `mailpilot-core/src/redact.rs` verwijst naar `docs/adr/0002-reuse-agentshield.md`. Dit bestand heet `0002-hergebruik-agentshield.md`; die verwijzing in de code klopt dus niet.
