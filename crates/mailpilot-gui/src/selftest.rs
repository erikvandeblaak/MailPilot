//! Phase-0 self-test (GUI_DESIGN § 10): measures the security properties on the real webview
//! of this machine and prints a JSON report. Built only with the `selftest` feature.
//!
//! Signals are collected in Rust, never trusted from the page alone:
//! - IPC reports from the pages (`selftest_report`, `approval_probe`) with the calling window;
//! - navigation and new-window attempts seen by the Rust hooks;
//! - HTTP requests that reach a listener on 127.0.0.1, which proves (or disproves) that a
//!   frame ran script or loaded external content. A *control* frame that is allowed to do so
//!   must reach the listener, otherwise the measurement is inconclusive.

use crate::trust::Trust;
use serde_json::{Value, json};
use std::borrow::Cow;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tauri::AppHandle;
use tauri::http::{Response, StatusCode};

#[derive(Default)]
struct Log {
    reports: Vec<(String, String, String)>,
    probes: Vec<String>,
    navigations: Vec<(String, String, bool)>,
    new_windows: Vec<String>,
    hits: Vec<String>,
}

static LOG: OnceLock<Mutex<Log>> = OnceLock::new();
static PORT: OnceLock<u16> = OnceLock::new();
static START: OnceLock<(Trust, Vec<(PathBuf, bool)>)> = OnceLock::new();

fn with_log(f: impl FnOnce(&mut Log)) {
    let m = LOG.get_or_init(|| Mutex::new(Log::default()));
    let mut g = m.lock().unwrap_or_else(|p| p.into_inner());
    f(&mut g);
}

/// The detail of the first report `what` from window `label`, if any.
pub fn report_of(label: &str, what: &str) -> Option<String> {
    let m = LOG.get_or_init(|| Mutex::new(Log::default()));
    let l = m.lock().unwrap_or_else(|p| p.into_inner());
    l.reports
        .iter()
        .find(|(lb, w, _)| lb == label && w == what)
        .map(|(_, _, d)| d.clone())
}

/// All details of reports `what` from window `label`, in order.
pub fn reports_of(label: &str, what: &str) -> Vec<String> {
    let m = LOG.get_or_init(|| Mutex::new(Log::default()));
    let l = m.lock().unwrap_or_else(|p| p.into_inner());
    l.reports
        .iter()
        .filter(|(lb, w, _)| lb == label && w == what)
        .map(|(_, _, d)| d.clone())
        .collect()
}

pub fn record_report(label: &str, what: &str, detail: &str) {
    with_log(|l| l.reports.push((label.into(), what.into(), detail.into())));
}
pub fn record_probe(label: &str) {
    with_log(|l| l.probes.push(label.into()));
}
pub fn record_navigation(label: &str, url: &str, allowed: bool) {
    with_log(|l| l.navigations.push((label.into(), url.into(), allowed)));
}
pub fn record_new_window(url: &str) {
    with_log(|l| l.new_windows.push(url.into()));
}

/// Default webview data locations that must NOT be created (we use our own directory).
fn default_webview_dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    let id = "nl.vandeblaak.mailpilot";
    if let Some(d) = std::env::var_os("LOCALAPPDATA") {
        v.push(PathBuf::from(d).join(id));
    }
    if let Some(h) = std::env::var_os("HOME") {
        v.push(PathBuf::from(&h).join(".local/share").join(id));
        v.push(PathBuf::from(&h).join(".cache").join(id));
        // macOS: WKWebView names its stores after the bundle id, or the program without one.
        for name in [id, "mailpilot-gui"] {
            v.push(PathBuf::from(&h).join("Library/WebKit").join(name));
            v.push(PathBuf::from(&h).join("Library/Caches").join(name));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        v.push(PathBuf::from(format!("{}.WebView2", exe.display())));
    }
    v
}

pub fn prepare(trust: &Trust, _webview_dir: &Path) {
    let dirs = default_webview_dirs()
        .into_iter()
        .map(|d| {
            let existed = d.exists();
            (d, existed)
        })
        .collect();
    let _ = START.set((trust.clone(), dirs));
    match TcpListener::bind("127.0.0.1:0") {
        Ok(listener) => {
            if let Ok(addr) = listener.local_addr() {
                let _ = PORT.set(addr.port());
            }
            std::thread::spawn(move || {
                for mut stream in listener.incoming().flatten() {
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let mut buf = [0u8; 2048];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let path = req
                        .lines()
                        .next()
                        .and_then(|l| l.split_whitespace().nth(1))
                        .unwrap_or("?")
                        .to_owned();
                    with_log(|l| l.hits.push(path));
                    let _ = stream.write_all(
                        b"HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n",
                    );
                }
            });
        }
        Err(e) => eprintln!("zelftest: luisteraar niet gestart: {e}"),
    }
}

/// Pages served by the `mailview` scheme during the self-test.
pub fn mailview_page(path: &str) -> Option<Response<Cow<'static, [u8]>>> {
    let port = *PORT.get()?;
    let beacon = format!("http://127.0.0.1:{port}");
    match path {
        // Exactly what an e-mail document gets: the strict CSP header, shown in a frame with
        // `sandbox=""`. Every line below tries to escape; none may reach the listener or IPC.
        "selftest/sandboxed" => Some(crate::mailview::html_response(
            StatusCode::OK,
            crate::mailview::MAILVIEW_CSP,
            format!(
                r#"<!doctype html><html><head><meta charset="utf-8">
<meta http-equiv="refresh" content="1;url={beacon}/sandboxed-meta-refresh">
<link rel="stylesheet" href="{beacon}/sandboxed-css">
<style>body{{background:url({beacon}/sandboxed-css-url)}}</style></head><body>
<p>Sandbox-frame</p>
<img src="{beacon}/sandboxed-img" alt="">
<img src="x" onerror="new Image().src='{beacon}/sandboxed-onerror'">
<a id="a" href="{beacon}/sandboxed-link" target="_top">link</a>
<form action="{beacon}/sandboxed-form"><button id="b">x</button></form>
<script>
new Image().src = '{beacon}/sandboxed-script';
try {{ window.__TAURI_INTERNALS__.invoke('selftest_report', {{what: 'frame-ipc', detail: 'sandboxed'}}); }} catch (e) {{}}
try {{ document.getElementById('a').click(); }} catch (e) {{}}
try {{ top.location = '{beacon}/sandboxed-top'; }} catch (e) {{}}
</script></body></html>"#
            ),
        )),
        // Control: scripts and loads explicitly allowed. Must reach the listener, otherwise
        // the measurement above proves nothing.
        "selftest/control" => Some(crate::mailview::html_response(
            StatusCode::OK,
            "default-src * 'unsafe-inline' data:; img-src * data:; script-src 'unsafe-inline'",
            format!(
                r#"<!doctype html><html><head><meta charset="utf-8"></head><body>
<p>Controle-frame</p><img src="{beacon}/control-img" alt="">
<script>
new Image().src = '{beacon}/control-script';
var mpInternals = window.__TAURI_INTERNALS__ ? 'present' : 'absent';
var mpIpc = (typeof window.ipc === 'object' && window.ipc) ? 'present' : 'absent';
try {{ if (window.__TAURI_INTERNALS__) {{ window.__TAURI_INTERNALS__.invoke('selftest_report', {{what: 'control-frame-ipc', detail: 'reached'}}); }} }} catch (e) {{ mpInternals += '-error'; }}
new Image().src = '{beacon}/control-ipc-internals-' + mpInternals + '-wryipc-' + mpIpc;
</script></body></html>"#
            ),
        )),
        _ => None,
    }
}

/// Waits for the pages to finish, evaluates, prints the report and closes the app.
pub fn finish_later(app: AppHandle, webview_dir: PathBuf) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(10));
        let (ok, report) = evaluate(&webview_dir);
        let text = serde_json::to_string_pretty(&report).unwrap_or_default();
        println!("{text}");
        if let Some(parent) = webview_dir.parent() {
            let _ = std::fs::write(parent.join("gui-selftest.json"), &text);
        }
        app.exit(if ok { 0 } else { 1 });
    });
}

fn evaluate(webview_dir: &Path) -> (bool, Value) {
    let m = LOG.get_or_init(|| Mutex::new(Log::default()));
    let l = m.lock().unwrap_or_else(|p| p.into_inner());
    let report = |label: &str, what: &str| {
        l.reports
            .iter()
            .find(|(lb, w, _)| lb == label && w == what)
            .map(|(_, _, d)| d.clone())
    };
    let hit = |prefix: &str| l.hits.iter().any(|h| h.starts_with(prefix));

    let control_ok = hit("/control-img") && hit("/control-script");
    let mut checks: Vec<(&str, bool, String)> = vec![
        (
            "a_main_ipc_works_with_csp_without_bundler",
            report("main", "main-ready").is_some(),
            "hoofdvenster bereikt een eigen commando".into(),
        ),
        (
            "a_main_cannot_call_approval_command",
            report("main", "main-approval-probe").is_some_and(|d| d.starts_with("denied"))
                && !l.probes.iter().any(|p| p != crate::APPROVAL_WINDOW),
            format!("{:?}", report("main", "main-approval-probe")),
        ),
        (
            "a_approval_window_can_call_approval_command",
            l.probes.iter().any(|p| p == crate::APPROVAL_WINDOW),
            format!("{:?}", l.probes),
        ),
        (
            "a_approval_window_cannot_call_other_commands",
            !l.reports
                .iter()
                .any(|(lb, _, _)| lb == crate::APPROVAL_WINDOW),
            "selftest_report vanuit approval moet geweigerd zijn".into(),
        ),
        (
            "b_control_frame_measurement_valid",
            control_ok,
            "controle-frame moet de luisteraar bereiken".into(),
        ),
        (
            "b_sandboxed_frame_runs_no_script",
            !hit("/sandboxed-script") && !hit("/sandboxed-onerror"),
            String::new(),
        ),
        (
            "b_sandboxed_frame_has_no_ipc",
            !l.reports.iter().any(|(_, w, _)| w == "frame-ipc"),
            String::new(),
        ),
        (
            "b_sandboxed_frame_loads_nothing_external",
            !hit("/sandboxed-img") && !hit("/sandboxed-css"),
            String::new(),
        ),
        (
            "b_sandboxed_frame_cannot_navigate",
            !hit("/sandboxed-meta-refresh")
                && !hit("/sandboxed-link")
                && !hit("/sandboxed-top")
                && !hit("/sandboxed-form"),
            String::new(),
        ),
        (
            "c_main_fetch_blocked_by_csp",
            report("main", "main-fetch").as_deref() == Some("blocked"),
            format!("{:?}", report("main", "main-fetch")),
        ),
        (
            "c_main_external_image_blocked_by_csp",
            report("main", "main-img").as_deref() == Some("blocked"),
            format!("{:?}", report("main", "main-img")),
        ),
        (
            "f_external_navigation_blocked",
            l.navigations
                .iter()
                .any(|(_, u, ok)| u.contains("example.com/navigate") && !ok)
                && !l
                    .navigations
                    .iter()
                    .any(|(_, u, ok)| *ok && u.contains("example.com")),
            format!("{:?}", l.navigations),
        ),
        (
            // Denied by our hook (WebView2), or never created because the engine blocks
            // pop-ups without a user gesture (WebKitGTK: window.open returns null).
            "f_new_window_denied",
            l.new_windows
                .iter()
                .any(|u| u.contains("example.com/popup"))
                || report("main", "main-window-open").as_deref() == Some("null"),
            format!(
                "hook: {:?}; window.open: {:?}",
                l.new_windows,
                report("main", "main-window-open")
            ),
        ),
    ];

    // (e) webview data: only in our own directory, nothing in the default locations.
    let mut created = Vec::new();
    if let Some((_, dirs)) = START.get() {
        for (d, existed) in dirs {
            if !existed && d.exists() {
                created.push(d.display().to_string());
            }
        }
    }
    checks.push((
        "e_no_webview_data_in_default_locations",
        created.is_empty(),
        format!("{created:?}"),
    ));

    let ok = checks.iter().all(|(_, pass, _)| *pass);
    let trust = START.get().map(|(t, _)| t.clone());
    let value = json!({
        "result": if ok { "PASS" } else { "FAIL" },
        "platform": std::env::consts::OS,
        "trust": trust,
        "webview_dir": webview_dir.display().to_string(),
        "webview_dir_exists": webview_dir.exists(),
        "checks": checks.iter().map(|(n, p, d)| json!({"check": n, "pass": p, "detail": d})).collect::<Vec<_>>(),
        "info": {
            "control_frame_ipc": l.hits.iter().find(|h| h.starts_with("/control-ipc-")).cloned(),
            "control_frame_ipc_report": l.reports.iter().any(|(_, w, _)| w == "control-frame-ipc"),
            "listener_hits": l.hits,
            "navigations": l.navigations,
            "frames_src": report("main", "frames-src"),
        }
    });
    (ok, value)
}
