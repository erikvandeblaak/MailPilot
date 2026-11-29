//! Sanitisation of untrusted text before it reaches a terminal or an AI client.
//!
//! E-mail content, headers and attachment names are attacker-controlled. Before display or
//! MCP output MailPilot removes:
//!
//! * ANSI/VT escape sequences (CSI, OSC — including OSC 52 clipboard writes and OSC 8
//!   hyperlinks —, DCS, SOS, PM, APC) in both 7-bit (`ESC [`) and 8-bit (`U+009B`) form;
//! * other C0 control characters except newline and tab, DEL, and C1 controls;
//! * Unicode bidirectional overrides/isolates (Trojan Source style spoofing);
//! * zero-width and invisible formatting characters.
//!
//! [`inspect`] reports what was found so callers can show a warning.

use serde::Serialize;

/// What [`sanitize`] removed. Used for security warnings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct TextFindings {
    pub escape_sequences: bool,
    pub control_chars: bool,
    pub bidi_controls: bool,
    pub invisible_chars: bool,
}

impl TextFindings {
    pub fn any(&self) -> bool {
        self.escape_sequences || self.control_chars || self.bidi_controls || self.invisible_chars
    }

    fn merge(&mut self, o: TextFindings) {
        self.escape_sequences |= o.escape_sequences;
        self.control_chars |= o.control_chars;
        self.bidi_controls |= o.bidi_controls;
        self.invisible_chars |= o.invisible_chars;
    }
}

/// Bidirectional formatting characters (Trojan-Source style reordering).
pub fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}' | '\u{061C}')
}

/// Invisible formatting / filler characters that render as nothing.
pub fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{200B}'..='\u{200D}'
            | '\u{2060}'..='\u{2064}'
            | '\u{206A}'..='\u{206F}'
            | '\u{FEFF}'
            | '\u{00AD}'
            | '\u{034F}'
            | '\u{115F}'
            | '\u{1160}'
            | '\u{17B4}'
            | '\u{17B5}'
            | '\u{180B}'..='\u{180F}'
            | '\u{3164}'
            | '\u{FFA0}'
            | '\u{FFF9}'..='\u{FFFB}'
            | '\u{1D173}'..='\u{1D17A}'
            | '\u{E0000}'..='\u{E007F}'
    )
}

/// True for characters that [`visible`] escapes: controls (except LF/TAB), bidi
/// formatting and invisible characters.
pub fn is_suspicious(c: char) -> bool {
    (c.is_control() && c != '\n' && c != '\t') || is_bidi_control(c) || is_invisible(c)
}

/// Render text for an **approval screen**: nothing is removed or interpreted. Every
/// control, bidi and invisible character is replaced by a visible marker such as `⟨ESC⟩`
/// or `⟨U+202E⟩`, so what the user approves is exactly what will be sent. `\r\n` is shown
/// as a newline; a lone `\r` as `⟨CR⟩`.
pub fn visible(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' if chars.peek() == Some(&'\n') => {}
            '\r' => out.push_str("⟨CR⟩"),
            '\u{1B}' => out.push_str("⟨ESC⟩"),
            c if is_suspicious(c) => out.push_str(&format!("⟨U+{:04X}⟩", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// Single-line variant of [`visible`]: newlines and tabs are shown as `⟨LF⟩` / `⟨TAB⟩`.
pub fn visible_line(s: &str) -> String {
    visible(s).replace('\n', "⟨LF⟩").replace('\t', "⟨TAB⟩")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Text,
    /// After ESC.
    Esc,
    /// Inside CSI: parameters until a final byte 0x40..=0x7E.
    Csi,
    /// Inside a string sequence (OSC/DCS/SOS/PM/APC) until BEL or ST.
    Str,
    /// Inside a string sequence, just saw ESC (possible ST = ESC \).
    StrEsc,
}

/// Sanitise multi-line text. Newlines and tabs are kept; `\r\n` becomes `\n`.
pub fn sanitize(s: &str) -> (String, TextFindings) {
    let mut out = String::with_capacity(s.len());
    let mut f = TextFindings::default();
    let mut st = State::Text;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match st {
            State::Text => match c {
                '\u{1B}' => {
                    f.escape_sequences = true;
                    st = State::Esc;
                }
                '\u{9B}' => {
                    f.escape_sequences = true;
                    st = State::Csi;
                }
                '\u{90}' | '\u{98}' | '\u{9D}' | '\u{9E}' | '\u{9F}' => {
                    f.escape_sequences = true;
                    st = State::Str;
                }
                '\n' | '\t' => out.push(c),
                '\r' => {
                    if chars.peek() != Some(&'\n') {
                        // A lone CR can overwrite the visible line in a terminal.
                        f.control_chars = true;
                        out.push('\n');
                    }
                }
                c if c.is_control() => f.control_chars = true,
                c if is_bidi_control(c) => f.bidi_controls = true,
                c if is_invisible(c) => f.invisible_chars = true,
                c => out.push(c),
            },
            State::Esc => {
                st = match c {
                    '[' => State::Csi,
                    ']' | 'P' | 'X' | '^' | '_' => State::Str,
                    // Two-character sequence (e.g. ESC c reset): drop both.
                    _ => State::Text,
                }
            }
            State::Csi => {
                if ('\u{40}'..='\u{7E}').contains(&c) {
                    st = State::Text;
                } else if !(('\u{20}'..='\u{3F}').contains(&c)) {
                    // Malformed: end the sequence, keep processing as text.
                    st = State::Text;
                    if c == '\u{1B}' {
                        st = State::Esc;
                    }
                }
            }
            State::Str => match c {
                '\u{07}' | '\u{9C}' => st = State::Text,
                '\u{1B}' => st = State::StrEsc,
                _ => {}
            },
            State::StrEsc => st = if c == '\\' { State::Text } else { State::Str },
        }
    }
    (out, f)
}

/// Sanitised multi-line text for display.
pub fn for_terminal(s: &str) -> String {
    sanitize(s).0
}

/// Sanitised single-line text (newlines/tabs become spaces), truncated to `max_chars`
/// characters with an ellipsis.
pub fn for_terminal_line(s: &str, max_chars: usize) -> String {
    let (clean, _) = sanitize(s);
    let mut out = String::with_capacity(clean.len().min(max_chars * 4));
    let mut n = 0;
    let mut last_space = false;
    for c in clean.chars() {
        let c = if c == '\n' || c == '\t' { ' ' } else { c };
        if c == ' ' && last_space {
            continue;
        }
        last_space = c == ' ';
        if n == max_chars {
            out.pop();
            out.push('…');
            return out;
        }
        out.push(c);
        n += 1;
    }
    out
}

/// Report what [`sanitize`] would remove, across several fields.
pub fn inspect<'a>(fields: impl IntoIterator<Item = &'a str>) -> TextFindings {
    let mut f = TextFindings::default();
    for s in fields {
        f.merge(sanitize(s).1);
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_csi_and_sgr() {
        let (s, f) = sanitize("\u{1b}[31mrood\u{1b}[0m normaal");
        assert_eq!(s, "rood normaal");
        assert!(f.escape_sequences);
    }

    #[test]
    fn strips_osc52_clipboard_and_osc8_links() {
        let (s, f) = sanitize(
            "a\u{1b}]52;c;ZWNobyBoYWNr\u{07}b\u{1b}]8;;https://evil\u{1b}\\link\u{1b}]8;;\u{1b}\\c",
        );
        assert_eq!(s, "ablinkc");
        assert!(f.escape_sequences);
    }

    #[test]
    fn strips_8bit_csi_and_osc() {
        let (s, _) = sanitize("x\u{9b}2Jy\u{9d}0;title\u{9c}z");
        assert_eq!(s, "xyz");
    }

    #[test]
    fn strips_bidi_and_invisible() {
        let (s, f) = sanitize("pay\u{202E}fdp.exe and z\u{200B}ero");
        assert_eq!(s, "payfdp.exe and zero");
        assert!(f.bidi_controls && f.invisible_chars);
    }

    #[test]
    fn keeps_dutch_text_newlines_and_tabs() {
        let t = "Geachte heer Ölçü,\n\tHartelijk dank — één vraag: café?";
        let (s, f) = sanitize(t);
        assert_eq!(s, t);
        assert!(!f.any());
    }

    #[test]
    fn lone_cr_becomes_newline() {
        let (s, f) = sanitize("veilig\rGEVAARLIJK\r\nok");
        assert_eq!(s, "veilig\nGEVAARLIJK\nok");
        assert!(f.control_chars);
    }

    #[test]
    fn single_line_truncates_and_collapses() {
        assert_eq!(for_terminal_line("a\n\n b", 10), "a b");
        assert_eq!(for_terminal_line("abcdefghij", 5), "abcd…");
        assert_eq!(for_terminal_line("abcde", 5), "abcde");
    }

    #[test]
    fn visible_hides_nothing() {
        let t = "1\u{1b}[000 000 euro\u{98}DRINGEND\u{202e}x\u{200b}y\r\nz\rw";
        let v = visible(t);
        assert_eq!(
            v,
            "1⟨ESC⟩[000 000 euro⟨U+0098⟩DRINGEND⟨U+202E⟩x⟨U+200B⟩y\nz⟨CR⟩w"
        );
        assert!(!v.chars().any(is_suspicious));
        assert_eq!(visible_line("a\nb\tc"), "a⟨LF⟩b⟨TAB⟩c");
        assert_eq!(visible("Ján — café"), "Ján — café");
    }

    #[test]
    fn unterminated_sequences_do_not_leak() {
        assert_eq!(for_terminal("ok\u{1b}]52;c;AAAA"), "ok");
        assert_eq!(for_terminal("ok\u{1b}["), "ok");
    }
}
