//! Detection of environments in which a "trusted" interface must not trust the person in front
//! of the screen: an AI agent's tool call, or a launch that makes a webview controllable from
//! outside.
//!
//! These checks are defence in depth, not a security boundary: a process of the same user can
//! always start a program with a clean environment (see docs/SECURITY_ARCHITECTURE.md and
//! docs/GUI_DESIGN.md § 5.9). They exist so that the *ordinary* ways in which an agent starts
//! MailPilot never produce an interface that may approve.

/// Environment variables that indicate the process runs inside an AI agent's tool call.
/// Verified for Claude Code (`CLAUDECODE`, `AI_AGENT`, `CLAUDE_CODE_SESSION_ID`); any
/// `CODEX_*` variable (except the user setting `CODEX_HOME`) is treated the same.
///
/// Deliberately an explicit list, not every `CLAUDE_CODE_*`: users keep Claude Code settings
/// such as `CLAUDE_CODE_GIT_BASH_PATH` permanently in their environment, and those must not
/// block the user's own terminal.
pub const AGENT_ENV: &[&str] = &[
    "CLAUDECODE",
    "AI_AGENT",
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_ENTRYPOINT",
];

/// Variables that make a system webview controllable or inspectable from outside the app:
/// WebDriver automation (Tauri/wry), the WebKit inspector and injected bundles, GTK/GIO module
/// loading, and dynamic-linker injection. None of them is needed for normal use.
pub const WEBVIEW_CONTROL_ENV: &[&str] = &[
    "TAURI_WEBVIEW_AUTOMATION",
    "WEBKIT_INSPECTOR_SERVER",
    "WEBKIT_INSPECTOR_HTTP_SERVER",
    "WEBKIT_INSPECTOR_PIPE",
    "WEBKIT_INJECTED_BUNDLE_PATH",
    "GTK_DEBUG",
    "GTK_PATH",
    "GTK_IM_MODULE_FILE",
    "GTK_EXE_PREFIX",
    "LD_PRELOAD",
    "LD_LIBRARY_PATH",
    "LD_AUDIT",
];

/// Families matched by pattern (upper case): every `GTK*_MODULES` (`GTK_MODULES`,
/// `GTK3_MODULES`, …), every `GIO_*MODULE*` (`GIO_EXTRA_MODULES`, `GIO_MODULE_DIR`, …) and every
/// `DYLD_*` (macOS dynamic linker: `DYLD_INSERT_LIBRARIES`, `DYLD_LIBRARY_PATH`, …).
fn webview_control_family(up: &str) -> bool {
    (up.starts_with("GTK") && up.ends_with("_MODULES"))
        || (up.starts_with("GIO_") && up.contains("MODULE"))
        || up.starts_with("DYLD_")
}

/// Prefix of the WebView2 environment overrides (`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS`,
/// `WEBVIEW2_BROWSER_EXECUTABLE_FOLDER`, `WEBVIEW2_USER_DATA_FOLDER`, …). All of them are
/// refused: none is needed for normal use.
pub const WEBVIEW2_ENV_PREFIX: &str = "WEBVIEW2_";

/// The name of the first agent marker in the current environment, if any.
pub fn agent_environment() -> Option<String> {
    agent_marker(std::env::vars_os().map(|(k, _)| k.to_string_lossy().into_owned()))
}

/// The name of the first variable that makes a webview externally controllable, if any.
pub fn webview_control_environment() -> Option<String> {
    webview_marker(std::env::vars_os().map(|(k, _)| k.to_string_lossy().into_owned()))
}

/// Pure check over a list of variable names (testable without touching the process
/// environment). Names are compared case-insensitively on Windows, where environment variable
/// names are case-insensitive.
pub fn agent_marker(names: impl IntoIterator<Item = String>) -> Option<String> {
    let names: Vec<String> = names.into_iter().collect();
    for k in AGENT_ENV {
        if let Some(n) = names.iter().find(|n| same_name(n, k)) {
            return Some(n.clone());
        }
    }
    names.into_iter().find(|k| {
        let up = k.to_ascii_uppercase();
        up.starts_with("CODEX_") && up != "CODEX_HOME"
    })
}

/// Pure check, see [`agent_marker`].
pub fn webview_marker(names: impl IntoIterator<Item = String>) -> Option<String> {
    names.into_iter().find(|n| {
        let up = n.to_ascii_uppercase();
        up.starts_with(WEBVIEW2_ENV_PREFIX)
            || webview_control_family(&up)
            || WEBVIEW_CONTROL_ENV.iter().any(|k| same_name(n, k))
    })
}

fn same_name(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(names: &[&str]) -> Vec<String> {
        names.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn detects_claude_code_and_codex() {
        assert_eq!(
            agent_marker(v(&["PATH", "CLAUDECODE"])).as_deref(),
            Some("CLAUDECODE")
        );
        assert_eq!(
            agent_marker(v(&["CODEX_SANDBOX"])).as_deref(),
            Some("CODEX_SANDBOX")
        );
    }

    #[test]
    fn codex_home_and_ordinary_variables_are_not_agent_markers() {
        assert_eq!(
            agent_marker(v(&["CODEX_HOME", "PATH", "HOME", "CLAUDE"])),
            None
        );
        assert_eq!(agent_marker(Vec::new()), None);
    }

    #[test]
    fn detects_every_webview_control_variable() {
        for k in WEBVIEW_CONTROL_ENV {
            assert_eq!(webview_marker(v(&["PATH", k])).as_deref(), Some(*k), "{k}");
        }
        assert_eq!(
            webview_marker(v(&["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"])).as_deref(),
            Some("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS")
        );
        assert_eq!(
            webview_marker(v(&["WEBVIEW2_USER_DATA_FOLDER"])).as_deref(),
            Some("WEBVIEW2_USER_DATA_FOLDER")
        );
    }

    #[test]
    fn module_families_are_detected() {
        for k in [
            "GTK3_MODULES",
            "GTK_MODULES",
            "GTK4_MODULES",
            "GIO_EXTRA_MODULES",
            "GIO_MODULE_DIR",
            "WEBKIT_INJECTED_BUNDLE_PATH",
            "LD_AUDIT",
            "LD_LIBRARY_PATH",
            "DYLD_INSERT_LIBRARIES",
            "DYLD_FRAMEWORK_PATH",
        ] {
            assert_eq!(webview_marker(v(&[k])).as_deref(), Some(k), "{k}");
        }
    }

    #[test]
    fn claude_code_user_settings_do_not_count_as_agent() {
        // Persistent user configuration, not a tool-call environment.
        assert_eq!(
            agent_marker(v(&["CLAUDE_CODE_GIT_BASH_PATH", "CLAUDE_CODE_USE_BEDROCK"])),
            None
        );
    }

    #[test]
    fn ordinary_variables_are_not_webview_markers() {
        // False-positive check: common variables of a normal desktop session.
        let normal = v(&[
            "PATH",
            "HOME",
            "USERPROFILE",
            "LOCALAPPDATA",
            "APPDATA",
            "DISPLAY",
            "WAYLAND_DISPLAY",
            "XDG_RUNTIME_DIR",
            "GTK_THEME",
            "GDK_SCALE",
            "LANG",
            "MAILPILOT_HOME",
            "WEBVIEW",
        ]);
        assert_eq!(webview_marker(normal), None);
    }
}
