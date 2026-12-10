# envcast

[![CI](https://github.com/Frank-/envcast/actions/workflows/ci.yml/badge.svg)](https://github.com/Frank-/envcast/actions/workflows/ci.yml)

Lossless, zero-dependency CLI that aligns `.env` files to `.env.example` without leaking secrets.

## Why `envcast`

- **Exact layout alignment:** Rebuilds `.env` to match `.env.example` section headers, comments, and key ordering, uncommenting optional `# KEY=` entries in place when populated.
- **Lossless secret preservation:** Keeps every populated secret verbatim (quotes, multiline values, literal `$VAR`/bcrypt strings) and preserves unmatched keys in a footer unless `--prune` is passed.
- **Zero secret leakage:** Never prints secret values—even in parse errors or `--format json` output (`SecretValue` redacts `Debug` and `Display` at compile time).
- **Zero dependencies & safe Rust:** Built on `std` alone with `#![forbid(unsafe_code)]`, zero network calls, and zero subprocess execution.
- **Tiny static binary:** Compiles to a single ~400 KB stripped binary (`opt-level = "z"`, LTO).

## Install

1. **Prebuilt binaries** from [GitHub Releases](https://github.com/Frank-/envcast/releases). Verify the checksum and build provenance before running:

   ```sh
   sha256sum -c SHA256SUMS.txt --ignore-missing
   gh attestation verify envcast-<version>-<target>.tar.gz --repo Frank-/envcast
   ```

2. **Build from source:**

   ```sh
   cargo install --git https://github.com/Frank-/envcast --locked
   ```

## Quick Usage

```sh
# Read-only dry-run (default): inspect planned changes without modifying .env
envcast

# Apply alignment atomically to .env
envcast --write

# Safe production update: add new template keys as empty (KEY=) instead of defaults
envcast --blank-new --write

# CI / deploy gate: exit 2 if .env differs, has unmatched keys, or triggers drift warnings
envcast --check --strict

# Migrate a renamed key after a drift warning
envcast --map DB_URL=DATABASE_URL --write
```

## CLI Options

| Flag | Description |
| --- | --- |
| `-t, --template PATH` | Master template file (default: `.env.example`) |
| `-e, --target PATH` | Target env file (default: `.env`) |
| `-w, --write` | Apply changes atomically to target |
| `--check` | Read-only CI check; exit `2` if target differs |
| `--prune` | Discard unmatched target keys instead of preserving them |
| `--blank-new` | Write newly added template keys as empty (`KEY=`) |
| `--keep-empty` | Keep empty target assignments instead of template defaults |
| `--map OLD=NEW` | Explicitly migrate a renamed key (repeatable) |
| `--dedupe fail\|last` | Duplicate target key policy (default: `fail`) |
| `--drift-threshold NUM` | Rename warning threshold `0.0..1.0` (default: `0.65`) |
| `--backup PATH` | Write pre-sync backup to `PATH` (mode `0600`, refuses overwrite) |
| `--follow-symlinks` | Allow writing through a symlink target |
| `--strict` | Exit `2` if any unmatched keys or drift warnings exist |
| `--format text\|json` | Report format (default: `text`) |
| `-h, --help` | Print usage |
| `-V, --version` | Print version |

Exit codes: `0` success or aligned, `1` operational/I/O/CLI error, `2` validation, `--check` diff, or `--strict` failure.

## Security & Auditability

- **Compile-time redaction:** Secret values live inside `SecretValue` (`src/secret.rs`), which has no public `.as_str()` or `Deref` and always formats as `[REDACTED]`.
- **Atomic `0600` writes:** Refuses symlinks by default, writes a `0600` temporary file in the target directory, calls `fsync`, and renames atomically.
- **Supply-chain minimalism:** `Cargo.lock` contains only `envcast` (`[dependencies]` is empty), enforced by `./scripts/verify.sh` alongside `clippy` and banned-API checks.

## Contributing & Scope

`envcast` is intentionally feature-complete and **does not accept unsolicited Pull Requests**, keeping the codebase small and the security audit surface minimal. You are welcome to fork freely under the [MIT License](LICENSE), and bug reports with a minimal sanitised reproduction are welcome in [Issues](https://github.com/Frank-/envcast/issues).
