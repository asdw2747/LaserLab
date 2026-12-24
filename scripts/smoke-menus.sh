#!/usr/bin/env bash
# Build a short project with every menu template plus styling overrides.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
WORK="${TMPDIR:-/tmp}/laserlab-menus-smoke"
rm -rf "$WORK"
mkdir -p "$WORK"
cd "$ROOT"

ffmpeg -hide_banner -nostdin -v error -y \
  -f lavfi -i testsrc2=size=640x360:rate=24000/1001:duration=4 \
  -f lavfi -i sine=frequency=440:sample_rate=48000:duration=4 \
  -map 0:v:0 -map 1:a:0 \
  -c:v libx264 -preset ultrafast -crf 30 -pix_fmt yuv420p \
  -c:a aac -b:a 128k \
  "$WORK/feature.mp4"

ffmpeg -hide_banner -nostdin -v error -y \
  -f lavfi -i "color=c=0x102040:size=1280x720:duration=1" -frames:v 1 \
  "$WORK/background.png"

for template in classic minimal cinema noir ocean forest; do
  cat > "$WORK/project.toml" <<EOF
name = "Menu $template Smoke"
output = "$WORK/out"

[menu]
background = "$WORK/background.png"
title = "A Very Long Validation Disc Title That Checks Layout Fitting ($template)"
subtitle = "Ocean template with maximum heading scale and custom styling"
template = "$template"
accent_color = [240, 180, 80]
heading_color = [235, 245, 255]
background_dim = 0.15
heading_scale = 1.1
button_radius = 20

[encoding]
fps = "24000/1001"
resolution = "720p"
video_bitrate = 4000000
audio_bitrate = 192000
fast = true

[[titles]]
name = "Main Feature"
video = "$WORK/feature.mp4"
chapters = [0.0, 2.0]
menu_title = "A Very Long Validation Disc Title That Checks Layout Fitting ($template)"
menu_subtitle = "Ocean template with maximum heading scale and custom styling"
EOF

  cargo run --quiet -- build "$WORK/project.toml" --iso > "$WORK/build-$template.log" 2>&1
  test -f "$WORK/out.iso"
  test -f "$WORK/out/BDMV/PLAYLIST/00002.mpls"
  test -f "$WORK/out/BDMV/PLAYLIST/00003.mpls"

  if command -v hdmv-menus >/dev/null 2>&1; then
    hdmv-menus "$WORK/out" --out "$WORK/menus-$template" > "$WORK/menus-$template.txt"
    grep -q "menu 00002" "$WORK/menus-$template.txt"
    grep -q "menu 00003" "$WORK/menus-$template.txt"
    test "$(grep -c "page 0: 2 buttons" "$WORK/menus-$template.txt")" -eq 2
  fi
  if command -v bd_info >/dev/null 2>&1; then
    bd_info "$WORK/out.iso" | grep -q "HDMV titles         : 3"
  fi
  echo "  $template: ok"
done

echo "menu template smoke test passed: $WORK"
