//! Terminal helpers: trusted-interface checks, prompts, hidden input, colours.

use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use mailpilot_core::{MailPilotError, Result};
use secrecy::SecretString;
use std::io::{IsTerminal, Write};

/// Environment variables that indicate the process runs inside an AI agent's tool call.
/// Verified for Claude Code (`CLAUDECODE`, `AI_AGENT`, `CLAUDE_CODE_SESSION_ID`); any
/// `CODEX_*` variable (except the user setting `CODEX_HOME`) is treated the same. This is a defence-in-depth heuristic, not a
/// security boundary (see docs/SECURITY_ARCHITECTURE.md).
const AGENT_ENV: &[&str] = &[
    "CLAUDECODE",
    "AI_AGENT",
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_ENTRYPOINT",
];

pub fn agent_environment() -> Option<String> {
    for k in AGENT_ENV {
        if std::env::var_os(k).is_some() {
            return Some((*k).to_owned());
        }
    }
    std::env::vars_os()
        .map(|(k, _)| k.to_string_lossy().into_owned())
        .find(|k| k.starts_with("CODEX_") && k != "CODEX_HOME")
}

pub fn interactive() -> bool {
    std::io::stdin().is_terminal() && std::io::stdout().is_terminal()
}

/// Gate for anything only a human may do (approvals, mode changes, passwords).
pub fn require_human(what: &str) -> Result<()> {
    if let Some(var) = agent_environment() {
        return Err(MailPilotError::policy(format!(
            "{what} is geweigerd: MailPilot draait binnen een AI-agent (omgevingsvariabele {var})."
        ))
        .with_hint(
            "Open zelf een terminal (buiten Claude Code / Codex) en voer de opdracht daar uit.",
        ));
    }
    if !interactive() {
        return Err(
            MailPilotError::policy(format!("{what} vereist een interactieve terminal.")).with_hint(
                "Voer de opdracht uit in een gewone terminal, niet via een script of pipe.",
            ),
        );
    }
    Ok(())
}

pub fn prompt(label: &str) -> Result<String> {
    print!("{label}");
    let _ = std::io::stdout().flush();
    let mut s = String::new();
    std::io::stdin()
        .read_line(&mut s)
        .map_err(|e| MailPilotError::internal(format!("Invoer mislukt: {e}")))?;
    Ok(s.trim_end_matches(['\r', '\n']).to_owned())
}

pub fn prompt_default(label: &str, default: &str) -> Result<String> {
    let v = prompt(&format!("{label} [{default}]: "))?;
    Ok(if v.trim().is_empty() {
        default.to_owned()
    } else {
        v.trim().to_owned()
    })
}

pub fn confirm(label: &str) -> Result<bool> {
    let v = prompt(&format!("{label} [j/N]: "))?;
    Ok(matches!(
        v.trim().to_lowercase().as_str(),
        "j" | "ja" | "y" | "yes"
    ))
}

struct RawGuard;
impl Drop for RawGuard {
    fn drop(&mut self) {
        let _ = crossterm::terminal::disable_raw_mode();
    }
}

/// Read a password without echo. Esc / Ctrl+C cancels.
pub fn password(label: &str) -> Result<SecretString> {
    print!("{label}");
    let _ = std::io::stdout().flush();
    crossterm::terminal::enable_raw_mode()
        .map_err(|e| MailPilotError::internal(format!("Terminal: {e}")))?;
    let guard = RawGuard;
    let mut buf = String::new();
    loop {
        let ev = event::read().map_err(|e| MailPilotError::internal(format!("Terminal: {e}")))?;
        if let Event::Key(k) = ev {
            if k.kind != KeyEventKind::Press {
                continue;
            }
            match k.code {
                KeyCode::Enter => break,
                KeyCode::Esc => {
                    drop(guard);
                    println!();
                    return Err(MailPilotError::validation("Geannuleerd."));
                }
                KeyCode::Char('c') if k.modifiers.contains(KeyModifiers::CONTROL) => {
                    drop(guard);
                    println!();
                    return Err(MailPilotError::validation("Geannuleerd."));
                }
                KeyCode::Backspace => {
                    buf.pop();
                }
                KeyCode::Char(c) => buf.push(c),
                _ => {}
            }
        }
    }
    drop(guard);
    println!();
    Ok(SecretString::from(buf))
}

/// Random confirmation code (4 letters without ambiguous characters). `None` if the OS
/// random generator is unavailable — approvals are then refused rather than weakened.
pub fn confirmation_code() -> Option<String> {
    const ALPHA: &[u8] = b"ABCDEFGHJKLMNPRSTUVWXYZ"; // 23 letters
    let mut out = String::new();
    while out.len() < 4 {
        let mut b = [0u8; 1];
        getrandom::fill(&mut b).ok()?;
        // Rejection sampling (230 = 10 * 23): no modulo bias.
        if usize::from(b[0]) < 230 {
            out.push(ALPHA[usize::from(b[0]) % ALPHA.len()] as char);
        }
    }
    Some(out)
}

/// ANSI styling that respects `--no-color` and `NO_COLOR`.
#[derive(Clone, Copy)]
pub struct Style {
    pub color: bool,
}

impl Style {
    pub fn new(no_color: bool) -> Self {
        Self {
            color: !no_color
                && std::env::var_os("NO_COLOR").is_none()
                && std::io::stdout().is_terminal(),
        }
    }
    fn wrap(&self, code: &str, s: &str) -> String {
        if self.color {
            format!("\x1b[{code}m{s}\x1b[0m")
        } else {
            s.to_owned()
        }
    }
    pub fn bold(&self, s: &str) -> String {
        self.wrap("1", s)
    }
    pub fn ok(&self, s: &str) -> String {
        self.wrap("32", s)
    }
    pub fn warn(&self, s: &str) -> String {
        self.wrap("33", s)
    }
    pub fn err(&self, s: &str) -> String {
        self.wrap("31", s)
    }
    pub fn dim(&self, s: &str) -> String {
        self.wrap("2", s)
    }
    pub fn accent(&self, s: &str) -> String {
        self.wrap("36", s)
    }
}

/// Truncate/pad to a display width (by chars; good enough for list columns).
pub fn cell(s: &str, w: usize) -> String {
    let clean = mailpilot_core::sanitize::for_terminal_line(s, w);
    let n = clean.chars().count();
    if n < w {
        format!("{clean}{}", " ".repeat(w - n))
    } else {
        clean
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_four_unambiguous_letters() {
        for _ in 0..50 {
            let c = confirmation_code().unwrap_or_else(|| panic!("rng"));
            assert_eq!(c.len(), 4);
            assert!(
                c.chars()
                    .all(|x| x.is_ascii_uppercase() && !"IOQ".contains(x))
            );
        }
    }

    #[test]
    fn agent_env_detected_here() {
        // When the test suite itself runs inside Claude Code, this must trigger.
        if std::env::var_os("CLAUDECODE").is_some() {
            assert!(agent_environment().is_some());
            assert!(require_human("Test").is_err());
        }
    }

    #[test]
    fn cell_sanitises_and_pads() {
        assert_eq!(cell("ab\u{1b}[31mc", 5), "abc  ");
        assert_eq!(cell("abcdefgh", 4), "abc…");
    }
}
