#!/usr/bin/env bash
# Run local release checks: formatting, unit tests, and all smoke scripts.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

echo "== cargo fmt --check =="
cargo fmt --check

echo "== cargo test =="
cargo test

for script in smoke.sh smoke-features.sh smoke-audio.sh smoke-menus.sh smoke-subtitles.sh smoke-series.sh smoke-popup.sh smoke-v04.sh; do
  echo "== scripts/$script =="
  "./scripts/$script"
done

echo "All release checks passed."
