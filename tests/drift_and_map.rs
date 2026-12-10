mod common;

use common::TempDir;

#[test]
fn detects_drift_db_host_to_database_host_warns_without_auto_migrating() {
    let td = TempDir::new();
    td.write_str(".env.example", "DATABASE_HOST=localhost\n");
    td.write_str(".env", "DB_HOST=db.prod.internal\n");

    let res = td.run(&["--write"]);
    res.assert_exit(0);

    let expected = "\
DATABASE_HOST=localhost

# === envcast: preserved unmatched keys ===
DB_HOST=db.prod.internal
";
    assert_eq!(td.read_str(".env"), expected);

    let out = res.combined();
    assert!(out.contains("DB_HOST"), "expected DB_HOST in output:\n{}", out);
    assert!(
        out.contains("DATABASE_HOST"),
        "expected DATABASE_HOST in output:\n{}",
        out
    );
    assert!(
        out.contains("--map DB_HOST=DATABASE_HOST"),
        "expected '--map DB_HOST=DATABASE_HOST' suggestion:\n{}",
        out
    );
}

#[test]
fn drift_threshold_controls_warning_emission() {
    let td = TempDir::new();
    td.write_str(".env.example", "DATABASE_HOST=localhost\n");
    td.write_str(".env", "DB_HOST=db.prod.internal\n");

    let default_res = td.run(&["--drift-threshold", "0.65"]);
    default_res.assert_exit(0);
    assert!(
        default_res
            .combined()
            .contains("--map DB_HOST=DATABASE_HOST"),
        "expected drift suggestion at 0.65:\n{}",
        default_res.combined()
    );

    let high_res = td.run(&["--drift-threshold", "0.99"]);
    high_res.assert_exit(0);
    assert!(
        !high_res.combined().contains("--map DB_HOST=DATABASE_HOST"),
        "did not expect drift suggestion at 0.99:\n{}",
        high_res.combined()
    );
}

#[test]
fn unrelated_keys_do_not_trigger_drift_warning() {
    let td = TempDir::new();
    td.write_str(".env.example", "DATABASE_HOST=localhost\n");
    td.write_str(".env", "TOTALLY_UNRELATED=123\n");

    let res = td.run(&[]);
    res.assert_exit(0);
    let out = res.combined();
    assert!(
        out.contains("TOTALLY_UNRELATED"),
        "expected unmatched warning:\n{}",
        out
    );
    assert!(
        !out.contains("--map TOTALLY_UNRELATED=DATABASE_HOST"),
        "unexpected drift suggestion for unrelated key:\n{}",
        out
    );
}

#[test]
fn map_migrates_value_cleanly_to_template_key() {
    let td = TempDir::new();
    td.write_str(".env.example", "DATABASE_HOST=localhost\n");
    td.write_str(".env", "DB_HOST=db.prod.internal\n");

    let res = td.run(&["--map", "DB_HOST=DATABASE_HOST", "--write"]);
    res.assert_exit(0);
    assert_eq!(td.read_str(".env"), "DATABASE_HOST=db.prod.internal\n");
}

#[test]
fn map_supports_repeatable_flags_and_commented_template_key() {
    let td = TempDir::new();
    td.write_str(
        ".env.example",
        "DATABASE_HOST=localhost\n# SENTRY_DSN=https://example@sentry.io/0\n",
    );
    td.write_str(
        ".env",
        "DB_HOST=db.prod.internal\nOLD_DSN=https://live@sentry.io/7\n",
    );

    let res = td.run(&[
        "--map",
        "DB_HOST=DATABASE_HOST",
        "--map",
        "OLD_DSN=SENTRY_DSN",
        "--write",
    ]);
    res.assert_exit(0);
    assert_eq!(
        td.read_str(".env"),
        "DATABASE_HOST=db.prod.internal\nSENTRY_DSN=https://live@sentry.io/7\n"
    );
}

#[test]
fn map_exits_2_when_source_missing_from_target() {
    let td = TempDir::new();
    td.write_str(".env.example", "DATABASE_HOST=localhost\n");
    let before = "APP_ENV=prod\n";
    td.write_str(".env", before);

    let res = td.run(&["--map", "NONEXISTENT=DATABASE_HOST", "--write"]);
    res.assert_exit(2);
    assert_eq!(td.read_str(".env"), before);
}

#[test]
fn map_exits_2_when_destination_missing_from_template() {
    let td = TempDir::new();
    td.write_str(".env.example", "DATABASE_HOST=localhost\n");
    let before = "DB_HOST=db.prod.internal\n";
    td.write_str(".env", before);

    let res = td.run(&["--map", "DB_HOST=NO_SUCH_KEY", "--write"]);
    res.assert_exit(2);
    assert_eq!(td.read_str(".env"), before);
}

#[test]
fn map_exits_2_when_destination_already_populated_in_target() {
    let td = TempDir::new();
    td.write_str(".env.example", "DATABASE_HOST=localhost\n");
    let before = "DB_HOST=old.internal\nDATABASE_HOST=current.internal\n";
    td.write_str(".env", before);

    let res = td.run(&["--map", "DB_HOST=DATABASE_HOST", "--write"]);
    res.assert_exit(2);
    assert_eq!(td.read_str(".env"), before);
}
