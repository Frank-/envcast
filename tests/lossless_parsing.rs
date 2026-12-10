mod common;

use common::TempDir;

#[test]
fn preserves_bcrypt_unexpanded_vars_backticks_base64_and_urls() {
    let td = TempDir::new();
    let tpl = "\
BCRYPT_QUOTED='template'
BCRYPT_RAW=template
EXPAND_BRACE=template
EXPAND_SIMPLE=template
BACKTICK_VAL=template
BASE64_KEY=template
CALLBACK_URL=template
";
    let target = "\
BCRYPT_QUOTED='$2b$10$N9qo8uLOickgx2ZMRZoMyeIjZAgcfl7p92ldGxad68LJZdL17lhWy'
BCRYPT_RAW=$2b$10$abcdefghijklmnopqrstuv123456789012345678901234567890
EXPAND_BRACE=${UNEXPANDED}_suffix
EXPAND_SIMPLE=$PLAIN_VAR
BACKTICK_VAL=`echo $(whoami)`
BASE64_KEY=dGVzdC1zZWNyZXQtdmFsdWU==
CALLBACK_URL=postgres://user:p@ss@db.local:5432/app?sslmode=require&pool_max=10
";
    td.write_str(".env.example", tpl);
    td.write_str(".env", target);

    let res = td.run(&["--write"]);
    res.assert_exit(0);
    assert_eq!(td.read_str(".env"), target);
}

#[test]
fn preserves_hash_inside_single_double_and_backtick_quotes() {
    let td = TempDir::new();
    let tpl = "\
SQ=t
DQ=t
BQ=t
UNQUOTED=t
";
    let target = "\
SQ='abc # not comment'
DQ=\"abc # \\\"escaped\\\" \\\\ not comment\"
BQ=`abc # not comment`
UNQUOTED=foo#bar
";
    td.write_str(".env.example", tpl);
    td.write_str(".env", target);

    let res = td.run(&["--write"]);
    res.assert_exit(0);
    assert_eq!(td.read_str(".env"), target);
}

#[test]
fn preserves_inline_comments_from_target_and_falls_back_to_template() {
    let td = TempDir::new();
    let tpl = "\
KEEP_TARGET_COMMENT=default # template comment
FALLBACK_COMMENT=default # template fallback
";
    let target = "\
KEEP_TARGET_COMMENT=prod_val # target comment
FALLBACK_COMMENT=prod_val2
";
    td.write_str(".env.example", tpl);
    td.write_str(".env", target);

    let res = td.run(&["--write"]);
    res.assert_exit(0);
    let expected = "\
KEEP_TARGET_COMMENT=prod_val # target comment
FALLBACK_COMMENT=prod_val2 # template fallback
";
    assert_eq!(td.read_str(".env"), expected);
}

#[test]
fn preserves_export_prefix_in_matched_unmatched_and_commented_keys() {
    let td = TempDir::new();
    let tpl = "\
export EXPORTED=default
# export OPT_EXPORT=default
";
    let target = "\
export EXPORTED=val
export OPT_EXPORT=live
export EXTRA_EXPORT=keep
";
    td.write_str(".env.example", tpl);
    td.write_str(".env", target);

    let res = td.run(&["--write"]);
    res.assert_exit(0);
    let expected = "\
export EXPORTED=val
export OPT_EXPORT=live

# === envcast: preserved unmatched keys ===
export EXTRA_EXPORT=keep
";
    assert_eq!(td.read_str(".env"), expected);
}

#[test]
fn preserves_multiline_double_quoted_and_single_quoted_pem_keys() {
    let td = TempDir::new();
    let tpl = "\
TLS_CERT=\"placeholder\"
SSH_KEY='placeholder'
";
    let target = "\
TLS_CERT=\"-----BEGIN CERTIFICATE-----
MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8A
line2==
-----END CERTIFICATE-----\"
SSH_KEY='-----BEGIN OPENSSH PRIVATE KEY-----
b3BlbnNzaC1rZXktdjEAAAAABG5vbmU=
-----END OPENSSH PRIVATE KEY-----'
";
    td.write_str(".env.example", tpl);
    td.write_str(".env", target);

    let res = td.run(&["--write"]);
    res.assert_exit(0);
    assert_eq!(td.read_str(".env"), target);
}

#[test]
fn strips_utf8_bom_from_target_and_emits_warning() {
    let td = TempDir::new();
    td.write_str(".env.example", "APP_KEY=default\n");
    let mut target_bytes = Vec::from(b"\xEF\xBB\xBF".as_slice());
    target_bytes.extend_from_slice(b"APP_KEY=secret_value\n");
    td.write_bytes(".env", &target_bytes);

    let res = td.run(&["--write"]);
    res.assert_exit(0);
    let out = td.read_bytes(".env");
    assert_eq!(out, b"APP_KEY=secret_value\n");
    assert!(
        res.combined().to_ascii_lowercase().contains("bom"),
        "expected BOM warning in output, got:\n{}",
        res.combined()
    );
}

#[test]
fn strips_utf8_bom_from_template_and_emits_warning() {
    let td = TempDir::new();
    let mut tpl_bytes = Vec::from(b"\xEF\xBB\xBF".as_slice());
    tpl_bytes.extend_from_slice(b"APP_KEY=default\n");
    td.write_bytes(".env.example", &tpl_bytes);
    td.write_str(".env", "APP_KEY=secret_value\n");

    let res = td.run(&["--write"]);
    res.assert_exit(0);
    let out = td.read_bytes(".env");
    assert_eq!(out, b"APP_KEY=secret_value\n");
    assert!(
        res.combined().to_ascii_lowercase().contains("bom"),
        "expected BOM warning in output, got:\n{}",
        res.combined()
    );
}

#[test]
fn preserves_target_crlf_line_endings_over_lf_template() {
    let td = TempDir::new();
    td.write_bytes(".env.example", b"A=1\nB=2\n");
    td.write_bytes(".env", b"A=live\r\n");

    let res = td.run(&["--write"]);
    res.assert_exit(0);
    assert_eq!(td.read_bytes(".env"), b"A=live\r\nB=2\r\n");
}

#[test]
fn preserves_target_lf_line_endings_over_crlf_template() {
    let td = TempDir::new();
    td.write_bytes(".env.example", b"A=1\r\nB=2\r\n");
    td.write_bytes(".env", b"A=live\n");

    let res = td.run(&["--write"]);
    res.assert_exit(0);
    let out = td.read_bytes(".env");
    assert_eq!(out, b"A=live\nB=2\n");
    assert!(!out.contains(&b'\r'));
}

#[test]
fn preserves_absence_of_trailing_newline() {
    let td = TempDir::new();
    td.write_bytes(".env.example", b"A=1\nB=2\n");
    td.write_bytes(".env", b"A=live");

    let res = td.run(&["--write"]);
    res.assert_exit(0);
    assert_eq!(td.read_bytes(".env"), b"A=live\nB=2");
}

#[test]
fn empty_target_adopts_template_eol_and_trailing_newline() {
    let td = TempDir::new();
    td.write_bytes(".env.example", b"A=1\r\nB=2\r\n");
    td.write_bytes(".env", b"");

    let res = td.run(&["--write"]);
    res.assert_exit(0);
    assert_eq!(td.read_bytes(".env"), b"A=1\r\nB=2\r\n");
}
