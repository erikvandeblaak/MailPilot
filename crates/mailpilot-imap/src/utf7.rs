//! IMAP modified UTF-7 mailbox names (RFC 3501 §5.1.3).
//!
//! MailPilot keeps the server's raw (encoded) name as the folder id and decodes it only for
//! display, so a round-trip encoding mismatch can never select the wrong mailbox.

use base64::Engine;
use base64::engine::general_purpose::STANDARD_NO_PAD;

/// Decode a modified UTF-7 name. Invalid sequences are kept verbatim.
pub fn decode(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut rest = name;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('-') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let chunk = &after[..end];
        if chunk.is_empty() {
            out.push('&');
        } else {
            let b64 = chunk.replace(',', "/");
            match STANDARD_NO_PAD.decode(b64.as_bytes()) {
                Ok(bytes) if bytes.len() % 2 == 0 => {
                    let units: Vec<u16> = bytes
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|c| u16::from_be_bytes(*c))
                        .collect();
                    match String::from_utf16(&units) {
                        Ok(s) => out.push_str(&s),
                        Err(_) => out.push_str(&rest[start..start + 2 + end]),
                    }
                }
                _ => out.push_str(&rest[start..start + 2 + end]),
            }
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Encode a Unicode name to modified UTF-7.
pub fn encode(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut buf: Vec<u16> = Vec::new();
    let flush = |buf: &mut Vec<u16>, out: &mut String| {
        if buf.is_empty() {
            return;
        }
        let bytes: Vec<u8> = buf.iter().flat_map(|u| u.to_be_bytes()).collect();
        out.push('&');
        out.push_str(&STANDARD_NO_PAD.encode(bytes).replace('/', ","));
        out.push('-');
        buf.clear();
    };
    for c in name.chars() {
        if ('\u{20}'..='\u{7e}').contains(&c) {
            flush(&mut buf, &mut out);
            if c == '&' {
                out.push_str("&-");
            } else {
                out.push(c);
            }
        } else {
            let mut tmp = [0u16; 2];
            buf.extend_from_slice(c.encode_utf16(&mut tmp));
        }
    }
    flush(&mut buf, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc_examples() {
        assert_eq!(
            decode("~peter/mail/&U,BTFw-/&ZeVnLIqe-"),
            "~peter/mail/台北/日本語"
        );
        assert_eq!(
            encode("~peter/mail/台北/日本語"),
            "~peter/mail/&U,BTFw-/&ZeVnLIqe-"
        );
        assert_eq!(decode("Tom &- Jerry"), "Tom & Jerry");
        assert_eq!(encode("Tom & Jerry"), "Tom &- Jerry");
    }

    #[test]
    fn dutch_and_roundtrip() {
        for s in [
            "Verzonden items",
            "Ongewenste e-mail",
            "Facturen ü 2026",
            "Één/twee",
            "😀 emoji",
        ] {
            assert_eq!(decode(&encode(s)), s);
        }
    }

    #[test]
    fn invalid_is_kept() {
        assert_eq!(decode("&%%%-x"), "&%%%-x");
        assert_eq!(decode("open&abc"), "open&abc");
    }
}
