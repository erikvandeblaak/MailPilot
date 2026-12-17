//! Platform-conforming locations.
//!
//! | | Windows | Linux | macOS |
//! |---|---|---|---|
//! | Configuration | `%APPDATA%\vandeblaak\MailPilot\config\config.toml` | `~/.config/mailpilot/config.toml` | `<app>/config.toml` |
//! | Data (database) | `%LOCALAPPDATA%\vandeblaak\MailPilot\data\mailpilot.db` | `~/.local/share/mailpilot/mailpilot.db` | `<app>/mailpilot.db` |
//! | Logs | `%LOCALAPPDATA%\vandeblaak\MailPilot\data\logs\` | `~/.local/share/mailpilot/logs/` | `<app>/logs/` |
//!
//! `<app>` on macOS is `~/Library/Application Support/nl.vandeblaak.MailPilot`.
//!
//! `MAILPILOT_HOME=<dir>` puts everything under one directory (`<dir>/config.toml`,
//! `<dir>/data/...`). Tests and VS Code tasks always set it so the real profile is never
//! touched.

use mailpilot_core::{MailPilotError, Result};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    pub config_file: PathBuf,
    pub data_dir: PathBuf,
    pub db_file: PathBuf,
    pub log_dir: PathBuf,
    /// True when `MAILPILOT_HOME` is in effect.
    pub isolated: bool,
}

impl Paths {
    pub fn resolve() -> Result<Self> {
        if let Some(home) = std::env::var_os("MAILPILOT_HOME").filter(|v| !v.is_empty()) {
            return Ok(Self::under(Path::new(&home)));
        }
        let dirs =
            directories::ProjectDirs::from("nl", "vandeblaak", "MailPilot").ok_or_else(|| {
                MailPilotError::config("Kan de gebruikersmap niet bepalen.").with_hint(
                    "Stel MAILPILOT_HOME in op een map waar MailPilot zijn gegevens mag bewaren.",
                )
            })?;
        let data = dirs.data_local_dir().to_path_buf();
        Ok(Self {
            config_file: dirs.config_dir().join("config.toml"),
            db_file: data.join("mailpilot.db"),
            log_dir: data.join("logs"),
            data_dir: data,
            isolated: false,
        })
    }

    pub fn under(home: &Path) -> Self {
        let data = home.join("data");
        Self {
            config_file: home.join("config.toml"),
            db_file: data.join("mailpilot.db"),
            log_dir: data.join("logs"),
            data_dir: data,
            isolated: true,
        }
    }

    /// Create directories with restrictive permissions where the platform supports it.
    pub fn ensure(&self) -> Result<()> {
        for d in [
            Some(self.data_dir.as_path()),
            Some(self.log_dir.as_path()),
            self.config_file.parent(),
        ]
        .into_iter()
        .flatten()
        {
            std::fs::create_dir_all(d).map_err(|e| {
                MailPilotError::config(format!("Kan map {} niet aanmaken: {e}", d.display()))
            })?;
            restrict_dir(d);
        }
        Ok(())
    }
}

#[cfg(unix)]
fn restrict_dir(d: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Err(e) = std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o700)) {
        tracing::warn!("kan rechten van {} niet beperken: {e}", d.display());
    }
}

#[cfg(not(unix))]
fn restrict_dir(_d: &Path) {
    // Windows: the per-user profile directories are already private to the user (ACL).
}

/// Restrict a file to the owner (Unix: 0600).
#[cfg(unix)]
pub fn restrict_file(f: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Err(e) = std::fs::set_permissions(f, std::fs::Permissions::from_mode(0o600)) {
        tracing::warn!("kan rechten van {} niet beperken: {e}", f.display());
    }
}

#[cfg(not(unix))]
pub fn restrict_file(_f: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn under_home_layout() {
        let p = Paths::under(Path::new("/tmp/mp"));
        assert_eq!(p.config_file, Path::new("/tmp/mp/config.toml"));
        assert_eq!(p.db_file, Path::new("/tmp/mp/data/mailpilot.db"));
        assert!(p.isolated);
    }
}
