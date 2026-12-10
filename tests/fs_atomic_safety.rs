mod common;

use common::TempDir;

#[test]
fn dry_run_never_modifies_target_file() {
    let td = TempDir::new();
    td.write_str(".env.example", "A=1\nB=2\n");
    let before = b"OLD=99\nA=live\n".to_vec();
    td.write_bytes(".env", &before);

    let res = td.run(&[]);
    res.assert_exit(0);
    assert_eq!(td.read_bytes(".env"), before);
    assert!(td.list_tmp_files().is_empty());
}

#[cfg(unix)]
#[test]
fn write_enforces_0600_warns_on_0644_and_leaves_no_temp_files() {
    let td = TempDir::new();
    td.write_str(".env.example", "A=1\n");
    let target = td.write_str(".env", "A=secret\n");
    common::set_mode(&target, 0o644);

    let res = td.run(&["--write"]);
    res.assert_exit(0);
    assert_eq!(common::get_mode(&target), 0o600);
    assert!(td.list_tmp_files().is_empty());

    let out = res.combined().to_ascii_lowercase();
    assert!(
        out.contains("0644") || out.contains("644") || out.contains("perm") || out.contains("mode"),
        "expected permission warning for 0644 target:\n{}",
        res.combined()
    );
}

#[cfg(unix)]
#[test]
fn write_on_0600_target_keeps_0600_without_permission_warning() {
    let td = TempDir::new();
    td.write_str(".env.example", "A=1\n");
    let target = td.write_str(".env", "A=secret\n");
    common::set_mode(&target, 0o600);

    let res = td.run(&["--write"]);
    res.assert_exit(0);
    assert_eq!(common::get_mode(&target), 0o600);

    let out = res.combined().to_ascii_lowercase();
    assert!(
        !out.contains("0644") && !out.contains("permission"),
        "did not expect permission warning on 0600 file:\n{}",
        res.combined()
    );
}

#[cfg(unix)]
#[test]
fn symlink_target_exits_1_by_default_without_modifying_real_file() {
    use std::os::unix::fs::symlink;

    let td = TempDir::new();
    td.write_str(".env.example", "A=1\nB=2\n");
    let real = td.write_str("real.env", "A=live\n");
    let link = td.path().join(".env");
    symlink(&real, &link).expect("failed to create symlink");

    let dry = td.run(&[]);
    dry.assert_exit(1);

    let write = td.run(&["--write"]);
    write.assert_exit(1);
    assert_eq!(td.read_str("real.env"), "A=live\n");
}

#[cfg(unix)]
#[test]
fn symlink_target_succeeds_with_follow_symlinks() {
    use std::os::unix::fs::symlink;

    let td = TempDir::new();
    td.write_str(".env.example", "A=1\nB=2\n");
    let real = td.write_str("real.env", "A=live\n");
    let link = td.path().join(".env");
    symlink(&real, &link).expect("failed to create symlink");

    let res = td.run(&["--follow-symlinks", "--write"]);
    res.assert_exit(0);
    assert_eq!(td.read_str(".env"), "A=live\nB=2\n");
    assert_eq!(common::get_mode(&link), 0o600);
    assert!(td.list_tmp_files().is_empty());
}

#[test]
fn backup_writes_presync_copy_with_0600_permissions() {
    let td = TempDir::new();
    td.write_str(".env.example", "A=1\nB=2\n");
    let before = "A=live\n";
    td.write_str(".env", before);

    let res = td.run(&["--write", "--backup", "pre.bak"]);
    res.assert_exit(0);
    assert_eq!(td.read_str("pre.bak"), before);
    assert_eq!(td.read_str(".env"), "A=live\nB=2\n");

    #[cfg(unix)]
    assert_eq!(common::get_mode(&td.path().join("pre.bak")), 0o600);
}

#[test]
fn backup_refuses_to_overwrite_existing_file_and_exits_1() {
    let td = TempDir::new();
    td.write_str(".env.example", "A=1\nB=2\n");
    td.write_str(".env", "A=live\n");
    td.write_str("pre.bak", "ORIGINAL_BACKUP_BYTES");

    let res = td.run(&["--write", "--backup", "pre.bak"]);
    res.assert_exit(1);
    assert_eq!(td.read_str("pre.bak"), "ORIGINAL_BACKUP_BYTES");
    assert_eq!(td.read_str(".env"), "A=live\n");
}

#[test]
fn missing_template_exits_1() {
    let td = TempDir::new();
    td.write_str(".env", "A=1\n");

    let res = td.run(&["-t", "nonexistent.example"]);
    res.assert_exit(1);
}

#[test]
fn unknown_cli_flag_exits_1() {
    let td = TempDir::new();
    td.write_str(".env.example", "A=1\n");
    td.write_str(".env", "A=1\n");

    let res = td.run(&["--totally-unknown-flag"]);
    res.assert_exit(1);
}
