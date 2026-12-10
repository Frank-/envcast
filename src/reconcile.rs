use std::collections::{HashMap, HashSet};
use std::fmt;

use crate::drift::{self, DriftCandidate, KeyCandidate};
use crate::parser::{Assignment, Document, Eol, Node};
use crate::report::{KeyReport, KeyStatus};
use crate::secret::SecretValue;

pub const FOOTER_MARKER: &str = "# === envcast: preserved unmatched keys ===";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DedupePolicy { Fail, Last }

#[derive(Debug, Clone)]
pub struct ReconcileOptions {
    pub prune: bool,
    pub blank_new: bool,
    pub keep_empty: bool,
    pub dedupe: DedupePolicy,
    pub maps: Vec<(String, String)>,
    pub drift_threshold: f64,
}

#[derive(Debug)]
pub enum ValidationError {
    DuplicateTemplateKey { key: String, lines: Vec<usize> },
    DuplicateTargetKey { key: String, lines: Vec<usize> },
    SelfMap { key: String },
    MapSourceMissing { from: String },
    MapDestMissingInTemplate { to: String },
    MapDestAlreadyPopulated { to: String },
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let fmt_lines = |ls: &[usize]| ls.iter().map(|l| l.to_string()).collect::<Vec<_>>().join(", ");
        match self {
            Self::DuplicateTemplateKey { key, lines } => write!(f, "duplicate key '{key}' in template at lines {}", fmt_lines(lines)),
            Self::DuplicateTargetKey { key, lines } => write!(f, "duplicate key '{key}' in target at lines {}", fmt_lines(lines)),
            Self::SelfMap { key } => write!(f, "--map source and destination key cannot be the same ('{key}')"),
            Self::MapSourceMissing { from } => write!(f, "--map source key '{from}' not found in target"),
            Self::MapDestMissingInTemplate { to } => write!(f, "--map destination key '{to}' not found in template"),
            Self::MapDestAlreadyPopulated { to } => write!(f, "--map destination key '{to}' is already populated in target"),
        }
    }
}

impl std::error::Error for ValidationError {}

pub struct RenderedAssignment {
    pub leading_ws: String,
    pub has_export: bool,
    pub export_ws: String,
    pub key: String,
    pub sep: String,
    pub value: Option<SecretValue>,
    pub inline_comment: Option<String>,
}

pub enum RenderedNode { BlankLine, RawLine(String), Assignment(RenderedAssignment) }

pub struct RenderedDocument { pub eol: Eol, pub trailing_newline: bool, pub nodes: Vec<RenderedNode> }

pub struct ReconcileOutput {
    pub rendered: RenderedDocument,
    pub entries: Vec<KeyReport>,
    pub warnings: Vec<String>,
    pub drift: Vec<DriftCandidate>,
}

struct TargetEntry { assignment: Assignment, mapped_from: Option<String> }

fn render_from(a: Assignment, value: Option<SecretValue>, inline_comment: Option<String>) -> RenderedNode {
    let sep = if value.is_none() { a.sep.trim_end_matches([' ', '\t']).to_string() } else { a.sep };
    RenderedNode::Assignment(RenderedAssignment {
        leading_ws: a.leading_ws, has_export: a.has_export, export_ws: a.export_ws,
        key: a.key, sep, value, inline_comment,
    })
}

fn unify_export(tpl: &mut Assignment, tgt: &mut Assignment) {
    if !tpl.has_export && tgt.has_export {
        tpl.has_export = true;
        tpl.export_ws = std::mem::take(&mut tgt.export_ws);
    }
}

fn push_report(reports: &mut Vec<KeyReport>, key: &str, status: KeyStatus, tl: Option<usize>, el: Option<usize>, mapped_from: Option<String>) {
    reports.push(KeyReport { key: key.to_string(), status, template_line: tl, target_line: el, mapped_from });
}

pub fn reconcile(template: Document, target: Document, options: &ReconcileOptions) -> Result<ReconcileOutput, ValidationError> {
    let mut warnings = Vec::new();
    if template.has_bom { warnings.push("stripped UTF-8 BOM from template".to_string()); }
    if target.has_bom { warnings.push("stripped UTF-8 BOM from target".to_string()); }

    let (out_eol, out_trailing_nl) = if target.is_empty {
        (template.eol, template.trailing_newline)
    } else {
        (target.detected_eol.unwrap_or(template.eol), target.trailing_newline)
    };

    let mut tpl_lines: HashMap<String, Vec<usize>> = HashMap::new();
    let mut tpl_order = Vec::new();
    let mut template_keys = HashSet::new();
    for node in &template.nodes {
        match node {
            Node::Comment(s) if s.trim() == FOOTER_MARKER => break,
            Node::Assignment(a) => {
                tpl_lines.entry(a.key.clone()).or_insert_with(|| { tpl_order.push(a.key.clone()); Vec::new() }).push(a.line_no);
                template_keys.insert(a.key.clone());
            }
            Node::CommentedAssignment(ca) => { template_keys.insert(ca.key.clone()); }
            _ => {}
        }
    }
    for k in tpl_order {
        if let Some(lines) = tpl_lines.get(&k) && lines.len() > 1 {
            return Err(ValidationError::DuplicateTemplateKey { key: k, lines: lines.clone() });
        }
    }

    let mut target_slots: Vec<Option<TargetEntry>> = Vec::new();
    let mut index_by_key: HashMap<String, usize> = HashMap::new();
    let mut occ_by_key: HashMap<String, Vec<usize>> = HashMap::new();
    let mut target_order = Vec::new();
    for node in target.nodes {
        if let Node::Assignment(a) = node {
            let (key, line) = (a.key.clone(), a.line_no);
            occ_by_key.entry(key.clone()).or_insert_with(|| { target_order.push(key.clone()); Vec::new() }).push(line);
            if let Some(&prev) = index_by_key.get(&key) { target_slots[prev] = None; }
            let idx = target_slots.len();
            target_slots.push(Some(TargetEntry { assignment: a, mapped_from: None }));
            index_by_key.insert(key, idx);
        }
    }
    for k in target_order {
        if let Some(lines) = occ_by_key.get(&k) && lines.len() > 1 {
            match options.dedupe {
                DedupePolicy::Fail => return Err(ValidationError::DuplicateTargetKey { key: k, lines: lines.clone() }),
                DedupePolicy::Last => warnings.push(format!(
                    "duplicate target key '{k}' at lines {}; keeping last definition",
                    lines.iter().map(|l| l.to_string()).collect::<Vec<_>>().join(", ")
                )),
            }
        }
    }

    for (from, to) in &options.maps {
        if from == to {
            return Err(ValidationError::SelfMap { key: from.clone() });
        }
        let Some(&src_idx) = index_by_key.get(from) else {
            return Err(ValidationError::MapSourceMissing { from: from.clone() });
        };
        if !template_keys.contains(to) {
            return Err(ValidationError::MapDestMissingInTemplate { to: to.clone() });
        }
        if let Some(&dst_idx) = index_by_key.get(to) && dst_idx != src_idx && let Some(existing) = &target_slots[dst_idx] {
            if !existing.assignment.is_empty {
                return Err(ValidationError::MapDestAlreadyPopulated { to: to.clone() });
            }
            target_slots[dst_idx] = None;
            index_by_key.remove(to);
        }
        let mut entry = target_slots[src_idx].take().expect("mapped source slot must exist");
        index_by_key.remove(from);
        entry.mapped_from = Some(from.clone());
        entry.assignment.key = to.clone();
        target_slots[src_idx] = Some(entry);
        index_by_key.insert(to.clone(), src_idx);
    }

    let (mut out_nodes, mut reports, mut new_cands, mut unmatched_cands) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());

    for node in template.nodes {
        match node {
            Node::Comment(s) if s.trim() == FOOTER_MARKER => break,
            Node::BlankLine => out_nodes.push(RenderedNode::BlankLine),
            Node::Comment(s) => out_nodes.push(RenderedNode::RawLine(s)),
            Node::Assignment(mut tpl) => {
                let tpl_shape = tpl.raw_value.classify_shape();
                let (key, tpl_line) = (tpl.key.clone(), tpl.line_no);
                let taken = index_by_key.remove(&key).and_then(|i| target_slots[i].take());
                match taken {
                    Some(mut tgt) if !tgt.assignment.is_empty || options.keep_empty => {
                        unify_export(&mut tpl, &mut tgt.assignment);
                        let status = if tgt.mapped_from.is_some() { KeyStatus::Mapped } else { KeyStatus::Kept };
                        let val = (!tgt.assignment.is_empty).then_some(tgt.assignment.raw_value);
                        let cmt = tgt.assignment.inline_comment.or_else(|| tpl.inline_comment.take());
                        push_report(&mut reports, &key, status, Some(tpl_line), Some(tgt.assignment.line_no), tgt.mapped_from);
                        out_nodes.push(render_from(tpl, val, cmt));
                    }
                    Some(mut tgt) if options.blank_new => {
                        unify_export(&mut tpl, &mut tgt.assignment);
                        let cmt = tgt.assignment.inline_comment.or_else(|| tpl.inline_comment.take());
                        push_report(&mut reports, &key, KeyStatus::KeptEmpty, Some(tpl_line), Some(tgt.assignment.line_no), None);
                        out_nodes.push(render_from(tpl, None, cmt));
                    }
                    Some(tgt) => {
                        new_cands.push(KeyCandidate { key: key.clone(), shape: tpl_shape });
                        push_report(&mut reports, &key, KeyStatus::Defaulted, Some(tpl_line), Some(tgt.assignment.line_no), None);
                        let cmt = tpl.inline_comment.take();
                        let raw = tpl.raw_value;
                        out_nodes.push(render_from(Assignment { raw_value: SecretValue::new(String::new()), ..tpl }, Some(raw), cmt));
                    }
                    None => {
                        new_cands.push(KeyCandidate { key: key.clone(), shape: tpl_shape });
                        let status = if options.blank_new { KeyStatus::AddedBlank } else { KeyStatus::Added };
                        push_report(&mut reports, &key, status, Some(tpl_line), None, None);
                        let cmt = tpl.inline_comment.take();
                        let raw = (!options.blank_new).then_some(tpl.raw_value);
                        out_nodes.push(render_from(Assignment { raw_value: SecretValue::new(String::new()), ..tpl }, raw, cmt));
                    }
                }
            }
            Node::CommentedAssignment(ca) => {
                if tpl_lines.contains_key(&ca.key) {
                    out_nodes.push(RenderedNode::RawLine(ca.raw_line));
                    continue;
                }
                let maybe_tgt = index_by_key.get(&ca.key).copied().and_then(|idx| {
                    let slot = target_slots[idx].as_ref()?;
                    if !slot.assignment.is_empty || options.keep_empty {
                        index_by_key.remove(&ca.key);
                        target_slots[idx].take()
                    } else {
                        if slot.mapped_from.is_some() {
                            index_by_key.remove(&ca.key);
                            let _ = target_slots[idx].take();
                        }
                        None
                    }
                });
                if let Some(tgt) = maybe_tgt {
                    let status = if tgt.mapped_from.is_some() { KeyStatus::Mapped } else { KeyStatus::Uncommented };
                    let has_export = ca.has_export || tgt.assignment.has_export;
                    let export_ws = if tgt.assignment.has_export { tgt.assignment.export_ws } else if ca.has_export { " ".to_string() } else { String::new() };
                    let val = (!tgt.assignment.is_empty).then_some(tgt.assignment.raw_value);
                    let sep = if val.is_none() { tgt.assignment.sep.trim_end_matches([' ', '\t']).to_string() } else { tgt.assignment.sep };
                    push_report(&mut reports, &ca.key, status, Some(ca.line_no), Some(tgt.assignment.line_no), tgt.mapped_from);
                    out_nodes.push(RenderedNode::Assignment(RenderedAssignment {
                        leading_ws: String::new(), has_export, export_ws, key: ca.key,
                        sep, value: val, inline_comment: tgt.assignment.inline_comment,
                    }));
                } else {
                    out_nodes.push(RenderedNode::RawLine(ca.raw_line));
                }
            }
        }
    }

    let remaining: Vec<TargetEntry> = target_slots.into_iter().flatten().collect();
    if !remaining.is_empty() {
        if options.prune {
            for tgt in remaining {
                push_report(&mut reports, &tgt.assignment.key, KeyStatus::Pruned, None, Some(tgt.assignment.line_no), tgt.mapped_from);
            }
        } else {
            if !out_nodes.is_empty() && !matches!(out_nodes.last(), Some(RenderedNode::BlankLine)) {
                out_nodes.push(RenderedNode::BlankLine);
            }
            out_nodes.push(RenderedNode::RawLine(FOOTER_MARKER.to_string()));
            for tgt in remaining {
                let a = tgt.assignment;
                unmatched_cands.push(KeyCandidate { key: a.key.clone(), shape: a.raw_value.classify_shape() });
                warnings.push(format!("unmatched target key: {} (line {})", a.key, a.line_no));
                push_report(&mut reports, &a.key, KeyStatus::Unmatched, None, Some(a.line_no), tgt.mapped_from);
                let val = (!a.is_empty).then_some(a.raw_value);
                let cmt = a.inline_comment;
                out_nodes.push(render_from(Assignment { raw_value: SecretValue::new(String::new()), inline_comment: None, ..a }, val, cmt));
            }
        }
    }

    let drift = drift::detect_drift(&unmatched_cands, &new_cands, options.drift_threshold);
    for d in &drift {
        warnings.push(format!("possible key rename: {} -> {} (score {:.2}); consider: --map {}={}", d.from_key, d.to_key, d.score, d.from_key, d.to_key));
    }

    Ok(ReconcileOutput {
        rendered: RenderedDocument { eol: out_eol, trailing_newline: out_trailing_nl, nodes: out_nodes },
        entries: reports,
        warnings,
        drift,
    })
}
