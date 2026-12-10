use std::ffi::OsString;
use std::path::PathBuf;

use crate::parser::is_valid_key;
use crate::reconcile::DedupePolicy;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat { Text, Json }

#[derive(Debug, Clone)]
pub struct CliArgs {
    pub template: PathBuf,
    pub target: PathBuf,
    pub write: bool,
    pub check: bool,
    pub prune: bool,
    pub blank_new: bool,
    pub keep_empty: bool,
    pub maps: Vec<(String, String)>,
    pub dedupe: DedupePolicy,
    pub drift_threshold: f64,
    pub backup: Option<PathBuf>,
    pub follow_symlinks: bool,
    pub strict: bool,
    pub format: OutputFormat,
}

impl Default for CliArgs {
    fn default() -> Self {
        Self {
            template: PathBuf::from(".env.example"), target: PathBuf::from(".env"),
            write: false, check: false, prune: false, blank_new: false, keep_empty: false,
            maps: Vec::new(), dedupe: DedupePolicy::Fail, drift_threshold: 0.65,
            backup: None, follow_symlinks: false, strict: false, format: OutputFormat::Text,
        }
    }
}

pub enum CliAction { Run(CliArgs), Help, Version }

pub fn parse_args<I: IntoIterator<Item = OsString>>(iter: I) -> Result<CliAction, String> {
    let mut cfg = CliArgs::default();
    let mut args = iter.into_iter().skip(1);

    while let Some(raw) = args.next() {
        let s = raw.to_str().ok_or_else(|| "non-UTF-8 CLI argument".to_string())?;
        if s == "-h" || s == "--help" { return Ok(CliAction::Help); }
        if s == "-V" || s == "--version" { return Ok(CliAction::Version); }

        let (flag, inline_val) = match s.split_once('=') {
            Some((k, v)) if k.starts_with("--") => (k, Some(v)),
            _ => (s, None),
        };
        let no_val = || -> Result<(), String> {
            if inline_val.is_some() { Err(format!("flag '{flag}' does not accept a value")) } else { Ok(()) }
        };

        match flag {
            "-w" | "--write" => { no_val()?; cfg.write = true; }
            "--check" => { no_val()?; cfg.check = true; }
            "--prune" => { no_val()?; cfg.prune = true; }
            "--blank-new" => { no_val()?; cfg.blank_new = true; }
            "--keep-empty" => { no_val()?; cfg.keep_empty = true; }
            "--follow-symlinks" => { no_val()?; cfg.follow_symlinks = true; }
            "--strict" => { no_val()?; cfg.strict = true; }
            "-t" | "--template" => cfg.template = take_nonempty_path(flag, inline_val, &mut args)?,
            "-e" | "--target" => cfg.target = take_nonempty_path(flag, inline_val, &mut args)?,
            "--backup" => cfg.backup = Some(take_nonempty_path(flag, inline_val, &mut args)?),
            "--map" => {
                let spec = take_val(flag, inline_val, &mut args)?;
                let (old, new) = spec.split_once('=').ok_or_else(|| format!("invalid --map '{spec}': expected OLD=NEW"))?;
                if !is_valid_key(old) || !is_valid_key(new) { return Err(format!("invalid key identifier in --map '{spec}'")); }
                cfg.maps.push((old.to_string(), new.to_string()));
            }
            "--dedupe" => match take_val(flag, inline_val, &mut args)?.as_str() {
                "fail" => cfg.dedupe = DedupePolicy::Fail,
                "last" => cfg.dedupe = DedupePolicy::Last,
                v => return Err(format!("invalid --dedupe '{v}': expected fail|last")),
            },
            "--drift-threshold" => {
                let val = take_val(flag, inline_val, &mut args)?;
                let n: f64 = val.parse().map_err(|_| format!("invalid --drift-threshold '{val}'"))?;
                if !n.is_finite() || !(0.0..=1.0).contains(&n) { return Err("--drift-threshold must be between 0.0 and 1.0".to_string()); }
                cfg.drift_threshold = n;
            }
            "--format" => match take_val(flag, inline_val, &mut args)?.as_str() {
                "text" => cfg.format = OutputFormat::Text,
                "json" => cfg.format = OutputFormat::Json,
                v => return Err(format!("invalid --format '{v}': expected text|json")),
            },
            other => return Err(format!("unknown or unexpected argument: {other}")),
        }
    }

    if cfg.write && cfg.check { return Err("--write and --check cannot be used together".to_string()); }
    Ok(CliAction::Run(cfg))
}

fn take_nonempty_path<I: Iterator<Item = OsString>>(flag: &str, inline: Option<&str>, args: &mut I) -> Result<PathBuf, String> {
    let val = take_val(flag, inline, args)?;
    if val.is_empty() { return Err(format!("path for '{flag}' cannot be empty")); }
    Ok(PathBuf::from(val))
}

fn take_val<I: Iterator<Item = OsString>>(flag: &str, inline: Option<&str>, args: &mut I) -> Result<String, String> {
    if let Some(v) = inline { return Ok(v.to_string()); }
    args.next().ok_or_else(|| format!("missing value for '{flag}'"))?
        .into_string().map_err(|_| format!("non-UTF-8 value for '{flag}'"))
}

pub fn usage_text() -> &'static str {
    "envcast - Lossless .env alignment against .env.example\n\nUSAGE:\n  envcast [OPTIONS]\n\nOPTIONS:\n  -t, --template PATH        Master template [default: .env.example]\n  -e, --target PATH          Target env file [default: .env]\n  -w, --write                Apply changes atomically\n      --check                Read-only CI check; exit 2 if target differs\n      --prune                Discard unmatched target keys\n      --blank-new            Write newly added template keys as empty (KEY=)\n      --keep-empty           Keep empty target assignments instead of defaults\n      --map OLD=NEW          Explicitly migrate a renamed key (repeatable)\n      --dedupe fail|last     Duplicate target key policy [default: fail]\n      --drift-threshold NUM  Rename warning threshold 0.0..1.0 [default: 0.65]\n      --backup PATH          Write pre-sync backup to PATH (0600, no overwrite)\n      --follow-symlinks      Allow writing through a symlink target\n      --strict               Exit 2 if unmatched keys or drift warnings exist\n      --format text|json     Report format [default: text]\n  -h, --help                 Print usage\n  -V, --version              Print version\n"
}

pub fn version_text() -> String { format!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION")) }
