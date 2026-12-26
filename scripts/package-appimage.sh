#!/usr/bin/env bash
# Build and assemble the Linux x86_64 AppImage:
#   dist/LaserLab-<version>-x86_64.AppImage
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
ARCH_NAME="x86_64"
APPIMAGETOOL="${APPIMAGETOOL:-appimagetool}"
SKIP_BUILD=0
if [[ "${1:-}" == "--skip-build" ]]; then
  SKIP_BUILD=1
fi

APPIMAGETOOL_URL="https://github.com/AppImage/AppImageKit/releases/download/continuous/appimagetool-x86_64.AppImage"
APPIMAGETOOL_SHA256="b90f4a8b18967545fda78a445b27680a1642f1ef9488ced28b65398f2be7add2"
if ! command -v "$APPIMAGETOOL" >/dev/null 2>&1; then
  TOOL_CACHE="${APPIMAGE_TOOL_CACHE:-$ROOT/vendor/appimagetool}"
  TOOL_CANDIDATE="$TOOL_CACHE/appimagetool-x86_64.AppImage"
  if [[ ! -x "$TOOL_CANDIDATE" ]]; then
    mkdir -p "$TOOL_CACHE"
    echo "Downloading appimagetool..."
    curl -fL --retry 3 -o "$TOOL_CANDIDATE" "$APPIMAGETOOL_URL"
    chmod +x "$TOOL_CANDIDATE"
    if [[ "$(sha256sum "$TOOL_CANDIDATE" | awk '{print $1}')" != "$APPIMAGETOOL_SHA256" ]]; then
      echo "SHA-256 mismatch for appimagetool" >&2
      exit 1
    fi
  fi
  APPIMAGETOOL="$TOOL_CANDIDATE"
fi

if [[ "$SKIP_BUILD" -eq 0 ]]; then
  echo "Building LaserLab ${VERSION} for Linux ${ARCH_NAME}..."
  cargo build --release
fi

BIN_DIR="$ROOT/target/release"
GUI_BIN="$BIN_DIR/laserlab-gui"
CLI_BIN="$BIN_DIR/laserlab"
if [[ ! -x "$GUI_BIN" || ! -x "$CLI_BIN" ]]; then
  echo "Missing built executables in $BIN_DIR" >&2
  exit 1
fi

TOOLS_SRC="${FFMPEG_LINUX_TOOLS:-$ROOT/vendor/linux-tools/bin}"
"$ROOT/scripts/fetch-linux-tools.sh" "$TOOLS_SRC"
for tool in ffmpeg ffprobe tsmuxer; do
  if [[ ! -x "$TOOLS_SRC/$tool" ]]; then
    echo "Linux tool not found or not executable: $TOOLS_SRC/$tool" >&2
    exit 1
  fi
done
FFMPEG_LICENSE="${FFMPEG_LINUX_CACHE:-$ROOT/vendor/linux-tools}/FFMPEG-LICENSE.txt"
if [[ ! -s "$FFMPEG_LICENSE" ]]; then
  echo "Missing FFmpeg license text: $FFMPEG_LICENSE" >&2
  exit 1
fi

APPDIR="$ROOT/dist/LaserLab.AppDir"
OUT="$ROOT/dist/LaserLab-${VERSION}-${ARCH_NAME}.AppImage"
mkdir -p "$ROOT/dist"
rm -rf "$APPDIR"
rm -f "$OUT" "$OUT.sha256"
mkdir -p \
  "$APPDIR/usr/bin" \
  "$APPDIR/usr/share/applications" \
  "$APPDIR/usr/share/icons/hicolor/256x256/apps" \
  "$APPDIR/usr/share/doc/laserlab/licenses"

install -m 755 "$CLI_BIN" "$APPDIR/usr/bin/laserlab"
install -m 755 "$GUI_BIN" "$APPDIR/usr/bin/laserlab-gui"
install -m 755 "$TOOLS_SRC/ffmpeg" "$APPDIR/usr/bin/ffmpeg"
install -m 755 "$TOOLS_SRC/ffprobe" "$APPDIR/usr/bin/ffprobe"
install -m 755 "$TOOLS_SRC/tsmuxer" "$APPDIR/usr/bin/tsmuxer"

install -m 644 "$ROOT/assets/icon.png" \
  "$APPDIR/usr/share/icons/hicolor/256x256/apps/laserlab.png"
cp "$ROOT/assets/icon.png" "$APPDIR/laserlab.png"

cat > "$APPDIR/usr/share/applications/laserlab.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=LaserLab
GenericName=Blu-ray authoring tool
Comment=Early-preview HDMV Blu-ray authoring tool
Exec=laserlab-gui %f
Icon=laserlab
Terminal=false
Categories=AudioVideo;Video;
StartupNotify=true
EOF
cp "$APPDIR/usr/share/applications/laserlab.desktop" "$APPDIR/laserlab.desktop"

cat > "$APPDIR/AppRun" <<'EOF'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
export PATH="$HERE/usr/bin:$PATH"
case "${1:-}" in
  build|init|info|check|diagnostic|gui|help|--help|-h|--version|-V)
    exec "$HERE/usr/bin/laserlab" "$@"
    ;;
  *)
    exec "$HERE/usr/bin/laserlab-gui" "$@"
    ;;
esac
EOF
chmod 755 "$APPDIR/AppRun"

DOC="$APPDIR/usr/share/doc/laserlab"
cp "$ROOT/packaging/README-LINUX.txt" "$DOC/README.txt"
cp "$ROOT/LICENSE" "$DOC/licenses/LaserLab-MIT.txt"
cp "$ROOT/packaging/FFMPEG-NOTICE.txt" "$DOC/licenses/FFMPEG-NOTICE.txt"
cp "$FFMPEG_LICENSE" "$DOC/licenses/FFMPEG-LICENSE.txt"
cp "$ROOT/packaging/TSMUXER-NOTICE.txt" "$DOC/licenses/TSMUXER-NOTICE.txt"
cp "$ROOT/packaging/TSMUXER-LICENSE.txt" "$DOC/licenses/TSMUXER-LICENSE.txt"
cp "$ROOT/packaging/DEJAVU-NOTICE.txt" "$DOC/licenses/DEJAVU-NOTICE.txt"
cp "$ROOT/packaging/DEJAVU-LICENSE.txt" "$DOC/licenses/DEJAVU-LICENSE.txt"

for rel in \
  "AppRun" \
  "laserlab.desktop" \
  "laserlab.png" \
  "usr/bin/laserlab" \
  "usr/bin/laserlab-gui" \
  "usr/bin/ffmpeg" \
  "usr/bin/ffprobe" \
  "usr/bin/tsmuxer" \
  "usr/share/doc/laserlab/README.txt" \
  "usr/share/doc/laserlab/licenses/LaserLab-MIT.txt" \
  "usr/share/doc/laserlab/licenses/FFMPEG-LICENSE.txt" \
  "usr/share/doc/laserlab/licenses/TSMUXER-LICENSE.txt" \
  "usr/share/doc/laserlab/licenses/DEJAVU-LICENSE.txt"; do
  if [[ ! -s "$APPDIR/$rel" ]]; then
    echo "Missing or empty AppDir file: $rel" >&2
    exit 1
  fi
done

echo "Building AppImage with $APPIMAGETOOL..."
ARCH="$ARCH_NAME" "$APPIMAGETOOL" --no-appstream "$APPDIR" "$OUT"
chmod 755 "$OUT"
rm -rf "$APPDIR"

"$ROOT/scripts/write-release-checksums.sh"
echo "Linux AppImage: $OUT"
ls -lh "$OUT"
