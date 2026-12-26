#!/usr/bin/env bash
# End-to-end smoke test for the multi-title / 720p / multi-audio / PGS path.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
WORK="${TMPDIR:-/tmp}/laserlab-features-smoke"
rm -rf "$WORK"
mkdir -p "$WORK"
cd "$ROOT"

ffmpeg -hide_banner -nostdin -v error -y \
  -f lavfi -i testsrc2=size=640x360:rate=24000/1001:duration=7 \
  -f lavfi -i sine=frequency=440:sample_rate=48000:duration=7 \
  -f lavfi -i sine=frequency=880:sample_rate=48000:duration=7 \
  -map 0:v:0 -map 1:a:0 -map 2:a:0 \
  -c:v libx264 -preset ultrafast -crf 30 -pix_fmt yuv420p \
  -c:a aac -b:a 128k \
  -metadata:s:a:0 language=eng -metadata:s:a:1 language=spa \
  "$WORK/feature.mp4"

ffmpeg -hide_banner -nostdin -v error -y \
  -f lavfi -i testsrc2=size=640x360:rate=24000/1001:duration=5 \
  -f lavfi -i sine=frequency=330:sample_rate=48000:duration=5 \
  -map 0:v:0 -map 1:a:0 \
  -c:v libx264 -preset ultrafast -crf 30 -pix_fmt yuv420p \
  -c:a aac -b:a 128k "$WORK/bonus.mp4"

ffmpeg -hide_banner -nostdin -v error -y \
  -f lavfi -i "color=c=0x102040:size=1920x1080:duration=1" -frames:v 1 \
  "$WORK/background.png"

ffmpeg -hide_banner -nostdin -v error -y \
  -f lavfi -i "sine=frequency=220:sample_rate=48000:duration=6" \
  -c:a ac3 -b:a 192k "$WORK/music.ac3"

cp "$ROOT/samples/fixtures/test.sub.sup" "$WORK/sub.sup"

cat > "$WORK/project.toml" <<EOF
name = "Feature Smoke"
output = "$WORK/out"
setup_menu = "off"         # keep legacy graph checks; smoke-v04 covers Setup menus

[menu]
background = "$WORK/background.png"
music = "$WORK/music.ac3"
title = "Feature Smoke Disc"
subtitle = "720p and multiple titles"
template = "cinema"

[encoding]
fps = "24000/1001"
resolution = "720p"
video_bitrate = 8000000
audio_bitrate = 192000
fast = true

[[titles]]
name = "Main Feature"
video = "$WORK/feature.mp4"
chapters = [0.0, 2.0, 5.0]
menu_title = "Main Feature"
menu_subtitle = "English and Spanish"

[[titles.audio]]
source = 0
language = "eng"
bitrate = 192000

[[titles.audio]]
source = 1
language = "spa"
bitrate = 128000

[[titles.subtitles]]
file = "$WORK/sub.sup"
language = "eng"

[[titles]]
name = "Bonus"
video = "$WORK/bonus.mp4"
chapters = [0.0, 3.0]
EOF

cargo run --quiet -- build "$WORK/project.toml" --iso

MOVIE="$WORK/out/BDMV/STREAM/00001.m2ts"
test -f "$WORK/out.iso"
test -f "$WORK/out/BDMV/STREAM/00007.m2ts"

chmod +x scripts/smoke-features.sh

ffprobe -v error -select_streams v:0 -show_entries stream=width,height -of csv=p=0 "$MOVIE" | grep -q '^1280,720$' || {
  echo "movie is not 720p" >&2; exit 1;
}
STREAMS="$(ffprobe -v error -show_entries stream=codec_name -of csv=p=0 "$MOVIE")"
echo "$STREAMS" | grep -q '^ac3$'
echo "$STREAMS" | grep -q '^hdmv_pgs_subtitle$'
test "$(echo "$STREAMS" | grep -c '^ac3$')" -eq 2

if command -v bd_info >/dev/null 2>&1; then
  bd_info "$WORK/out.iso" | tee "$WORK/bd_info.txt"
  grep -q "HDMV titles         : 7" "$WORK/bd_info.txt"
fi
if command -v hdmv-menus >/dev/null 2>&1; then
  hdmv-menus "$WORK/out" --out "$WORK/menus" | tee "$WORK/menus.txt"
  grep -q "menu 00005" "$WORK/menus.txt"
  grep -q "menu 00007" "$WORK/menus.txt"
  grep -q "page 0: 3 buttons" "$WORK/menus.txt"
  grep -q "page 0: 2 buttons" "$WORK/menus.txt"
fi

echo "feature smoke test passed: $WORK"
