#![allow(dead_code)]

pub mod json;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

pub const FOOTER_MARKER: &str = "# === envcast: preserved unmatched keys ===";
pub const SENTINEL: &str = "SENTINEL_SECRET_DO_NOT_LEAK_9F8A";

static COUNTER: AtomicU64 = AtomicU64::new(0);

pub struct TempDir {
    path: PathBuf,
}

impl TempDir {
    pub fn new() -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "envcast-test-{}-{}",
            std::process::id(),
            id
        ));
        fs::create_dir_all(&dir).expect("failed to create isolated temp dir");
        Self { path: dir }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn write_bytes(&self, rel: &str, bytes: &[u8]) -> PathBuf {
        let p = self.path.join(rel);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).expect("failed to create parent dir");
        }
        fs::write(&p, bytes).expect("failed to write test file");
        p
    }

    pub fn write_str(&self, rel: &str, content: &str) -> PathBuf {
        self.write_bytes(rel, content.as_bytes())
    }

    pub fn read_bytes(&self, rel: &str) -> Vec<u8> {
        fs::read(self.path.join(rel)).expect("failed to read test file")
    }

    pub fn read_str(&self, rel: &str) -> String {
        fs::read_to_string(self.path.join(rel)).expect("failed to read test file as UTF-8")
    }

    pub fn run(&self, args: &[&str]) -> CmdResult {
        let output = Command::new(env!("CARGO_BIN_EXE_envcast"))
            .args(args)
            .current_dir(&self.path)
            .output()
            .expect("failed to execute envcast binary");
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        CmdResult {
            code: output.status.code(),
            stdout_bytes: output.stdout,
            stderr_bytes: output.stderr,
            stdout,
            stderr,
        }
    }

    pub fn list_tmp_files(&self) -> Vec<String> {
        let mut found = Vec::new();
        for entry in fs::read_dir(&self.path).expect("failed to read temp dir") {
            let entry = entry.expect("failed to read dir entry");
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(".envcast.tmp.") {
                found.push(name);
            }
        }
        found
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

pub struct CmdResult {
    pub code: Option<i32>,
    pub stdout_bytes: Vec<u8>,
    pub stderr_bytes: Vec<u8>,
    pub stdout: String,
    pub stderr: String,
}

impl CmdResult {
    pub fn combined(&self) -> String {
        format!("{}\n{}", self.stdout, self.stderr)
    }

    pub fn assert_exit(&self, expected: i32) {
        assert_eq!(
            self.code,
            Some(expected),
            "expected exit code {}, got {:?}\n--- stdout ---\n{}\n--- stderr ---\n{}",
            expected,
            self.code,
            self.stdout,
            self.stderr
        );
    }

    pub fn assert_no_leak(&self, needle: &str) {
        let nb = needle.as_bytes();
        let stdout_has = !nb.is_empty() && self.stdout_bytes.windows(nb.len()).any(|w| w == nb);
        let stderr_has = !nb.is_empty() && self.stderr_bytes.windows(nb.len()).any(|w| w == nb);
        assert!(
            !stdout_has && !self.stdout.contains(needle),
            "SECRET LEAKED TO STDOUT (needle={:?}):\n{}",
            needle,
            self.stdout
        );
        assert!(
            !stderr_has && !self.stderr.contains(needle),
            "SECRET LEAKED TO STDERR (needle={:?}):\n{}",
            needle,
            self.stderr
        );
    }
}

#[cfg(unix)]
pub fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    let perms = fs::Permissions::from_mode(mode);
    fs::set_permissions(path, perms).expect("failed to set permissions");
}

#[cfg(unix)]
pub fn get_mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path)
        .expect("failed to read metadata")
        .permissions()
        .mode()
        & 0o777
}
