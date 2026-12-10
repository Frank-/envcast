mod common;

use common::{FOOTER_MARKER, TempDir};

#[test]
fn unquoted_empty_adopts_template_default_by_default() {
    let td = TempDir::new();
    td.write_str(".env.example", "FOO=default_foo\nBAR=default_bar\n");
    td.write_str(".env", "FOO=\nBAR=   # note\n");

    let res = td.run(&["--write"]);
    res.assert_exit(0);
    assert_eq!(
        td.read_str(".env"),
        "FOO=default_foo\nBAR=default_bar\n"
    );
}

#[test]
fn unquoted_empty_preserved_with_keep_empty() {
    let td = TempDir::new();
    td.write_str(".env.example", "FOO=default_foo\nBAR=default_bar\n");
    td.write_str(".env", "FOO=\nBAR=set\n");

    let res = td.run(&["--keep-empty", "--write"]);
    res.assert_exit(0);
    assert_eq!(td.read_str(".env"), "FOO=\nBAR=set\n");
}

#[test]
fn explicit_empty_quotes_always_preserved_without_keep_empty() {
    let td = TempDir::new();
    td.write_str(".env.example", "DQ=default_dq\nSQ=default_sq\n");
    td.write_str(".env", "DQ=\"\"\nSQ=''\n");

    let res = td.run(&["--write"]);
    res.assert_exit(0);
    assert_eq!(td.read_str(".env"), "DQ=\"\"\nSQ=''\n");
}

#[test]
fn aligns_ordering_blank_lines_and_section_headers_from_fixtures() {
    let td = TempDir::new();
    let tpl = include_str!("fixtures/complex.env.example");
    let target = include_str!("fixtures/complex.env");
    td.write_str(".env.example", tpl);
    td.write_str(".env", target);

    let res = td.run(&["--write"]);
    res.assert_exit(0);

    let expected = "\
# === Application ===
APP_NAME=my-prod-service
APP_ENV=production # prod cluster

# === Security & Database ===
BCRYPT_HASH='$2b$10$N9qo8uLOickgx2ZMRZoMyeIjZAgcfl7p92ldGxad68LJZdL17lhWy'
DATABASE_URL=postgres://prod:secret@db.internal:5432/app?sslmode=require&pool=10
API_TOKEN=c3VwZXItc2VjcmV0LXRva2Vu==

# === Optional Integrations ===
SENTRY_DSN=https://live-key@sentry.io/99
# METRICS_ENABLED=false
JWT_PRIVATE_KEY=\"-----BEGIN PRIVATE KEY-----
MIIEvgIBADANBgkqhkiG9w0BAQEFAASCBKgw
-----END PRIVATE KEY-----\"

# === envcast: preserved unmatched keys ===
LEGACY_FLAG=true
";
    assert_eq!(td.read_str(".env"), expected);
}

#[test]
fn uncomments_commented_optional_key_in_place() {
    let td = TempDir::new();
    let tpl = "\
# === Core ===
APP_NAME=demo

# === Telemetry ===
# SENTRY_DSN=https://example@sentry.io/0
# METRICS_ENABLED=false
";
    let target = "\
SENTRY_DSN=https://prod@sentry.io/42
APP_NAME=prod-app
";
    td.write_str(".env.example", tpl);
    td.write_str(".env", target);

    let res = td.run(&["--write"]);
    res.assert_exit(0);

    let expected = "\
# === Core ===
APP_NAME=prod-app

# === Telemetry ===
SENTRY_DSN=https://prod@sentry.io/42
# METRICS_ENABLED=false
";
    let actual = td.read_str(".env");
    assert_eq!(actual, expected);
    assert!(!actual.contains(FOOTER_MARKER));
}

#[test]
fn uncomments_commented_optional_key_with_explicit_empty_quotes() {
    let td = TempDir::new();
    td.write_str(".env.example", "# SENTRY_DSN=default\n");
    td.write_str(".env", "SENTRY_DSN=\"\"\n");

    let res = td.run(&["--write"]);
    res.assert_exit(0);

    let actual = td.read_str(".env");
    assert_eq!(actual, "SENTRY_DSN=\"\"\n");
    assert!(!actual.contains(FOOTER_MARKER));
}

#[test]
fn non_assignment_comment_mentioning_key_is_not_uncommented() {
    let td = TempDir::new();
    let tpl = "\
# SENTRY_DSN is optional
APP_NAME=demo
";
    let target = "\
APP_NAME=prod
SENTRY_DSN=https://prod@sentry.io/1
";
    td.write_str(".env.example", tpl);
    td.write_str(".env", target);

    let res = td.run(&["--write"]);
    res.assert_exit(0);

    let expected = "\
# SENTRY_DSN is optional
APP_NAME=prod

# === envcast: preserved unmatched keys ===
SENTRY_DSN=https://prod@sentry.io/1
";
    assert_eq!(td.read_str(".env"), expected);
}
