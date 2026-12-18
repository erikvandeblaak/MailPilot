//! Command-line definitions (Dutch help texts).

use clap::{Args, Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "mailpilot",
    version,
    about = "MailPilot — Uw inbox. Uw gesprek.\nIntelligente terminal-e-mailclient met veilige MCP-koppeling voor Claude Code en Codex.",
    long_about = None,
    disable_help_subcommand = true
)]
pub struct Cli {
    #[command(flatten)]
    pub global: Global,
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Args, Clone, Copy)]
pub struct Global {
    /// Machineleesbare JSON-uitvoer (zonder geheimen).
    #[arg(long, global = true)]
    pub json: bool,
    /// Geen kleuren gebruiken.
    #[arg(long, global = true)]
    pub no_color: bool,
    /// Meer diagnostische meldingen (op stderr).
    #[arg(long, short, global = true)]
    pub verbose: bool,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Installatiewizard: accounts, beveiliging, privacy en AI-koppelingen.
    Setup,
    /// Open het terminaldashboard.
    Dashboard,
    /// Accounts beheren.
    Accounts {
        #[command(subcommand)]
        action: Option<AccountsCmd>,
    },
    /// Toon de inbox (gecombineerd of per account).
    Inbox(ListArgs),
    /// Zoek berichten.
    Search {
        /// Zoektekst.
        query: String,
        #[command(flatten)]
        list: ListArgs,
        /// Alleen berichten van deze afzender.
        #[arg(long)]
        from: Option<String>,
        /// Map: inbox, sent, drafts, trash, archive, junk of een mapnaam.
        #[arg(long)]
        folder: Option<String>,
    },
    /// Lees een bericht.
    Read {
        /// Bericht-id (zoals getoond in de lijst).
        id: String,
        /// Toon ook de risicoanalyse.
        #[arg(long)]
        risk: bool,
    },
    /// Lokale concepten.
    Drafts {
        #[command(subcommand)]
        action: Option<DraftsCmd>,
    },
    /// Recent verzonden berichten.
    Sent(ListArgs),
    /// Verzonden berichten zonder waargenomen antwoord.
    Followups {
        #[arg(long)]
        account: Option<String>,
    },
    /// Statistieken.
    Statistics {
        #[arg(long)]
        account: Option<String>,
        /// Periode in dagen.
        #[arg(long, default_value_t = 14)]
        days: u32,
    },
    /// Synchroniseer berichtgegevens (metadata) van de accounts.
    Sync {
        #[arg(long)]
        account: Option<String>,
    },
    /// Beveiligingsstatus en -modus.
    Security {
        #[command(subcommand)]
        action: Option<SecurityCmd>,
    },
    /// Privacyprofiel bekijken of wijzigen.
    Privacy {
        #[command(subcommand)]
        action: Option<PrivacyCmd>,
    },
    /// Acties beoordelen: goedkeuren, afwijzen of annuleren (alleen interactief).
    Approvals {
        #[command(subcommand)]
        action: Option<ApprovalsCmd>,
    },
    /// Auditlog tonen.
    Audit {
        #[arg(long, default_value_t = 30)]
        limit: u32,
        /// Controleer de integriteit van de hash-keten.
        #[arg(long)]
        verify: bool,
    },
    /// Diagnose van configuratie, opslag, verbindingen en integraties.
    Doctor,
    /// Toon de configuratie en de bestandslocaties.
    Config,
    /// Koppeling met Claude Code of Codex installeren.
    Install {
        #[command(subcommand)]
        target: InstallTarget,
    },
    /// Koppeling met Claude Code of Codex verwijderen.
    Uninstall {
        #[command(subcommand)]
        target: InstallTarget,
    },
    /// Start de MCP-server op stdio (wordt door Claude Code / Codex gestart).
    Mcp,
    /// Versie-informatie.
    Version,
}

#[derive(Debug, Args, Clone)]
pub struct ListArgs {
    /// Alleen dit account.
    #[arg(long)]
    pub account: Option<String>,
    /// Maximaal aantal berichten.
    #[arg(long, default_value_t = 25)]
    pub limit: u32,
    /// Alleen ongelezen berichten.
    #[arg(long)]
    pub unread: bool,
}

#[derive(Debug, Subcommand)]
pub enum AccountsCmd {
    /// Toon de accounts.
    List,
    /// Voeg een IMAP/SMTP-account toe (bijv. Protagonist). Elke vraag kan vooraf worden
    /// beantwoord met een optie; het wachtwoord typt u altijd zelf.
    Add(Box<AccountPreset>),
    /// Voeg een Gmail-account toe (OAuth via uw eigen Google Cloud-client; zie docs/GMAIL_SETUP.md).
    AddGmail {
        /// Pad naar het gedownloade OAuth-clientbestand (JSON, type 'Desktop app').
        #[arg(long)]
        client_file: Option<String>,
    },
    /// Verwijder een account (vraagt bevestiging; verwijdert ook het opgeslagen wachtwoord).
    Remove { account: String },
    /// Test de verbinding (IMAP en SMTP, zonder e-mail te versturen).
    Test { account: Option<String> },
    /// Stel het wachtwoord in (verborgen invoer; opslag in de beveiligde opslag van het OS).
    Password {
        account: String,
        /// Apart SMTP-wachtwoord instellen (anders wordt het IMAP-wachtwoord gebruikt).
        #[arg(long)]
        smtp: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum DraftsCmd {
    /// Toon de concepten.
    List {
        #[arg(long)]
        account: Option<String>,
    },
    /// Toon één concept.
    Show { id: String },
    /// Nieuw concept.
    New {
        #[arg(long)]
        account: String,
        #[arg(long, num_args = 1..)]
        to: Vec<String>,
        #[arg(long)]
        subject: String,
        /// Berichttekst (anders wordt die interactief gevraagd).
        #[arg(long)]
        body: Option<String>,
    },
    /// Verwijder een lokaal concept.
    Delete { id: String },
    /// Zet een kopie van een concept in de map Concepten op de server; verzendt niets (alleen als 'allow_provider_drafts' aan staat).
    Push { id: String },
    /// Stel verzending van een concept voor (daarna goedkeuren via 'mailpilot approvals').
    Send { id: String },
}

#[derive(Debug, Subcommand)]
pub enum SecurityCmd {
    /// Toon de status.
    Status,
    /// Wijzig de beveiligingsmodus: observer, draft, approval of automation (alleen interactief).
    Mode { mode: String },
}

#[derive(Debug, Subcommand)]
pub enum PrivacyCmd {
    /// Toon het privacyprofiel.
    Status,
    /// Wijzig het profiel: metadata_only, selected_content, extended_context of local_only.
    Profile {
        profile: String,
        /// Alleen voor dit account.
        #[arg(long)]
        account: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum ApprovalsCmd {
    /// Toon openstaande acties.
    List,
    /// Beoordeel openstaande acties één voor één (interactief).
    Review,
    /// Annuleer een actie.
    Cancel { id: String },
    /// Leg de uitkomst vast van een actie met onbekende uitkomst (interactief).
    Resolve { id: String },
}

#[derive(Debug, Subcommand, Clone, Copy)]
pub enum InstallTarget {
    /// Claude Code.
    Claude,
    /// OpenAI Codex.
    Codex,
}

/// Antwoorden vooraf voor `mailpilot accounts add`. Wat ontbreekt, wordt gevraagd. Bevat nooit
/// een wachtwoord: dat typt de gebruiker altijd zelf, verborgen.
#[derive(Debug, Clone, Default, clap::Args)]
pub struct AccountPreset {
    /// Account-id (korte naam, bijv. protagonist).
    #[arg(long)]
    pub id: Option<String>,
    /// E-mailadres.
    #[arg(long)]
    pub email: Option<String>,
    /// Weergavenaam in MailPilot.
    #[arg(long)]
    pub display_name: Option<String>,
    /// Afzendernaam zoals ontvangers die zien.
    #[arg(long)]
    pub sender_name: Option<String>,
    /// IMAP-server.
    #[arg(long)]
    pub imap_host: Option<String>,
    /// IMAP-poort (standaard 993).
    #[arg(long)]
    pub imap_port: Option<u16>,
    /// IMAP-beveiliging: tls of starttls.
    #[arg(long)]
    pub imap_security: Option<String>,
    /// SMTP-server (standaard dezelfde als de IMAP-server).
    #[arg(long)]
    pub smtp_host: Option<String>,
    /// SMTP-poort (standaard 587).
    #[arg(long)]
    pub smtp_port: Option<u16>,
    /// SMTP-beveiliging: tls of starttls.
    #[arg(long)]
    pub smtp_security: Option<String>,
    /// Gebruikersnaam (standaard het e-mailadres).
    #[arg(long)]
    pub username: Option<String>,
    /// Handtekening (één regel; leeg = geen).
    #[arg(long)]
    pub signature: Option<String>,
}
