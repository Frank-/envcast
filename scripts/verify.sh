#!/usr/bin/env bash
set -euo pipefail
if [ -n "${1:-}" ]; then
  git diff --quiet "$1" -- tests/ SPEC.md || { echo "FAIL: locked files changed"; exit 1; }
fi


if grep -rnE 'std::net|std::process::Command|std::env::var\b|std::env::vars|unsafe\s*\{' src/; then
  echo "FAIL: banned API or unsafe block in src/"; exit 1
fi

if grep -rnE '#\[ignore|#\[allow\((dead_code|unused)' src/ tests/; then
  echo "FAIL: ignored test or suppressed warning"; exit 1
fi

cargo metadata --format-version 1 | python3 -c '
import json, sys
m = json.load(sys.stdin)
pkgs = m["packages"]
if len(pkgs) != 1 or pkgs[0]["dependencies"]:
    print("FAIL: external dependency detected:", [p["name"] for p in pkgs])
    sys.exit(1)
'

cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
ls -lh target/release/envcast