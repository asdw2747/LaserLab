#!/usr/bin/env bash
# Write per-file .sha256 sidecars and a combined checksum manifest in dist/.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
MANIFEST="$ROOT/dist/LaserLab-${VERSION}-checksums.txt"

hash_file() {
  local algo="$1"
  local file="$2"
  if [[ "$algo" == "sha256" ]]; then
    if command -v sha256sum >/dev/null 2>&1; then
      sha256sum "$file" | awk '{print $1}'
    elif command -v shasum >/dev/null 2>&1; then
      shasum -a 256 "$file" | awk '{print $1}'
    else
      python3 - "$file" <<'PY'
import hashlib, sys
print(hashlib.sha256(open(sys.argv[1], 'rb').read()).hexdigest())
PY
    fi
  else
    if command -v md5sum >/dev/null 2>&1; then
      md5sum "$file" | awk '{print $1}'
    else
      python3 - "$file" <<'PY'
import hashlib, sys
print(hashlib.md5(open(sys.argv[1], 'rb').read()).hexdigest())
PY
    fi
  fi
}

shopt -s nullglob
FILES=("$ROOT/dist"/LaserLab-"${VERSION}"-*.zip "$ROOT/dist"/LaserLab-"${VERSION}"-*.AppImage)
shopt -u nullglob

if [[ ${#FILES[@]} -eq 0 ]]; then
  echo "No release artifacts found in $ROOT/dist" >&2
  exit 1
fi

printf '' > "$MANIFEST"
for file in "${FILES[@]}"; do
  name="$(basename "$file")"
  sha="$(hash_file sha256 "$file")"
  md5="$(hash_file md5 "$file")"
  printf '%s  %s\n' "$sha" "$name" > "$file.sha256"
  printf 'SHA256  %s  %s\n' "$sha" "$name" >> "$MANIFEST"
  printf 'MD5     %s  %s\n' "$md5" "$name" >> "$MANIFEST"
done

echo "Checksums written:"
ls -lh "$MANIFEST" "$ROOT"/dist/LaserLab-"${VERSION}"-*.sha256
