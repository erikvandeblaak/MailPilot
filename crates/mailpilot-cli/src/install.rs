//! `mailpilot install claude|codex`: register the MCP server through the agents' own
//! documented CLIs (`claude mcp add`, `codex mcp add`), so no configuration format is
//! guessed and existing configuration is preserved. A backup of the agent's config file is
//! made first; the planned command is shown and requires confirmation.

use crate::args::InstallTarget;
use crate::term::{self, Style};
use mailpilot_app::MailService;
use mailpilot_core::{MailPilotError, Result};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

const SERVER_NAME: &str = "mailpilot";

pub enum IntegrationStatus {
    Installed(String),
    NotInstalled,
    ClientMissing,
    Unknown(String),
}

fn client_name(t: InstallTarget) -> &'static str {
    match t {
        InstallTarget::Claude => "claude",
        InstallTarget::Codex => "codex",
    }
}

fn label(t: InstallTarget) -> &'static str {
    match t {
        InstallTarget::Claude => "Claude Code",
        InstallTarget::Codex => "Codex",
    }
}

/// Locate an executable on PATH (Windows: .exe, .cmd, .bat).
fn find_on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let exts: &[&str] = if cfg!(windows) {
        &["exe", "cmd", "bat"]
    } else {
        &[""]
    };
    for dir in std::env::split_paths(&path) {
        for ext in exts {
            let p = if ext.is_empty() {
                dir.join(name)
            } else {
                dir.join(format!("{name}.{ext}"))
            };
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

/// Characters that cmd.exe would interpret; refuse them in arguments to .cmd shims.
fn cmd_safe(s: &str) -> bool {
    !s.chars().any(|c| "&|<>^%\"!\r\n".contains(c))
}

/// `cmd /d /s /c ""<script>" "arg" ..."`: with /s, cmd strips exactly the outer quotes,
/// so paths with spaces survive. Arguments were checked by `cmd_safe` (no quotes or
/// metacharacters), so quoting each one is sufficient.
#[cfg(windows)]
fn cmd_script_command(exe: &Path, args: &[String]) -> tokio::process::Command {
    let mut line = format!("\"{}\"", exe.display());
    for a in args {
        line.push_str(&format!(" \"{a}\""));
    }
    let mut c = tokio::process::Command::new("cmd");
    c.raw_arg(format!("/d /s /c \"{line}\""));
    c
}

#[cfg(not(windows))]
fn cmd_script_command(exe: &Path, args: &[String]) -> tokio::process::Command {
    let mut c = tokio::process::Command::new(exe);
    c.args(args);
    c
}

async fn run_client(exe: &Path, args: &[String]) -> Result<(bool, String)> {
    let is_script = exe
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
    let mut cmd = if is_script {
        if !args.iter().all(|a| cmd_safe(a)) || !cmd_safe(&exe.to_string_lossy()) {
            return Err(MailPilotError::validation(
                "Pad of argument bevat tekens die via cmd.exe niet veilig zijn.",
            ));
        }
        cmd_script_command(exe, args)
    } else {
        let mut c = tokio::process::Command::new(exe);
        c.args(args);
        c
    };
    cmd.stdin(std::process::Stdio::null()).kill_on_drop(true);
    let out = tokio::time::timeout(Duration::from_secs(60), cmd.output())
        .await
        .map_err(|_| MailPilotError::network("De AI-client reageert niet binnen 60 seconden."))?
        .map_err(|e| MailPilotError::internal(format!("Kan de AI-client niet starten: {e}")))?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    Ok((
        out.status.success(),
        mailpilot_core::sanitize::for_terminal(&text),
    ))
}

fn config_file(t: InstallTarget) -> Option<PathBuf> {
    let home =
        std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    match t {
        InstallTarget::Claude => match std::env::var_os("CLAUDE_CONFIG_DIR") {
            Some(d) => Some(PathBuf::from(d).join(".claude.json")),
            None => home.map(|h| h.join(".claude.json")),
        },
        InstallTarget::Codex => match std::env::var_os("CODEX_HOME") {
            Some(d) => Some(PathBuf::from(d).join("config.toml")),
            None => home.map(|h| h.join(".codex").join("config.toml")),
        },
    }
}

fn backup(svc: &MailService, src: &Path, t: InstallTarget) -> Result<Option<PathBuf>> {
    if !src.is_file() {
        return Ok(None);
    }
    let dir = svc.paths().data_dir.join("backups");
    std::fs::create_dir_all(&dir)
        .map_err(|e| MailPilotError::config(format!("Back-upmap: {e}")))?;
    let stamp = jiff::Timestamp::now().strftime("%Y%m%d-%H%M%S").to_string();
    let name = format!("{}-{stamp}.bak", client_name(t));
    let dst = dir.join(name);
    std::fs::copy(src, &dst)
        .map_err(|e| MailPilotError::config(format!("Back-up maken mislukt: {e}")))?;
    mailpilot_app::paths::restrict_file(&dst);
    Ok(Some(dst))
}

fn add_args(t: InstallTarget, exe: &Path, isolated_home: Option<&Path>) -> Vec<String> {
    let mut a: Vec<String> = vec!["mcp".into(), "add".into()];
    match t {
        InstallTarget::Claude => {
            a.extend(["--scope".into(), "user".into()]);
            if let Some(h) = isolated_home {
                a.extend(["-e".into(), format!("MAILPILOT_HOME={}", h.display())]);
            }
            a.push(SERVER_NAME.into());
        }
        InstallTarget::Codex => {
            a.push(SERVER_NAME.into());
            if let Some(h) = isolated_home {
                a.extend(["--env".into(), format!("MAILPILOT_HOME={}", h.display())]);
            }
        }
    }
    a.push("--".into());
    a.push(exe.display().to_string());
    a.push("mcp".into());
    a
}

pub async fn status(t: InstallTarget) -> IntegrationStatus {
    let Some(exe) = find_on_path(client_name(t)) else {
        return IntegrationStatus::ClientMissing;
    };
    match run_client(&exe, &["mcp".into(), "get".into(), SERVER_NAME.into()]).await {
        Ok((true, out)) => IntegrationStatus::Installed(
            out.lines()
                .find(|l| l.contains("ommand") || l.contains("mailpilot"))
                .unwrap_or("geregistreerd")
                .trim()
                .to_owned(),
        ),
        Ok((false, _)) => IntegrationStatus::NotInstalled,
        Err(e) => IntegrationStatus::Unknown(e.message),
    }
}

pub async fn install(svc: Arc<MailService>, t: InstallTarget) -> Result<()> {
    term::require_human(&format!("De koppeling met {} installeren", label(t)))?;
    let st = Style::new(false);
    let client = find_on_path(client_name(t)).ok_or_else(|| {
        MailPilotError::not_found(format!("{} is niet gevonden in PATH.", label(t)))
            .with_hint(format!("Installeer {} en probeer het opnieuw.", label(t)))
    })?;
    let (_, version) = run_client(&client, &["--version".into()]).await?;
    println!("{} {} gevonden: {}", st.ok("✓"), label(t), version.trim());
    let exe = std::env::current_exe()
        .map_err(|e| MailPilotError::internal(format!("Pad van MailPilot onbekend: {e}")))?;
    let exe = std::fs::canonicalize(&exe).unwrap_or(exe);
    let exe = PathBuf::from(exe.to_string_lossy().trim_start_matches(r"\\?\").to_owned());
    let isolated = svc
        .paths()
        .isolated
        .then(|| svc.paths().config_file.parent().map(Path::to_path_buf))
        .flatten();

    if let IntegrationStatus::Installed(cur) = status(t).await {
        println!("Er is al een MailPilot-koppeling: {cur}");
        if !term::confirm("Vervangen door de huidige MailPilot?")? {
            return Ok(());
        }
        let mut rm = vec!["mcp".to_owned(), "remove".to_owned()];
        if matches!(t, InstallTarget::Claude) {
            rm.extend(["--scope".into(), "user".into()]);
        }
        rm.push(SERVER_NAME.into());
        run_client(&client, &rm).await?;
    }

    let args = add_args(t, &exe, isolated.as_deref());
    println!(
        "\nMailPilot voert de volgende opdracht uit:\n  {} {}",
        client_name(t),
        args.join(" ")
    );
    if let Some(cf) = config_file(t) {
        println!("Dit wijzigt: {}", cf.display());
    }
    println!(
        "Claude Code/Codex start daarna zelf 'mailpilot mcp' wanneer nodig. Goedkeuren blijft alleen in MailPilot mogelijk."
    );
    if !term::confirm("Doorgaan?")? {
        println!("Niets gewijzigd.");
        return Ok(());
    }
    if let Some(cf) = config_file(t)
        && let Some(b) = backup(&svc, &cf, t)?
    {
        println!("{} Back-up gemaakt: {}", st.ok("✓"), b.display());
    }
    let (ok, out) = run_client(&client, &args).await?;
    if !ok {
        return Err(MailPilotError::config(format!(
            "{} meldt een fout:\n{}",
            label(t),
            out.trim()
        )));
    }
    match status(t).await {
        IntegrationStatus::Installed(d) => println!("{} Gekoppeld: {d}", st.ok("✓")),
        _ => println!(
            "{} De koppeling is toegevoegd maar kon niet worden geverifieerd.",
            st.warn("!")
        ),
    }
    svc.audit_event(
        "integration.installed",
        None,
        mailpilot_core::policy::Interface::CliInteractive,
        Some(label(t).into()),
    );
    println!(
        "\nProbeer in {}:\n  \"Neem mijn inbox door en vertel welke berichten vandaag mijn aandacht nodig hebben.\"",
        label(t)
    );
    if matches!(t, InstallTarget::Claude) {
        println!("Tip: met '/mcp' in Claude Code ziet u de verbindingsstatus.");
    }
    Ok(())
}

pub async fn uninstall(svc: Arc<MailService>, t: InstallTarget) -> Result<()> {
    term::require_human(&format!("De koppeling met {} verwijderen", label(t)))?;
    let client = find_on_path(client_name(t)).ok_or_else(|| {
        MailPilotError::not_found(format!("{} is niet gevonden in PATH.", label(t)))
    })?;
    if !matches!(status(t).await, IntegrationStatus::Installed(_)) {
        println!("Er is geen MailPilot-koppeling met {}.", label(t));
        return Ok(());
    }
    if !term::confirm(&format!(
        "MailPilot-koppeling uit {} verwijderen?",
        label(t)
    ))? {
        return Ok(());
    }
    if let Some(cf) = config_file(t) {
        backup(&svc, &cf, t)?;
    }
    let mut rm = vec!["mcp".to_owned(), "remove".to_owned()];
    if matches!(t, InstallTarget::Claude) {
        rm.extend(["--scope".into(), "user".into()]);
    }
    rm.push(SERVER_NAME.into());
    let (ok, out) = run_client(&client, &rm).await?;
    if !ok {
        return Err(MailPilotError::config(format!(
            "Verwijderen mislukt:\n{}",
            out.trim()
        )));
    }
    svc.audit_event(
        "integration.removed",
        None,
        mailpilot_core::policy::Interface::CliInteractive,
        Some(label(t).into()),
    );
    println!("✓ Koppeling verwijderd.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_args_match_documented_syntax() {
        let a = add_args(
            InstallTarget::Claude,
            Path::new("C:/Tools/mailpilot.exe"),
            None,
        );
        assert_eq!(
            a,
            [
                "mcp",
                "add",
                "--scope",
                "user",
                "mailpilot",
                "--",
                "C:/Tools/mailpilot.exe",
                "mcp"
            ]
        );
        let a = add_args(
            InstallTarget::Claude,
            Path::new("/usr/bin/mailpilot"),
            Some(Path::new("/tmp/mp")),
        );
        assert_eq!(
            a,
            [
                "mcp",
                "add",
                "--scope",
                "user",
                "-e",
                "MAILPILOT_HOME=/tmp/mp",
                "mailpilot",
                "--",
                "/usr/bin/mailpilot",
                "mcp"
            ]
        );
    }

    #[test]
    fn codex_args_match_documented_syntax() {
        let a = add_args(InstallTarget::Codex, Path::new("/usr/bin/mailpilot"), None);
        assert_eq!(
            a,
            ["mcp", "add", "mailpilot", "--", "/usr/bin/mailpilot", "mcp"]
        );
    }

    #[test]
    fn cmd_safety() {
        assert!(cmd_safe(r"C:\Users\erik\bin\mailpilot.exe"));
        assert!(!cmd_safe("a & calc"));
        assert!(!cmd_safe("%PATH%"));
    }
}
