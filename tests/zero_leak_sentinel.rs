mod common;

use common::json::parse_json;
use common::{SENTINEL, TempDir};

#[test]
fn zero_leak_across_dry_run_write_and_prune_text_mode() {
    let td = TempDir::new();
    td.write_str(
        ".env.example",
        &format!(
            "ACTIVE_KEY=tpl_{s}\nADDED_KEY=added_{s}\n# OPT_KEY=opt_{s}\nNEW_TARGET=new_{s}\n",
            s = SENTINEL
        ),
    );
    td.write_str(
        ".env",
        &format!(
            "ACTIVE_KEY=live_{s}\nOPT_KEY=optlive_{s}\nUNMATCHED_KEY=unmatched_{s}\nOLD_SRC=mapped_{s}\n",
            s = SENTINEL
        ),
    );

    let dry = td.run(&[]);
    dry.assert_exit(0);
    dry.assert_no_leak(SENTINEL);

    let write = td.run(&["--write"]);
    write.assert_exit(0);
    write.assert_no_leak(SENTINEL);

    let prune = td.run(&["--prune", "--write"]);
    prune.assert_exit(0);
    prune.assert_no_leak(SENTINEL);

    td.write_str(
        ".env",
        &format!("ACTIVE_KEY=live_{s}\nOLD_SRC=mapped_{s}\n", s = SENTINEL),
    );
    let mapped = td.run(&["--map", "OLD_SRC=NEW_TARGET", "--write"]);
    mapped.assert_exit(0);
    mapped.assert_no_leak(SENTINEL);
}

#[test]
fn zero_leak_in_check_mode_aligned_and_out_of_sync() {
    let td = TempDir::new();
    td.write_str(".env.example", &format!("K=tpl_{}\nNEW_K=new_{}\n", SENTINEL, SENTINEL));
    td.write_str(".env", &format!("K=live_{}\n", SENTINEL));

    let out_of_sync = td.run(&["--check"]);
    out_of_sync.assert_exit(2);
    out_of_sync.assert_no_leak(SENTINEL);

    td.run(&["--write"]).assert_exit(0);
    let aligned = td.run(&["--check"]);
    aligned.assert_exit(0);
    aligned.assert_no_leak(SENTINEL);
}

#[test]
fn zero_leak_in_strict_mode() {
    let td = TempDir::new();
    td.write_str(".env.example", &format!("DATABASE_HOST=tpl_{}\n", SENTINEL));
    td.write_str(
        ".env",
        &format!("DB_HOST=drift_{}\nEXTRA=unmatched_{}\n", SENTINEL, SENTINEL),
    );

    let res = td.run(&["--strict"]);
    res.assert_exit(2);
    res.assert_no_leak(SENTINEL);
}

#[test]
fn zero_leak_in_json_format_across_modes() {
    let td = TempDir::new();
    td.write_str(
        ".env.example",
        &format!("DATABASE_HOST=tpl_{}\n# OPT=opt_{}\n", SENTINEL, SENTINEL),
    );
    td.write_str(
        ".env",
        &format!("DB_HOST=drift_{}\nOPT=optlive_{}\n", SENTINEL, SENTINEL),
    );

    let dry = td.run(&["--format", "json"]);
    dry.assert_exit(0);
    dry.assert_no_leak(SENTINEL);
    parse_json(&dry.stdout).expect("dry-run --format json must be valid JSON");

    let check = td.run(&["--check", "--format", "json"]);
    check.assert_exit(2);
    check.assert_no_leak(SENTINEL);

    let strict = td.run(&["--strict", "--format", "json"]);
    strict.assert_exit(2);
    strict.assert_no_leak(SENTINEL);

    let write = td.run(&["--write", "--format", "json"]);
    write.assert_exit(0);
    write.assert_no_leak(SENTINEL);
    parse_json(&write.stdout).expect("write --format json must be valid JSON");
}

#[test]
fn zero_leak_with_multiline_values() {
    let td = TempDir::new();
    td.write_str(".env.example", "CERT=\"tpl\"\nKEY='tpl'\n");
    td.write_str(
        ".env",
        &format!(
            "CERT=\"line1\n{s}\nline3\"\nKEY='lineA\n{s}\nlineC'\n",
            s = SENTINEL
        ),
    );

    let dry = td.run(&[]);
    dry.assert_exit(0);
    dry.assert_no_leak(SENTINEL);

    let write = td.run(&["--write"]);
    write.assert_exit(0);
    write.assert_no_leak(SENTINEL);

    let json = td.run(&["--format", "json"]);
    json.assert_exit(0);
    json.assert_no_leak(SENTINEL);
}

#[test]
fn zero_leak_on_duplicate_key_errors_and_dedupe_last() {
    let td = TempDir::new();
    td.write_str(".env.example", "DUP=default\n");
    td.write_str(
        ".env",
        &format!("DUP=first_{s}\nDUP=second_{s}\n", s = SENTINEL),
    );

    let fail_res = td.run(&[]);
    fail_res.assert_exit(2);
    fail_res.assert_no_leak(SENTINEL);

    let last_res = td.run(&["--dedupe", "last", "--write"]);
    last_res.assert_exit(0);
    last_res.assert_no_leak(SENTINEL);

    td.write_str(
        ".env.example",
        &format!("TPL_DUP=one_{s}\nTPL_DUP=two_{s}\n", s = SENTINEL),
    );
    td.write_str(".env", "TPL_DUP=val\n");
    let tpl_dup = td.run(&["--dedupe", "last"]);
    tpl_dup.assert_exit(2);
    tpl_dup.assert_no_leak(SENTINEL);
}

#[test]
fn zero_leak_on_drifted_keys() {
    let td = TempDir::new();
    td.write_str(
        ".env.example",
        &format!("DATABASE_PASSWORD=dev_{}\n", SENTINEL),
    );
    td.write_str(".env", &format!("DB_PASS=prod_{}\n", SENTINEL));

    let text_res = td.run(&[]);
    text_res.assert_exit(0);
    text_res.assert_no_leak(SENTINEL);

    let json_res = td.run(&["--format", "json"]);
    json_res.assert_exit(0);
    json_res.assert_no_leak(SENTINEL);
}

#[test]
fn zero_leak_on_malformed_target_syntax_lines() {
    let cases = [
        format!("BAD_DQ=\"unterminated_{}\n", SENTINEL),
        format!("BAD_SQ='unterminated_{}\n", SENTINEL),
        format!("BAD_BQ=`unterminated_{}\n", SENTINEL),
        format!("MISSING_EQUALS_{}\n", SENTINEL),
        format!("123BAD={}\n", SENTINEL),
    ];

    for (idx, content) in cases.iter().enumerate() {
        let td = TempDir::new();
        td.write_str(".env.example", "OK=1\n");
        td.write_str(".env", &format!("OK=1\n{}", content));

        let res = td.run(&["--write"]);
        res.assert_exit(2);
        res.assert_no_leak(SENTINEL);
        assert!(
            res.combined().contains('2'),
            "case {}: expected line number '2' in parse error:\n{}",
            idx,
            res.combined()
        );
    }
}

#[test]
fn zero_leak_on_malformed_template_syntax_line() {
    let td = TempDir::new();
    td.write_str(".env.example", &format!("NOT_AN_ASSIGNMENT_{}\n", SENTINEL));
    td.write_str(".env", "OK=1\n");

    let res = td.run(&[]);
    res.assert_exit(2);
    res.assert_no_leak(SENTINEL);
}
