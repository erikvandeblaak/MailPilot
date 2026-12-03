//! Static guards on the desktop app's security configuration (GUI_DESIGN § 5.4, § 5.5, § 9).
//! They read the real files, so weakening the configuration breaks the build.

use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read(p: impl AsRef<Path>) -> String {
    let p = root().join(p);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn json(p: &str) -> Value {
    serde_json::from_str(&read(p)).unwrap_or_else(|e| panic!("{p}: {e}"))
}

/// `COMMANDS` from src/commands_list.rs.
fn manifest_commands() -> BTreeSet<String> {
    let src = read("src/commands_list.rs");
    // The value, not the type `&[&str]`.
    let start = src.find("= &[").unwrap_or_else(|| panic!("COMMANDS")) + 2;
    let end = src[start..]
        .find(']')
        .unwrap_or_else(|| panic!("COMMANDS end"))
        + start;
    src[start + 2..end]
        .split(',')
        .map(|s| s.trim().trim_matches('"').to_owned())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Command names inside `generate_handler![...]` in src/main.rs.
fn registered_commands() -> BTreeSet<String> {
    let src = read("src/main.rs");
    let start = src
        .find("generate_handler![")
        .unwrap_or_else(|| panic!("generate_handler"));
    let end = src[start..]
        .find(']')
        .unwrap_or_else(|| panic!("handler end"))
        + start;
    src[start + "generate_handler![".len()..end]
        .split(',')
        .map(|s| s.trim().rsplit("::").next().unwrap_or("").to_owned())
        .filter(|s| !s.is_empty())
        .collect()
}

fn capabilities() -> Vec<(String, Value)> {
    let mut v = Vec::new();
    for e in std::fs::read_dir(root().join("capabilities")).unwrap_or_else(|e| panic!("{e}")) {
        let p = e.unwrap_or_else(|e| panic!("{e}")).path();
        if p.extension().is_some_and(|x| x == "json") {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            v.push((
                name,
                serde_json::from_str(&read(&p)).unwrap_or_else(|e| panic!("{e}")),
            ));
        }
    }
    v
}

fn permissions(cap: &Value) -> Vec<String> {
    cap["permissions"]
        .as_array()
        .unwrap_or_else(|| panic!("permissions"))
        .iter()
        .map(|p| match p {
            Value::String(s) => s.clone(),
            other => other["identifier"].as_str().unwrap_or_default().to_owned(),
        })
        .collect()
}

#[test]
fn command_lists_agree() {
    let manifest = manifest_commands();
    assert_eq!(
        manifest,
        registered_commands(),
        "AppManifest vs invoke_handler"
    );
    let granted: BTreeSet<String> = capabilities()
        .iter()
        .flat_map(|(_, c)| permissions(c))
        .filter_map(|p| p.strip_prefix("allow-").map(|s| s.replace('-', "_")))
        .collect();
    assert_eq!(manifest, granted, "AppManifest vs capabilities");
}

#[test]
fn approval_commands_only_in_the_approval_window() {
    for (name, cap) in capabilities() {
        let windows: Vec<&str> = cap["windows"]
            .as_array()
            .unwrap_or_else(|| panic!("{name}: windows"))
            .iter()
            .filter_map(|w| w.as_str())
            .collect();
        assert!(!windows.contains(&"*"), "{name}: wildcard window");
        assert!(
            cap.get("remote").is_none(),
            "{name}: remote URLs must never get IPC"
        );
        for p in permissions(&cap) {
            let approval_cmd = p.contains("approv") || p.contains("reject");
            if approval_cmd {
                assert_eq!(
                    windows,
                    ["approval"],
                    "{name}: {p} outside the approval window"
                );
            }
            if p == "allow-close-self" {
                assert!(
                    windows.iter().all(|w| *w == "account" || *w == "approval"),
                    "{name}: only the account and approval windows close themselves"
                );
            }
            if p.starts_with("allow-account-") {
                assert_eq!(
                    windows,
                    ["account"],
                    "{name}: {p} outside the account window"
                );
            }
        }
    }
}

#[test]
fn no_window_or_webview_creation_rights() {
    for (name, cap) in capabilities() {
        for p in permissions(&cap) {
            assert!(
                !(p.starts_with("core:window") || p.starts_with("core:webview")),
                "{name}: {p} would let a page create or control windows"
            );
            assert!(p != "core:default", "{name}: core:default is too broad");
            for plugin in ["shell:", "fs:", "http:", "dialog:", "opener:", "process:"] {
                assert!(!p.starts_with(plugin), "{name}: {p}");
            }
        }
        if name == "approval.json" {
            assert!(
                permissions(&cap).iter().all(|p| !p.starts_with("core:")),
                "approval window gets no core permissions"
            );
        }
    }
}

#[test]
fn csp_is_strict_and_not_disabled() {
    let conf = json("tauri.conf.json");
    let sec = &conf["app"]["security"];
    let csp = sec["csp"].as_str().unwrap_or_else(|| panic!("CSP missing"));
    for must in [
        "default-src 'self'",
        "script-src 'self'",
        "object-src 'none'",
        "base-uri 'none'",
        "form-action 'none'",
        "frame-ancestors 'none'",
        "frame-src mailview://localhost http://mailview.localhost",
        "connect-src ipc: http://ipc.localhost",
    ] {
        assert!(csp.contains(must), "CSP lacks {must}");
    }
    for never in [
        "unsafe-eval",
        "unsafe-inline",
        "http:;",
        "https:",
        " *",
        "data: blob:",
    ] {
        assert!(!csp.contains(never), "CSP contains {never}");
    }
    assert!(sec.get("dangerousDisableAssetCspModification").is_none());
    assert!(sec.get("dangerousRemoteDomainIpcAccess").is_none());
    assert!(
        sec.get("pattern").is_none(),
        "no isolation pattern (ADR 0008)"
    );
    assert_eq!(sec["freezePrototype"], Value::Bool(true));
    assert_eq!(
        conf["app"]["windows"],
        Value::Array(vec![]),
        "windows are created in Rust"
    );
}

#[test]
fn devtools_and_extra_plugins_are_not_enabled() {
    let cargo = read("Cargo.toml");
    let tauri_line = cargo
        .lines()
        .find(|l| l.starts_with("tauri ="))
        .unwrap_or_else(|| panic!("tauri dependency"));
    assert!(!tauri_line.contains("devtools"), "{tauri_line}");
    for plugin in [
        "tauri-plugin-shell",
        "tauri-plugin-fs",
        "tauri-plugin-http",
        "tauri-plugin-dialog",
        "tauri-plugin-opener",
    ] {
        assert!(!cargo.contains(plugin), "{plugin}");
    }
    // `single-instance` is allowed since 2026-11-30 (GUI_DESIGN § 5.6), without the deep-link
    // feature: a second launch may only bring the window forward.
    let si = cargo
        .lines()
        .find(|l| l.starts_with("tauri-plugin-single-instance"))
        .unwrap_or_default();
    assert!(!si.contains("deep-link"), "{si}");
}

/// No window may get a plugin permission: plugins work from Rust only.
#[test]
fn no_window_has_plugin_permissions() {
    for e in std::fs::read_dir(root().join("capabilities")).unwrap_or_else(|e| panic!("{e}")) {
        let p = e.unwrap_or_else(|e| panic!("{e}")).path();
        let text = read(&p);
        for plugin in ["single-instance:", "opener:", "shell:", "notification:"] {
            assert!(!text.contains(plugin), "{}: {plugin}", p.display());
        }
    }
}

/// The e-mail frame must never be allowed to run script or share the app origin (GHSA-57fm-
/// 592m-34r7; measured in phase 0: Tauri's IPC objects appear in scripted frames on Windows).
/// Only the self-test's *control* frame may use `allow-scripts`.
#[test]
fn production_pages_never_relax_the_frame_sandbox() {
    for e in std::fs::read_dir(root().join("ui")).unwrap_or_else(|e| panic!("{e}")) {
        let p = e.unwrap_or_else(|e| panic!("{e}")).path();
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let text = read(&p);
        assert!(!text.contains("allow-same-origin"), "{name}");
        assert!(!text.contains("innerHTML"), "{name}: use textContent");
        assert!(
            !text.contains("srcdoc"),
            "{name}: e-mail goes through mailview, never srcdoc"
        );
        if !name.starts_with("selftest") {
            assert!(!text.contains("allow-scripts"), "{name}");
            assert!(!text.contains("<script>"), "{name}: inline script");
        }
    }
}
