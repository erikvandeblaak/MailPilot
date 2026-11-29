//! The `mailview` URI scheme (GUI_DESIGN § 5.3): e-mail HTML is never placed in the app page;
//! Rust serves it as a separate document with its own, strict Content-Security-Policy
//! *header*, shown in `<iframe sandbox>` without `allow-scripts` / `allow-same-origin`.
//!
//! Phase 0 only serves the self-test pages; the sanitised message view arrives in phase 3.

use std::borrow::Cow;
use tauri::http::{Request, Response, StatusCode, header};

/// CSP for every e-mail document: sandboxed (unique origin, no scripts, no forms, no
/// popups, no top navigation), nothing may load except inline images and inline styles.
pub const MAILVIEW_CSP: &str = "sandbox; default-src 'none'; img-src data:; style-src 'unsafe-inline'; frame-ancestors 'self' tauri://localhost http://tauri.localhost";

pub fn handle(request: &Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let path = decode_path(request.uri().path());
    #[cfg(feature = "selftest")]
    if let Some(page) = crate::selftest::mailview_page(&path) {
        return page;
    }
    let _ = path;
    html_response(
        StatusCode::NOT_FOUND,
        MAILVIEW_CSP,
        "<!doctype html><meta charset=utf-8><p>Niet beschikbaar.</p>".to_owned(),
    )
}

/// Paths arrive percent-encoded (`convertFileSrc` encodes the whole path). Only `%2F`/`%2f`
/// is decoded; anything else stays as is, so no other character can be smuggled in.
pub fn decode_path(raw: &str) -> String {
    raw.trim_start_matches('/')
        .replace("%2F", "/")
        .replace("%2f", "/")
}

pub fn html_response(status: StatusCode, csp: &str, body: String) -> Response<Cow<'static, [u8]>> {
    let mut r = Response::new(Cow::Owned(body.into_bytes()));
    *r.status_mut() = status;
    let h = r.headers_mut();
    let pairs: [(header::HeaderName, &str); 5] = [
        (header::CONTENT_TYPE, "text/html; charset=utf-8"),
        (header::CONTENT_SECURITY_POLICY, csp),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::CACHE_CONTROL, "no-store"),
    ];
    for (k, v) in pairs {
        if let Ok(v) = header::HeaderValue::from_str(v) {
            h.insert(k, v);
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csp_is_sandboxed_and_loads_nothing_external() {
        assert!(MAILVIEW_CSP.starts_with("sandbox;"));
        assert!(MAILVIEW_CSP.contains("default-src 'none'"));
        assert!(MAILVIEW_CSP.contains("img-src data:;"));
        assert!(!MAILVIEW_CSP.contains("script-src"));
        assert!(!MAILVIEW_CSP.contains("allow-scripts"));
        assert!(!MAILVIEW_CSP.contains("http:") || MAILVIEW_CSP.contains("frame-ancestors"));
    }

    #[test]
    fn path_decoding_only_touches_slashes() {
        assert_eq!(decode_path("/selftest%2Fsandboxed"), "selftest/sandboxed");
        assert_eq!(decode_path("/a%2fb"), "a/b");
        assert_eq!(decode_path("/a%3Cb"), "a%3Cb");
    }

    #[test]
    fn responses_carry_the_security_headers() {
        let r = html_response(StatusCode::OK, MAILVIEW_CSP, "<p>x</p>".into());
        let h = r.headers();
        assert_eq!(
            h.get(header::CONTENT_SECURITY_POLICY)
                .and_then(|v| v.to_str().ok()),
            Some(MAILVIEW_CSP)
        );
        assert_eq!(
            h.get(header::X_CONTENT_TYPE_OPTIONS)
                .and_then(|v| v.to_str().ok()),
            Some("nosniff")
        );
    }

    #[test]
    fn unknown_paths_are_not_found() {
        let req = Request::builder()
            .uri("mailview://localhost/whatever")
            .body(Vec::new())
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(handle(&req).status(), StatusCode::NOT_FOUND);
    }
}
