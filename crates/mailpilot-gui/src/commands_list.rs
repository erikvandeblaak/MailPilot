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
    "drafts",
    "draft_save",
    "draft_reply",
    "draft_forward",
    "draft_delete",
    "propose_send",
    "propose_mailbox",
    "cancel_action",
    "review_proposal",
    "approval_open",
    "approval_status",
    "approve",
    "reject",
    "open_account_window",
    "account_add",
    "account_test",
    "account_undo",
    "approval_probe",
    "selftest_report",
];
