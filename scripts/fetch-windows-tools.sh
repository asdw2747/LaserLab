#!/usr/bin/env bash
# Fetch the pinned Windows FFmpeg/FFprobe + tsMuxeR binaries used in the
# portable release.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
FFMPEG_VERSION="9.1"
FFMPEG_URL="https://www.gyan.dev/ffmpeg/builds/packages/ffmpeg-${FFMPEG_VERSION}-essentials_build.zip"
FFMPEG_SHA256="b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd"
TSMUXER_VERSION="2.7.0"
TSMUXER_URL="https://github.com/justdan96/tsMuxer/releases/download/${TSMUXER_VERSION}/tsMuxer-${TSMUXER_VERSION}-win64.zip"
TSMUXER_SHA256="e3cf117d2c6f01332188123641c63fe38ab9731ae7aa23645f6f9a261a7a301c"
CACHE="${FFMPEG_WIN_CACHE:-$ROOT/vendor/ffmpeg-win64}"
OUT="${1:-$CACHE/bin}"

mkdir -p "$CACHE" "$OUT"

extract_zip() {
  local zip="$1"
  local dest="$2"
  rm -rf "$dest"
  mkdir -p "$dest"
  if command -v unzip >/dev/null 2>&1; then
    unzip -q "$zip" -d "$dest"
  else
    python3 -c 'import sys,zipfile; zipfile.ZipFile(sys.argv[1]).extractall(sys.argv[2])' "$zip" "$dest"
  fi
}

if [[ ! -x "$OUT/ffmpeg.exe" || ! -x "$OUT/ffprobe.exe" ]]; then
  FFMPEG_ZIP="$CACHE/ffmpeg-${FFMPEG_VERSION}-essentials_build.zip"
  if [[ ! -f "$FFMPEG_ZIP" ]]; then
    echo "Downloading FFmpeg ${FFMPEG_VERSION} Windows essentials build..."
    curl -L --fail --retry 3 -o "$FFMPEG_ZIP.part" "$FFMPEG_URL"
    mv "$FFMPEG_ZIP.part" "$FFMPEG_ZIP"
  fi
  echo "$FFMPEG_SHA256  $FFMPEG_ZIP" | sha256sum -c -

  extract_zip "$FFMPEG_ZIP" "$CACHE/extracted"
  FFMPEG="$(find "$CACHE/extracted" -name ffmpeg.exe -type f | head -1)"
  FFPROBE="$(find "$CACHE/extracted" -name ffprobe.exe -type f | head -1)"
  LICENSE="$(find "$CACHE/extracted" -maxdepth 3 -iname 'LICENSE*' -type f | head -1 || true)"
  if [[ -z "$FFMPEG" || -z "$FFPROBE" ]]; then
    echo "ffmpeg.exe/ffprobe.exe missing from downloaded archive" >&2
    exit 1
  fi
  cp "$FFMPEG" "$OUT/ffmpeg.exe"
  cp "$FFPROBE" "$OUT/ffprobe.exe"
  if [[ -n "$LICENSE" ]]; then
    cp "$LICENSE" "$CACHE/FFMPEG-LICENSE.txt"
  fi
fi

if [[ ! -x "$OUT/tsmuxer.exe" ]]; then
  TSMUXER_ZIP="$CACHE/tsMuxer-${TSMUXER_VERSION}-win64.zip"
  if [[ ! -f "$TSMUXER_ZIP" ]]; then
    echo "Downloading tsMuxeR ${TSMUXER_VERSION} Windows build..."
    curl -L --fail --retry 3 -o "$TSMUXER_ZIP.part" "$TSMUXER_URL"
    mv "$TSMUXER_ZIP.part" "$TSMUXER_ZIP"
  fi
  echo "$TSMUXER_SHA256  $TSMUXER_ZIP" | sha256sum -c -

  extract_zip "$TSMUXER_ZIP" "$CACHE/tsmuxer-extracted"
  TSMUXER="$(find "$CACHE/tsmuxer-extracted" -iname 'tsMuxeR.exe' -type f | head -1)"
  if [[ -z "$TSMUXER" ]]; then
    echo "tsMuxeR.exe missing from downloaded archive" >&2
    exit 1
  fi
  cp "$TSMUXER" "$OUT/tsmuxer.exe"
fi

if [[ ! -f "$OUT/ffmpeg.exe" || ! -f "$OUT/ffprobe.exe" || ! -f "$OUT/tsmuxer.exe" ]]; then
  echo "required bundled tools missing from $OUT" >&2
  exit 1
fi
echo "Windows tools ready in $OUT"
