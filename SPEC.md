# envcast — Engineering Specification (v1.0)

## 1. Purpose

`envcast` is a tiny, standalone, zero-network Rust CLI that aligns a target `.env`
file to the exact layout, section headers, comments, and key ordering of a master
template file (`.env.example`) while preserving every populated secret in `.env`
losslessly and never printing secret values to stdout, stderr, or logs.

## 2. Hard Engineering & Security Constraints

Violating any constraint below is a build/review failure:

1. **Zero third-party dependencies:** `[dependencies]` and `[dev-dependencies]`
   in `Cargo.toml` MUST remain empty. Standard library (`std`) only.
2. **Safe Rust only:** `#![forbid(unsafe_code)]` and `#![deny(unused_must_use)]`
   at the top of `src/main.rs` and `src/lib.rs`.
3. **Zero-network & zero-exec invariant:** Source files MUST NOT reference
   `std::net`, `std::process::Command`, `std::env::var`, or `std::env::vars`.
   (Only `std::env::args_os` is permitted for CLI parsing.)
4. **No secret leakage (compile-time enforced):**
   - Raw secret values MUST be stored in `SecretValue` inside `src/secret.rs`
     with a private inner `String` field.
   - `SecretValue` MUST implement `Debug` and `Display` to output `"[REDACTED]"`.
   - `SecretValue` MUST NOT expose `.as_str()` or `Deref<Target = str>` publicly.
   - Only two operations may touch the inner string:
     - `SecretValue::classify_shape(&self) -> ValueShape` (returns an enum:
       `Empty`, `Bool`, `Integer`, `Url`, `Email`, `Path`, `Duration`, `Multiline`, `Opaque`).
     - `SecretValue::write_raw<W: std::io::Write>(&self, w: &mut W) -> std::io::Result<()>`
       used exclusively by the file writer.
5. **Boring, auditable code:** Target <= 1,200 LOC across `src/` (excluding tests).
   No custom macros, no complex trait hierarchies, no unnecessary generics.

## 3. Module Layout

src/
lib.rs // Crate root, #![forbid(unsafe_code)], public pipeline entry
main.rs // Thin CLI entrypoint mapping Result to exit codes
cli.rs // Hand-written arg parser (no external crate)
secret.rs // SecretValue newtype + ValueShape classifier
parser.rs // Lossless byte-scanner CST parser
reconcile.rs // Template alignment, uncommenting, footer preservation
drift.rs // Heuristic rename/drift scorer (Jaccard + Jaro-Winkler + shape)
fs_atomic.rs // Symlink guard, 0600 temp file, fsync, atomic rename
report.rs // Text & JSON reporting (keys, line numbers, statuses only)

## 4. Lossless CST Parsing Rules (`src/parser.rs`)

Parse raw bytes into a `Document { has_bom: bool, eol: Eol, trailing_newline: bool, nodes: Vec<Node> }`.
Never perform variable expansion (`$VAR`, `${VAR}`, backticks, bcrypt `$2b$...`
must remain literal bytes).

### Node Variants

- `BlankLine`
- `Comment(String)` — Any `#` line that is NOT a valid `CommentedAssignment`
- `CommentedAssignment { raw_line: String, key: String, has_export: bool }`
  - Matches `^[ \t]*#[ \t]*(export[ \t]+)?([A-Za-z_][A-Za-z0-9_]*)[ \t]*=.*$`
  - Used so active keys in target `.env` can match optional commented keys in `.env.example`.
- `Assignment`:
  - `leading_ws: String`
  - `has_export: bool`
  - `key: String`
  - `sep: String` (exact whitespace + `=` + whitespace between key and value)
  - `raw_value: SecretValue` (exact raw bytes of the value, preserving quotes and multiline newlines)
  - `is_empty: bool` (`true` ONLY for unquoted empty value `KEY=` or `KEY=   # comment`;
    `KEY=""` and `KEY=''` MUST have `is_empty == false`)
  - `inline_comment: Option<String>` (leading spaces + `#...` outside quotes)
  - `line_no: usize` (1-based start line)

### Quoting & Multiline Rules

Single-quoted (`'...'`): strictly literal until the next `'` (no escape processing); may span lines.

- Double-quoted (`"..."`): supports `\"` and `\\` escapes; may span lines.
- Backtick-quoted (`` `...` ``): literal until matching `` ` ``; may span lines.
- Unquoted: runs until unescaped `#` preceded by at least one space/tab, or EOL.
  Trailing whitespace before EOL/inline comment is excluded from the value.
- **Malformed syntax** (unterminated multiline quote, invalid key identifier,
  non-comment line missing `=`): return `ParseError { file_role, line_no, kind }`.
  NEVER include the offending line text or value in the error message.
- **BOM & EOL:** Detect UTF-8 BOM (`\xEF\xBB\xBF`), strip on parse, emit warning.
  Preserve target file's EOL (`LF` or `CRLF`, defaulting to template EOL if target
  is empty/missing) and trailing newline state.

## 5. Reconciliation Semantics (`src/reconcile.rs`)

Input: `template: Document`, `target: Document`, `options: ReconcileOptions`.

### Duplicate Keys in Target

- If `target` defines the same key more than once:
  - Default (`--dedupe fail`): abort with exit code `2` listing key name + line numbers.
  - `--dedupe last`: keep the last definition and emit a warning.
- Duplicate keys in `template` always fail with exit code `2`.

### Explicit Remapping (`--map OLD=NEW`)

- Applied before matching. Moves target's `OLD` value to key `NEW`.
- Fails with exit code `2` if `OLD` does not exist in target, `NEW` does not
  exist in template (active or commented), or `NEW` is already populated in target.

### Template Walk (exact top-to-bottom order)

1. `BlankLine` / `Comment`: emit verbatim from template.
   (If a template accidentally contains the `envcast` footer marker, stop before duplicating.)
2. `Assignment` (template key `K`):
   - If target has `K` and (`!target.is_empty` OR `--keep-empty`):
     emit `K` with target's `raw_value`, preserving template's section position
     and keeping target's `inline_comment` (falling back to template's `inline_comment`
     if target has none). Status: `Kept`.
   - Else if target has `K` and `target.is_empty`:
     if `--blank-new` is false, adopt template's `raw_value` (`Defaulted`);
     if `--blank-new` is true, emit empty `K=` (`KeptEmpty`).
   - Else (target missing `K`):
     if `--blank-new` is true, emit `K=` (empty value) with status `AddedBlank`;
     else emit template's line verbatim with status `Added`.
3. `CommentedAssignment` (template key `K`, e.g., `# SENTRY_DSN=`):
   - If target has active `K` (and `!target.is_empty` OR `--keep-empty`):
     uncomment IN PLACE at this exact position using target's `raw_value`.
     Status: `Uncommented`.
   - Else: emit template's commented line verbatim.

### Unmatched Target Keys (Failsafe Preservation)

- Any active key in `target` not consumed by template (and not mapped via `--map`)
  is `Unmatched`.
- If `--prune` is NOT set (default):
  - Append a single blank line followed by exact delimiter:
    `# === envcast: preserved unmatched keys ===`
  - Emit unmatched target assignments in their original target order.
  - Emit a `WARN` entry for every unmatched key.
- If `--prune` IS set:
  - Omit unmatched keys from output and report them as `Pruned`.

### Idempotency Invariant

- Strip any previous `# === envcast: preserved unmatched keys ===` header when
  parsing `target` so running `envcast --write` twice produces byte-for-byte
  identical output with zero duplicate headers.

## 6. Key-Name Drift / Rename Detection (`src/drift.rs`)

Compare ONLY `U` (unmatched target keys) against `N` (template keys with status
`Added`, `AddedBlank`, or `Defaulted`).

For each pair `(u, n)`:

1. **Canonical tokens:** split on `_`, uppercase, normalize synonyms via static table:
   `DB<->DATABASE`, `PWD/PASS<->PASSWORD`, `URI<->URL`, `HOST<->HOSTNAME`,
   `ADDR<->ADDRESS`, `SEC<->SECRET`, `KEY<->TOKEN`, `ENV<->ENVIRONMENT`,
   `APP<->SERVICE`, `MSG<->MESSAGE`, `CFG/CONF<->CONFIG`, `MAX<->LIMIT`.
2. **Score** `S in [0.0, 1.0]`:
   - `0.55 * weighted_jaccard(tokens_u, tokens_n)` (1.25x boost for matching
     first token prefix or last token suffix, clamped to 1.0)
   - `0.35 * jaro_winkler(u_upper, n_upper)`
   - `0.10 * shape_match(u.value_shape, n.template_shape)` (1.0 if identical
     non-Opaque/non-Empty shape, 0.0 otherwise)
3. Report best 1-to-1 greedy match per unmatched key where `S >= threshold`
   (default `0.65`, configurable via `--drift-threshold`).
4. **Never auto-migrate.** Always emit as a warning suggesting `--map OLD=NEW`.

## 7. Atomic Filesystem & Permission Contract (`src/fs_atomic.rs`)

- **Symlink guard:** Use `std::fs::symlink_metadata` on target path. If target
  is a symlink, fail with exit code `1` unless `--follow-symlinks` is set.
- **Permission audit:** On Unix, warn if existing target permissions have group
  or other bits set (`mode & 0o077 != 0`).
- **Atomic write (`--write`):**
  1. If `--backup PATH` is given, write original target bytes to `PATH` with
     `create_new(true)` and mode `0o600` (Unix), `sync_all()`.
  2. Create temp file `.envcast.tmp.<pid>.<counter>` in the SAME directory as
     target with `OpenOptions::create_new(true)` and mode `0o600` (Unix).
  3. Stream rendered output directly via `SecretValue::write_raw`.
  4. Call `file.sync_all()`.
  5. Atomically `std::fs::rename(tmp_path, target_path)`.
  6. Best-effort `sync_all()` on parent directory.
  7. On any error before rename, unlink the temp file before returning error.

## 8. CLI Interface & Exit Codes (`src/cli.rs`, `src/report.rs`)

Default mode (no `--write`): **read-only dry run**.

Options:
-t, --template PATH Master template [default: .env.example]
-e, --target PATH Target env file [default: .env]
-w, --write Apply changes atomically
--check Read-only CI check; exit 2 if target differs from output
--prune Discard unmatched target keys instead of preserving them
--blank-new Write newly added template keys as empty (`KEY=`)
--keep-empty Keep empty target assignments instead of template defaults
--map OLD=NEW Explicitly migrate a renamed key (repeatable)
--dedupe fail|last Duplicate target key policy [default: fail]
--drift-threshold NUM Rename warning threshold 0.0..1.0 [default: 0.65]
--backup PATH Write pre-sync backup to PATH (mode 0600, refuses overwrite)
--follow-symlinks Allow writing through a symlink target
--strict Exit 2 if any unmatched keys or drift warnings exist
--format text|json Report format [default: text]
-h, --help Print usage
-V, --version Print version

Exit Codes:
0 = Success (or already aligned in --check mode)
1 = Operational/IO/CLI-argument error
2 = Validation/sync error (--check diff found, parse error, duplicate key, --strict violation)

JSON report schema MUST contain only key names, line numbers, status counts,
warnings, and drift candidates—NEVER values.

### JSON Error Contract (`--format json`)

- When `--format json` is active, any operational, parse, or validation error
  (exit code `1` or `2`) MUST be written to `stdout` as a single valid JSON
  object with `"error"` (string) and `"exit_code"` (integer `1` or `2`), and
  `stderr` MUST remain empty. (Non-error `--check` diffs and `--strict`
  violations continue to emit the JSON sync report on `stdout` with exit code
  `2` and empty `stderr`.)
- Error JSON MUST still obey the zero-leak invariant (never include raw secret
  values or offending line text) and MUST properly escape JSON string
  characters (such as quotes, backslashes, and control characters).
- Default `--format text` error behaviour on `stderr` remains unchanged.

## 9. Release Profile (`Cargo.toml`)

[profile.release]
opt-level = "z"
lto = true
codegen-units = 1
panic = "abort"
strip = true
