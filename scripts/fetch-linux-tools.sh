#!/usr/bin/env bash
# Fetch pinned Linux FFmpeg/FFprobe and tsMuxeR binaries used in the AppImage.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
CACHE="${FFMPEG_LINUX_CACHE:-$ROOT/vendor/linux-tools}"
OUT="${1:-$CACHE/bin}"

FFMPEG_VERSION="N-130659-g2e805fa820"
FFMPEG_URL="https://github.com/BtbN/FFmpeg-Builds/releases/download/autobuild-2026-12-24-14-01/ffmpeg-N-130659-g2e805fa820-linux64-gpl.tar.xz"
FFMPEG_SHA256="dbd32e923aa6ff0b811efe31cf69afbf70b17ab41cf2586a4a422059a24b566d"
FFMPEG_DIR="ffmpeg-N-130659-g2e805fa820-linux64-gpl"
TSMUXER_VERSION="2.7.0"
TSMUXER_URL="https://github.com/justdan96/tsMuxer/releases/download/${TSMUXER_VERSION}/tsMuxer-${TSMUXER_VERSION}-linux.zip"
TSMUXER_SHA256="ceaaa181ab70e201685b1e45260d337d1cbdb0aba1408d4fbc47e232a7e4c987"

mkdir -p "$CACHE" "$OUT"

check_sha256() {
  local expected="$1"
  local file="$2"
  local actual
  if command -v sha256sum >/dev/null 2>&1; then
    actual="$(sha256sum "$file" | awk '{print $1}')"
  elif command -v shasum >/dev/null 2>&1; then
    actual="$(shasum -a 256 "$file" | awk '{print $1}')"
  else
    actual="$(python3 - "$file" <<'PY'
import hashlib, sys
print(hashlib.sha256(open(sys.argv[1], 'rb').read()).hexdigest())
PY
)"
  fi
  if [[ "$actual" != "$expected" ]]; then
    echo "SHA-256 mismatch for $file" >&2
    echo "  expected: $expected" >&2
    echo "  actual:   $actual" >&2
    return 1
  fi
}

if [[ ! -x "$OUT/ffmpeg" || ! -x "$OUT/ffprobe" || ! -f "$CACHE/FFMPEG-LICENSE.txt" ]]; then
  echo "Downloading FFmpeg ${FFMPEG_VERSION} GPL static Linux build..."
  ARCHIVE="$CACHE/ffmpeg-linux-static.tar.xz"
  curl -fL --retry 3 -o "$ARCHIVE" "$FFMPEG_URL"
  check_sha256 "$FFMPEG_SHA256" "$ARCHIVE"
  TMPDIR_EXTRACT="$(mktemp -d "$CACHE/ffmpeg-extract.XXXXXX")"
  tar -xJf "$ARCHIVE" -C "$TMPDIR_EXTRACT" --strip-components=1 \
    "${FFMPEG_DIR}/bin/ffmpeg" \
    "${FFMPEG_DIR}/bin/ffprobe" \
    "${FFMPEG_DIR}/LICENSE.txt"
  install -m 755 "$TMPDIR_EXTRACT/bin/ffmpeg" "$OUT/ffmpeg"
  install -m 755 "$TMPDIR_EXTRACT/bin/ffprobe" "$OUT/ffprobe"
  install -m 644 "$TMPDIR_EXTRACT/LICENSE.txt" "$CACHE/FFMPEG-LICENSE.txt"
  rm -rf "$TMPDIR_EXTRACT"
  rm -f "$ARCHIVE"
fi

if [[ ! -x "$OUT/tsmuxer" ]]; then
  echo "Downloading tsMuxeR ${TSMUXER_VERSION} Linux build..."
  ARCHIVE="$CACHE/tsMuxer-${TSMUXER_VERSION}-linux.zip"
  curl -fL --retry 3 -o "$ARCHIVE" "$TSMUXER_URL"
  check_sha256 "$TSMUXER_SHA256" "$ARCHIVE"
  TMPDIR_EXTRACT="$(mktemp -d "$CACHE/tsmuxer-extract.XXXXXX")"
  unzip -q "$ARCHIVE" -d "$TMPDIR_EXTRACT"
  install -m 755 "$TMPDIR_EXTRACT/tsMuxeR" "$OUT/tsmuxer"
  rm -rf "$TMPDIR_EXTRACT"
  rm -f "$ARCHIVE"
fi

echo "Linux tools ready in $OUT"
