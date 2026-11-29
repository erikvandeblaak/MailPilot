//! Setup wizard and account management. Passwords are only ever read with hidden local
//! input and stored in the OS credential store — never via an AI client, command-line
//! arguments or configuration files.

use crate::args::{AccountsCmd, Global, InstallTarget};
use crate::cmd::print_json;
use crate::term::{self, Style};
use mailpilot_app::MailService;
use mailpilot_app::config::{AccountConfig, FolderOverrides, ServerConfig, TlsMode};
use mailpilot_app::credentials::{SecretKind, StoreStatus};
use mailpilot_core::ids::ProviderKind;
use mailpilot_core::model::MailAddress;
use mailpilot_core::policy::{Interface, PrivacyProfile, SecurityMode};
use mailpilot_core::{AccountId, MailPilotError, Result};
use std::sync::Arc;
use std::time::Duration;

fn banner(st: Style) {
    println!(
        "{}",
        st.accent("╭──────────────────────────────────────────────╮")
    );
    println!(
        "{}",
        st.accent("│  MAILPILOT                                   │")
    );
    println!(
        "{}",
        st.accent("│  Uw inbox. Uw gesprek.                       │")
    );
    println!(
        "{}",
        st.accent("╰──────────────────────────────────────────────╯")
    );
}

pub async fn wizard(svc: Arc<MailService>) -> Result<()> {
    term::require_human("De installatiewizard")?;
    let st = Style::new(false);
    banner(st);
    println!("\nWelkom bij MailPilot. U kunt elke stap overslaan en later opnieuw uitvoeren.\n");
    println!("Uw gegevens worden lokaal opgeslagen:");
    println!("  Configuratie: {}", svc.paths().config_file.display());
    println!("  Database:     {}", svc.paths().db_file.display());
    println!("  Wachtwoorden: in de beveiligde opslag van uw besturingssysteem.\n");
    match svc.credentials().status() {
        StoreStatus::Available { backend } => {
            println!("{} Beveiligde opslag beschikbaar: {backend}\n", st.ok("✓"))
        }
        StoreStatus::Unavailable { reason } => println!(
            "{} Beveiligde opslag NIET beschikbaar: {reason}\n   Wachtwoorden kunnen dan niet worden bewaard.\n",
            st.warn("!")
        ),
    }

    let steps = [
        "1. Protagonist- of ander IMAP/SMTP-account toevoegen",
        "2. Gmail-account toevoegen",
        "3. Beveiligingsmodus kiezen",
        "4. Privacyprofiel kiezen",
        "5. Claude Code verbinden",
        "6. Codex verbinden",
        "7. Verbindingen testen",
    ];
    for s in steps {
        println!("{s}");
    }
    println!();

    if term::confirm("Stap 1 — IMAP/SMTP-account toevoegen?")? {
        add_imap_account(&svc, st, &crate::args::AccountPreset::default()).await?;
    }
    if term::confirm("Stap 2 — Gmail-account toevoegen?")?
        && let Err(e) = add_gmail_account(&svc, st, None).await
    {
        println!("{} {}", st.warn("Niet gelukt:"), e.render_nl());
    }
    if term::confirm("Stap 3 — Beveiligingsmodus kiezen?")? {
        choose_mode(&svc).await?;
    }
    if term::confirm("Stap 4 — Privacyprofiel kiezen?")? {
        choose_privacy(&svc).await?;
    }
    if term::confirm("Stap 5 — Claude Code verbinden?")?
        && let Err(e) = crate::install::install(svc.clone(), InstallTarget::Claude).await
    {
        println!("{} {}", st.warn("Niet gelukt:"), e.render_nl());
    }
    if term::confirm("Stap 6 — Codex verbinden?")?
        && let Err(e) = crate::install::install(svc.clone(), InstallTarget::Codex).await
    {
        println!("{} {}", st.warn("Niet gelukt:"), e.render_nl());
    }
    if term::confirm("Stap 7 — Verbindingen testen?")? {
        for id in svc.account_ids() {
            test_account(&svc, &id, st).await;
        }
    }
    println!(
        "\n{} MailPilot is klaar. Start het dashboard met 'mailpilot' of vraag in Claude Code:",
        st.ok("✓")
    );
    println!("   \"Goedemorgen. Wat staat er vandaag in mijn inbox?\"");
    Ok(())
}

async fn choose_mode(svc: &Arc<MailService>) -> Result<()> {
    for m in [
        SecurityMode::Observer,
        SecurityMode::Draft,
        SecurityMode::Approval,
        SecurityMode::Automation,
    ] {
        println!("  {:<11} {}", m.as_str(), m.description_nl());
    }
    let cur = svc.config().security.mode;
    let v = term::prompt_default("Modus", cur.as_str())?;
    let m =
        SecurityMode::parse(&v).ok_or_else(|| MailPilotError::validation("Onbekende modus."))?;
    let mut cfg = svc.config();
    cfg.security.mode = m;
    svc.save_config(cfg, Interface::CliInteractive).await?;
    println!("✓ {}", m.label_nl());
    Ok(())
}

async fn choose_privacy(svc: &Arc<MailService>) -> Result<()> {
    println!("  metadata_only     AI ziet alleen afzender, onderwerp, datum en leesstatus");
    println!(
        "  selected_content  AI ziet de inhoud van berichten die expliciet worden opgevraagd (standaard)"
    );
    println!("  extended_context  AI ziet ook volledige conversaties");
    println!("  local_only        geen e-mailinformatie naar AI-clients");
    println!(
        "Let op: inhoud die u met Claude Code of Codex deelt, wordt door die AI-dienst verwerkt."
    );
    let cur = svc.config().privacy.profile;
    let v = term::prompt_default("Profiel", cur.as_str())?;
    let p =
        PrivacyProfile::parse(&v).ok_or_else(|| MailPilotError::validation("Onbekend profiel."))?;
    let mut cfg = svc.config();
    cfg.privacy.profile = p;
    cfg.privacy.redact_personal_data = term::confirm(
        "Telefoonnummers, e-mailadressen en IBANs maskeren in wat AI te zien krijgt?",
    )?;
    svc.save_config(cfg, Interface::CliInteractive).await?;
    println!("✓ {}", p.label_nl());
    Ok(())
}

/// The preset answer if given, otherwise the question with its default.
fn given_or(given: Option<&str>, label: &str, default: &str) -> Result<String> {
    match given {
        Some(v) => {
            println!("{label}: {}", if v.is_empty() { "(leeg)" } else { v });
            Ok(v.trim().to_owned())
        }
        None => term::prompt_default(label, default),
    }
}

/// A preset TLS mode, or the question.
fn given_tls(given: Option<&str>, label: &str, default: TlsMode) -> Result<TlsMode> {
    match given.map(|v| v.trim().to_lowercase()) {
        Some(v) => {
            println!("{label}: {v}");
            match v.as_str() {
                "tls" | "ssl" | "ssl/tls" => Ok(TlsMode::Tls),
                "starttls" => Ok(TlsMode::Starttls),
                _ => Err(MailPilotError::validation(
                    "Kies tls of starttls. Onbeveiligde verbindingen worden niet ondersteund.",
                )),
            }
        }
        None => ask_tls(label, default),
    }
}

fn ask_port(label: &str, default: u16) -> Result<u16> {
    term::prompt_default(label, &default.to_string())?
        .parse()
        .map_err(|_| MailPilotError::validation("Ongeldig poortnummer."))
}

fn ask_tls(label: &str, default: TlsMode) -> Result<TlsMode> {
    let d = match default {
        TlsMode::Tls => "tls",
        TlsMode::Starttls => "starttls",
    };
    match term::prompt_default(&format!("{label} (tls/starttls)"), d)?
        .to_lowercase()
        .as_str()
    {
        "tls" | "ssl" | "ssl/tls" => Ok(TlsMode::Tls),
        "starttls" => Ok(TlsMode::Starttls),
        _ => Err(MailPilotError::validation(
            "Kies tls of starttls. Onbeveiligde verbindingen worden niet ondersteund.",
        )),
    }
}

pub async fn add_imap_account(
    svc: &Arc<MailService>,
    st: Style,
    pre: &crate::args::AccountPreset,
) -> Result<AccountId> {
    // Also with every answer given in advance: only a human in a real terminal, outside an AI
    // agent, adds an account, and the password is always typed by that human.
    term::require_human("Een account toevoegen")?;
    println!("\n{}", st.bold("IMAP/SMTP-ACCOUNT TOEVOEGEN"));
    println!(
        "Voor Protagonist vindt u de servernaam in uw klantenpaneel onder Domeinen → Mailserver instellingen."
    );
    println!(
        "Protagonist documenteert: IMAP poort 993 (SSL/TLS), SMTP poort 587 (STARTTLS), gebruikersnaam = volledig e-mailadres.\n"
    );
    let id = AccountId::new(&given_or(
        pre.id.as_deref(),
        "Account-id (korte naam)",
        "protagonist",
    )?)?;
    if svc.config().accounts.contains_key(id.as_str()) {
        return Err(MailPilotError::validation(format!(
            "Account '{id}' bestaat al."
        )));
    }
    let email = match pre.email.as_deref() {
        Some(e) => {
            println!("E-mailadres: {e}");
            e.trim().to_owned()
        }
        None => term::prompt("E-mailadres: ")?.trim().to_owned(),
    };
    MailAddress::outgoing(&email, None)?;
    let display = given_or(
        pre.display_name.as_deref(),
        "Weergavenaam in MailPilot",
        "Protagonist",
    )?;
    let sender = given_or(
        pre.sender_name.as_deref(),
        "Afzendernaam (zoals ontvangers die zien)",
        "",
    )?;
    let imap_host = given_or(
        pre.imap_host.as_deref(),
        "IMAP-server (bijv. uit het klantenpaneel)",
        "",
    )?
    .to_lowercase();
    if imap_host.is_empty() {
        return Err(MailPilotError::validation("Een IMAP-server is verplicht."));
    }
    let imap_port = match pre.imap_port {
        Some(p) => {
            println!("IMAP-poort: {p}");
            p
        }
        None => ask_port("IMAP-poort", 993)?,
    };
    let imap_tls = given_tls(
        pre.imap_security.as_deref(),
        "IMAP-beveiliging",
        if imap_port == 993 {
            TlsMode::Tls
        } else {
            TlsMode::Starttls
        },
    )?;
    let smtp_host = given_or(pre.smtp_host.as_deref(), "SMTP-server", &imap_host)?.to_lowercase();
    let smtp_port = match pre.smtp_port {
        Some(p) => {
            println!("SMTP-poort: {p}");
            p
        }
        None => ask_port("SMTP-poort", 587)?,
    };
    let smtp_tls = given_tls(
        pre.smtp_security.as_deref(),
        "SMTP-beveiliging",
        if smtp_port == 465 {
            TlsMode::Tls
        } else {
            TlsMode::Starttls
        },
    )?;
    let username = given_or(pre.username.as_deref(), "Gebruikersnaam", &email)?;
    let signature = match pre.signature.as_deref() {
        Some(v) => {
            println!("Handtekening: {}", if v.is_empty() { "(geen)" } else { v });
            v.to_owned()
        }
        None => term::prompt(
            "Handtekening (één regel, leeg = geen; later aan te passen in config.toml): ",
        )?,
    };

    let acc = AccountConfig {
        provider: ProviderKind::ImapSmtp,
        display_name: display,
        email: email.clone(),
        sender_name: (!sender.is_empty()).then_some(sender),
        enabled: true,
        signature: (!signature.trim().is_empty()).then_some(signature),
        imap: Some(ServerConfig {
            host: imap_host,
            port: imap_port,
            security: imap_tls,
            username: username.clone(),
            ca_file: None,
        }),
        smtp: Some(ServerConfig {
            host: smtp_host,
            port: smtp_port,
            security: smtp_tls,
            username,
            ca_file: None,
        }),
        folders: FolderOverrides::default(),
        privacy_profile: None,
        oauth_client_file: None,
        gmail_access: None,
    };
    let mut cfg = svc.config();
    cfg.accounts.insert(id.to_string(), acc);
    cfg.validate()?;

    println!(
        "\nHet wachtwoord wordt verborgen ingevoerd en opgeslagen in de beveiligde opslag van uw besturingssysteem."
    );
    set_password(svc, &id, SecretKind::ImapPassword)?;
    svc.save_config(cfg, Interface::CliInteractive).await?;
    svc.audit_event("account.added", Some(&id), Interface::CliInteractive, None);
    println!("{} Account '{id}' opgeslagen.", st.ok("✓"));
    test_account(svc, &id, st).await;
    Ok(id)
}

fn set_password(svc: &Arc<MailService>, id: &AccountId, kind: SecretKind) -> Result<()> {
    if let StoreStatus::Unavailable { reason } = svc.credentials().status() {
        return Err(MailPilotError::credential_store(format!(
            "De beveiligde opslag is niet beschikbaar: {reason}"
        ))
        .with_hint("MailPilot slaat wachtwoorden nooit onversleuteld op."));
    }
    let p1 = term::password(&format!("{}: ", kind.label_nl()))?;
    let p2 = term::password("Herhaal: ")?;
    use secrecy::ExposeSecret;
    if p1.expose_secret() != p2.expose_secret() {
        return Err(MailPilotError::validation(
            "De wachtwoorden komen niet overeen.",
        ));
    }
    svc.credentials().set(id, kind, &p1)?;
    svc.audit_event(
        "credential.set",
        Some(id),
        Interface::CliInteractive,
        Some(kind.label_nl().into()),
    );
    Ok(())
}

pub async fn test_account(svc: &Arc<MailService>, id: &AccountId, st: Style) {
    let kind = svc
        .config()
        .accounts
        .get(id.as_str())
        .map(|a| a.provider)
        .unwrap_or(ProviderKind::ImapSmtp);
    print!(
        "Verbinding met {id} ({}) ... ",
        if kind == ProviderKind::Gmail {
            "Gmail"
        } else {
            "IMAP"
        }
    );
    match svc.check_account(id).await {
        Ok(()) => println!("{}", st.ok("OK")),
        Err(e) => println!("{}\n{}", st.err("MISLUKT"), e.render_nl()),
    }
    if let Ok(acc) = svc.config().account(id).cloned()
        && acc.provider == ProviderKind::ImapSmtp
    {
        print!("Verbinding met {id} (SMTP, zonder te verzenden) ... ");
        let t = Duration::from_secs(u64::from(svc.config().sync.timeout_seconds));
        match mailpilot_app::factory::smtp_check(&acc, id, svc.credentials(), t).await {
            Ok(()) => println!("{}", st.ok("OK")),
            Err(e) => println!("{}\n{}", st.err("MISLUKT"), e.render_nl()),
        }
    }
}

pub async fn accounts(svc: Arc<MailService>, action: Option<AccountsCmd>, g: Global) -> Result<()> {
    let st = Style::new(g.no_color);
    match action.unwrap_or(AccountsCmd::List) {
        AccountsCmd::List => {
            let list = svc.accounts();
            if g.json {
                return print_json(&list);
            }
            if list.is_empty() {
                println!(
                    "Nog geen accounts. Voer 'mailpilot setup' of 'mailpilot accounts add' uit."
                );
            }
            for a in list {
                let creds = svc
                    .credentials()
                    .get(&a.id, SecretKind::ImapPassword)
                    .map(|p| p.is_some())
                    .unwrap_or(false);
                println!(
                    "{} {}  {}  {}  {}",
                    if a.enabled {
                        st.ok("●")
                    } else {
                        st.dim("○")
                    },
                    a.id,
                    a.provider.as_str(),
                    a.email,
                    if creds || a.provider == ProviderKind::Gmail {
                        st.dim("")
                    } else {
                        st.warn("(geen wachtwoord opgeslagen)")
                    }
                );
            }
            Ok(())
        }
        AccountsCmd::Add(preset) => add_imap_account(&svc, st, &preset).await.map(|_| ()),
        AccountsCmd::AddGmail { client_file } => {
            add_gmail_account(&svc, st, client_file).await.map(|_| ())
        }
        AccountsCmd::Remove { account } => {
            term::require_human("Een account verwijderen")?;
            let id = AccountId::new(&account)?;
            svc.config().account(&id)?;
            println!(
                "Account '{id}' wordt verwijderd uit MailPilot: configuratie, lokale gegevens, concepten en het opgeslagen wachtwoord."
            );
            println!("Uw e-mail bij de provider wordt NIET aangeraakt.");
            if !term::confirm("Doorgaan?")? {
                return Ok(());
            }
            let mut cfg = svc.config();
            cfg.accounts.remove(id.as_str());
            svc.save_config(cfg, Interface::CliInteractive).await?;
            svc.forget_account(&id, Interface::CliInteractive)?;
            if let Ok(Some(rt)) = svc.credentials().get(&id, SecretKind::GmailRefreshToken)
                && let Ok(http) = mailpilot_gmail::api::http_client(Duration::from_secs(15))
            {
                match mailpilot_gmail::oauth::revoke(&http, &rt).await {
                    Ok(()) => println!("{} Toegang bij Google ingetrokken.", st.ok("✓")),
                    Err(e) => println!(
                        "{} Intrekken bij Google mislukt ({}); doe dit zo nodig via myaccount.google.com/permissions.",
                        st.warn("!"),
                        e.message
                    ),
                }
            }
            for k in [
                SecretKind::ImapPassword,
                SecretKind::SmtpPassword,
                SecretKind::GmailRefreshToken,
            ] {
                let _ = svc.credentials().delete(&id, k);
            }
            println!("{} Account verwijderd.", st.ok("✓"));
            Ok(())
        }
        AccountsCmd::Test { account } => {
            let ids = match account {
                Some(a) => vec![AccountId::new(&a)?],
                None => svc.account_ids(),
            };
            for id in ids {
                test_account(&svc, &id, st).await;
            }
            Ok(())
        }
        AccountsCmd::Password { account, smtp } => {
            term::require_human("Een wachtwoord instellen")?;
            let id = AccountId::new(&account)?;
            svc.config().account(&id)?;
            set_password(
                &svc,
                &id,
                if smtp {
                    SecretKind::SmtpPassword
                } else {
                    SecretKind::ImapPassword
                },
            )?;
            println!("{} Opgeslagen in de beveiligde opslag.", st.ok("✓"));
            Ok(())
        }
    }
}

/// Display path without the Windows verbatim prefix that `canonicalize` adds.
fn client_path_string(p: &std::path::Path) -> String {
    let s = p.display().to_string();
    s.strip_prefix(r"\\?\").map(str::to_owned).unwrap_or(s)
}

/// Open a URL in the default browser without going through a shell.
fn open_browser(url: &str) {
    #[cfg(windows)]
    let r = std::process::Command::new("rundll32")
        .arg("url.dll,FileProtocolHandler")
        .arg(url)
        .spawn();
    #[cfg(not(windows))]
    let r = std::process::Command::new("xdg-open")
        .arg(url)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    if r.is_err() {
        println!("(De browser kon niet automatisch worden geopend.)");
    }
}

pub async fn add_gmail_account(
    svc: &Arc<MailService>,
    st: Style,
    client_file: Option<String>,
) -> Result<AccountId> {
    term::require_human("Een Gmail-account toevoegen")?;
    println!(
        "
{}",
        st.bold("GMAIL-ACCOUNT TOEVOEGEN")
    );
    println!(
        "U gebruikt uw eigen Google Cloud OAuth-client (type 'Desktop app'). Zie docs/GMAIL_SETUP.md."
    );
    let file = match client_file {
        Some(f) => f,
        None => term::prompt("Pad naar het OAuth-clientbestand (JSON): ")?
            .trim()
            .trim_matches('"')
            .to_owned(),
    };
    let path = std::fs::canonicalize(&file)
        .map_err(|e| MailPilotError::config(format!("Bestand niet gevonden: {e}")))?;
    let client = mailpilot_gmail::OAuthClient::load(&path)?;
    let id = AccountId::new(&term::prompt_default("Account-id (korte naam)", "gmail")?)?;
    let existing = svc.config().accounts.get(id.as_str()).cloned();
    let reauth = match &existing {
        Some(a) if a.provider == ProviderKind::Gmail => {
            if !term::confirm(&format!(
                "Account '{id}' bestaat al. Opnieuw autoriseren (concepten en gegevens blijven behouden)?"
            ))? {
                return Ok(id);
            }
            true
        }
        Some(_) => {
            return Err(MailPilotError::validation(format!(
                "Account '{id}' bestaat al en is geen Gmail-account."
            )));
        }
        None => false,
    };
    let email = match (&existing, reauth) {
        (Some(a), true) => a.email.clone(),
        _ => term::prompt("Gmail-adres: ")?.trim().to_owned(),
    };
    MailAddress::outgoing(&email, None)?;
    let mode = svc.config().security.mode;
    let suggested = match mode {
        SecurityMode::Observer => mailpilot_gmail::Access::ReadOnly,
        SecurityMode::Draft => mailpilot_gmail::Access::Compose,
        _ => mailpilot_gmail::Access::Modify,
    };
    println!(
        "
Toegangsniveaus (minimaal nodig voor uw modus {}):",
        mode.label_nl()
    );
    for (k, a) in [
        ("1", mailpilot_gmail::Access::ReadOnly),
        ("2", mailpilot_gmail::Access::Compose),
        ("3", mailpilot_gmail::Access::Modify),
    ] {
        println!(
            "  {k}. {}{}",
            a.label_nl(),
            if a == suggested { "  (aanbevolen)" } else { "" }
        );
    }
    let def = match suggested {
        mailpilot_gmail::Access::ReadOnly => "1",
        mailpilot_gmail::Access::Compose => "2",
        mailpilot_gmail::Access::Modify => "3",
    };
    let access = match term::prompt_default("Keuze", def)?.as_str() {
        "1" => mailpilot_gmail::Access::ReadOnly,
        "2" => mailpilot_gmail::Access::Compose,
        "3" => mailpilot_gmail::Access::Modify,
        _ => return Err(MailPilotError::validation("Kies 1, 2 of 3.")),
    };
    if let StoreStatus::Unavailable { reason } = svc.credentials().status() {
        return Err(MailPilotError::credential_store(format!(
            "De beveiligde opslag is niet beschikbaar: {reason}"
        )));
    }
    println!(
        "
De browser opent de aanmeldpagina van Google. Rond de aanmelding daar af (maximaal 5 minuten)."
    );
    let http = mailpilot_gmail::api::http_client(Duration::from_secs(30))?;
    let tokens = mailpilot_gmail::oauth::authorize(
        &http,
        &client,
        access,
        Some(&email),
        |url| {
            println!(
                "Lukt het openen niet? Open deze link zelf:
{url}
"
            );
            open_browser(url);
        },
        Duration::from_secs(300),
    )
    .await?;
    // The account that was actually authorised must be the one the user meant.
    let actual = mailpilot_gmail::oauth::profile_email(&http, &tokens.access_token).await?;
    if !actual.eq_ignore_ascii_case(&email) {
        let _ = mailpilot_gmail::oauth::revoke(&http, &tokens.refresh_token).await;
        return Err(MailPilotError::auth(format!(
            "U hebt bij Google aangemeld als {}, maar {email} opgegeven. De autorisatie is ingetrokken; probeer het opnieuw met het juiste account.",
            mailpilot_core::sanitize::for_terminal_line(&actual, 254)
        )));
    }
    svc.credentials()
        .set(&id, SecretKind::GmailRefreshToken, &tokens.refresh_token)?;
    let mut cfg = svc.config();
    if reauth {
        if let Some(a) = cfg.accounts.get_mut(id.as_str()) {
            a.gmail_access = Some(access);
            a.oauth_client_file = Some(client_path_string(&path));
        }
        svc.save_config(cfg, Interface::CliInteractive).await?;
        svc.audit_event(
            "account.reauthorized",
            Some(&id),
            Interface::CliInteractive,
            Some("gmail".into()),
        );
        println!(
            "{} Gmail-account '{id}' opnieuw geautoriseerd ({}).",
            st.ok("✓"),
            access.label_nl()
        );
        return Ok(id);
    }
    cfg.accounts.insert(
        id.to_string(),
        AccountConfig {
            provider: ProviderKind::Gmail,
            display_name: "Gmail".into(),
            email: email.clone(),
            sender_name: None,
            enabled: true,
            signature: None,
            imap: None,
            smtp: None,
            folders: FolderOverrides::default(),
            privacy_profile: None,
            oauth_client_file: Some(client_path_string(&path)),
            gmail_access: Some(access),
        },
    );
    svc.save_config(cfg, Interface::CliInteractive).await?;
    svc.audit_event(
        "account.added",
        Some(&id),
        Interface::CliInteractive,
        Some("gmail".into()),
    );
    print!("Verbinding met Gmail testen ... ");
    match svc.check_account(&id).await {
        Ok(()) => println!("{}", st.ok("OK")),
        Err(e) => println!(
            "{}
{}",
            st.err("MISLUKT"),
            e.render_nl()
        ),
    }
    println!(
        "{} Gmail-account '{id}' toegevoegd ({}).",
        st.ok("✓"),
        access.label_nl()
    );
    Ok(id)
}

#[cfg(test)]
mod tests {
    #[test]
    fn verbatim_prefix_is_removed() {
        assert_eq!(
            super::client_path_string(std::path::Path::new(r"\\?\C:\Users\x\client.json")),
            r"C:\Users\x\client.json"
        );
        assert_eq!(
            super::client_path_string(std::path::Path::new("/home/x/client.json")),
            "/home/x/client.json"
        );
    }
}
