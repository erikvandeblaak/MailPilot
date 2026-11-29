//! Opens a terminal window with `mailpilot approvals review` (GUI_DESIGN § 7, phase 1). The
//! human approves there, with a real TTY and the confirmation code. Fixed arguments only:
//! nothing from the page reaches the command line.

use std::path::PathBuf;
use std::process::Command;

/// The terminal client next to this program (installed together), else `mailpilot` from
/// PATH.
fn cli_path() -> (PathBuf, String) {
    let name = if cfg!(windows) {
        "mailpilot.exe"
    } else {
        "mailpilot"
    };
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
        && dir.join(name).is_file()
    {
        return (dir.to_path_buf(), name.to_owned());
    }
    (
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
        "mailpilot".to_owned(),
    )
}

#[cfg(windows)]
pub fn open_approvals() -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
    let (dir, name) = cli_path();
    // The program runs from its own directory, so its path never needs quoting. `cmd /k`
    // keeps the window open after the review so the user can read the result. Windows 11
    // shows it in the default terminal (usually Windows Terminal).
    Command::new("cmd.exe")
        .args(["/d", "/k", &name, "approvals", "review"])
        .current_dir(dir)
        .creation_flags(CREATE_NEW_CONSOLE)
        .spawn()
        .map(|_| ())
}

#[cfg(not(windows))]
pub fn open_approvals() -> std::io::Result<()> {
    let (dir, name) = cli_path();
    let program = if name.contains('/') || dir.join(&name).is_file() {
        dir.join(&name).display().to_string()
    } else {
        name
    };
    // `x-terminal-emulator` is the Debian/Mint alternative for the user's terminal. The
    // program path is passed as `$0`, never interpolated into the script text.
    Command::new("x-terminal-emulator")
        .args([
            "-e",
            "sh",
            "-c",
            r#""$0" approvals review; echo; printf 'Druk op Enter om te sluiten.'; read _"#,
            &program,
        ])
        .spawn()
        .map(|_| ())
}
