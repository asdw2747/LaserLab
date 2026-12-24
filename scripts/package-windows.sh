#!/usr/bin/env bash
# Build and assemble the portable Windows ZIP:
#   dist/LaserLab-<version>-win64.zip
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
TARGET="${TARGET:-x86_64-pc-windows-gnu}"
SKIP_BUILD=0
if [[ "${1:-}" == "--skip-build" ]]; then
  SKIP_BUILD=1
fi

if [[ "$SKIP_BUILD" -eq 0 ]]; then
  echo "Building LaserLab ${VERSION} for ${TARGET}..."
  if [[ "$TARGET" == *-msvc && "${USE_XWIN:-0}" == "1" ]]; then
    cargo xwin build --release --target "$TARGET"
  else
    cargo build --release --target "$TARGET"
  fi
fi

BIN_DIR="$ROOT/target/$TARGET/release"
GUI_EXE="$BIN_DIR/laserlab-gui.exe"
CLI_EXE="$BIN_DIR/laserlab.exe"
if [[ ! -f "$GUI_EXE" || ! -f "$CLI_EXE" ]]; then
  echo "Missing built executables in $BIN_DIR" >&2
  exit 1
fi

if [[ -n "${FFMPEG_WIN_DIR:-}" && -f "$FFMPEG_WIN_DIR/ffmpeg.exe" ]]; then
  TOOLS_SRC="$FFMPEG_WIN_DIR"
else
  TOOLS_SRC="${FFMPEG_WIN_CACHE:-$ROOT/vendor/ffmpeg-win64}/bin"
  "$ROOT/scripts/fetch-windows-tools.sh" "$TOOLS_SRC"
fi
if [[ ! -f "$TOOLS_SRC/ffmpeg.exe" || ! -f "$TOOLS_SRC/ffprobe.exe" || ! -f "$TOOLS_SRC/tsmuxer.exe" ]]; then
  echo "ffmpeg.exe / ffprobe.exe / tsmuxer.exe not found in $TOOLS_SRC" >&2
  exit 1
fi

STAGE="$ROOT/dist/LaserLab"
ZIP="$ROOT/dist/LaserLab-${VERSION}-win64.zip"
mkdir -p "$ROOT/dist"
rm -rf "$STAGE"
rm -f "$ZIP" "$ZIP.sha256" "$ROOT/dist/LaserLab-${VERSION}-checksums.txt"
mkdir -p "$STAGE/tools" "$STAGE/LICENSES"
cp "$GUI_EXE" "$STAGE/LaserLab.exe"
cp "$CLI_EXE" "$STAGE/laserlab.exe"
cp "$TOOLS_SRC/ffmpeg.exe" "$STAGE/tools/ffmpeg.exe"
cp "$TOOLS_SRC/ffprobe.exe" "$STAGE/tools/ffprobe.exe"
cp "$TOOLS_SRC/tsmuxer.exe" "$STAGE/tools/tsmuxer.exe"
cp "$ROOT/LICENSE" "$STAGE/LICENSES/LaserLab-MIT.txt"
cp "$ROOT/packaging/FFMPEG-NOTICE.txt" "$STAGE/LICENSES/FFMPEG-NOTICE.txt"
if [[ -f "${FFMPEG_WIN_CACHE:-$ROOT/vendor/ffmpeg-win64}/FFMPEG-LICENSE.txt" ]]; then
  cp "${FFMPEG_WIN_CACHE:-$ROOT/vendor/ffmpeg-win64}/FFMPEG-LICENSE.txt" \
    "$STAGE/LICENSES/FFMPEG-LICENSE.txt"
elif [[ -f "${FFMPEG_WIN_DIR:-}/LICENSE" ]]; then
  cp "${FFMPEG_WIN_DIR:-}/LICENSE" "$STAGE/LICENSES/FFMPEG-LICENSE.txt"
fi
if [[ ! -s "$STAGE/LICENSES/FFMPEG-LICENSE.txt" ]]; then
  echo "Missing FFmpeg license text (expected vendor/ffmpeg-win64/FFMPEG-LICENSE.txt)" >&2
  exit 1
fi
cp "$ROOT/packaging/TSMUXER-NOTICE.txt" "$STAGE/LICENSES/TSMUXER-NOTICE.txt"
cp "$ROOT/packaging/TSMUXER-LICENSE.txt" "$STAGE/LICENSES/TSMUXER-LICENSE.txt"
cp "$ROOT/packaging/DEJAVU-NOTICE.txt" "$STAGE/LICENSES/DEJAVU-NOTICE.txt"
cp "$ROOT/packaging/DEJAVU-LICENSE.txt" "$STAGE/LICENSES/DEJAVU-LICENSE.txt"
cp "$ROOT/packaging/README-WINDOWS.txt" "$STAGE/README.txt"

REQUIRED=(
  "LaserLab.exe"
  "laserlab.exe"
  "tools/ffmpeg.exe"
  "tools/ffprobe.exe"
  "tools/tsmuxer.exe"
  "LICENSES/LaserLab-MIT.txt"
  "LICENSES/FFMPEG-NOTICE.txt"
  "LICENSES/TSMUXER-NOTICE.txt"
  "LICENSES/TSMUXER-LICENSE.txt"
  "LICENSES/DEJAVU-NOTICE.txt"
  "LICENSES/DEJAVU-LICENSE.txt"
  "README.txt"
)
for rel in "${REQUIRED[@]}"; do
  if [[ ! -s "$STAGE/$rel" ]]; then
    echo "Missing or empty package file: $rel" >&2
    exit 1
  fi
done

if command -v zip >/dev/null 2>&1; then
  (cd "$ROOT/dist" && zip -q -r "$(basename "$ZIP")" "LaserLab")
else
  python3 - "$ROOT/dist" "LaserLab" "$ZIP" <<'PY'
import os, sys, zipfile
base, folder, out = sys.argv[1:]
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
    for root, dirs, files in os.walk(os.path.join(base, folder)):
        for f in files:
            p = os.path.join(root, f)
            z.write(p, os.path.relpath(p, base))
PY
fi

if command -v sha256sum >/dev/null 2>&1; then
  SHA256="$(sha256sum "$ZIP" | awk '{print $1}')"
  MD5="$(md5sum "$ZIP" | awk '{print $1}')"
elif command -v shasum >/dev/null 2>&1; then
  SHA256="$(shasum -a 256 "$ZIP" | awk '{print $1}')"
  MD5="$(md5sum "$ZIP" 2>/dev/null | awk '{print $1}' || true)"
else
  SHA256="$(python3 - "$ZIP" <<'PY'
import hashlib, sys
print(hashlib.sha256(open(sys.argv[1], 'rb').read()).hexdigest())
PY
)"
  MD5="$(python3 - "$ZIP" <<'PY'
import hashlib, sys
print(hashlib.md5(open(sys.argv[1], 'rb').read()).hexdigest())
PY
)"
fi
ZIP_NAME="$(basename "$ZIP")"
printf '%s  %s\n' "$SHA256" "$ZIP_NAME" > "$ZIP.sha256"
{
  printf 'SHA256  %s  %s\n' "$SHA256" "$ZIP_NAME"
  printf 'MD5     %s  %s\n' "$MD5" "$ZIP_NAME"
} > "$ROOT/dist/LaserLab-${VERSION}-checksums.txt"

echo "Portable package: $ZIP"
ls -lh "$ZIP"
echo "SHA256: $SHA256"
echo "MD5:    $MD5"
echo "Checksums: $ZIP.sha256"
echo "           $ROOT/dist/LaserLab-${VERSION}-checksums.txt"
