use std::fmt::Write as _;

use crate::drift::DriftCandidate;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyStatus { Kept, Added, AddedBlank, Defaulted, KeptEmpty, Uncommented, Mapped, Unmatched, Pruned }

impl KeyStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Kept => "kept", Self::Added => "added", Self::AddedBlank => "added_blank",
            Self::Defaulted => "defaulted", Self::KeptEmpty => "kept_empty", Self::Uncommented => "uncommented",
            Self::Mapped => "mapped", Self::Unmatched => "unmatched", Self::Pruned => "pruned",
        }
    }
}

#[derive(Debug, Clone)]
pub struct KeyReport {
    pub key: String,
    pub status: KeyStatus,
    pub template_line: Option<usize>,
    pub target_line: Option<usize>,
    pub mapped_from: Option<String>,
}

#[derive(Debug, Default, Clone, Copy)]
pub struct StatusCounts {
    pub kept: usize, pub added: usize, pub added_blank: usize, pub defaulted: usize,
    pub kept_empty: usize, pub uncommented: usize, pub mapped: usize, pub unmatched: usize, pub pruned: usize,
}

impl StatusCounts {
    pub fn from_keys(keys: &[KeyReport]) -> Self {
        let mut c = Self::default();
        for k in keys {
            match k.status {
                KeyStatus::Kept => c.kept += 1, KeyStatus::Added => c.added += 1,
                KeyStatus::AddedBlank => c.added_blank += 1, KeyStatus::Defaulted => c.defaulted += 1,
                KeyStatus::KeptEmpty => c.kept_empty += 1, KeyStatus::Uncommented => c.uncommented += 1,
                KeyStatus::Mapped => c.mapped += 1, KeyStatus::Unmatched => c.unmatched += 1, KeyStatus::Pruned => c.pruned += 1,
            }
        }
        c
    }
}

pub struct SyncReport {
    pub mode: &'static str,
    pub changed: bool,
    pub counts: StatusCounts,
    pub keys: Vec<KeyReport>,
    pub warnings: Vec<String>,
    pub drift: Vec<DriftCandidate>,
}

pub fn format_text(r: &SyncReport) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "envcast ({}) changed={} kept={} added={} added_blank={} defaulted={} kept_empty={} uncommented={} mapped={} unmatched={} pruned={}",
        r.mode, r.changed, r.counts.kept, r.counts.added, r.counts.added_blank, r.counts.defaulted,
        r.counts.kept_empty, r.counts.uncommented, r.counts.mapped, r.counts.unmatched, r.counts.pruned,
    );
    for k in &r.keys {
        let _ = write!(out, "  {:<12} {}", k.status.as_str(), k.key);
        if let Some(from) = &k.mapped_from { let _ = write!(out, " <- {from}"); }
        if let Some(tl) = k.template_line { let _ = write!(out, " tpl:{tl}"); }
        if let Some(el) = k.target_line { let _ = write!(out, " env:{el}"); }
        out.push('\n');
    }
    for w in &r.warnings { let _ = writeln!(out, "WARN: {w}"); }
    out
}

pub fn format_json(r: &SyncReport) -> String {
    let mut out = String::new();
    let _ = write!(
        out,
        "{{\"mode\":\"{}\",\"changed\":{},\"counts\":{{\"kept\":{},\"added\":{},\"added_blank\":{},\"defaulted\":{},\"kept_empty\":{},\"uncommented\":{},\"mapped\":{},\"unmatched\":{},\"pruned\":{}}},\"keys\":[",
        escape_json(r.mode), r.changed, r.counts.kept, r.counts.added, r.counts.added_blank,
        r.counts.defaulted, r.counts.kept_empty, r.counts.uncommented, r.counts.mapped, r.counts.unmatched, r.counts.pruned,
    );
    for (i, k) in r.keys.iter().enumerate() {
        if i > 0 { out.push(','); }
        let _ = write!(out, "{{\"key\":\"{}\",\"status\":\"{}\",\"template_line\":", escape_json(&k.key), k.status.as_str());
        if let Some(tl) = k.template_line { let _ = write!(out, "{tl}"); } else { out.push_str("null"); }
        out.push_str(",\"target_line\":");
        if let Some(el) = k.target_line { let _ = write!(out, "{el}"); } else { out.push_str("null"); }
        out.push_str(",\"mapped_from\":");
        if let Some(f) = &k.mapped_from { let _ = write!(out, "\"{}\"", escape_json(f)); } else { out.push_str("null"); }
        out.push('}');
    }
    out.push_str("],\"warnings\":[");
    for (i, w) in r.warnings.iter().enumerate() {
        if i > 0 { out.push(','); }
        let _ = write!(out, "\"{}\"", escape_json(w));
    }
    out.push_str("],\"drift\":[");
    for (i, d) in r.drift.iter().enumerate() {
        if i > 0 { out.push(','); }
        let _ = write!(out, "{{\"from\":\"{}\",\"to\":\"{}\",\"score\":{:.4},\"suggestion\":\"--map {}={}\"}}",
            escape_json(&d.from_key), escape_json(&d.to_key), d.score, escape_json(&d.from_key), escape_json(&d.to_key));
    }
    out.push_str("]}\n");
    out
}

pub fn format_error_json(message: &str, exit_code: i32) -> String {
    format!("{{\"error\":\"{}\",\"exit_code\":{exit_code}}}\n", escape_json(message))
}

fn escape_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""), '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"), '\r' => out.push_str("\\r"), '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => { let _ = write!(out, "\\u{:04x}", c as u32); }
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::format_error_json;

    #[test]
    fn format_error_json_escapes_and_terminates_with_newline() {
        let rendered = format_error_json("bad \"quote\" \\ path\nline\r\t\x08", 2);
        assert_eq!(
            rendered,
            "{\"error\":\"bad \\\"quote\\\" \\\\ path\\nline\\r\\t\\u0008\",\"exit_code\":2}\n"
        );
    }
}
