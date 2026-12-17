//! Opens a terminal window with `mailpilot approvals review` (GUI_DESIGN § 7). The human
//! approves there, with a real TTY and the confirmation code. Fixed arguments only: nothing
//! from the page reaches the command line.
//!
//! Security review (phase 2a, finding 6): only the terminal client installed *next to this
//! program* is started, by absolute path, through an absolutely addressed shell. There is no
//! fallback to a name looked up in the working directory or PATH, where an agent could have
//! planted `mailpilot.cmd` or `./mailpilot` to run in a human's console.

use std::path::PathBuf;
use std::process::Command;

/// Absolute path of the terminal client next to this program, if it exists.
fn cli_path() -> Option<PathBuf> {
    let name = if cfg!(windows) {
        "mailpilot.exe"
    } else {
        "mailpilot"
    };
    let exe = std::env::current_exe().ok()?;
    let p = exe.parent()?.join(name);
    p.is_file().then_some(p)
}

fn not_found() -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::NotFound,
        "het terminalprogramma staat niet naast de app",
    )
}

#[cfg(windows)]
pub fn open_approvals() -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
    let cli = cli_path().ok_or_else(not_found)?;
    let dir = cli.parent().map(PathBuf::from).ok_or_else(not_found)?;
    let system_root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let cmd = system_root.join("System32").join("cmd.exe");
    // The full path, quoted, so `cmd` resolves no name at all. A Windows path cannot contain a
    // double quote; refuse one anyway rather than build a broken command line. `/k` keeps the
    // window open so the user can read the result. `raw_arg` passes cmd's own quoting as is.
    let shown = cli.display().to_string();
    if shown.contains('"') {
        return Err(not_found());
    }
    Command::new(cmd)
        .raw_arg(format!(r#"/d /k ""{shown}" approvals review""#))
        .current_dir(dir)
        .creation_flags(CREATE_NEW_CONSOLE)
        .spawn()
        .map(|_| ())
}

/// The script that Terminal.app runs, relative to the directory of this program
/// (`MailPilot.app/Contents/MacOS`). It is a fixed file in the app bundle
/// (packaging/macos/goedkeuren.command) that starts the `mailpilot` of the same bundle.
#[cfg(target_os = "macos")]
const APPROVALS_SCRIPT: &str = "../Resources/goedkeuren.command";

#[cfg(target_os = "macos")]
const TERMINAL_APP: &str = "/System/Applications/Utilities/Terminal.app";

/// macOS: hand the bundled script to Terminal.app through `/usr/bin/open`. No AppleScript, so
/// no "wants to control Terminal" permission, and nothing is interpolated into a script.
/// Terminal starts with the user's own environment, not with this program's: an isolated
/// profile (`MAILPILOT_HOME`) would silently show the real queue there, so that is refused.
#[cfg(target_os = "macos")]
pub fn open_approvals() -> std::io::Result<()> {
    if std::env::var_os("MAILPILOT_HOME").is_some_and(|v| !v.is_empty()) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "niet beschikbaar met MAILPILOT_HOME op macOS",
        ));
    }
    let cli = cli_path().ok_or_else(not_found)?;
    let dir = cli.parent().ok_or_else(not_found)?;
    let script = dir
        .join(APPROVALS_SCRIPT)
        .canonicalize()
        .map_err(|_| not_found())?;
    let status = Command::new("/usr/bin/open")
        .args(["-a", TERMINAL_APP])
        .arg(&script)
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other("Terminal kon niet worden gestart"))
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn open_approvals() -> std::io::Result<()> {
    let cli = cli_path().ok_or_else(not_found)?;
    // `x-terminal-emulator` is the Debian/Mint alternative for the user's terminal, addressed
    // by absolute path. The program path is passed as `$0`, never interpolated into the script.
    Command::new("/usr/bin/x-terminal-emulator")
        .args([
            "-e",
            "/bin/sh",
            "-c",
            r#""$0" approvals review; echo; printf 'Druk op Enter om te sluiten.'; read _"#,
        ])
        .arg(&cli)
        .spawn()
        .map(|_| ())
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    /// Really opens Terminal.app. scripts/macos/smoke-test.sh runs this test program from inside
    /// the installed app bundle, because the paths are relative to the running program.
    #[test]
    #[ignore = "opens a Terminal window; must run from inside MailPilot.app"]
    fn opens_the_bundled_approval_script() {
        super::open_approvals().unwrap_or_else(|e| panic!("{e}"));
    }
}
