use std::fmt;
use std::io::{self, Write};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueShape { Empty, Bool, Integer, Url, Email, Path, Duration, Multiline, Opaque }

pub struct SecretValue(String);

impl SecretValue {
    pub fn new(raw: String) -> Self { Self(raw) }

    pub fn classify_shape(&self) -> ValueShape {
        let raw = self.0.as_str();
        if raw.is_empty() { return ValueShape::Empty; }
        if raw.contains('\n') || raw.contains('\r') { return ValueShape::Multiline; }
        let inner = strip_outer_quotes(raw);
        if inner.is_empty() { ValueShape::Empty }
        else if inner.eq_ignore_ascii_case("true") || inner.eq_ignore_ascii_case("false") { ValueShape::Bool }
        else if is_integer(inner) { ValueShape::Integer }
        else if is_url(inner) { ValueShape::Url }
        else if is_email(inner) { ValueShape::Email }
        else if is_duration(inner) { ValueShape::Duration }
        else if is_path(inner) { ValueShape::Path }
        else { ValueShape::Opaque }
    }

    pub fn write_raw<W: Write>(&self, w: &mut W) -> io::Result<()> { w.write_all(self.0.as_bytes()) }
}

impl fmt::Debug for SecretValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str("[REDACTED]") }
}

impl fmt::Display for SecretValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str("[REDACTED]") }
}

fn strip_outer_quotes(s: &str) -> &str {
    let b = s.as_bytes();
    if b.len() >= 2 && ((b[0] == b'"' && b[b.len() - 1] == b'"') || (b[0] == b'\'' && b[b.len() - 1] == b'\'') || (b[0] == b'`' && b[b.len() - 1] == b'`')) {
        &s[1..s.len() - 1]
    } else { s }
}

fn is_integer(s: &str) -> bool {
    let rest = s.strip_prefix(['+', '-']).unwrap_or(s);
    !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit())
}

fn is_url(s: &str) -> bool {
    let Some((scheme, rest)) = s.split_once("://") else { return false; };
    let mut b = scheme.bytes();
    !rest.is_empty()
        && b.next().is_some_and(|c| c.is_ascii_alphabetic())
        && b.all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'-' | b'.'))
}

fn is_email(s: &str) -> bool {
    if s.contains(char::is_whitespace) || s.contains("://") { return false; }
    let Some((local, domain)) = s.split_once('@') else { return false; };
    !local.is_empty() && !domain.is_empty() && !domain.contains('@') && domain.contains('.') && domain.split('.').all(|l| !l.is_empty())
}

fn is_duration(s: &str) -> bool {
    ["ns", "us", "ms", "sec", "min", "hr", "s", "m", "h", "d"].iter().any(|suf| {
        s.strip_suffix(suf).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    })
}

fn is_path(s: &str) -> bool {
    !s.contains(char::is_whitespace) && (s.starts_with('/') || s.starts_with("./") || s.starts_with("../") || s.starts_with("~/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_and_display_redact_secret_value() {
        let sv = SecretValue::new("super_secret_token_123".to_string());
        let dbg = format!("{sv:?}");
        let disp = format!("{sv}");
        assert_eq!(dbg, "[REDACTED]");
        assert_eq!(disp, "[REDACTED]");
        assert!(!dbg.contains("super_secret"));
        assert!(!disp.contains("super_secret"));
    }

    #[test]
    fn classifies_all_nine_value_shapes() {
        let cases = [
            ("", ValueShape::Empty),
            ("\"\"", ValueShape::Empty),
            ("''", ValueShape::Empty),
            ("true", ValueShape::Bool),
            ("'FALSE'", ValueShape::Bool),
            ("42", ValueShape::Integer),
            ("-10", ValueShape::Integer),
            ("https://example.com/api", ValueShape::Url),
            ("postgres://u:p@host:5432/db", ValueShape::Url),
            ("ops@example.com", ValueShape::Email),
            ("/var/run/app.sock", ValueShape::Path),
            ("./config.toml", ValueShape::Path),
            ("30s", ValueShape::Duration),
            ("250ms", ValueShape::Duration),
            ("\"line1\nline2\"", ValueShape::Multiline),
            ("sk_live_opaque_123", ValueShape::Opaque),
        ];
        for (raw, expected) in cases {
            assert_eq!(SecretValue::new(raw.to_string()).classify_shape(), expected, "failed for {raw:?}");
        }
    }
}
