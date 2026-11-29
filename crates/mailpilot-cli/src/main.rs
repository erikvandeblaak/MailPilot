//! `mailpilot` — Your inbox. Your conversation.
//!
//! Logging never goes to stdout: for `mailpilot mcp` stdout is reserved for the MCP
//! protocol, so diagnostics go to stderr (and nothing is printed before the server starts).

mod approvals;
mod args;
mod cmd;
mod doctor;
mod install;
mod setup;
mod term;

use args::{Cli, Command};
use clap::Parser;
use mailpilot_app::{MailService, Paths};
use mailpilot_core::MailPilotError;
use std::process::ExitCode;
use std::sync::Arc;
use tracing_subscriber::Layer;

/// Logging: always to `<data>/logs/mailpilot.log` (secrets are never logged; messages are
/// redacted at the source), and to stderr only with `--verbose`. stdout is never used, so
/// `mailpilot mcp` keeps a clean protocol stream.
fn init_logging(verbose: bool) {
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;
    let configured = Paths::resolve()
        .ok()
        .and_then(|p| mailpilot_app::Config::load(&p.config_file).ok())
        .map(|c| c.logging.level)
        .unwrap_or_else(|| "info".into());
    let level = if verbose {
        "debug".to_owned()
    } else {
        configured
    };
    let filter = || {
        tracing_subscriber::EnvFilter::try_from_env("MAILPILOT_LOG").unwrap_or_else(|_| {
            tracing_subscriber::EnvFilter::new(format!("warn,mailpilot={level}"))
        })
    };
    let file = Paths::resolve().ok().and_then(|p| {
        std::fs::create_dir_all(&p.log_dir).ok()?;
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(p.log_dir.join("mailpilot.log"))
            .ok()
    });
    let file_layer = file.map(|f| {
        tracing_subscriber::fmt::layer()
            .with_ansi(false)
            .with_writer(std::sync::Mutex::new(f))
            .with_filter(filter())
    });
    let stderr_layer = verbose.then(|| {
        tracing_subscriber::fmt::layer()
            .with_writer(std::io::stderr)
            .with_filter(filter())
    });
    let _ = tracing_subscriber::registry()
        .with(file_layer)
        .with(stderr_layer)
        .try_init();
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let is_mcp = matches!(cli.command, Some(Command::Mcp));
    let _ = is_mcp;
    init_logging(cli.global.verbose);
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("MailPilot kan niet starten: {e}");
            return ExitCode::from(1);
        }
    };
    match rt.block_on(run(cli)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            let style = term::Style::new(false);
            eprintln!("{} {}", style.err("Fout:"), e.render_nl());
            ExitCode::from(u8::try_from(e.kind.exit_code()).unwrap_or(1))
        }
    }
}

fn open() -> Result<Arc<MailService>, MailPilotError> {
    let paths = Paths::resolve()?;
    Ok(Arc::new(MailService::open(paths)?))
}

async fn run(cli: Cli) -> Result<(), MailPilotError> {
    let g = cli.global;
    let Some(command) = cli.command else {
        // No subcommand: dashboard when interactive, otherwise a short hint.
        if term::interactive() {
            let svc = open()?;
            return cmd::dashboard(svc).await;
        }
        println!(
            "MailPilot — Uw inbox. Uw gesprek.\nGebruik 'mailpilot --help' voor alle opdrachten."
        );
        return Ok(());
    };
    match command {
        Command::Version => {
            cmd::version(g);
            Ok(())
        }
        Command::Mcp => {
            let svc = open()?;
            mailpilot_mcp::serve_stdio(svc)
                .await
                .map_err(|e| MailPilotError::internal(format!("MCP-server gestopt: {e}")))
        }
        Command::Setup => setup::wizard(open()?).await,
        Command::Dashboard => cmd::dashboard(open()?).await,
        Command::Accounts { action } => setup::accounts(open()?, action, g).await,
        Command::Inbox(a) => cmd::list(open()?, a, None, None, None, false, g).await,
        Command::Sent(a) => cmd::list(open()?, a, None, None, Some("sent".into()), false, g).await,
        Command::Search {
            query,
            list,
            from,
            folder,
        } => cmd::list(open()?, list, Some(query), from, folder, true, g).await,
        Command::Read { id, risk } => cmd::read(open()?, &id, risk, g).await,
        Command::Drafts { action } => cmd::drafts(open()?, action, g).await,
        Command::Followups { account } => cmd::followups(open()?, account, g),
        Command::Statistics { account, days } => cmd::statistics(open()?, account, days, g),
        Command::Sync { account } => cmd::sync(open()?, account, g).await,
        Command::Security { action } => cmd::security(open()?, action, g).await,
        Command::Privacy { action } => cmd::privacy(open()?, action, g).await,
        Command::Approvals { action } => approvals::run(open()?, action, g).await,
        Command::Audit { limit, verify } => cmd::audit(open()?, limit, verify, g),
        Command::Doctor => doctor::run(open()?, g).await,
        Command::Config => cmd::config(open()?, g),
        Command::Install { target } => install::install(open()?, target).await,
        Command::Uninstall { target } => install::uninstall(open()?, target).await,
    }
}
