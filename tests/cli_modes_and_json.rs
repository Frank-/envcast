mod common;

use common::json::parse_json;
use common::{SENTINEL, TempDir};

#[test]
fn duplicate_target_key_exits_2_under_default_dedupe_fail() {
    let td = TempDir::new();
    td.write_str(".env.example", "APP_NAME=app\nDUP_KEY=default\n");
    let before = "APP_NAME=prod\nDUP_KEY=first\nOTHER=1\nOTHER2=2\nDUP_KEY=second\n";
    td.write_str(".env", before);

    let res = td.run(&["--write"]);
    res.assert_exit(2);
    assert_eq!(td.read_str(".env"), before);

    let out = res.combined();
    assert!(out.contains("DUP_KEY"), "expected DUP_KEY:\n{}", out);
    assert!(out.contains('2'), "expected line 2:\n{}", out);
    assert!(out.contains('5'), "expected line 5:\n{}", out);
}

#[test]
fn duplicate_target_key_keeps_last_with_warning_under_dedupe_last() {
    let td = TempDir::new();
    td.write_str(".env.example", "APP_NAME=app\nDUP_KEY=default\n");
    td.write_str(
        ".env",
        "APP_NAME=prod\nDUP_KEY=first\nDUP_KEY=second_wins\n",
    );

    let res = td.run(&["--dedupe", "last", "--write"]);
    res.assert_exit(0);
    assert_eq!(
        td.read_str(".env"),
        "APP_NAME=prod\nDUP_KEY=second_wins\n"
    );
    assert!(
        res.combined().contains("DUP_KEY"),
        "expected duplicate warning:\n{}",
        res.combined()
    );
}

#[test]
fn duplicate_template_key_always_exits_2_even_with_dedupe_last() {
    let td = TempDir::new();
    td.write_str(".env.example", "TPL_DUP=one\nTPL_DUP=two\n");
    td.write_str(".env", "TPL_DUP=val\n");

    let def_res = td.run(&[]);
    def_res.assert_exit(2);
    assert!(
        def_res.combined().contains("TPL_DUP"),
        "expected TPL_DUP in output:\n{}",
        def_res.combined()
    );

    let last_res = td.run(&["--dedupe", "last"]);
    last_res.assert_exit(2);
    assert!(
        last_res.combined().contains("TPL_DUP"),
        "expected TPL_DUP in output:\n{}",
        last_res.combined()
    );
}

#[test]
fn check_exits_2_when_out_of_sync_without_modifying_disk() {
    let td = TempDir::new();
    td.write_str(".env.example", "A=1\nB=2\n");
    let before = "A=live\n";
    td.write_str(".env", before);

    let res = td.run(&["--check"]);
    res.assert_exit(2);
    assert_eq!(td.read_str(".env"), before);
}

#[test]
fn check_exits_0_when_already_aligned_without_modifying_disk() {
    let td = TempDir::new();
    td.write_str(".env.example", "A=1\nB=2\n");
    let aligned = "A=live\nB=2\n";
    td.write_str(".env", aligned);

    let res = td.run(&["--check"]);
    res.assert_exit(0);
    assert_eq!(td.read_str(".env"), aligned);
}

#[test]
fn strict_exits_2_when_unmatched_key_exists() {
    let td = TempDir::new();
    td.write_str(".env.example", "APP_NAME=app\n");
    td.write_str(".env", "APP_NAME=prod\nEXTRA_KEY=1\n");

    let res = td.run(&["--strict"]);
    res.assert_exit(2);
}

#[test]
fn strict_exits_2_when_drift_warning_exists() {
    let td = TempDir::new();
    td.write_str(".env.example", "DATABASE_HOST=localhost\n");
    td.write_str(".env", "DB_HOST=db.internal\n");

    let res = td.run(&["--strict"]);
    res.assert_exit(2);
}

#[test]
fn strict_exits_0_when_aligned_and_when_drift_resolved_with_map() {
    let td = TempDir::new();
    td.write_str(".env.example", "DATABASE_HOST=localhost\n");
    td.write_str(".env", "DATABASE_HOST=db.internal\n");

    let clean = td.run(&["--strict"]);
    clean.assert_exit(0);

    td.write_str(".env", "DB_HOST=db.internal\n");
    let mapped = td.run(&["--map", "DB_HOST=DATABASE_HOST", "--strict"]);
    mapped.assert_exit(0);
}

#[test]
fn format_json_outputs_valid_json_with_keys_counts_warnings_and_zero_values() {
    let td = TempDir::new();
    td.write_str(
        ".env.example",
        "APP_NAME=tpl_secret_1\n# SENTRY_DSN=tpl_secret_2\nDATABASE_HOST=tpl_secret_3\n",
    );
    td.write_str(
        ".env",
        &format!(
            "APP_NAME=SECRET_VAL_1\nSENTRY_DSN=SECRET_VAL_2\nDB_HOST=SECRET_VAL_3_{}\n",
            SENTINEL
        ),
    );

    let res = td.run(&["--format", "json"]);
    res.assert_exit(0);

    for secret in [
        "tpl_secret_1",
        "tpl_secret_2",
        "tpl_secret_3",
        "SECRET_VAL_1",
        "SECRET_VAL_2",
        "SECRET_VAL_3",
        SENTINEL,
    ] {
        res.assert_no_leak(secret);
    }

    let val = parse_json(&res.stdout).expect("expected valid JSON on stdout");
    assert!(val.is_object(), "expected top-level JSON object");

    for key in ["APP_NAME", "SENTRY_DSN", "DB_HOST", "DATABASE_HOST"] {
        assert!(
            val.contains_substring_in_strings(key),
            "expected key '{}' in JSON output:\n{}",
            key,
            res.stdout
        );
    }

    let mut nums = Vec::new();
    val.collect_numbers(&mut nums);
    assert!(
        nums.iter().any(|&n| n >= 1.0),
        "expected at least one positive numeric count in JSON:\n{}",
        res.stdout
    );
}

#[test]
fn help_and_version_exit_0() {
    let td = TempDir::new();

    let help = td.run(&["--help"]);
    help.assert_exit(0);
    assert!(!help.stdout.trim().is_empty());

    let ver = td.run(&["--version"]);
    ver.assert_exit(0);
    assert!(!ver.stdout.trim().is_empty());
}
