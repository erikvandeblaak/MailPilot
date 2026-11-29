//! Navigation lock (GUI_DESIGN § 5.4): a window may only show the app's own pages and the
//! app's own `mailview` documents.
//!
//! On Linux (WebKitGTK) the hook also fires for iframe navigations, so the `mailview` origin
//! must be allowed for the e-mail frame to load at all. That is safe: every `mailview`
//! response carries a `sandbox` CSP header (no script, no forms, unique origin), so even a
//! top-level `mailview` page cannot run code or reach IPC.

use tauri::Url;

/// True for the app's own origins: `tauri://localhost` / `mailview://localhost` (Linux) or
/// `http://tauri.localhost` / `http://mailview.localhost` (Windows, `use_https_scheme` off).
/// Everything else is refused.
pub fn allowed(url: &Url) -> bool {
    let host = url.host_str().unwrap_or_default();
    match url.scheme() {
        "tauri" | "mailview" => host == "localhost" && url.port().is_none(),
        "http" => {
            (host == "tauri.localhost" || host == "mailview.localhost") && url.port().is_none()
        }
        _ => false,
    }
}

/// True only for the app's own pages (`tauri://localhost` or `http://tauri.localhost`), not
/// for `mailview` documents: IPC is accepted from these pages only.
pub fn is_app_page(url: &Url) -> bool {
    let host = url.host_str().unwrap_or_default();
    url.port().is_none()
        && match url.scheme() {
            "tauri" => host == "localhost",
            "http" => host == "tauri.localhost",
            _ => false,
        }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> Url {
        Url::parse(s).unwrap_or_else(|e| panic!("{s}: {e}"))
    }

    #[test]
    fn own_origins_are_allowed() {
        assert!(allowed(&u("tauri://localhost/index.html")));
        assert!(allowed(&u("http://tauri.localhost/index.html")));
        assert!(allowed(&u("mailview://localhost/selftest%2Fsandboxed")));
        assert!(allowed(&u(
            "http://mailview.localhost/selftest%2Fsandboxed"
        )));
    }

    #[test]
    fn only_app_pages_may_use_ipc() {
        assert!(is_app_page(&u("tauri://localhost/index.html")));
        assert!(is_app_page(&u("http://tauri.localhost/index.html")));
        for s in [
            "mailview://localhost/x",
            "http://mailview.localhost/x",
            "https://tauri.localhost/",
            "http://tauri.localhost:1/",
            "https://example.com/",
        ] {
            assert!(!is_app_page(&u(s)), "{s}");
        }
    }

    #[test]
    fn everything_else_is_refused() {
        for s in [
            "https://example.com/",
            "http://example.com/",
            "https://tauri.localhost/",
            "http://tauri.localhost:8080/",
            "http://tauri.localhost.example.com/",
            "tauri://evil/",
            "mailview://evil/x",
            "http://mailview.localhost.example.com/x",
            "http://mailview.localhost:9000/x",
            "file:///C:/Windows/win.ini",
            "data:text/html,<script>1</script>",
            "javascript:alert(1)",
            "about:blank",
        ] {
            assert!(!allowed(&u(s)), "{s}");
        }
    }
}
