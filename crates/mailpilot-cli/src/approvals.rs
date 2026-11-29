//! Trusted approval interface (spec §19).
//!
//! Requirements before anything can be approved:
//! 1. a real interactive terminal on stdin and stdout,
//! 2. no AI-agent environment detected,
//! 3. the user types a random confirmation code shown next to the full preview.
//!
//! The action is approved against the hash of exactly the preview that was shown.

use crate::args::{ApprovalsCmd, Global};
use crate::cmd::print_json;
use crate::term::{self, Style};
use mailpilot_app::MailService;
use mailpilot_core::approval::{ActionStatus, preview_nl};
use mailpilot_core::policy::Interface;
use mailpilot_core::{MailPilotError, Result};
use std::sync::Arc;

fn parse_id(s: &str) -> Result<uuid::Uuid> {
    uuid::Uuid::parse_str(s.trim()).map_err(|_| MailPilotError::validation("Ongeldige actie-id."))
}

pub async fn run(svc: Arc<MailService>, action: Option<ApprovalsCmd>, g: Global) -> Result<()> {
    let st = Style::new(g.no_color);
    // Without a subcommand: review when a human is at the terminal, otherwise just list.
    let action = action.unwrap_or(
        if term::interactive() && term::agent_environment().is_none() {
            ApprovalsCmd::Review
        } else {
            ApprovalsCmd::List
        },
    );
    match action {
        ApprovalsCmd::List => {
            let iface = crate::cmd::local_iface();
            if g.json {
                return print_json(&svc.pending_views(100, iface)?);
            }
            let list: Vec<_> = svc
                .pending(100)?
                .into_iter()
                .filter(|a| svc.visible_to(&a.account, iface))
                .collect();
            if list.is_empty() {
                println!("{}", st.dim("Er wachten geen acties op goedkeuring."));
                return Ok(());
            }
            for a in &list {
                println!(
                    "{}  {}  {}  {}  {}",
                    st.accent(a.status.label_nl()),
                    a.kind.label_nl(),
                    a.account,
                    st.dim(&a.created_at.to_string()),
                    a.id
                );
            }
            println!("\nBeoordelen: mailpilot approvals review   (of in het dashboard)");
            Ok(())
        }
        ApprovalsCmd::Review => review(svc, st).await,
        ApprovalsCmd::Cancel { id } => {
            svc.cancel(&parse_id(&id)?, crate::cmd::local_iface())?;
            println!("{} Actie geannuleerd.", st.ok("✓"));
            Ok(())
        }
        ApprovalsCmd::Resolve { id } => {
            term::require_human("De uitkomst van een actie vastleggen")?;
            let id = parse_id(&id)?;
            let a = svc.action(&id)?;
            if a.status != ActionStatus::UnknownOutcome {
                return Err(MailPilotError::validation(
                    "Deze actie heeft geen onbekende uitkomst.",
                ));
            }
            println!("{}", preview_nl(&a));
            if let (Some(d), _) = svc.action_result(&id)? {
                println!("{}", st.dim(&d));
            }
            match svc.reconcile(&id, Interface::CliInteractive).await {
                Ok(Some(true)) => {
                    println!(
                        "{} Het bericht is gevonden in 'Verzonden'; de actie is als verzonden gemarkeerd.",
                        st.ok("✓")
                    );
                    return Ok(());
                }
                Ok(_) => println!(
                    "Het bericht is niet in 'Verzonden' gevonden. Bij SMTP kan het toch zijn afgeleverd."
                ),
                Err(e) => println!("Automatische controle niet mogelijk: {}", e.message),
            }
            let ans = term::prompt(
                "Is het bericht aangekomen? [v]erzonden / [n]iet verzonden / [o]verslaan: ",
            )?;
            match ans.trim().to_lowercase().as_str() {
                "v" => svc.resolve_unknown(&id, true, Interface::CliInteractive)?,
                "n" => svc.resolve_unknown(&id, false, Interface::CliInteractive)?,
                _ => println!("Niets gewijzigd."),
            }
            Ok(())
        }
    }
}

async fn review(svc: Arc<MailService>, st: Style) -> Result<()> {
    term::require_human("Acties goedkeuren")?;
    let list: Vec<_> = svc
        .pending(100)?
        .into_iter()
        .filter(|a| a.status == ActionStatus::AwaitingApproval)
        .collect();
    if list.is_empty() {
        println!("{}", st.dim("Er wachten geen acties op goedkeuring."));
        return Ok(());
    }
    println!("{} actie(s) wachten op uw beoordeling.\n", list.len());
    for (i, listed) in list.iter().enumerate() {
        // Re-read right before display: the shown version is the one that gets approved.
        let a = match svc.action(&listed.id) {
            Ok(a) if a.status == ActionStatus::AwaitingApproval => a,
            Ok(a) => {
                println!("Actie {} is intussen {}.", a.id, a.status.label_nl());
                continue;
            }
            Err(e) => {
                println!("{} {}", st.err("Actie overgeslagen:"), e.message);
                continue;
            }
        };
        println!(
            "{}",
            st.bold(&format!("━━━ Actie {} van {} ━━━", i + 1, list.len()))
        );
        println!("{}", preview_nl(&a));
        let shown_hash = a.content_hash.clone();
        loop {
            let ans = term::prompt(&format!(
                "{} [g]oedkeuren  [a]fwijzen  [o]verslaan  [s]toppen: ",
                st.accent("Keuze")
            ))?;
            match ans.trim().to_lowercase().as_str() {
                "g" => {
                    let Some(code) = term::confirmation_code() else {
                        println!("{}", st.err("Geen veilige willekeurige code beschikbaar; goedkeuren is niet mogelijk."));
                        break;
                    };
                    let typed = term::prompt(&format!(
                        "Typ ter bevestiging de code {} : ",
                        st.bold(&code)
                    ))?;
                    if typed.trim().to_uppercase() != code {
                        println!("{}", st.warn("Code onjuist; niet goedgekeurd."));
                        continue;
                    }
                    match svc
                        .approve_and_execute(&a.id, &shown_hash, Interface::CliInteractive)
                        .await
                    {
                        Ok(r) => {
                            let mark = if r.status == "succeeded" {
                                st.ok("✓")
                            } else {
                                st.warn("!")
                            };
                            println!("{mark} {}: {}", r.status_label, r.detail);
                        }
                        Err(e) => println!("{} {}", st.err("✗"), e.render_nl()),
                    }
                    break;
                }
                "a" => {
                    svc.reject(&a.id, Interface::CliInteractive)?;
                    println!("{} Afgewezen.", st.ok("✓"));
                    break;
                }
                "o" => break,
                "s" => return Ok(()),
                _ => println!("Kies g, a, o of s."),
            }
        }
        println!();
    }
    Ok(())
}
