#!/usr/bin/env bash
# Audio passthrough / fallback smoke test: copied AC-3/DTS/TrueHD, coreless
# E-AC-3 compatibility policies (dual AC-3 fallback + untouched E-AC-3,
# keep-only, transcode-only), FLAC -> LPCM, AAC 5.1 -> AC-3 5.1, language
# tags, and Blu-ray primary-audio PES framing.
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
# 1 title + 1 scene -> playlists 1..3, Setup menu is playlist/stream 4. The
# Setup clip must carry 7 silent AC-3 placeholder streams matching the
# expanded title audio list (AC-3 copy, AC-3 compat, E-AC-3 original, DTS,
# LPCM, AAC->AC-3, TrueHD+core).
test -f "$WORK/out/BDMV/STREAM/00004.m2ts"
test "$(ffprobe -v error -select_streams a -show_entries stream=codec_name -of csv=p=0 "$WORK/out/BDMV/STREAM/00004.m2ts" | wc -l)" -eq 7
CODECS="$(ffprobe -v error -select_streams a -show_entries stream=codec_name -of csv=p=0 "$MOVIE")"
echo "$CODECS" | grep -q '^eac3$'
echo "$CODECS" | grep -q '^dts$'
echo "$CODECS" | grep -q '^pcm_bluray$'
echo "$CODECS" | grep -q '^truehd$'
test "$(echo "$CODECS" | grep -c '^ac3$')" -ge 4
CHANNELS="$(ffprobe -v error -select_streams a -show_entries stream=channels -of csv=p=0 "$MOVIE" | awk '$1 > 0')"
test "$(echo "$CHANNELS" | sort -u)" = "6"

# Bit-exact passthrough: source index -> output audio index -> raw format.
# Output order: AC-3 copy, AC-3 compat (source E-AC-3), untouched E-AC-3,
# DTS, LPCM, AAC->AC-3, TrueHD + AC-3 core.
for spec in "0 0 ac3" "1 2 eac3" "2 3 dts" "5 6 truehd"; do
  set -- $spec
  src_idx=$1
  out_idx=$2
  fmt=$3
  src_hash="$(ffmpeg -v quiet -i "$WORK/source.mkv" -map "0:a:$src_idx" -c copy -f "$fmt" - 2>/dev/null | sha256sum | awk '{print $1}')"
  out_hash="$(ffmpeg -v quiet -i "$MOVIE" -map "0:a:$out_idx" -c copy -f "$fmt" - 2>/dev/null | sha256sum | awk '{print $1}')"
  if [[ "$src_hash" != "$out_hash" ]]; then
    echo "$fmt passthrough was not bit-exact (source $src_idx -> output $out_idx)" >&2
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

# Parse the first (possibly multi-packet) PMT: stream types and ISO 639
# language descriptors.
def ts_payload(off):
    p = off + 4
    b1 = data[p + 1]
    pid = ((b1 & 0x1f) << 8) | data[p + 2]
    pusi = bool(b1 & 0x40)
    afc = (data[p + 3] >> 4) & 3
    r = p + 4
    if afc & 2:
        r += 1 + data[r]
    if not (afc & 1) or r >= p + 188:
        return pid, pusi, b""
    return pid, pusi, data[r:p + 188]

pmt_bytes = bytearray()
pmt_expected = None
pmt_started = False
for off in range(0, len(data), 192):
    pid, pusi, payload = ts_payload(off)
    if pid != 0x100:
        continue
    if pusi:
        if pmt_started:
            break
        ptr = payload[0] if payload else 0
        chunk = payload[1 + ptr:]
        pmt_started = True
    else:
        if not pmt_started:
            continue
        chunk = payload
    pmt_bytes.extend(chunk)
    if pmt_expected is None and len(pmt_bytes) >= 3:
        pmt_expected = 3 + (((pmt_bytes[1] & 0x0f) << 8) | pmt_bytes[2])
    if pmt_expected is not None and len(pmt_bytes) >= pmt_expected:
        break
assert pmt_started and pmt_expected is not None and len(pmt_bytes) >= pmt_expected
sec = bytes(pmt_bytes[:pmt_expected])
stream_types = {}
stream_langs = {}
pil = ((sec[10] & 0x0f) << 8) | sec[11]
e = 12 + pil
end = len(sec) - 4
while e + 5 <= end:
    stream_type = sec[e]
    es_pid = ((sec[e + 1] & 0x1f) << 8) | sec[e + 2]
    elen = ((sec[e + 3] & 0x0f) << 8) | sec[e + 4]
    desc = sec[e + 5:e + 5 + elen]
    stream_types[es_pid] = stream_type
    langs = []
    d = 0
    while d + 2 <= len(desc):
        dtag = desc[d]
        dlen = desc[d + 1]
        payload = desc[d + 2:d + 2 + dlen]
        if dtag == 0x0a:
            assert dlen == 4, payload.hex()
            langs.append(payload[0:3].decode("ascii"))
        d += 2 + dlen
    assert d == len(desc)
    if langs:
        stream_langs[es_pid] = langs
    e += 5 + elen
assert e == end, (e, end)

expected_types = {
    0x1011: 0x1b,
    0x1100: 0x81,  # AC-3 copy
    0x1101: 0x81,  # generated AC-3 compatibility track (first)
    0x1102: 0x84,  # untouched E-AC-3 original (second)
    0x1103: 0x82,  # DTS core copy
    0x1104: 0x80,  # LPCM
    0x1105: 0x81,  # AAC -> encoded AC-3
    0x1106: 0x83,  # TrueHD + embedded AC-3 core
}
for pid, stream_type in expected_types.items():
    assert stream_types.get(pid) == stream_type, (hex(pid), stream_types.get(pid), stream_type)
assert stream_langs.get(0x1101) == ["spa"], stream_langs
assert stream_langs.get(0x1102) == ["spa"], stream_langs

expected_subtypes = {
    0x1100: [0x71],        # AC-3 copy
    0x1101: [0x71],        # generated AC-3 compatibility track
    0x1102: [0x72],        # untouched original E-AC-3
    0x1103: [0x71],        # DTS core
    0x1105: [0x71],        # AAC -> encoded AC-3
    0x1106: [0x72, 0x76],  # TrueHD data + embedded AC-3 core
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
    if pid not in expected_subtypes and pid != 0x1104:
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
    if pid == 0x1104:  # LPCM remains a private_stream_1 PES carrying its 4-byte LPCM header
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

compat_ac3_pts = pts_by_key[(0x1101, 0x71)]
eac3_pts = pts_by_key[(0x1102, 0x72)]
dts_pts = pts_by_key[(0x1103, 0x71)]
truehd_pts = pts_by_key[(0x1106, 0x72)]
truehd_core_pts = pts_by_key[(0x1106, 0x76)]
assert len(compat_ac3_pts) > 10
assert all(b - a == 2880 for a, b in zip(compat_ac3_pts, compat_ac3_pts[1:])), compat_ac3_pts[:10]
assert len(eac3_pts) > 10
assert all(b - a == 2880 for a, b in zip(eac3_pts, eac3_pts[1:])), eac3_pts[:10]
assert len(dts_pts) > 10
assert all(b - a == 960 for a, b in zip(dts_pts, dts_pts[1:])), dts_pts[:10]
assert len(truehd_pts) > 10
assert all(b - a == 75 for a, b in zip(truehd_pts, truehd_pts[1:])), truehd_pts[:10]
assert len(truehd_core_pts) > 10
assert all(b - a == 2880 for a, b in zip(truehd_core_pts, truehd_core_pts[1:])), truehd_core_pts[:10]
PY
fi

# Keep-only + transcode-only policies on the same coreless E-AC-3 source.
cat > "$WORK/policies.toml" <<EOF
name = "Coreless EAC3 Policies"
output = "$WORK/policies"
setup_menu = "off"
[encoding]
fps = "24000/1001"
resolution = "720p"
video_bitrate = 4000000
fast = true
[[titles]]
name = "Policies"
video = "$WORK/source.mkv"
chapters = [0.0]
[[titles.audio]]
source = 1
language = "eng"
mode = "auto"
coreless_eac3_policy = "keep_eac3_only"
[[titles.audio]]
source = 1
language = "spa"
mode = "auto"
coreless_eac3_policy = "transcode_ac3"
EOF
cargo run --quiet -- build "$WORK/policies.toml" >"$WORK/policies.log" 2>&1
P_MOVIE="$WORK/policies/BDMV/STREAM/00001.m2ts"
P_STREAMS="$(ffprobe -v error -select_streams a -show_entries stream=codec_name,channels,bit_rate -of csv=p=0 "$P_MOVIE")"
echo "$P_STREAMS"
test "$(echo "$P_STREAMS" | sed -n '1p' | cut -d, -f1)" = "eac3"
test "$(echo "$P_STREAMS" | sed -n '2p' | cut -d, -f1)" = "ac3"
echo "$P_STREAMS" | grep -q '^eac3,6,'
echo "$P_STREAMS" | grep -q '^ac3,6,640000$'
src_hash="$(ffmpeg -v quiet -i "$WORK/source.mkv" -map 0:a:1 -c copy -f eac3 - 2>/dev/null | sha256sum | awk '{print $1}')"
out_hash="$(ffmpeg -v quiet -i "$P_MOVIE" -map 0:a:0 -c copy -f eac3 - 2>/dev/null | sha256sum | awk '{print $1}')"
test "$src_hash" = "$out_hash"

# Copy mode cannot request transcode_ac3 for a coreless E-AC-3 track.
cat > "$WORK/copy-reject.toml" <<EOF
name = "Reject Copy + Transcode"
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
coreless_eac3_policy = "transcode_ac3"
EOF
if cargo run --quiet -- build "$WORK/copy-reject.toml" >"$WORK/copy-reject.log" 2>&1; then
  echo "copy + transcode_ac3 should have been rejected" >&2
  exit 1
fi
grep -q 'mode = "copy" cannot be combined with coreless_eac3_policy = "transcode_ac3"' "$WORK/copy-reject.log" || {
  cat "$WORK/copy-reject.log" >&2
  echo "missing copy + transcode_ac3 rejection guidance" >&2
  exit 1
}

if command -v bd_info >/dev/null 2>&1; then
  bd_info "$WORK/out.iso" >/dev/null
fi
echo "audio smoke test passed: $WORK"
