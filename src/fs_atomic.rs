use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

use crate::reconcile::{RenderedDocument, RenderedNode};

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

pub struct TargetInfo {
    pub resolved_path: PathBuf,
    pub bytes: Vec<u8>,
    pub exists: bool,
    pub perm_warning: Option<String>,
}

pub fn inspect_and_read_target(path: &Path, follow_symlinks: bool) -> io::Result<TargetInfo> {
    if path.as_os_str().is_empty() {
        return Err(io::Error::new(ErrorKind::InvalidInput, "target path cannot be empty"));
    }
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            return Ok(TargetInfo { resolved_path: path.to_path_buf(), bytes: Vec::new(), exists: false, perm_warning: None });
        }
        Err(e) => return Err(e),
    };

    let resolved_path = if meta.file_type().is_symlink() {
        if !follow_symlinks {
            return Err(io::Error::new(ErrorKind::PermissionDenied, "refusing to operate on symlink target (pass --follow-symlinks to allow)"));
        }
        resolve_symlink_chain(path)?
    } else {
        path.to_path_buf()
    };

    let (exists, perm_warning) = match fs::metadata(&resolved_path) {
        Ok(m) => (true, check_permissions(&m)),
        Err(e) if e.kind() == ErrorKind::NotFound => (false, None),
        Err(e) => return Err(e),
    };
    let bytes = if exists { fs::read(&resolved_path)? } else { Vec::new() };
    Ok(TargetInfo { resolved_path, bytes, exists, perm_warning })
}

fn resolve_symlink_chain(path: &Path) -> io::Result<PathBuf> {
    match fs::canonicalize(path) {
        Ok(p) => return Ok(p),
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let mut cur = path.to_path_buf();
    for _ in 0..40 {
        match fs::symlink_metadata(&cur) {
            Ok(m) if m.file_type().is_symlink() => {
                let target = fs::read_link(&cur)?;
                cur = if target.is_absolute() { target } else { parent_dir(&cur).join(target) };
            }
            Ok(_) => return Ok(cur),
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(cur),
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(ErrorKind::InvalidInput, "too many levels of symbolic links"))
}

fn parent_dir(path: &Path) -> &Path {
    path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."))
}

#[cfg(unix)]
fn check_permissions(meta: &fs::Metadata) -> Option<String> {
    let mode = meta.permissions().mode() & 0o777;
    (mode & 0o077 != 0).then(|| format!("target permissions are {:04o}; expected 0600 (group/other access detected)", mode))
}

#[cfg(not(unix))]
fn check_permissions(_meta: &fs::Metadata) -> Option<String> { None }

pub fn write_document<W: Write>(doc: &RenderedDocument, w: &mut W) -> io::Result<()> {
    let len = doc.nodes.len();
    for (idx, node) in doc.nodes.iter().enumerate() {
        match node {
            RenderedNode::BlankLine => {}
            RenderedNode::RawLine(line) => w.write_all(line.as_bytes())?,
            RenderedNode::Assignment(a) => {
                w.write_all(a.leading_ws.as_bytes())?;
                if a.has_export { w.write_all(b"export")?; w.write_all(a.export_ws.as_bytes())?; }
                w.write_all(a.key.as_bytes())?;
                w.write_all(a.sep.as_bytes())?;
                if let Some(val) = &a.value { val.write_raw(w)?; }
                if let Some(comment) = &a.inline_comment { w.write_all(comment.as_bytes())?; }
            }
        }
        if idx + 1 < len || doc.trailing_newline { w.write_all(doc.eol.as_bytes())?; }
    }
    Ok(())
}

struct CompareWriter<'a> { expected: &'a [u8], pos: usize, matches: bool }

impl Write for CompareWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.matches {
            let end = self.pos.saturating_add(buf.len());
            if end > self.expected.len() || &self.expected[self.pos..end] != buf { self.matches = false; }
            else { self.pos = end; }
        }
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> { Ok(()) }
}

pub fn matches_rendered(original: &[u8], doc: &RenderedDocument) -> bool {
    let mut cw = CompareWriter { expected: original, pos: 0, matches: true };
    write_document(doc, &mut cw).is_ok() && cw.matches && cw.pos == original.len()
}

pub fn write_backup(backup_path: &Path, original_bytes: &[u8]) -> io::Result<()> {
    let mut guard = TempGuard { path: backup_path.to_path_buf(), armed: false };
    let mut file = open_new_0600(backup_path)?;
    guard.armed = true;
    enforce_0600(&file)?;
    file.write_all(original_bytes)?;
    file.sync_all()?;
    guard.armed = false;
    Ok(())
}

struct TempGuard { path: PathBuf, armed: bool }

impl Drop for TempGuard {
    fn drop(&mut self) { if self.armed { let _ = fs::remove_file(&self.path); } }
}

pub fn write_atomic(target_path: &Path, doc: &RenderedDocument) -> io::Result<()> {
    let parent = parent_dir(target_path);
    let pid = std::process::id();
    let mut guard = TempGuard { path: PathBuf::new(), armed: false };
    let file = loop {
        let ctr = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".envcast.tmp.{pid}.{ctr}"));
        match open_new_0600(&candidate) {
            Ok(f) => {
                guard.path = candidate;
                guard.armed = true;
                break f;
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };

    enforce_0600(&file)?;
    {
        let mut bw = BufWriter::new(&file);
        write_document(doc, &mut bw)?;
        bw.flush()?;
    }
    file.sync_all()?;
    drop(file);
    fs::rename(&guard.path, target_path)?;
    guard.armed = false;
    if let Ok(dir_file) = File::open(parent) { let _ = dir_file.sync_all(); }
    Ok(())
}

fn open_new_0600(path: &Path) -> io::Result<File> {
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    opts.mode(0o600);
    opts.open(path)
}

#[cfg(unix)]
fn enforce_0600(file: &File) -> io::Result<()> { file.set_permissions(fs::Permissions::from_mode(0o600)) }

#[cfg(not(unix))]
fn enforce_0600(_file: &File) -> io::Result<()> { Ok(()) }
