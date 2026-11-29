//! `mailpilot doctor`: diagnostics. A check is only reported OK when it was actually
//! performed; otherwise it is "niet gecontroleerd".

use crate::args::Global;
use crate::cmd::print_json;
use crate::term::Style;
use mailpilot_app::MailService;
use mailpilot_app::credentials::{SecretKind, StoreStatus};
use mailpilot_core::ids::ProviderKind;
use serde::Serialize;
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Ok,
    Warning,
    Error,
    NotChecked,
}

#[derive(Debug, Serialize)]
pub struct Check {
    pub name: String,
    pub status: Status,
    pub detail: String,
}

fn push(v: &mut Vec<Check>, name: impl Into<String>, status: Status, detail: impl Into<String>) {
    v.push(Check {
        name: name.into(),
        status,
        detail: detail.into(),
    });
}

pub async fn run(svc: Arc<MailService>, g: Global) -> mailpilot_core::Result<()> {
    let mut v = Vec::new();
    push(
        &mut v,
        "Besturingssysteem",
        Status::Ok,
        format!("{} ({})", std::env::consts::OS, std::env::consts::ARCH),
    );
    push(
        &mut v,
        "Versie",
        Status::Ok,
        format!("MailPilot {}", env!("CARGO_PKG_VERSION")),
    );
    let cfg = svc.config();
    match cfg.validate() {
        Ok(()) => push(
            &mut v,
            "Configuratie",
            Status::Ok,
            svc.paths().config_file.display().to_string(),
        ),
        Err(e) => push(&mut v, "Configuratie", Status::Error, e.message),
    }
    match svc.store_read(|s| Ok((s.schema_version()?, s.quick_check()?))) {
        Ok((ver, check)) if check == "ok" => push(
            &mut v,
            "SQLite-database",
            Status::Ok,
            format!("schema v{ver}, integriteit ok"),
        ),
        Ok((_, check)) => push(&mut v, "SQLite-database", Status::Error, check),
        Err(e) => push(&mut v, "SQLite-database", Status::Error, e.message),
    }
    match svc.store_read(|s| s.verify_audit()) {
        Ok(r) if r.ok => push(
            &mut v,
            "Auditlog",
            Status::Ok,
            format!("{} regels, hash-keten intact", r.entries),
        ),
        Ok(r) => push(
            &mut v,
            "Auditlog",
            Status::Error,
            format!("hash-keten beschadigd vanaf regel {:?}", r.first_bad_id),
        ),
        Err(e) => push(&mut v, "Auditlog", Status::Error, e.message),
    }
    match svc.credentials().status() {
        StoreStatus::Available { backend } => {
            push(&mut v, "Beveiligde opslag", Status::Ok, backend)
        }
        StoreStatus::Unavailable { reason } => {
            push(&mut v, "Beveiligde opslag", Status::Error, reason)
        }
    }
    let t = Duration::from_secs(u64::from(cfg.sync.timeout_seconds));
    if cfg.accounts.is_empty() {
        push(
            &mut v,
            "Accounts",
            Status::Warning,
            "nog geen accounts ('mailpilot setup')",
        );
    }
    for (id, acc) in &cfg.accounts {
        let Ok(aid) = mailpilot_core::AccountId::new(id) else {
            continue;
        };
        if !acc.enabled {
            push(&mut v, id.clone(), Status::NotChecked, "uitgeschakeld");
            continue;
        }
        match acc.provider {
            ProviderKind::Gmail => {
                let has_token = svc
                    .credentials()
                    .get(&aid, SecretKind::GmailRefreshToken)
                    .map(|p| p.is_some())
                    .unwrap_or(false);
                if !has_token {
                    push(
                        &mut v,
                        format!("{id} Gmail"),
                        Status::Error,
                        "niet geautoriseerd ('mailpilot accounts add-gmail')",
                    );
                } else {
                    match svc.check_account(&aid).await {
                        Ok(()) => push(
                            &mut v,
                            format!("{id} Gmail"),
                            Status::Ok,
                            acc.gmail_access
                                .map(|a| a.label_nl())
                                .unwrap_or("onbekend toegangsniveau"),
                        ),
                        Err(e) => push(&mut v, format!("{id} Gmail"), Status::Error, e.render_nl()),
                    }
                }
            }
            ProviderKind::ImapSmtp => {
                let has_pw = svc
                    .credentials()
                    .get(&aid, SecretKind::ImapPassword)
                    .map(|p| p.is_some())
                    .unwrap_or(false);
                if !has_pw {
                    push(
                        &mut v,
                        format!("{id} IMAP"),
                        Status::Error,
                        "geen wachtwoord opgeslagen ('mailpilot accounts password')",
                    );
                    push(
                        &mut v,
                        format!("{id} SMTP"),
                        Status::NotChecked,
                        "geen wachtwoord",
                    );
                    continue;
                }
                match svc.check_account(&aid).await {
                    Ok(()) => push(
                        &mut v,
                        format!("{id} IMAP"),
                        Status::Ok,
                        acc.imap
                            .as_ref()
                            .map(|s| format!("{}:{} ({})", s.host, s.port, s.security.label_nl()))
                            .unwrap_or_default(),
                    ),
                    Err(e) => push(&mut v, format!("{id} IMAP"), Status::Error, e.render_nl()),
                }
                match mailpilot_app::factory::smtp_check(acc, &aid, svc.credentials(), t).await {
                    Ok(()) => push(
                        &mut v,
                        format!("{id} SMTP"),
                        Status::Ok,
                        "verbinding, TLS en inloggen OK (niets verzonden)",
                    ),
                    Err(e) => push(&mut v, format!("{id} SMTP"), Status::Error, e.render_nl()),
                }
            }
        }
    }
    for (name, check) in [
        (
            "Claude Code MCP",
            crate::install::status(crate::args::InstallTarget::Claude).await,
        ),
        (
            "Codex MCP",
            crate::install::status(crate::args::InstallTarget::Codex).await,
        ),
    ] {
        match check {
            crate::install::IntegrationStatus::Installed(d) => push(&mut v, name, Status::Ok, d),
            crate::install::IntegrationStatus::NotInstalled => push(
                &mut v,
                name,
                Status::Warning,
                "niet gekoppeld ('mailpilot install …')",
            ),
            crate::install::IntegrationStatus::ClientMissing => push(
                &mut v,
                name,
                Status::NotChecked,
                "client niet gevonden in PATH",
            ),
            crate::install::IntegrationStatus::Unknown(d) => push(&mut v, name, Status::Warning, d),
        }
    }
    let term_ok = std::io::IsTerminal::is_terminal(&std::io::stdout());
    push(
        &mut v,
        "Terminal",
        if term_ok {
            Status::Ok
        } else {
            Status::NotChecked
        },
        if term_ok {
            "interactief"
        } else {
            "geen interactieve terminal"
        },
    );
    push(
        &mut v,
        "Beveiligingsmodus",
        Status::Ok,
        cfg.security.mode.label_nl(),
    );
    push(
        &mut v,
        "Privacyprofiel",
        Status::Ok,
        cfg.privacy.profile.label_nl(),
    );
    if let Some(var) = crate::term::agent_environment() {
        push(
            &mut v,
            "AI-agentomgeving",
            Status::Warning,
            format!("gedetecteerd ({var}): goedkeuren is hier geblokkeerd"),
        );
    }

    if g.json {
        return print_json(&v);
    }
    let st = Style::new(g.no_color);
    println!("{}\n", st.bold("MAILPILOT DOCTOR"));
    for c in &v {
        let tag = match c.status {
            Status::Ok => st.ok("[OK]          "),
            Status::Warning => st.warn("[WAARSCHUWING]"),
            Status::Error => st.err("[FOUT]        "),
            Status::NotChecked => st.dim("[NIET GETEST] "),
        };
        println!(
            "{tag} {}: {}",
            c.name,
            c.detail.replace('\n', "\n                ")
        );
    }
    let errors = v.iter().filter(|c| c.status == Status::Error).count();
    let unchecked = v.iter().filter(|c| c.status == Status::NotChecked).count();
    println!();
    if errors == 0 && unchecked == 0 {
        println!("Alle gecontroleerde onderdelen functioneren.");
    } else if errors == 0 {
        println!("Geen fouten gevonden; {unchecked} onderdeel/onderdelen niet gecontroleerd.");
    } else {
        println!("{errors} fout(en) gevonden.");
    }
    Ok(())
}
