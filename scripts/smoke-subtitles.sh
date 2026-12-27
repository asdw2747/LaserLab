#!/usr/bin/env bash
# End-to-end SRT-to-PGS subtitle authoring smoke test.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
WORK="${TMPDIR:-/tmp}/laserlab-subtitles-smoke"
rm -rf "$WORK"
mkdir -p "$WORK"
cd "$ROOT"

ffmpeg -hide_banner -nostdin -v error -y \
  -f lavfi -i testsrc2=size=640x360:rate=24000/1001:duration=6 \
  -f lavfi -i sine=frequency=440:sample_rate=48000:duration=6 \
  -map 0:v:0 -map 1:a:0 \
  -c:v libx264 -preset ultrafast -g 24 -crf 30 -pix_fmt yuv420p \
  -c:a aac -b:a 128k "$WORK/feature.mp4"

cat > "$WORK/sub.srt" <<'EOF'
1
00:00:00,500 --> 00:00:02,500
Hello <i>subtitle</i> world!
Second line with Café — naïve

2
00:00:03,000 --> 00:00:05,500
A longer subtitle line to test wrapping across the safe area and anti-aliased outline.
EOF

cat > "$WORK/project.toml" <<EOF
name = "Subtitle Smoke"
output = "$WORK/out"

[encoding]
fps = "24000/1001"
resolution = "1080p"
video_bitrate = 6000000
audio_bitrate = 192000
fast = true

[[titles]]
name = "Main Feature"
video = "$WORK/feature.mp4"
chapters = [0.0, 2.0]

[[titles.audio]]
source = 0
language = "eng"

[[titles.subtitles]]
file = "$WORK/sub.srt"
language = "eng"
font_size = 56
position = "bottom"
outline = 3
margin = 72
text_color = [255, 240, 180]
outline_color = [0, 0, 0]
EOF

cargo run --quiet -- build "$WORK/project.toml" --iso --keep-work

test -f "$WORK/out.iso"
SUP="$(find "$WORK/.out-cache/subs" -name 'sub-*.sup' | head -1)"
test -n "$SUP"
echo "generated SUP: $SUP"

ffprobe -v error -show_entries stream=codec_name,width,height -of default=nw=1 "$SUP" | tee "$WORK/sup-info.txt"
grep -q '^codec_name=hdmv_pgs_subtitle$' "$WORK/sup-info.txt"
grep -q '^width=1920$' "$WORK/sup-info.txt"
grep -q '^height=1080$' "$WORK/sup-info.txt"

ffprobe -v error -show_entries packet=pts_time,size -of csv=p=0 "$SUP" > "$WORK/packets.txt"
grep -q '^0.500000,' "$WORK/packets.txt"
grep -q '^2.500000,14' "$WORK/packets.txt"
grep -q '^3.000000,' "$WORK/packets.txt"
grep -q '^5.500000,14' "$WORK/packets.txt"

ffprobe -v error -select_streams s -show_entries stream=codec_name -of csv=p=0 \
  "$WORK/out/BDMV/STREAM/00001.m2ts" | grep -q '^hdmv_pgs_subtitle$'

if command -v python3 >/dev/null 2>&1; then
  python3 - "$SUP" <<'PY'
import struct
import sys

data = open(sys.argv[1], "rb").read()
offset = 0
first = None
ods = 0
while offset + 13 <= len(data):
    assert data[offset:offset + 2] == b"PG"
    pts, dts = struct.unpack(">II", data[offset + 2:offset + 10])
    kind = data[offset + 10]
    size = struct.unpack(">H", data[offset + 11:offset + 13])[0]
    payload = data[offset + 13:offset + 13 + size]
    if first is None:
        assert kind == 0x16, "first PGS segment must be PCS"
        assert pts > dts, "visible PGS display set needs decode lead"
        assert payload[7] == 0x80 and payload[10] == 1, "first set should be visible epoch start"
        first = (pts, dts)
    if kind == 0x15:
        assert payload.endswith(b"\x00\x00"), "ODS RLE must end with EOL 00 00"
        ods += 1
    offset += 13 + size
assert offset == len(data)
assert ods == 2, ods
assert first[0] == 45_000, (first, "script should start at first cue, not PTS 0 clear")
PY
fi

# Decode the generated PGS with FFmpeg and overlay a frame to make sure it renders.
ffmpeg -hide_banner -nostdin -v error -y \
  -f lavfi -i "color=c=0x203040:s=1920x1080:r=24000/1001:d=6" \
  -i "$SUP" \
  -filter_complex "[0:v][1:s]overlay=eof_action=pass:shortest=0,format=rgb24" \
  -ss 1 -frames:v 1 "$WORK/cue1.png"
test -s "$WORK/cue1.png"

echo "subtitle smoke test passed: $WORK"
