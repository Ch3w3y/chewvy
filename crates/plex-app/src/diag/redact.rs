//! The last line of defence between a log record and the log file.
//!
//! Tokens are kept out of log records by construction (`plex_core::secret`,
//! header-only tokens, `plex_core::log::scrub`). A file on disk outlives the
//! terminal, gets attached to bug reports and is read by other programs, so
//! every line written to it also passes through [`redact`]: whatever value
//! follows a credential-looking key is replaced with
//! [`plex_core::secret::REDACTED`], and so is the user-info part of a URL.
//! It is a backstop, not the guarantee: it cannot know a bare token that is
//! printed without a key in front of it.

use plex_core::secret::REDACTED;

/// Keys whose value is a credential, compared without regard to case. A key
/// only counts when an `=` or `:` follows it (optionally quoted), so prose such
/// as "the token store could not be opened" is left alone.
const SECRET_KEYS: &[&str] = &[
    "x-plex-token",
    "x-emby-token",
    "x-mediabrowser-token",
    "x-emby-authorization",
    "access_token",
    "accesstoken",
    "authtoken",
    "auth_token",
    "api_key",
    "apikey",
    "api-key",
    "authorization",
    "password",
    "passwd",
    "secret",
    "token",
];

/// Authorization schemes that sit between a key and its credential.
const SCHEMES: &[&str] = &["bearer ", "basic ", "mediabrowser ", "emby "];

/// Replace credentials in `line` with [`REDACTED`].
#[must_use]
pub fn redact(line: &str) -> String {
    redact_userinfo(&redact_keyed(line))
}

/// `key=value`, `key: value`, `"key":"value"` and `Key="value"` forms.
fn redact_keyed(line: &str) -> String {
    let lower = line.to_ascii_lowercase();
    let mut out = String::with_capacity(line.len());
    let mut copied = 0_usize;
    let mut at = 0_usize;
    while at < line.len() {
        let Some((key_end, value_start, value_end)) = keyed_value(&lower, at) else {
            at = next_boundary(line, at);
            continue;
        };
        if value_end > value_start {
            out.push_str(line.get(copied..value_start).unwrap_or_default());
            out.push_str(REDACTED);
            copied = value_end;
            at = value_end;
        } else {
            at = key_end;
        }
    }
    out.push_str(line.get(copied..).unwrap_or_default());
    out
}

/// When a secret key starts at byte `at` of `line`: where the key ends and
/// the byte range of its value.
fn keyed_value(lower: &str, at: usize) -> Option<(usize, usize, usize)> {
    let rest = lower.get(at..)?;
    // A key glued to a longer word ("mytoken=") is still a key; one in the
    // middle of an identifier on its left ("tokenizer") is not, which the
    // separator check below decides.
    let key = SECRET_KEYS.iter().find(|key| rest.starts_with(**key))?;
    let key_end = at + key.len();
    let bytes = lower.as_bytes();
    let mut i = key_end;
    // An optional closing quote of a JSON key, then spaces.
    if matches!(bytes.get(i), Some(b'"' | b'\'')) {
        i += 1;
    }
    while bytes.get(i) == Some(&b' ') {
        i += 1;
    }
    if !matches!(bytes.get(i), Some(b'=' | b':')) {
        return None;
    }
    i += 1;
    while bytes.get(i) == Some(&b' ') {
        i += 1;
    }
    let quote = match bytes.get(i) {
        Some(q @ (b'"' | b'\'')) => {
            i += 1;
            Some(*q)
        }
        _ => None,
    };
    if let Some(scheme) = SCHEMES.iter().find(|scheme| {
        lower
            .get(i..)
            .is_some_and(|tail| tail.starts_with(**scheme))
    }) {
        i += scheme.len();
    }
    let start = i;
    while let Some(byte) = bytes.get(i) {
        let ends = match quote {
            Some(q) => *byte == q,
            None => matches!(
                byte,
                b'&' | b' ' | b',' | b';' | b'"' | b'\'' | b')' | b']' | b'}' | b'\n' | b'\t'
            ),
        };
        if ends {
            break;
        }
        i += 1;
    }
    Some((key_end, start, i))
}

/// The byte index of the character after the one at `at`.
fn next_boundary(line: &str, at: usize) -> usize {
    line.get(at..)
        .and_then(|rest| rest.chars().next())
        .map_or(line.len(), |c| at + c.len_utf8())
}

/// `scheme://user:pass@host` loses its `user:pass`.
fn redact_userinfo(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(found) = rest.find("://") {
        let (head, tail) = rest.split_at(found + 3);
        out.push_str(head);
        let authority_end = tail
            .find(|c: char| matches!(c, '/' | '?' | '#') || c.is_whitespace())
            .unwrap_or(tail.len());
        let authority = tail.get(..authority_end).unwrap_or_default();
        match authority.rfind('@') {
            Some(at) => {
                out.push_str(REDACTED);
                out.push_str(authority.get(at..).unwrap_or_default());
            }
            None => out.push_str(authority),
        }
        rest = tail.get(authority_end..).unwrap_or_default();
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "zQ9xSECRETt0ken";

    #[test]
    fn query_and_header_forms_lose_their_value() {
        for line in [
            format!("GET https://pms:32400/library?X-Plex-Token={TOKEN}&a=1"),
            format!("header X-Plex-Token: {TOKEN}"),
            format!(r#"{{"authToken":"{TOKEN}","name":"x"}}"#),
            format!(r#"MediaBrowser Client="Chewvy", Token="{TOKEN}""#),
            format!("Authorization: Bearer {TOKEN}"),
            format!("api_key={TOKEN}"),
            format!("password = '{TOKEN}'"),
        ] {
            let out = redact(&line);
            assert!(!out.contains(TOKEN), "{line} -> {out}");
            assert!(out.contains(REDACTED), "{line} -> {out}");
        }
    }

    #[test]
    fn the_rest_of_the_line_is_kept() {
        let out = redact(&format!("a=1&X-Plex-Token={TOKEN}&b=2"));
        assert_eq!(out, format!("a=1&X-Plex-Token={REDACTED}&b=2"));
    }

    #[test]
    fn prose_about_tokens_is_left_alone() {
        let line = "the token store could not be opened; tokenizer ok";
        assert_eq!(redact(line), line);
    }

    #[test]
    fn url_user_info_is_removed() {
        let out = redact(&format!("open https://me:{TOKEN}@example.org/a?b"));
        assert_eq!(out, format!("open https://{REDACTED}@example.org/a?b"));
        let plain = "open https://example.org/a@b";
        assert_eq!(redact(plain), plain);
    }

    #[test]
    fn non_ascii_text_survives() {
        let line = format!("„Film“ ö token={TOKEN} — ok");
        let out = redact(&line);
        assert_eq!(out, format!("„Film“ ö token={REDACTED} — ok"));
    }
}
