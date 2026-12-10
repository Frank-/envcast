use std::fmt;

use crate::secret::SecretValue;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Eol { Lf, Crlf }

impl Eol {
    pub fn as_bytes(self) -> &'static [u8] {
        match self { Eol::Lf => b"\n", Eol::Crlf => b"\r\n" }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileRole { Template, Target }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseErrorKind { InvalidUtf8, UnterminatedQuote, TrailingGarbage, InvalidKey, MissingEquals }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseError { pub file_role: FileRole, pub line_no: usize, pub kind: ParseErrorKind }

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let role = match self.file_role { FileRole::Template => "template", FileRole::Target => "target" };
        let msg = match self.kind {
            ParseErrorKind::InvalidUtf8 => "invalid UTF-8",
            ParseErrorKind::UnterminatedQuote => "unterminated quoted value",
            ParseErrorKind::TrailingGarbage => "unexpected characters after closing quote",
            ParseErrorKind::InvalidKey => "invalid key identifier",
            ParseErrorKind::MissingEquals => "missing '=' in assignment",
        };
        write!(f, "parse error in {role} at line {}: {msg}", self.line_no)
    }
}

impl std::error::Error for ParseError {}

#[derive(Debug)]
pub struct CommentedAssignment { pub raw_line: String, pub key: String, pub has_export: bool, pub line_no: usize }

#[derive(Debug)]
pub struct Assignment {
    pub leading_ws: String,
    pub has_export: bool,
    pub export_ws: String,
    pub key: String,
    pub sep: String,
    pub raw_value: SecretValue,
    pub is_empty: bool,
    pub inline_comment: Option<String>,
    pub line_no: usize,
}

#[derive(Debug)]
pub enum Node { BlankLine, Comment(String), CommentedAssignment(CommentedAssignment), Assignment(Assignment) }

#[derive(Debug)]
pub struct Document {
    pub has_bom: bool,
    pub eol: Eol,
    pub detected_eol: Option<Eol>,
    pub trailing_newline: bool,
    pub is_empty: bool,
    pub nodes: Vec<Node>,
}

pub fn is_valid_key(s: &str) -> bool {
    let mut b = s.bytes();
    b.next().is_some_and(|f| f.is_ascii_alphabetic() || f == b'_')
        && b.all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

pub fn parse(raw: &[u8], role: FileRole) -> Result<Document, ParseError> {
    let (has_bom, body) = raw.strip_prefix(b"\xEF\xBB\xBF").map_or((false, raw), |r| (true, r));
    let text = std::str::from_utf8(body).map_err(|e| ParseError {
        file_role: role,
        line_no: body[..e.valid_up_to()].iter().filter(|&&b| b == b'\n').count() + 1,
        kind: ParseErrorKind::InvalidUtf8,
    })?;
    if text.is_empty() {
        return Ok(Document { has_bom, eol: Eol::Lf, detected_eol: None, trailing_newline: false, is_empty: true, nodes: Vec::new() });
    }

    let bytes = text.as_bytes();
    let trailing_newline = bytes.ends_with(b"\n");
    let detected_eol = bytes.iter().position(|&b| b == b'\n').map(|i| {
        if i > 0 && bytes[i - 1] == b'\r' { Eol::Crlf } else { Eol::Lf }
    });
    let eol = detected_eol.unwrap_or(Eol::Lf);
    let (mut nodes, mut pos, mut line_no) = (Vec::new(), 0usize, 1usize);

    while pos < bytes.len() {
        let (start_line, line_start) = (line_no, pos);
        let ws_end = skip_ws(bytes, pos);
        if is_eol_or_eof(bytes, ws_end) {
            nodes.push(Node::BlankLine);
            (pos, line_no) = advance_eol(bytes, ws_end, line_no);
            continue;
        }
        if bytes[ws_end] == b'#' {
            let line_end = find_eol(bytes, ws_end);
            let raw_line = &text[line_start..line_end];
            if let Some((has_export, key)) = parse_commented_assignment(raw_line) {
                nodes.push(Node::CommentedAssignment(CommentedAssignment {
                    raw_line: raw_line.to_string(), key: key.to_string(), has_export, line_no: start_line,
                }));
            } else {
                nodes.push(Node::Comment(raw_line.to_string()));
            }
            (pos, line_no) = advance_eol(bytes, line_end, line_no);
            continue;
        }

        let leading_ws = text[line_start..ws_end].to_string();
        let (has_export, export_ws, key_start) = detect_export(text, ws_end);
        let line_end = find_eol(bytes, key_start);
        let eq_pos = bytes[key_start..line_end].iter().position(|&b| b == b'=')
            .map(|r| key_start + r)
            .ok_or(ParseError { file_role: role, line_no: start_line, kind: ParseErrorKind::MissingEquals })?;

        let key_end = rtrim_ws(bytes, key_start, eq_pos);
        let key_slice = &text[key_start..key_end];
        if !is_valid_key(key_slice) {
            return Err(ParseError { file_role: role, line_no: start_line, kind: ParseErrorKind::InvalidKey });
        }

        let after_ws = skip_ws(bytes, eq_pos + 1);
        if is_eol_or_eof(bytes, after_ws) || (bytes[after_ws] == b'#' && after_ws > eq_pos + 1) {
            let inline_comment = (!is_eol_or_eof(bytes, after_ws)).then(|| text[eq_pos + 1..line_end].to_string());
            nodes.push(Node::Assignment(Assignment {
                leading_ws, has_export, export_ws, key: key_slice.to_string(),
                sep: text[key_end..=eq_pos].to_string(), raw_value: SecretValue::new(String::new()),
                is_empty: true, inline_comment, line_no: start_line,
            }));
            (pos, line_no) = advance_eol(bytes, line_end, line_no);
            continue;
        }

        let sep = text[key_end..after_ws].to_string();
        let val_start = after_ws;
        let quote = bytes[val_start];
        let (raw_val, inline_comment, end_after_val) = if matches!(quote, b'\'' | b'`' | b'"') {
            let mut i = val_start + 1;
            let mut closed = None;
            while i < bytes.len() {
                if bytes[i] == b'\\' && quote == b'"' {
                    i += 1;
                    if i >= bytes.len() { break; }
                    if bytes[i] == b'\n' { line_no += 1; }
                    i += 1;
                    continue;
                }
                if bytes[i] == quote { closed = Some(i); break; }
                if bytes[i] == b'\n' { line_no += 1; }
                i += 1;
            }
            let q_end = closed.ok_or(ParseError { file_role: role, line_no: start_line, kind: ParseErrorKind::UnterminatedQuote })?;
            let tail_eol = find_eol(bytes, q_end + 1);
            let after_tail = skip_ws(bytes, q_end + 1);
            let cmt = if after_tail < tail_eol {
                if bytes[after_tail] != b'#' {
                    return Err(ParseError { file_role: role, line_no: start_line, kind: ParseErrorKind::TrailingGarbage });
                }
                Some(text[q_end + 1..tail_eol].to_string())
            } else {
                None
            };
            (text[val_start..=q_end].to_string(), cmt, tail_eol)
        } else {
            let comment_hash = (val_start + 1..line_end).find(|&i| bytes[i] == b'#' && matches!(bytes[i - 1], b' ' | b'\t'));
            let (val_end, cmt) = if let Some(h) = comment_hash {
                let ws_start = rtrim_ws(bytes, val_start, h);
                (ws_start, Some(text[ws_start..line_end].to_string()))
            } else {
                (rtrim_ws(bytes, val_start, line_end), None)
            };
            (text[val_start..val_end].to_string(), cmt, line_end)
        };

        let is_empty = raw_val.is_empty();
        (pos, line_no) = advance_eol(bytes, end_after_val, line_no);
        nodes.push(Node::Assignment(Assignment {
            leading_ws, has_export, export_ws, key: key_slice.to_string(), sep,
            raw_value: SecretValue::new(raw_val), is_empty, inline_comment, line_no: start_line,
        }));
    }

    Ok(Document { has_bom, eol, detected_eol, trailing_newline, is_empty: false, nodes })
}

fn skip_ws(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && matches!(bytes[i], b' ' | b'\t') { i += 1; }
    i
}

fn rtrim_ws(bytes: &[u8], min: usize, mut i: usize) -> usize {
    while i > min && matches!(bytes[i - 1], b' ' | b'\t') { i -= 1; }
    i
}

fn is_eol_or_eof(bytes: &[u8], i: usize) -> bool {
    i >= bytes.len() || bytes[i] == b'\n' || (bytes[i] == b'\r' && bytes.get(i + 1) == Some(&b'\n'))
}

fn find_eol(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && !is_eol_or_eof(bytes, i) { i += 1; }
    i
}

fn advance_eol(bytes: &[u8], i: usize, line_no: usize) -> (usize, usize) {
    if i >= bytes.len() { (i, line_no) }
    else if bytes[i] == b'\r' && bytes.get(i + 1) == Some(&b'\n') { (i + 2, line_no + 1) }
    else if bytes[i] == b'\n' { (i + 1, line_no + 1) }
    else { (i, line_no) }
}

fn detect_export(text: &str, start: usize) -> (bool, String, usize) {
    let bytes = text.as_bytes();
    if bytes[start..].starts_with(b"export") {
        let after_kw = start + 6;
        let ws_end = skip_ws(bytes, after_kw);
        if ws_end > after_kw && ws_end < bytes.len() && bytes[ws_end] != b'=' && !is_eol_or_eof(bytes, ws_end) {
            return (true, text[after_kw..ws_end].to_string(), ws_end);
        }
    }
    (false, String::new(), start)
}

fn parse_commented_assignment(raw_line: &str) -> Option<(bool, &str)> {
    let bytes = raw_line.as_bytes();
    let i = skip_ws(bytes, 0);
    if bytes.get(i) != Some(&b'#') { return None; }
    let (has_export, _, key_start) = detect_export(raw_line, skip_ws(bytes, i + 1));
    let eq_pos = key_start + bytes[key_start..].iter().position(|&b| b == b'=')?;
    let key = &raw_line[key_start..rtrim_ws(bytes, key_start, eq_pos)];
    is_valid_key(key).then_some((has_export, key))
}
