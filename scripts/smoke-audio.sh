#!/usr/bin/env bash
# Audio passthrough / fallback smoke test: copied AC-3/DTS/TrueHD, pure
# E-AC-3 -> AC-3 compatibility conversion, FLAC -> LPCM, AAC 5.1 -> AC-3 5.1,
# and Blu-ray primary-audio PES framing.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
WORK="${TMPDIR:-/tmp}/laserlab-audio-smoke"
rm -rf "$WORK"
mkdir -p "$WORK"
cd "$ROOT"

ffmpeg -hide_banner -nostdin -v error -y \
  -f lavfi -i testsrc2=size=320x180:rate=24000/1001:duration=2 \
  -c:v libx264 -preset ultrafast -crf 30 -pix_fmt yuv420p "$WORK/video.mkv"

tone=(-f lavfi -i "sine=frequency=440:sample_rate=48000:duration=2"
      -af "pan=5.1|FL=c0|FR=c0|FC=c0|LFE=c0|BL=c0|BR=c0")
ffmpeg -hide_banner -v error -y "${tone[@]}" -c:a ac3 -b:a 448k "$WORK/ac3.mkv"
ffmpeg -hide_banner -v error -y "${tone[@]}" -c:a eac3 -b:a 192k "$WORK/eac3.mkv"
# DTS fixtures are never generated with FFmpeg. This independently encoded
# 5.1 core (dcaenc, 1536 kbps, 48 kHz) is muxed unchanged below.
ffmpeg -hide_banner -v error -y -f dts -i "$ROOT/samples/fixtures/dts_core_5_1.dts" -c copy "$WORK/dts.mkv"
ffmpeg -hide_banner -v error -y "${tone[@]}" -c:a flac "$WORK/flac.mkv"
ffmpeg -hide_banner -v error -y "${tone[@]}" -c:a aac -b:a 384k "$WORK/aac.mkv"
ffmpeg -hide_banner -v error -y "${tone[@]}" -c:a truehd -strict -2 -b:a 1500k "$WORK/truehd.mkv"

ffmpeg -hide_banner -v error -y \
  -i "$WORK/video.mkv" -i "$WORK/ac3.mkv" -i "$WORK/eac3.mkv" \
  -i "$WORK/dts.mkv" -i "$WORK/flac.mkv" -i "$WORK/aac.mkv" -i "$WORK/truehd.mkv" \
  -map 0:v -map 1:a -map 2:a -map 3:a -map 4:a -map 5:a -map 6:a \
  -c copy "$WORK/source.mkv"

cat > "$WORK/project.toml" <<EOF
name = "Audio Smoke"
output = "$WORK/out"

[encoding]
fps = "24000/1001"
resolution = "720p"
video_bitrate = 4000000
fast = true

[[titles]]
name = "Audio Test"
video = "$WORK/source.mkv"
chapters = [0.0, 1.0]

[[titles.audio]]
source = 0
language = "eng"

[[titles.audio]]
source = 1
language = "spa"

[[titles.audio]]
source = 2
language = "fre"

[[titles.audio]]
source = 3
language = "ita"

[[titles.audio]]
source = 4
language = "jpn"

[[titles.audio]]
source = 5
language = "ger"
EOF

cargo run --quiet -- build "$WORK/project.toml" --iso

MOVIE="$WORK/out/BDMV/STREAM/00001.m2ts"
test -f "$WORK/out.iso"
CODECS="$(ffprobe -v error -select_streams a -show_entries stream=codec_name -of csv=p=0 "$MOVIE")"
echo "$CODECS" | grep -q '^ac3$'
if echo "$CODECS" | grep -q '^eac3$'; then
  echo "pure E-AC-3 should have been converted to AC-3" >&2
  exit 1
fi
echo "$CODECS" | grep -q '^dts$'
echo "$CODECS" | grep -q '^pcm_bluray$'
echo "$CODECS" | grep -q '^truehd$'
test "$(echo "$CODECS" | grep -c '^ac3$')" -ge 3
CHANNELS="$(ffprobe -v error -select_streams a -show_entries stream=channels -of csv=p=0 "$MOVIE" | awk '$1 > 0')"
test "$(echo "$CHANNELS" | sort -u)" = "6"

for spec in "0 ac3" "2 dts" "5 truehd"; do
  set -- $spec
  idx=$1
  fmt=$2
  src_hash="$(ffmpeg -v quiet -i "$WORK/source.mkv" -map "0:a:$idx" -c copy -f "$fmt" - 2>/dev/null | sha256sum | awk '{print $1}')"
  out_hash="$(ffmpeg -v quiet -i "$MOVIE" -map "0:a:$idx" -c copy -f "$fmt" - 2>/dev/null | sha256sum | awk '{print $1}')"
  if [[ "$src_hash" != "$out_hash" ]]; then
    echo "$fmt passthrough was not bit-exact" >&2
    exit 1
  fi
done

if command -v python3 >/dev/null 2>&1; then
  python3 - "$MOVIE" <<'PY'
import sys

data = open(sys.argv[1], "rb").read()
assert len(data) % 192 == 0

def parse_pts(b, i):
    return (((b[i] >> 1) & 7) << 30) | (b[i + 1] << 22) | (((b[i + 2] >> 1) & 0x7f) << 15) | (b[i + 3] << 7) | (b[i + 4] >> 1)

# Blu-ray carries audio language in MPLS/CLPI, not PMT ES descriptors.
pmt_seen = False
for off in range(0, len(data), 192):
    p = off + 4
    b1 = data[p + 1]
    pid = ((b1 & 0x1f) << 8) | data[p + 2]
    if pid != 0x100 or not (b1 & 0x40):
        continue
    afc = (data[p + 3] >> 4) & 3
    r = p + 4
    if afc & 2:
        r += 1 + data[r]
    r += 1 + data[r]
    sec = data[r:r + 188]
    slen = ((sec[1] & 0x0f) << 8) | sec[2]
    sec = sec[:3 + slen]
    pil = ((sec[10] & 0x0f) << 8) | sec[11]
    e = 12 + pil
    end = len(sec) - 4
    while e + 5 <= end:
        elen = ((sec[e + 3] & 0x0f) << 8) | sec[e + 4]
        d = e + 5
        while d + 2 <= e + 5 + elen:
            dtag = sec[d]
            dlen = sec[d + 1]
            assert dtag != 0x0a, "unexpected PMT ISO 639 language descriptor"
            d += 2 + dlen
        assert d == e + 5 + elen
        e += 5 + elen
    assert e == end
    pmt_seen = True
    break
assert pmt_seen

expected_subtypes = {
    0x1100: [0x71],        # AC-3 copy
    0x1101: [0x71],        # pure E-AC-3 auto-converted to AC-3
    0x1102: [0x71],        # DTS core
    0x1104: [0x71],        # AAC -> encoded AC-3
    0x1105: [0x72, 0x76],  # TrueHD data + embedded AC-3 core
}
pts_by_pid = {pid: [] for pid in expected_subtypes}
pts_by_key = {}
leads_by_pid = {pid: [] for pid in expected_subtypes}
last_pcr = None
for off in range(0, len(data), 192):
    p = off + 4
    b1 = data[p + 1]
    pid = ((b1 & 0x1f) << 8) | data[p + 2]
    afc = (data[p + 3] >> 4) & 3
    if pid == 0x1001 and afc & 2:
        alen = data[p + 4]
        if alen >= 7 and data[p + 5] & 0x10:
            x = data[p + 6:p + 12]
            base = (x[0] << 25) | (x[1] << 17) | (x[2] << 9) | (x[3] << 1) | (x[4] >> 7)
            ext = ((x[4] & 1) << 8) | x[5]
            last_pcr = (base * 300 + ext) / 300
    if pid not in expected_subtypes and pid != 0x1103:
        continue
    if not (b1 & 0x40):
        continue
    afc = (data[p + 3] >> 4) & 3
    q = p + 4
    if afc & 2:
        q += 1 + data[q]
    if not (afc & 1):
        continue
    payload = data[q:p + 188]
    if pid == 0x1103:  # LPCM remains a private_stream_1 PES carrying its 4-byte LPCM header
        assert payload[3] == 0xBD, payload[:8].hex()
        continue
    assert payload[3] == 0xFD, (hex(pid), payload[:16].hex())
    assert payload[7] == 0x81, (hex(pid), payload[:16].hex())
    assert payload[8] == 8, (hex(pid), payload[:16].hex())
    assert payload[14:16] == bytes([0x01, 0x81]), (hex(pid), payload[:17].hex())
    subtype = payload[16]
    assert subtype in expected_subtypes[pid], (hex(pid), hex(subtype), payload[:17].hex())
    pts = parse_pts(payload, 9)
    pts_by_pid[pid].append(pts)
    pts_by_key.setdefault((pid, subtype), []).append(pts)
    assert last_pcr is not None, hex(pid)
    leads_by_pid[pid].append(pts - last_pcr)

for pid, leads in leads_by_pid.items():
    assert leads, hex(pid)
    assert all(-15_000 <= lead <= 60_100 for lead in leads), (hex(pid), min(leads), max(leads))

converted_ac3_pts = pts_by_key[(0x1101, 0x71)]
dts_pts = pts_by_key[(0x1102, 0x71)]
truehd_pts = pts_by_key[(0x1105, 0x72)]
truehd_core_pts = pts_by_key[(0x1105, 0x76)]
assert len(converted_ac3_pts) > 10
assert all(b - a == 2880 for a, b in zip(converted_ac3_pts, converted_ac3_pts[1:])), converted_ac3_pts[:10]
assert len(dts_pts) > 10
assert all(b - a == 960 for a, b in zip(dts_pts, dts_pts[1:])), dts_pts[:10]
assert len(truehd_pts) > 10
assert all(b - a == 75 for a, b in zip(truehd_pts, truehd_pts[1:])), truehd_pts[:10]
assert len(truehd_core_pts) > 10
assert all(b - a == 2880 for a, b in zip(truehd_core_pts, truehd_core_pts[1:])), truehd_core_pts[:10]
PY
fi

cat > "$WORK/copy-eac3.toml" <<EOF
name = "Reject Pure E-AC-3 Copy"
output = "$WORK/copy-out"
[encoding]
fps = "24000/1001"
resolution = "720p"
video_bitrate = 4000000
fast = true
[[titles]]
name = "Audio Test"
video = "$WORK/source.mkv"
chapters = [0.0]
[[titles.audio]]
source = 1
language = "spa"
mode = "copy"
EOF
if cargo run --quiet -- build "$WORK/copy-eac3.toml" >"$WORK/copy-eac3.log" 2>&1; then
  echo "pure E-AC-3 copy should have been rejected" >&2
  exit 1
fi
grep -q "pure E-AC-3 without an embedded AC-3 core" "$WORK/copy-eac3.log" || {
  cat "$WORK/copy-eac3.log" >&2
  echo "missing pure E-AC-3 copy rejection guidance" >&2
  exit 1
}

if command -v bd_info >/dev/null 2>&1; then
  bd_info "$WORK/out.iso" >/dev/null
fi
echo "audio smoke test passed: $WORK"
