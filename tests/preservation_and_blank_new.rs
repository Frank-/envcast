mod common;

use common::{FOOTER_MARKER, TempDir};

#[test]
fn preserves_unmatched_keys_under_exact_footer_and_warns() {
    let td = TempDir::new();
    td.write_str(".env.example", "APP_NAME=app\n");
    td.write_str(
        ".env",
        "Z_OLD=z_val\nAPP_NAME=live\nA_LEGACY=a_val\n",
    );

    let res = td.run(&["--write"]);
    res.assert_exit(0);

    let expected = "\
APP_NAME=live

# === envcast: preserved unmatched keys ===
Z_OLD=z_val
A_LEGACY=a_val
";
    assert_eq!(td.read_str(".env"), expected);
    let out = res.combined();
    assert!(out.contains("Z_OLD"), "expected Z_OLD warning:\n{}", out);
    assert!(
        out.contains("A_LEGACY"),
        "expected A_LEGACY warning:\n{}",
        out
    );
}

#[test]
fn prune_removes_unmatched_keys_and_reports_pruned() {
    let td = TempDir::new();
    td.write_str(".env.example", "APP_NAME=app\n");
    td.write_str(
        ".env",
        "Z_OLD=z_val\nAPP_NAME=live\nA_LEGACY=a_val\n",
    );

    let res = td.run(&["--prune", "--write"]);
    res.assert_exit(0);

    let actual = td.read_str(".env");
    assert_eq!(actual, "APP_NAME=live\n");
    assert!(!actual.contains(FOOTER_MARKER));
    let out = res.combined();
    assert!(out.contains("Z_OLD"), "expected Z_OLD in report:\n{}", out);
    assert!(
        out.contains("A_LEGACY"),
        "expected A_LEGACY in report:\n{}",
        out
    );
    assert!(
        out.to_ascii_lowercase().contains("pruned"),
        "expected 'pruned' in report:\n{}",
        out
    );
}

#[test]
fn write_twice_is_byte_for_byte_idempotent_with_single_footer() {
    let td = TempDir::new();
    td.write_str(".env.example", "APP_NAME=app\nPORT=3000\n");
    td.write_str(".env", "OLD_KEY=legacy\nAPP_NAME=prod\n");

    let first = td.run(&["--write"]);
    first.assert_exit(0);
    let after_first = td.read_bytes(".env");
    let expected = b"\
APP_NAME=prod
PORT=3000

# === envcast: preserved unmatched keys ===
OLD_KEY=legacy
";
    assert_eq!(after_first, expected);

    let second = td.run(&["--write"]);
    second.assert_exit(0);
    let after_second = td.read_bytes(".env");
    assert_eq!(after_second, after_first);

    let text = td.read_str(".env");
    assert_eq!(text.matches(FOOTER_MARKER).count(), 1);

    let check = td.run(&["--check"]);
    check.assert_exit(0);
}

#[test]
fn template_containing_footer_marker_does_not_duplicate_footer() {
    let td = TempDir::new();
    td.write_str(
        ".env.example",
        "APP_NAME=app\n\n# === envcast: preserved unmatched keys ===\n",
    );
    td.write_str(".env", "APP_NAME=prod\nEXTRA=1\n");

    let res = td.run(&["--write"]);
    res.assert_exit(0);

    let text = td.read_str(".env");
    assert_eq!(text.matches(FOOTER_MARKER).count(), 1);
    assert!(text.contains("EXTRA=1"));
}

#[test]
fn blank_new_writes_added_keys_empty_without_touching_existing_keys() {
    let td = TempDir::new();
    td.write_str(
        ".env.example",
        "APP_ENV=development\nDEBUG=true\nLOG_LEVEL=debug\n",
    );
    td.write_str(".env", "APP_ENV=production\n");

    let res = td.run(&["--blank-new", "--write"]);
    res.assert_exit(0);
    assert_eq!(
        td.read_str(".env"),
        "APP_ENV=production\nDEBUG=\nLOG_LEVEL=\n"
    );
}

#[test]
fn blank_new_keeps_empty_target_keys_empty() {
    let td = TempDir::new();
    td.write_str(".env.example", "APP_ENV=development\nDEBUG=true\n");
    td.write_str(".env", "APP_ENV=production\nDEBUG=\n");

    let res = td.run(&["--blank-new", "--write"]);
    res.assert_exit(0);
    assert_eq!(td.read_str(".env"), "APP_ENV=production\nDEBUG=\n");
}

#[test]
fn default_paths_use_dot_env_example_and_dot_env() {
    let td = TempDir::new();
    td.write_str(".env.example", "K1=v1\nK2=v2\n");
    td.write_str(".env", "K1=live1\n");

    let res = td.run(&["--write"]);
    res.assert_exit(0);
    assert_eq!(td.read_str(".env"), "K1=live1\nK2=v2\n");
}
