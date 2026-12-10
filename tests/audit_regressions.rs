mod common;

use common::json::{JsonValue, parse_json};
use common::{FOOTER_MARKER, TempDir};

// ---------------------------------------------------------------------------
// 1. Trailing garbage after closing quote -> ParseError (exit 2), zero leak
// ---------------------------------------------------------------------------

#[test]
fn trailing_garbage_after_double_quote_exits_2_without_leak() {
    let td = TempDir::new();
    td.write_str(".env.example", "SECRET=default\n");
    let before = "SECRET=\"abc\"def123_SENTINEL\n";
    td.write_str(".env", before);

    let res = td.run(&["--write"]);
    res.assert_exit(2);
    assert_eq!(td.read_str(".env"), before);
    res.assert_no_leak("def123_SENTINEL");
    res.assert_no_leak("SENTINEL");
    res.assert_no_leak("abc");
}

#[test]
fn trailing_garbage_after_single_quote_exits_2_without_leak() {
    let td = TempDir::new();
    td.write_str(".env.example", "SECRET=default\n");
    let before = "SECRET='abc'def123_SENTINEL\n";
    td.write_str(".env", before);

    let res = td.run(&["--write"]);
    res.assert_exit(2);
    assert_eq!(td.read_str(".env"), before);
    res.assert_no_leak("def123_SENTINEL");
    res.assert_no_leak("SENTINEL");
    res.assert_no_leak("abc");
}

#[test]
fn trailing_garbage_after_whitespace_and_backtick_exits_2_without_leak() {
    for before in [
        "SECRET=\"abc\"   def123_SENTINEL\n",
        "SECRET=`abc`def123_SENTINEL\n",
    ] {
        let td = TempDir::new();
        td.write_str(".env.example", "SECRET=default\n");
        td.write_str(".env", before);

        let res = td.run(&["--write"]);
        res.assert_exit(2);
        assert_eq!(td.read_str(".env"), before);
        res.assert_no_leak("def123_SENTINEL");
        res.assert_no_leak("SENTINEL");
        res.assert_no_leak("abc");
    }
}

// ---------------------------------------------------------------------------
// 2. Strict literal single quotes (no escape processing inside '...')
// ---------------------------------------------------------------------------

#[test]
fn single_quoted_trailing_backslash_preserved_verbatim() {
    let td = TempDir::new();
    td.write_str(".env.example", "RAW=default\n");
    let target = "RAW='ends_with_slash\\'\n";
    td.write_str(".env", target);

    let res = td.run(&["--write"]);
    res.assert_exit(0);
    assert_eq!(td.read_str(".env"), "RAW='ends_with_slash\\'\n");

    let check = td.run(&["--check"]);
    check.assert_exit(0);
}

#[test]
fn single_quoted_escaped_apostrophe_exits_2_without_leak() {
    let td = TempDir::new();
    td.write_str(".env.example", "PASS=default\n");
    let before = "PASS='it\\'s_secret_SENTINEL'\n";
    td.write_str(".env", before);

    let res = td.run(&["--write"]);
    res.assert_exit(2);
    assert_eq!(td.read_str(".env"), before);
    res.assert_no_leak("s_secret_SENTINEL");
    res.assert_no_leak("SENTINEL");
}

// ---------------------------------------------------------------------------
// 3. Multiline DQ escapes, multiline backticks, multi-byte UTF-8, unquoted #
// ---------------------------------------------------------------------------

#[test]
fn multiline_double_quoted_escapes_multiline_backticks_utf8_and_unquoted_hash() {
    let td = TempDir::new();
    let tpl = "\
# 配置 — café 🚀
MULTI_DQ=\"placeholder\"
MULTI_BQ=`placeholder`
UTF8_QUOTED=\"placeholder\"
UTF8_PLAIN=placeholder # 默认注释
COLOR=#000000
COLOR_WITH_COMMENT=#111111 # default colour
";
    let target = "\
MULTI_DQ=\"line1 \\\"quoted\\\" \\\\slash
line2 \\\\\\\"triple\\\\\\\"
line3 ends with \\\\\"
MULTI_BQ=`line1 'single'
line2 \"double\"
line3 #not-comment`
UTF8_QUOTED=\"héllo 日本語 🎉\"
UTF8_PLAIN=naïve_résumé # 注釈 café
COLOR=#ff00aa
COLOR_WITH_COMMENT=#ff00aa # accent colour
";
    td.write_str(".env.example", tpl);
    td.write_str(".env", target);

    let res = td.run(&["--write"]);
    res.assert_exit(0);

    let expected = format!("# 配置 — café 🚀\n{}", target);
    assert_eq!(td.read_str(".env"), expected);

    let check = td.run(&["--check"]);
    check.assert_exit(0);
}

// ---------------------------------------------------------------------------
// 4. Self-mapping --map FOO=FOO (empty and populated) -> exit 2, no panic
// ---------------------------------------------------------------------------

#[test]
fn self_map_empty_key_exits_2_without_panic() {
    let td = TempDir::new();
    td.write_str(".env.example", "FOO=default\n");
    let before = "FOO=\n";
    td.write_str(".env", before);

    let res = td.run(&["--map", "FOO=FOO", "--write"]);
    res.assert_exit(2);
    let combined = res.combined();
    assert!(
        !combined.to_ascii_lowercase().contains("panicked"),
        "must not panic on self-map:\n{}",
        combined
    );
    assert!(!res.stderr.trim().is_empty(), "expected error on stderr");
    assert!(
        combined.contains("FOO"),
        "expected 'FOO' in error message:\n{}",
        combined
    );
    assert_eq!(td.read_str(".env"), before);
}

#[test]
fn self_map_populated_key_exits_2_without_panic() {
    let td = TempDir::new();
    td.write_str(".env.example", "FOO=default\n");
    let before = "FOO=val\n";
    td.write_str(".env", before);

    let res = td.run(&["--map", "FOO=FOO", "--write"]);
    res.assert_exit(2);
    let combined = res.combined();
    assert!(
        !combined.to_ascii_lowercase().contains("panicked"),
        "must not panic on self-map:\n{}",
        combined
    );
    assert!(!res.stderr.trim().is_empty(), "expected error on stderr");
    assert!(
        combined.contains("FOO"),
        "expected 'FOO' in error message:\n{}",
        combined
    );
    assert_eq!(td.read_str(".env"), before);
}

// ---------------------------------------------------------------------------
// 5. Template has both # SENTRY_DSN=a and active SENTRY_DSN=b
// ---------------------------------------------------------------------------

#[test]
fn template_commented_and_active_same_key_keeps_comment_and_writes_active_once() {
    let td = TempDir::new();
    td.write_str(".env.example", "# SENTRY_DSN=a\nSENTRY_DSN=b\n");
    td.write_str(".env", "SENTRY_DSN=live\n");

    let first = td.run(&["--write"]);
    first.assert_exit(0);
    let expected = "# SENTRY_DSN=a\nSENTRY_DSN=live\n";
    assert_eq!(td.read_str(".env"), expected);

    let second = td.run(&["--write"]);
    second.assert_exit(0);
    assert_eq!(td.read_bytes(".env"), expected.as_bytes());

    let check = td.run(&["--check"]);
    check.assert_exit(0);
}

// ---------------------------------------------------------------------------
// 6. Mapping empty target key to commented template key without --keep-empty
// ---------------------------------------------------------------------------

#[test]
fn map_empty_key_to_commented_template_key_does_not_dump_to_unmatched() {
    let td = TempDir::new();
    td.write_str(".env.example", "APP=app\n# OPT=default\n");
    td.write_str(".env", "APP=live\nOLD=\n");

    let res = td.run(&["--map", "OLD=OPT", "--write"]);
    res.assert_exit(0);

    let actual = td.read_str(".env");
    assert_eq!(actual, "APP=live\n# OPT=default\n");
    assert!(!actual.contains(FOOTER_MARKER));
    assert!(!actual.contains("\nOPT="));
}

// ---------------------------------------------------------------------------
// 7. Spaces around = with --blank-new and --keep-empty
// ---------------------------------------------------------------------------

#[test]
fn spaces_around_equals_with_blank_new_no_trailing_ws_or_double_space() {
    let td = TempDir::new();
    td.write_str(
        ".env.example",
        "KEEP = orig\nFOO = default\nBAR = default # note\n",
    );
    td.write_str(".env", "KEEP = live\n");

    let res = td.run(&["--blank-new", "--write"]);
    res.assert_exit(0);

    let actual = td.read_str(".env");
    let lines: Vec<&str> = actual.lines().collect();
    assert_eq!(lines.len(), 3, "unexpected lines:\n{}", actual);
    assert_eq!(lines[0], "KEEP = live");

    assert!(
        lines[1].starts_with("FOO") && lines[1].ends_with('='),
        "FOO line must not have trailing whitespace after '=': {:?}",
        lines[1]
    );
    assert!(
        lines[2].starts_with("BAR")
            && lines[2].ends_with("# note")
            && lines[2].contains("= # note")
            && !lines[2].contains("  #"),
        "BAR line must not have double-space before inline comment: {:?}",
        lines[2]
    );

    let check = td.run(&["--blank-new", "--check"]);
    check.assert_exit(0);
}

#[test]
fn spaces_around_equals_with_keep_empty_no_trailing_ws_or_double_space() {
    let td = TempDir::new();
    td.write_str(".env.example", "FOO = default\nBAR = default # note\n");
    td.write_str(".env", "FOO=\nBAR=\n");

    let res = td.run(&["--keep-empty", "--write"]);
    res.assert_exit(0);

    let actual = td.read_str(".env");
    let lines: Vec<&str> = actual.lines().collect();
    assert_eq!(lines.len(), 2, "unexpected lines:\n{}", actual);

    assert!(
        lines[0].starts_with("FOO") && lines[0].ends_with('='),
        "FOO line must not have trailing whitespace after '=': {:?}",
        lines[0]
    );
    assert!(
        lines[1].starts_with("BAR")
            && lines[1].ends_with("# note")
            && lines[1].contains("= # note")
            && !lines[1].contains("  #"),
        "BAR line must not have double-space before inline comment: {:?}",
        lines[1]
    );

    let check = td.run(&["--keep-empty", "--check"]);
    check.assert_exit(0);
}

// ---------------------------------------------------------------------------
// 8. --write --strict with unmatched key: exit 2, no disk write, no false claim
// ---------------------------------------------------------------------------

#[test]
fn write_strict_with_unmatched_key_exits_2_without_modifying_or_claiming_write() {
    let td = TempDir::new();
    td.write_str(".env.example", "APP_NAME=default\nNEW_KEY=added_val\n");
    let before = "APP_NAME=live\nEXTRA_UNMATCHED=secret_val\n";
    td.write_str(".env", before);

    let res = td.run(&["--write", "--strict", "--format", "json"]);
    res.assert_exit(2);
    assert_eq!(td.read_str(".env"), before);
    assert!(td.list_tmp_files().is_empty());
    res.assert_no_leak("secret_val");

    if !res.stdout.trim().is_empty() {
        let json = parse_json(&res.stdout).expect("stdout must be valid JSON");
        assert_ne!(
            json.get("changed").and_then(JsonValue::as_bool),
            Some(true),
            "JSON must not claim changed: true when --write --strict fails:\n{}",
            res.stdout
        );
        if let Some(written) = json.get("written").and_then(JsonValue::as_bool) {
            assert!(!written, "JSON must not claim written: true:\n{}", res.stdout);
        }
        assert_ne!(
            json.get("mode").and_then(JsonValue::as_str),
            Some("write"),
            "JSON mode must not claim 'write' when write was aborted:\n{}",
            res.stdout
        );
    }
}

// ---------------------------------------------------------------------------
// 9. Empty target path (-e "") exits 1 even in dry-run mode
// ---------------------------------------------------------------------------

#[test]
fn empty_target_path_exits_1_in_dry_run_and_write() {
    let td = TempDir::new();
    td.write_str(".env.example", "A=1\n");

    td.run(&["-e", ""]).assert_exit(1);
    td.run(&["--target", ""]).assert_exit(1);
    td.run(&["--target="]).assert_exit(1);
}

// ---------------------------------------------------------------------------
// 10. Existing preserved-unmatched footer + new unmatched key
// ---------------------------------------------------------------------------

#[test]
fn existing_footer_plus_new_unmatched_key_keeps_single_footer_and_is_idempotent() {
    let td = TempDir::new();
    td.write_str(".env.example", "APP_NAME=app\nPORT=3000\n");
    let target = format!(
        "APP_NAME=prod\nPORT=8080\nNEW_EXTRA=fresh\n\n{}\nOLD_EXTRA=legacy\n",
        FOOTER_MARKER
    );
    td.write_str(".env", &target);

    let first = td.run(&["--write"]);
    first.assert_exit(0);

    let expected = format!(
        "APP_NAME=prod\nPORT=8080\n\n{}\nNEW_EXTRA=fresh\nOLD_EXTRA=legacy\n",
        FOOTER_MARKER
    );
    let after_first = td.read_str(".env");
    assert_eq!(after_first, expected);
    assert_eq!(after_first.matches(FOOTER_MARKER).count(), 1);

    let second = td.run(&["--write"]);
    second.assert_exit(0);
    assert_eq!(td.read_bytes(".env"), after_first.as_bytes());

    let check = td.run(&["--check"]);
    check.assert_exit(0);
}

// ---------------------------------------------------------------------------
// 11. Missing target .env file & comment-only target file
// ---------------------------------------------------------------------------

#[test]
fn missing_target_file_in_dry_run_and_write_modes() {
    let td = TempDir::new();
    let tpl_bytes = b"# Header\r\nA=1\r\nB=2\r\n";
    td.write_bytes(".env.example", tpl_bytes);

    let dry = td.run(&[]);
    dry.assert_exit(0);
    assert!(!td.path().join(".env").exists());

    let dry_json = td.run(&["--format", "json"]);
    dry_json.assert_exit(0);
    let val = parse_json(&dry_json.stdout).expect("valid JSON");
    assert_eq!(val.get("changed").and_then(JsonValue::as_bool), Some(true));
    assert_eq!(
        val.get("counts")
            .and_then(|c| c.get("added"))
            .and_then(JsonValue::as_f64),
        Some(2.0)
    );
    assert!(!td.path().join(".env").exists());

    let write = td.run(&["--write"]);
    write.assert_exit(0);
    assert_eq!(td.read_bytes(".env"), tpl_bytes);
    assert!(td.list_tmp_files().is_empty());

    #[cfg(unix)]
    assert_eq!(common::get_mode(&td.path().join(".env")), 0o600);
}

#[test]
fn comment_only_target_file_aligns_cleanly_preserving_target_eol() {
    let td = TempDir::new();
    td.write_bytes(".env.example", b"# Section\nA=1\nB=2\n");
    let before = b"# local comment only\r\n# another comment\r\n";
    td.write_bytes(".env", before);

    let dry = td.run(&[]);
    dry.assert_exit(0);
    assert_eq!(td.read_bytes(".env"), before);

    let write = td.run(&["--write"]);
    write.assert_exit(0);
    assert_eq!(td.read_bytes(".env"), b"# Section\r\nA=1\r\nB=2\r\n");

    let check = td.run(&["--check"]);
    check.assert_exit(0);
}

// ---------------------------------------------------------------------------
// 12. Stronger JSON schema checks, drift synonyms, and 1-to-1 greedy matching
// ---------------------------------------------------------------------------

fn assert_has_exact_keys(obj: &JsonValue, expected: &[&str]) {
    let entries = obj.as_object().expect("expected JSON object");
    assert_eq!(
        entries.len(),
        expected.len(),
        "unexpected field count in JSON object: {:?}",
        entries
    );
    for k in expected {
        assert!(
            entries.iter().any(|(ek, _)| ek == k),
            "missing JSON key '{}' in {:?}",
            k,
            entries
        );
    }
}

#[test]
fn json_schema_exact_keys_counts_drift_fields_and_zero_secrets() {
    let td = TempDir::new();
    td.write_str(
        ".env.example",
        "\
KEEP_KEY=tpl_keep_secret
DEFAULT_KEY=tpl_default_secret
ADDED_KEY=tpl_added_secret
# OPT_KEY=tpl_opt_secret
MAPPED_DST=tpl_mapped_secret
REDIS_URL=redis://tpl_redis_secret:6379
",
    );
    td.write_str(
        ".env",
        "\
KEEP_KEY=live_keep_secret
DEFAULT_KEY=
OPT_KEY=live_opt_secret
OLD_SRC=live_mapped_secret
REDIS_URI=redis://live_redis_secret:6379
EXTRA_FOO=live_extra_secret
",
    );

    let res = td.run(&["--map", "OLD_SRC=MAPPED_DST", "--format", "json"]);
    res.assert_exit(0);

    for secret in [
        "tpl_keep_secret",
        "tpl_default_secret",
        "tpl_added_secret",
        "tpl_opt_secret",
        "tpl_mapped_secret",
        "tpl_redis_secret",
        "live_keep_secret",
        "live_opt_secret",
        "live_mapped_secret",
        "live_redis_secret",
        "live_extra_secret",
    ] {
        res.assert_no_leak(secret);
    }

    let root = parse_json(&res.stdout).expect("expected valid JSON");
    assert_has_exact_keys(
        &root,
        &["mode", "changed", "counts", "keys", "warnings", "drift"],
    );
    assert_eq!(
        root.get("mode").and_then(JsonValue::as_str),
        Some("dry-run")
    );
    assert_eq!(root.get("changed").and_then(JsonValue::as_bool), Some(true));

    let counts = root.get("counts").expect("counts object");
    assert_has_exact_keys(
        counts,
        &[
            "kept",
            "added",
            "added_blank",
            "defaulted",
            "kept_empty",
            "uncommented",
            "mapped",
            "unmatched",
            "pruned",
        ],
    );
    let expected_counts = [
        ("kept", 1.0),
        ("added", 2.0),
        ("added_blank", 0.0),
        ("defaulted", 1.0),
        ("kept_empty", 0.0),
        ("uncommented", 1.0),
        ("mapped", 1.0),
        ("unmatched", 2.0),
        ("pruned", 0.0),
    ];
    for (field, expected_val) in expected_counts {
        assert_eq!(
            counts.get(field).and_then(JsonValue::as_f64),
            Some(expected_val),
            "mismatch for counts.{}",
            field
        );
    }

    let keys = root.get("keys").and_then(JsonValue::as_array).expect("keys array");
    assert_eq!(keys.len(), 8);
    for item in keys {
        assert_has_exact_keys(
            item,
            &["key", "status", "template_line", "target_line", "mapped_from"],
        );
    }
    let mapped_entry = keys
        .iter()
        .find(|k| k.get("key").and_then(JsonValue::as_str) == Some("MAPPED_DST"))
        .expect("MAPPED_DST key entry");
    assert_eq!(
        mapped_entry.get("status").and_then(JsonValue::as_str),
        Some("mapped")
    );
    assert_eq!(
        mapped_entry.get("mapped_from").and_then(JsonValue::as_str),
        Some("OLD_SRC")
    );

    let drift = root.get("drift").and_then(JsonValue::as_array).expect("drift array");
    assert_eq!(drift.len(), 1, "expected 1 drift candidate: {:?}", drift);
    let d = &drift[0];
    assert_has_exact_keys(d, &["from", "to", "score", "suggestion"]);
    assert_eq!(d.get("from").and_then(JsonValue::as_str), Some("REDIS_URI"));
    assert_eq!(d.get("to").and_then(JsonValue::as_str), Some("REDIS_URL"));
    let score = d.get("score").and_then(JsonValue::as_f64).expect("drift score");
    assert!((0.65..=1.0).contains(&score), "unexpected drift score: {score}");
    assert_eq!(
        d.get("suggestion").and_then(JsonValue::as_str),
        Some("--map REDIS_URI=REDIS_URL")
    );
}

#[test]
fn drift_synonyms_uri_url_sec_secret_key_token() {
    let td = TempDir::new();
    td.write_str(
        ".env.example",
        "REDIS_URL=redis://localhost:6379\nJWT_SECRET=dev_jwt\nAPI_TOKEN=dev_tok\n",
    );
    td.write_str(
        ".env",
        "REDIS_URI=redis://prod:6379\nJWT_SEC=prod_jwt\nAPI_KEY=prod_tok\n",
    );

    let res = td.run(&["--format", "json"]);
    res.assert_exit(0);

    let root = parse_json(&res.stdout).expect("valid JSON");
    let drift = root.get("drift").and_then(JsonValue::as_array).expect("drift array");
    assert_eq!(drift.len(), 3, "expected 3 drift candidates: {:?}", drift);

    for (from, to) in [
        ("REDIS_URI", "REDIS_URL"),
        ("JWT_SEC", "JWT_SECRET"),
        ("API_KEY", "API_TOKEN"),
    ] {
        let found = drift.iter().any(|d| {
            d.get("from").and_then(JsonValue::as_str) == Some(from)
                && d.get("to").and_then(JsonValue::as_str) == Some(to)
                && d.get("suggestion").and_then(JsonValue::as_str)
                    == Some(&format!("--map {from}={to}"))
        });
        assert!(
            found,
            "missing drift candidate {from} -> {to} in {:?}",
            drift
        );
    }
}

#[test]
fn drift_one_to_one_greedy_matching() {
    // Case A: two unmatched target keys competing for one added template key.
    let td_a = TempDir::new();
    td_a.write_str(".env.example", "DATABASE_URL=postgres://dev@localhost/db\n");
    td_a.write_str(
        ".env",
        "DB_URL=postgres://a@prod/db\nDATABASE_URI=postgres://b@prod/db\n",
    );
    let res_a = td_a.run(&["--format", "json"]);
    res_a.assert_exit(0);
    let root_a = parse_json(&res_a.stdout).expect("valid JSON");
    let drift_a = root_a
        .get("drift")
        .and_then(JsonValue::as_array)
        .expect("drift array");
    assert_eq!(drift_a.len(), 1, "expected 1-to-1 match in case A: {:?}", drift_a);
    assert_eq!(
        drift_a[0].get("from").and_then(JsonValue::as_str),
        Some("DATABASE_URI")
    );
    assert_eq!(
        drift_a[0].get("to").and_then(JsonValue::as_str),
        Some("DATABASE_URL")
    );

    // Case B: one unmatched target key competing for two added template keys.
    let td_b = TempDir::new();
    td_b.write_str(".env.example", "API_TOKEN=dev1\nAPI_AUTH_TOKEN=dev2\n");
    td_b.write_str(".env", "API_KEY=prod1\n");
    let res_b = td_b.run(&["--format", "json"]);
    res_b.assert_exit(0);
    let root_b = parse_json(&res_b.stdout).expect("valid JSON");
    let drift_b = root_b
        .get("drift")
        .and_then(JsonValue::as_array)
        .expect("drift array");
    assert_eq!(drift_b.len(), 1, "expected 1-to-1 match in case B: {:?}", drift_b);
    assert_eq!(
        drift_b[0].get("from").and_then(JsonValue::as_str),
        Some("API_KEY")
    );
    assert_eq!(
        drift_b[0].get("to").and_then(JsonValue::as_str),
        Some("API_TOKEN")
    );
}
