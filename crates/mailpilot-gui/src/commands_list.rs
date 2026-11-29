// Single source of truth for the IPC commands of the desktop app. Included by `build.rs`
// (AppManifest: without it Tauri allows every command in every window) and checked by tests
// against the `invoke_handler` list in `main.rs` and the capability files.
#[allow(dead_code)]
pub const COMMANDS: &[&str] = &[
    "app_status",
    "accounts",
    "folders",
    "list_messages",
    "read_message",
    "pending",
    "claude_activity",
    "sync",
    "open_in_terminal",
    "approval_probe",
    "selftest_report",
];
