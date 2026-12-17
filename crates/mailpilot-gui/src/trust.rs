//! Decides once, at startup and before any webview exists, whether this process may act as
//! the trusted interface (`Interface::Gui`) or runs limited (`Interface::GuiUntrusted`).
//! GUI_DESIGN § 5.2. Defence in depth, not a boundary (§ 5.9).

use serde::Serialize;

/// Where the user starts the app themselves, for messages.
pub(crate) const START_MENU: &str = if cfg!(target_os = "macos") {
    "de map Programma's"
} else {
    "het Startmenu"
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Trust {
    /// True only when no check below found anything.
    pub trusted: bool,
    /// Dutch explanation for the red banner when limited.
    pub reason: Option<String>,
}

impl Trust {
    pub fn evaluate() -> Self {
        Self::from_findings(
            mailpilot_app::environment::agent_environment(),
            mailpilot_app::environment::webview_control_environment(),
            webview2_policy(),
        )
    }

    /// Pure decision over the three findings (testable).
    pub fn from_findings(
        agent: Option<String>,
        webview_env: Option<String>,
        policy: Option<String>,
    ) -> Self {
        let reason = if let Some(v) = agent {
            Some(format!(
                "Beperkte modus: gestart vanuit een AI-agent (omgevingsvariabele {v}). \
                 Goedkeuren en instellingen wijzigen zijn uitgeschakeld."
            ))
        } else if let Some(v) = webview_env {
            Some(format!(
                "Beperkte modus: de omgevingsvariabele {v} maakt het venster van buitenaf \
                 bestuurbaar. Start MailPilot via {START_MENU}."
            ))
        } else {
            policy.map(|p| {
                format!(
                    "Beperkte modus: het WebView2-beleid {p} is ingesteld en kan het venster van \
                     buitenaf bestuurbaar maken."
                )
            })
        };
        Self {
            trusted: reason.is_none(),
            reason,
        }
    }
}

/// WebView2 policies in the registry. Any value or sub-key under the WebView2 policy key
/// (HKCU or HKLM) counts: besides the browser folder, arguments and data folder, the loader
/// also reads release-channel settings that can select a different runtime. Only
/// *detectable*: a process of the same user can set them after this check (GUI_DESIGN § 5.2).
#[cfg(windows)]
pub(crate) fn webview2_policy() -> Option<String> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    const BASE: &str = r"Software\Policies\Microsoft\Edge\WebView2";
    for (hive_name, hive) in [("HKCU", HKEY_CURRENT_USER), ("HKLM", HKEY_LOCAL_MACHINE)] {
        if let Ok(key) = RegKey::predef(hive).open_subkey(BASE) {
            let has_values = key.enum_values().next().is_some();
            let sub = key.enum_keys().flatten().next();
            if has_values || sub.is_some() {
                return Some(match sub {
                    Some(k) => format!(r"{hive_name}\{BASE}\{k}"),
                    None => format!(r"{hive_name}\{BASE}"),
                });
            }
        }
    }
    None
}

#[cfg(not(windows))]
pub(crate) fn webview2_policy() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_environment_is_trusted() {
        let t = Trust::from_findings(None, None, None);
        assert!(t.trusted);
        assert_eq!(t.reason, None);
    }

    #[test]
    fn each_finding_makes_the_app_limited_with_a_reason() {
        for t in [
            Trust::from_findings(Some("CLAUDECODE".into()), None, None),
            Trust::from_findings(
                None,
                Some("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS".into()),
                None,
            ),
            Trust::from_findings(None, None, Some(r"HKCU\x".into())),
        ] {
            assert!(!t.trusted);
            assert!(
                t.reason
                    .as_deref()
                    .is_some_and(|r| r.starts_with("Beperkte modus"))
            );
        }
    }

    #[test]
    fn agent_reason_names_the_variable() {
        let t = Trust::from_findings(Some("CLAUDECODE".into()), Some("GTK_MODULES".into()), None);
        assert!(
            t.reason
                .as_deref()
                .is_some_and(|r| r.contains("CLAUDECODE"))
        );
    }
}
