mod common;

use common::json::parse_json;
use common::{CmdResult, SENTINEL, TempDir};

fn assert_json_error(res: &CmdResult, expected_exit: i32) -> String {
    res.assert_exit(expected_exit);
    assert!(
        res.stderr.is_empty(),
        "expected empty stderr under --format json, got:\n--- stderr ---\n{}\n--- stdout ---\n{}",
        res.stderr,
        res.stdout
    );

    let val = parse_json(&res.stdout).unwrap_or_else(|e| {
        panic!(
            "expected valid JSON on stdout, parse failed ({e}):\n--- stdout ---\n{}",
            res.stdout
        )
    });
    assert!(
        val.is_object(),
        "expected top-level JSON object, got:\n{}",
        res.stdout
    );

    let exit_code = val
        .get("exit_code")
        .and_then(|v| v.as_f64())
        .unwrap_or_else(|| {
            panic!(
                "expected numeric 'exit_code' field in JSON error:\n{}",
                res.stdout
            )
        });
    assert_eq!(
        exit_code, expected_exit as f64,
        "expected exit_code {} in JSON:\n{}",
        expected_exit, res.stdout
    );

    let err = val
        .get("error")
        .and_then(|v| v.as_str())
        .unwrap_or_else(|| {
            panic!(
                "expected string 'error' field in JSON error:\n{}",
                res.stdout
            )
        });
    assert!(
        !err.is_empty(),
        "expected non-empty 'error' message in JSON:\n{}",
        res.stdout
    );

    err.to_string()
}

#[test]
fn json_error_duplicate_target_key_exits_2_on_stdout_without_leak() {
    let td = TempDir::new();
    td.write_str(".env.example", "APP_NAME=app\nDUP_KEY=default\n");
    td.write_str(
        ".env",
        &format!(
            "APP_NAME=prod\nDUP_KEY=first_{s}\nDUP_KEY=second_{s}\n",
            s = SENTINEL
        ),
    );

    let res = td.run(&["--dedupe", "fail", "--format", "json"]);
    let err = assert_json_error(&res, 2);
    assert!(
        err.contains("DUP_KEY"),
        "expected duplicate key 'DUP_KEY' in error message: {err}"
    );
    res.assert_no_leak(SENTINEL);
}

#[test]
fn json_error_malformed_syntax_line_exits_2_on_stdout_without_leak() {
    let cases = [
        format!("BAD_DQ=\"unterminated_{}\n", SENTINEL),
        format!("MISSING_EQUALS_{}\n", SENTINEL),
    ];

    for bad_line in cases {
        let td = TempDir::new();
        td.write_str(".env.example", "OK=1\n");
        td.write_str(".env", &format!("OK=1\n{}", bad_line));

        let res = td.run(&["--format", "json"]);
        assert_json_error(&res, 2);
        res.assert_no_leak(SENTINEL);
    }
}

#[cfg(unix)]
#[test]
fn json_error_symlink_target_rejection_exits_1_on_stdout_without_leak() {
    use std::os::unix::fs::symlink;

    let td = TempDir::new();
    td.write_str(".env.example", "A=1\nB=2\n");
    let real_content = format!("A=live_{}\n", SENTINEL);
    let real = td.write_str("real.env", &real_content);
    let link = td.path().join(".env");
    symlink(&real, &link).expect("failed to create symlink");

    let res = td.run(&["--format", "json"]);
    assert_json_error(&res, 1);
    res.assert_no_leak(SENTINEL);
    assert_eq!(td.read_str("real.env"), real_content);
}

#[test]
fn json_error_backup_overwrite_refusal_exits_1_on_stdout_without_leak() {
    let td = TempDir::new();
    td.write_str(".env.example", "A=1\nB=2\n");
    let env_content = format!("A=live_{}\n", SENTINEL);
    let bak_content = format!("ORIGINAL_BACKUP_{}", SENTINEL);
    td.write_str(".env", &env_content);
    td.write_str("pre.bak", &bak_content);

    let res = td.run(&["--write", "--backup", "pre.bak", "--format", "json"]);
    assert_json_error(&res, 1);
    res.assert_no_leak(SENTINEL);
    assert_eq!(td.read_str("pre.bak"), bak_content);
    assert_eq!(td.read_str(".env"), env_content);
}

#[test]
fn json_error_escapes_quotes_and_backslashes_in_message() {
    let td = TempDir::new();
    td.write_str(".env", "A=1\n");

    let res = td.run(&["-t", r#"missing_"quoted"\path.example"#, "--format", "json"]);
    let err = assert_json_error(&res, 1);
    assert!(
        err.contains('"') && err.contains('\\'),
        "expected escaped quote and backslash to round-trip in JSON error: {err}"
    );
}
