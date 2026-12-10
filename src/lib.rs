#![forbid(unsafe_code)]
#![deny(unused_must_use)]

pub mod cli;
pub mod drift;
pub mod fs_atomic;
pub mod parser;
pub mod reconcile;
pub mod report;
pub mod secret;

use std::ffi::OsString;
use std::fs;
use std::io::Write;

use cli::{CliAction, OutputFormat};
use parser::FileRole;
use reconcile::ReconcileOptions;
use report::{StatusCounts, SyncReport};

fn emit_error(format: OutputFormat, out: &mut dyn Write, err: &mut dyn Write, message: &str, exit_code: i32) -> i32 {
    match format {
        OutputFormat::Text => { let _ = writeln!(err, "{message}"); }
        OutputFormat::Json => { let _ = out.write_all(report::format_error_json(message, exit_code).as_bytes()); }
    }
    exit_code
}

pub fn run<I: IntoIterator<Item = OsString>>(args: I, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let cfg = match cli::parse_args(args) {
        Ok(CliAction::Help) => { let _ = out.write_all(cli::usage_text().as_bytes()); return 0; }
        Ok(CliAction::Version) => { let _ = writeln!(out, "{}", cli::version_text()); return 0; }
        Ok(CliAction::Run(c)) => c,
        Err(e) => { let _ = writeln!(err, "error: {e}"); return 1; }
    };

    let tpl_bytes = match fs::read(&cfg.template) {
        Ok(b) => b,
        Err(e) => return emit_error(cfg.format, out, err, &format!("error reading template '{}': {e}", cfg.template.display()), 1),
    };
    let target_info = match fs_atomic::inspect_and_read_target(&cfg.target, cfg.follow_symlinks) {
        Ok(info) => info,
        Err(e) => return emit_error(cfg.format, out, err, &format!("error inspecting target '{}': {e}", cfg.target.display()), 1),
    };

    let tpl_doc = match parser::parse(&tpl_bytes, FileRole::Template) {
        Ok(d) => d,
        Err(e) => return emit_error(cfg.format, out, err, &e.to_string(), 2),
    };
    drop(tpl_bytes);
    let target_doc = match parser::parse(&target_info.bytes, FileRole::Target) {
        Ok(d) => d,
        Err(e) => return emit_error(cfg.format, out, err, &e.to_string(), 2),
    };

    let opts = ReconcileOptions {
        prune: cfg.prune, blank_new: cfg.blank_new, keep_empty: cfg.keep_empty,
        dedupe: cfg.dedupe, maps: cfg.maps, drift_threshold: cfg.drift_threshold,
    };
    let mut result = match reconcile::reconcile(tpl_doc, target_doc, &opts) {
        Ok(r) => r,
        Err(e) => return emit_error(cfg.format, out, err, &e.to_string(), 2),
    };
    if let Some(perm_warn) = target_info.perm_warning { result.warnings.insert(0, perm_warn); }

    let changed = !target_info.exists || !fs_atomic::matches_rendered(&target_info.bytes, &result.rendered);
    let counts = StatusCounts::from_keys(&result.entries);
    let strict_violation = cfg.strict && (counts.unmatched > 0 || !result.drift.is_empty());

    if cfg.write && !strict_violation {
        if let Some(backup_path) = &cfg.backup
            && let Err(e) = fs_atomic::write_backup(backup_path, &target_info.bytes)
        {
            return emit_error(cfg.format, out, err, &format!("error writing backup '{}': {e}", backup_path.display()), 1);
        }
        if let Err(e) = fs_atomic::write_atomic(&target_info.resolved_path, &result.rendered) {
            return emit_error(cfg.format, out, err, &format!("error writing target '{}': {e}", target_info.resolved_path.display()), 1);
        }
    }

    let write_aborted = cfg.write && strict_violation;
    let mode = if write_aborted { "write-aborted" } else if cfg.write { "write" } else if cfg.check { "check" } else { "dry-run" };
    let report = SyncReport { mode, changed: if write_aborted { false } else { changed }, counts, keys: result.entries, warnings: result.warnings, drift: result.drift };
    let rendered_report = match cfg.format { OutputFormat::Text => report::format_text(&report), OutputFormat::Json => report::format_json(&report) };
    if let Err(e) = out.write_all(rendered_report.as_bytes()) {
        return emit_error(cfg.format, out, err, &format!("error writing output: {e}"), 1);
    }

    if (cfg.check && changed) || strict_violation { 2 } else { 0 }
}
