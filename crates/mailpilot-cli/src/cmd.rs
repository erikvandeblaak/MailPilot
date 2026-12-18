//! General commands: lists, reading, drafts, statistics, security/privacy settings, audit.

use crate::args::{DraftsCmd, Global, ListArgs, PrivacyCmd, SecurityCmd};
use crate::term::{self, Style, cell};
use mailpilot_app::MailService;
use mailpilot_app::service::DraftInput;
use mailpilot_app::views::SummaryView;
use mailpilot_core::model::{FolderRole, FolderSelector, MessageQuery};
use mailpilot_core::policy::{Interface, PrivacyProfile, SecurityMode};
use mailpilot_core::{AccountId, MailPilotError, MessageKey, Result};
use serde::Serialize;
use std::sync::Arc;

pub fn print_json<T: Serialize>(v: &T) -> Result<()> {
    let s = serde_json::to_string_pretty(v).map_err(|e| MailPilotError::internal(e.to_string()))?;
    println!("{s}");
    Ok(())
}

fn opt_account(a: &Option<String>) -> Result<Option<AccountId>> {
    a.as_deref().map(AccountId::new).transpose()
}

/// Interface for local commands: interactive CLI only with a real terminal outside an agent.
pub fn local_iface() -> Interface {
    if term::interactive() && term::agent_environment().is_none() {
        Interface::CliInteractive
    } else {
        Interface::Cli
    }
}

pub fn folder_selector(f: &str) -> FolderSelector {
    match f.trim().to_lowercase().as_str() {
        "inbox" => FolderSelector::Role(FolderRole::Inbox),
        "sent" | "verzonden" => FolderSelector::Role(FolderRole::Sent),
        "drafts" | "concepten" => FolderSelector::Role(FolderRole::Drafts),
        "trash" | "prullenbak" => FolderSelector::Role(FolderRole::Trash),
        "archive" | "archief" => FolderSelector::Role(FolderRole::Archive),
        "junk" | "spam" => FolderSelector::Role(FolderRole::Junk),
        _ => FolderSelector::Id(f.trim().to_owned()),
    }
}

pub fn short_date(iso: &Option<String>) -> String {
    let Some(s) = iso else { return String::new() };
    let Ok(ts) = s.parse::<jiff::Timestamp>() else {
        return String::new();
    };
    let local = ts.to_zoned_datetime(jiff::tz::TimeZone::system());
    let today = jiff::Timestamp::now().to_zoned_datetime(jiff::tz::TimeZone::system());
    if local.date() == today.date() {
        local.strftime("%H:%M").to_string()
    } else {
        local.strftime("%d-%m-%y").to_string()
    }
}

fn print_summaries(items: &[SummaryView], st: Style) {
    if items.is_empty() {
        println!("{}", st.dim("Geen berichten."));
        return;
    }
    for m in items {
        let from = m
            .from
            .as_ref()
            .map(|a| a.name.clone().unwrap_or_else(|| a.email.clone()))
            .unwrap_or_default();
        let mark = if m.unread {
            st.accent("●")
        } else {
            " ".into()
        };
        let att = if m.has_attachments { "📎" } else { "  " };
        println!(
            "{mark} {}  {}  {}  {} {}",
            st.dim(&cell(&short_date(&m.date), 8)),
            cell(&m.account, 10),
            cell(&from, 22),
            att,
            if m.unread {
                st.bold(&cell(&m.subject, 60))
            } else {
                cell(&m.subject, 60)
            }
        );
        println!("    {}", st.dim(&m.id));
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn list(
    svc: Arc<MailService>,
    a: ListArgs,
    text: Option<String>,
    from: Option<String>,
    folder: Option<String>,
    search: bool,
    g: Global,
) -> Result<()> {
    let account = opt_account(&a.account)?;
    let q = MessageQuery {
        folder: folder.as_deref().map(folder_selector),
        unread_only: a.unread,
        text,
        from,
        limit: a.limit.clamp(1, 200),
        ..Default::default()
    };
    let r = svc.list(account.as_ref(), &q, local_iface()).await?;
    if g.json {
        return print_json(&r);
    }
    let st = Style::new(g.no_color);
    if search {
        println!(
            "{}",
            st.bold(&format!("ZOEKRESULTATEN ({})", r.messages.len()))
        );
    }
    print_summaries(&r.messages, st);
    for (acc, e) in &r.errors {
        eprintln!("{} {acc}: {e}", st.warn("Waarschuwing:"));
    }
    if r.messages.is_empty() && svc.accounts().is_empty() {
        println!("Er zijn nog geen accounts. Voer 'mailpilot setup' uit.");
    }
    Ok(())
}

pub async fn read(svc: Arc<MailService>, id: &str, risk: bool, g: Global) -> Result<()> {
    let key = MessageKey::parse(id.trim())?;
    let v = svc.read(&key, local_iface()).await?;
    if g.json {
        return print_json(&v);
    }
    let st = Style::new(g.no_color);
    let s = &v.summary;
    let from = s.from.as_ref().map(|a| match &a.name {
        Some(n) => format!("{n} <{}>", a.email),
        None => a.email.clone(),
    });
    println!("{}", st.bold(&s.subject));
    println!("Van:       {}", from.unwrap_or_default());
    if let Some(rt) = v.reply_to.first()
        && s.from
            .as_ref()
            .is_some_and(|f| !f.email.eq_ignore_ascii_case(&rt.email))
    {
        println!(
            "Reply-To:  {} {}",
            rt.email,
            st.warn("(wijkt af van de afzender)")
        );
    }
    println!(
        "Aan:       {}",
        s.to.iter()
            .map(|a| a.email.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    );
    if !v.cc.is_empty() {
        println!(
            "CC:        {}",
            v.cc.iter()
                .map(|a| a.email.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    println!("Datum:     {}", s.date.clone().unwrap_or_default());
    println!(
        "Account:   {}   Map: {}",
        s.account,
        s.folder.clone().unwrap_or_default()
    );
    if !v.attachments.is_empty() {
        println!("Bijlagen:");
        for a in &v.attachments {
            println!(
                "  - {} ({}, {} bytes)",
                a.filename.clone().unwrap_or_else(|| "(naamloos)".into()),
                a.mime_type,
                a.size.unwrap_or(0)
            );
        }
    }
    let high: Vec<_> = v
        .security_signals
        .iter()
        .filter(|x| x.severity >= mailpilot_core::phishing::Severity::Warning)
        .collect();
    if !high.is_empty() && !risk {
        println!(
            "{}",
            st.warn(&format!(
                "⚠ {} beveiligingssignaal/signalen — gebruik --risk voor details.",
                high.len()
            ))
        );
    }
    println!("{}", st.dim(&"─".repeat(72)));
    println!(
        "{}",
        v.body
            .clone()
            .unwrap_or_else(|| "(geen tekstinhoud)".into())
    );
    println!("{}", st.dim(&"─".repeat(72)));
    if risk {
        println!(
            "{}",
            mailpilot_core::phishing::render_nl(&v.security_signals)
        );
    }
    println!(
        "{}",
        st.dim("Externe afbeeldingen en links worden nooit automatisch geladen.")
    );
    Ok(())
}

pub async fn drafts(svc: Arc<MailService>, action: Option<DraftsCmd>, g: Global) -> Result<()> {
    let st = Style::new(g.no_color);
    match action.unwrap_or(DraftsCmd::List { account: None }) {
        DraftsCmd::List { account } => {
            let a = opt_account(&account)?;
            let list = svc.drafts_for(a.as_ref(), 200, local_iface())?;
            if g.json {
                return print_json(&list);
            }
            if list.is_empty() {
                println!("{}", st.dim("Geen concepten."));
            }
            for d in list {
                println!(
                    "{}  {}  {}  {}",
                    st.dim(&cell(&d.updated_at.strftime("%d-%m %H:%M").to_string(), 11)),
                    cell(d.draft.account.as_str(), 10),
                    cell(
                        &d.draft
                            .to
                            .iter()
                            .map(|a| a.email.as_str())
                            .collect::<Vec<_>>()
                            .join(", "),
                        28
                    ),
                    cell(&d.draft.subject, 50)
                );
                println!("    {}", st.dim(&d.id));
            }
        }
        DraftsCmd::Show { id } => {
            let d = svc
                .drafts_for(None, 10_000, local_iface())?
                .into_iter()
                .find(|d| d.id == id)
                .ok_or_else(|| MailPilotError::not_found("Concept niet gevonden."))?;
            if g.json {
                return print_json(&d);
            }
            println!("Account:   {}", d.draft.account);
            println!("Van:       {}", d.draft.from.email);
            println!(
                "Aan:       {}",
                d.draft
                    .to
                    .iter()
                    .map(|a| a.email.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            println!(
                "Onderwerp: {}",
                mailpilot_core::sanitize::visible_line(&d.draft.subject)
            );
            println!("{}", st.dim(&"─".repeat(72)));
            println!("{}", mailpilot_core::sanitize::visible(&d.draft.body_text));
        }
        DraftsCmd::New {
            account,
            to,
            subject,
            body,
        } => {
            let a = AccountId::new(&account)?;
            let body = match body {
                Some(b) => b,
                None => {
                    if !term::interactive() {
                        return Err(MailPilotError::validation("Geef de tekst op met --body."));
                    }
                    println!(
                        "Typ de berichttekst. Sluit af met een regel met alleen een punt (.)."
                    );
                    let mut lines = Vec::new();
                    loop {
                        let l = term::prompt("")?;
                        if l == "." {
                            break;
                        }
                        lines.push(l);
                    }
                    lines.join("\n")
                }
            };
            let d = svc.create_draft(
                &a,
                DraftInput {
                    to,
                    subject,
                    body,
                    ..Default::default()
                },
                local_iface(),
            )?;
            if g.json {
                return print_json(&d);
            }
            println!(
                "{} Concept {} opgeslagen (lokaal, niets verzonden).",
                st.ok("✓"),
                d.id
            );
        }
        DraftsCmd::Delete { id } => {
            svc.delete_draft(&id, local_iface())?;
            println!("{} Lokaal concept verwijderd.", st.ok("✓"));
        }
        DraftsCmd::Push { id } => {
            let r = svc.save_provider_draft(&id, local_iface()).await?;
            if g.json {
                return print_json(&r);
            }
            println!(
                "{} Concept opgeslagen bij de provider ({}). Er is niets verzonden.",
                st.ok("✓"),
                mailpilot_core::sanitize::for_terminal_line(&r.provider_id, 80)
            );
            if r.earlier_copy_left {
                println!(
                    "  Een eerdere kopie van dit concept staat nog in uw map Concepten; MailPilot verwijdert die niet. Verwijder haar zo nodig zelf in uw mailclient."
                );
            }
        }
        DraftsCmd::Send { id } => {
            let v = svc.prepare_send(&id, None, local_iface())?;
            if g.json {
                return print_json(&v);
            }
            println!("{}", v.preview);
            println!("Beoordeel deze actie met: mailpilot approvals review");
        }
    }
    Ok(())
}

pub fn followups(svc: Arc<MailService>, account: Option<String>, g: Global) -> Result<()> {
    let a = opt_account(&account)?;
    let f = svc.followups_for(a.as_ref(), 100, local_iface())?;
    if g.json {
        return print_json(&f);
    }
    let st = Style::new(g.no_color);
    println!(
        "{}",
        st.bold("OPVOLGING — verzonden berichten zonder waargenomen antwoord")
    );
    if f.is_empty() {
        println!("{}", st.dim("Geen. (Gebaseerd op gesynchroniseerde gegevens; voer zo nodig 'mailpilot sync' uit.)"));
    }
    for x in &f {
        println!(
            "{} dagen  {}  {}",
            cell(&x.days_waiting.unwrap_or(0).to_string(), 3),
            cell(&x.to.join(", "), 28),
            cell(&x.subject, 50)
        );
    }
    println!("{}", st.dim("Een ontbrekend antwoord in MailPilot bewijst niet dat er niet via een ander kanaal is gereageerd."));
    Ok(())
}

pub fn statistics(
    svc: Arc<MailService>,
    account: Option<String>,
    days: u32,
    g: Global,
) -> Result<()> {
    let a = opt_account(&account)?;
    let s = svc.statistics_for(a.as_ref(), days, local_iface())?;
    if g.json {
        return print_json(&s);
    }
    let st = Style::new(g.no_color);
    println!(
        "{}",
        st.bold(&format!("STATISTIEKEN — laatste {days} dagen"))
    );
    let max = s
        .days
        .iter()
        .map(|d| d.received + d.sent)
        .max()
        .unwrap_or(1)
        .max(1);
    for d in &s.days {
        let w = ((d.received + d.sent) * 40 / max) as usize;
        println!(
            "{}  {} {} ontvangen, {} verzonden",
            d.day,
            st.accent(&"█".repeat(w.max(1))),
            d.received,
            d.sent
        );
    }
    for acc in &s.accounts {
        println!(
            "Account {}: {} berichten in cache, {} ongelezen",
            acc.account, acc.cached_messages, acc.unread_cached
        );
    }
    println!(
        "Concepten: {}   Openstaande acties: {}   Opvolging: {}",
        s.drafts, s.pending_actions, s.followups
    );
    if let Some(b) = &s.busiest_weekday {
        println!("Drukste dag: {b}");
    }
    println!("{}", st.dim(s.note));
    Ok(())
}

pub async fn sync(svc: Arc<MailService>, account: Option<String>, g: Global) -> Result<()> {
    let a = opt_account(&account)?;
    let r = svc.sync(a.as_ref()).await;
    if g.json {
        return print_json(&r);
    }
    let st = Style::new(g.no_color);
    for x in &r {
        match &x.error {
            None => println!(
                "{} {}: {} inbox, {} verzonden",
                st.ok("✓"),
                x.account,
                x.inbox,
                x.sent
            ),
            Some(e) => println!("{} {}: {e}", st.err("✗"), x.account),
        }
    }
    if r.is_empty() {
        println!("Geen accounts. Voer 'mailpilot setup' uit.");
    }
    Ok(())
}

pub async fn security(svc: Arc<MailService>, action: Option<SecurityCmd>, g: Global) -> Result<()> {
    match action.unwrap_or(SecurityCmd::Status) {
        SecurityCmd::Status => {
            let s = svc.security_status()?;
            if g.json {
                return print_json(&s);
            }
            let st = Style::new(g.no_color);
            println!("{}", st.bold("SECURITY CENTER"));
            println!(
                "Modus:              {} — {}",
                st.accent(s.mode_label),
                s.mode_description
            );
            println!(
                "Wachtwoordopslag:   {}",
                if s.credential_store_ok {
                    st.ok(&s.credential_store)
                } else {
                    st.err(&s.credential_store)
                }
            );
            println!(
                "Wacht op goedkeuring: {}   Onzekere uitkomst: {}",
                s.pending_approvals, s.unknown_outcomes
            );
            println!(
                "Auditlog:           {} regels, keten {}",
                s.audit_entries,
                if s.audit_chain_ok {
                    st.ok("intact")
                } else {
                    st.err("BESCHADIGD")
                }
            );
            if !s.recent_denied.is_empty() {
                println!("Recent geblokkeerd:");
                for d in &s.recent_denied {
                    println!("  - {d}");
                }
            }
            println!("\nBeperkingen:");
            for l in &s.limitations {
                println!("  - {}", st.dim(l));
            }
            Ok(())
        }
        SecurityCmd::Mode { mode } => {
            term::require_human("De beveiligingsmodus wijzigen")?;
            let m = SecurityMode::parse(&mode).ok_or_else(|| {
                MailPilotError::validation("Kies observer, draft, approval of automation.")
            })?;
            println!("Nieuwe modus: {} — {}", m.label_nl(), m.description_nl());
            if !term::confirm("Weet u het zeker?")? {
                println!("Niets gewijzigd.");
                return Ok(());
            }
            let mut cfg = svc.config();
            cfg.security.mode = m;
            svc.save_config(cfg, Interface::CliInteractive).await?;
            println!("✓ Beveiligingsmodus is nu {}.", m.label_nl());
            Ok(())
        }
    }
}

pub async fn privacy(svc: Arc<MailService>, action: Option<PrivacyCmd>, g: Global) -> Result<()> {
    match action.unwrap_or(PrivacyCmd::Status) {
        PrivacyCmd::Status => {
            let p = svc.privacy_status();
            if g.json {
                return print_json(&p);
            }
            println!("Privacyprofiel: {}", p.profile_label);
            for (a, l) in &p.per_account {
                println!("  {a}: {l}");
            }
            println!(
                "Persoonsgegevens maskeren voor AI: {}",
                if p.redact_personal_data { "aan" } else { "uit" }
            );
            println!(
                "Berichtinhoud lokaal opgeslagen: nee   Externe inhoud geladen: nooit   Telemetrie: geen"
            );
            println!("\n{}", p.explanation);
            Ok(())
        }
        PrivacyCmd::Profile { profile, account } => {
            term::require_human("Het privacyprofiel wijzigen")?;
            let pr = PrivacyProfile::parse(&profile).ok_or_else(|| {
                MailPilotError::validation(
                    "Kies metadata_only, selected_content, extended_context of local_only.",
                )
            })?;
            let mut cfg = svc.config();
            match account {
                Some(a) => {
                    let id = AccountId::new(&a)?;
                    cfg.accounts
                        .get_mut(id.as_str())
                        .ok_or_else(|| MailPilotError::not_found("Account bestaat niet."))?
                        .privacy_profile = Some(pr);
                }
                None => cfg.privacy.profile = pr,
            }
            svc.save_config(cfg, Interface::CliInteractive).await?;
            println!("✓ Privacyprofiel ingesteld op {}.", pr.label_nl());
            Ok(())
        }
    }
}

pub fn audit(svc: Arc<MailService>, limit: u32, verify: bool, g: Global) -> Result<()> {
    let entries = svc.audit_for(limit.clamp(1, 10_000), local_iface())?;
    let report = if verify {
        Some(svc.store_read(|s| s.verify_audit())?)
    } else {
        None
    };
    if g.json {
        return print_json(&serde_json::json!({"entries": entries, "verification": report}));
    }
    let st = Style::new(g.no_color);
    for e in &entries {
        let outcome = match e.event.outcome {
            mailpilot_storage::AuditOutcome::Ok => st.ok("ok"),
            mailpilot_storage::AuditOutcome::Denied => st.warn("geweigerd"),
            mailpilot_storage::AuditOutcome::Failed => st.err("mislukt"),
            mailpilot_storage::AuditOutcome::Pending => st.accent("wacht"),
            mailpilot_storage::AuditOutcome::Unknown => st.warn("onzeker"),
        };
        println!(
            "{}  {}  {}  {}  {}  {}",
            st.dim(&cell(&e.ts_utc, 20)),
            cell(&e.event.event, 22),
            cell(e.event.interface.as_str(), 15),
            outcome,
            cell(e.event.account_id.as_deref().unwrap_or("-"), 10),
            e.event.detail.clone().unwrap_or_default()
        );
    }
    if let Some(r) = report {
        if r.ok {
            println!(
                "{} Hash-keten intact ({} regels, {} geregistreerde onderbrekingen).",
                st.ok("✓"),
                r.entries,
                r.recorded_breaks
            );
        } else {
            println!(
                "{} Hash-keten beschadigd vanaf regel {:?}.",
                st.err("✗"),
                r.first_bad_id
            );
        }
        println!("{}", st.dim("Let op: het auditlog is manipulatie-zichtbaar, niet manipulatie-bestendig (zie SECURITY.md)."));
    }
    Ok(())
}

pub fn config(svc: Arc<MailService>, g: Global) -> Result<()> {
    let p = svc.paths();
    let cfg = svc.config();
    if g.json {
        return print_json(&serde_json::json!({
            "config_file": p.config_file, "database": p.db_file, "logs": p.log_dir, "isolated": p.isolated,
            "security_mode": cfg.security.mode.as_str(), "privacy_profile": cfg.privacy.profile.as_str(),
            "accounts": cfg.accounts.keys().collect::<Vec<_>>(),
        }));
    }
    println!("Configuratiebestand: {}", p.config_file.display());
    println!("Database:            {}", p.db_file.display());
    println!("Logbestanden:        {}", p.log_dir.display());
    if p.isolated {
        println!("(MAILPILOT_HOME is actief: geïsoleerd profiel)");
    }
    println!("\n{}", cfg.to_toml()?);
    Ok(())
}

pub fn version(g: Global) {
    let v = env!("CARGO_PKG_VERSION");
    if g.json {
        println!("{}", serde_json::json!({"name": "mailpilot", "version": v}));
    } else {
        println!("MailPilot {v}\nUw inbox. Uw gesprek.\nGemaakt door Erik van de Blaak.");
    }
}

pub async fn dashboard(svc: Arc<MailService>) -> Result<()> {
    if !term::interactive() {
        return Err(MailPilotError::validation(
            "Het dashboard vereist een interactieve terminal.",
        ));
    }
    // Trusted (approvals allowed) only for a human outside an AI agent.
    let trusted = term::agent_environment().is_none();
    mailpilot_tui::run(svc, trusted).await
}
