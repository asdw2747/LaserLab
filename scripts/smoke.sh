#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
WORK="${TMPDIR:-/tmp}/laserlab-smoke"
rm -rf "$WORK"
mkdir -p "$WORK"

cd "$ROOT"
cargo run --quiet -- init "$WORK/demo"
cargo run --quiet -- build "$WORK/demo/project.toml" --fast --iso

test -f "$WORK/demo/out/BDMV/index.bdmv"
test -f "$WORK/demo/out.iso"

if command -v bd_info >/dev/null 2>&1; then
  bd_info "$WORK/demo/out" | tee "$WORK/bd_info.txt"
  grep -q "HDMV titles         : 3" "$WORK/bd_info.txt"
  bd_info "$WORK/demo/out.iso" | tee "$WORK/bd_info_iso.txt"
  grep -q "HDMV titles         : 3" "$WORK/bd_info_iso.txt"
fi

if command -v hdmv-menus >/dev/null 2>&1; then
  hdmv-menus "$WORK/demo/out" --out "$WORK/menus" | tee "$WORK/menus.txt"
  grep -q "button   0: plays 00001" "$WORK/menus.txt"
  grep -q "plays 00002 (title 2)" "$WORK/menus.txt"
fi

echo "smoke test passed: $WORK"
