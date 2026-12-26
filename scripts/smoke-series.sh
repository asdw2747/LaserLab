#!/usr/bin/env bash
# End-to-end smoke test for TV Series mode: two-page episode selection,
# detail submenus, scene grids, GPR0 Play All / episode-end navigation, and
# Smart Bitrate across every episode.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
WORK="${TMPDIR:-/tmp}/laserlab-series-smoke"
rm -rf "$WORK"
mkdir -p "$WORK"
cd "$ROOT"

for spec in "a 4 440" "b 5 660"; do
  set -- $spec
  ffmpeg -hide_banner -nostdin -v error -y \
    -f lavfi -i "testsrc2=size=640x360:rate=24000/1001:duration=$2" \
    -f lavfi -i "sine=frequency=$3:sample_rate=48000:duration=$2" \
    -map 0:v:0 -map 1:a:0 \
    -c:v libx264 -preset ultrafast -crf 30 -pix_fmt yuv420p \
    -c:a aac -b:a 128k \
    "$WORK/ep_$1.mp4"
done
cp "$WORK/ep_a.mp4" "$WORK/Show.S01E01.mp4"
cp "$WORK/ep_b.mp4" "$WORK/Show.S01E02.mp4"
cp "$WORK/ep_a.mp4" "$WORK/Show.S01E03.mp4"
cp "$WORK/ep_b.mp4" "$WORK/Show.S01E04.mp4"
cp "$WORK/ep_a.mp4" "$WORK/Show.S01E05.mp4"
printf '1\n00:00:00,500 --> 00:00:02,000\nSeries captions\n' > "$WORK/Show.S01E02.srt"

cat > "$WORK/project.toml" <<EOF
name = "Series Smoke"
output = "$WORK/out"
disc_mode = "series"
setup_menu = "off"         # keep legacy GPR0/graph checks; smoke-v04 covers Setup

[series]
series_title = "Smoke Show"
season_number = 1
disc_number = 2
episodes_per_page = 4
episode_submenus = true

[encoding]
fps = "24000/1001"
resolution = "720p"
video_bitrate = 4000000
audio_bitrate = 192000
fast = true
disc_size = "bd25"
smart_bitrate = true

[[titles]]
name = "Episode 1"
video = "$WORK/Show.S01E01.mp4"
chapters = [0.0, 1.5]
episode_number = 1
episode_title = "First Light"
synopsis = "The crew wakes up."

[[titles.audio]]
source = 0
language = "eng"

[[titles]]
name = "Episode 2"
video = "$WORK/Show.S01E02.mp4"
chapters = [0.0, 1.5]
episode_number = 2
episode_title = "Second Signal"
synopsis = "A message arrives."

[[titles.audio]]
source = 0
language = "eng"

[[titles.subtitles]]
file = "$WORK/Show.S01E02.srt"
language = "eng"

[[titles]]
name = "Episode 3"
video = "$WORK/Show.S01E03.mp4"
chapters = [0.0, 1.5]
episode_number = 3
episode_title = "Third Move"

[[titles.audio]]
source = 0
language = "eng"

[[titles]]
name = "Episode 4"
video = "$WORK/Show.S01E04.mp4"
chapters = [0.0]
episode_number = 4
episode_title = "Fourth Wall"

[[titles.audio]]
source = 0
language = "eng"

[[titles]]
name = "Episode 5"
video = "$WORK/Show.S01E05.mp4"
chapters = [0.0]
episode_number = 5
episode_title = "Finale"

[[titles.audio]]
source = 0
language = "eng"
EOF
cargo run --quiet -- build "$WORK/project.toml" --iso > "$WORK/build.log" 2>&1 || {
  cat "$WORK/build.log" >&2
  exit 1
}
grep -q "5 title(s)" "$WORK/build.log" || {
  echo "Smart Bitrate did not sum all episodes" >&2
  grep -i "bitrate" "$WORK/build.log" >&2
  exit 1
}
grep -q "Series mode: 5 episode(s), 2 page(s), 4 per page, episode submenus true" "$WORK/build.log"

test -f "$WORK/out.iso"
test -f "$WORK/out/BDMV/index.bdmv"
# Playlists: 5 episodes, 1 series main, 2 pages, 5 details, 3 scene grids.
test "$(ls "$WORK/out/BDMV/PLAYLIST" | wc -l | tr -d ' ')" -eq 16
test -f "$WORK/out/BDMV/PLAYLIST/00006.mpls"
test -f "$WORK/out/BDMV/PLAYLIST/00008.mpls"
test -f "$WORK/out/BDMV/PLAYLIST/00013.mpls"
test -f "$WORK/out/BDMV/PLAYLIST/00016.mpls"
test ! -e "$WORK/out/BDMV/PLAYLIST/00017.mpls"

ffprobe -v error -select_streams v:0 -show_entries stream=width,height -of csv=p=0 \
  "$WORK/out/BDMV/STREAM/00001.m2ts" | grep -q '^1280,720$'
ffprobe -v error -show_entries stream=codec_name -of csv=p=0 \
  "$WORK/out/BDMV/STREAM/00002.m2ts" | grep -q '^hdmv_pgs_subtitle$'

if command -v python3 >/dev/null 2>&1; then
  python3 - "$WORK/out" <<'PY'
import struct
import sys
from pathlib import Path

root = Path(sys.argv[1])

idx = (root / "BDMV/index.bdmv").read_bytes()
assert idx[:4] == b"INDX"
index_start = struct.unpack(">I", idx[8:12])[0]
table = idx[index_start + 4:]


def entry(off):
    assert struct.unpack(">I", table[off:off + 4])[0] == 1 << 30
    typ = struct.unpack(">H", table[off + 4:off + 6])[0] >> 14
    obj = struct.unpack(">H", table[off + 6:off + 8])[0]
    return typ, obj


assert entry(0) == (1, 16), "first play must be interactive object 16"
assert entry(12) == (1, 17), "top menu must be interactive object 17"
count = struct.unpack(">H", table[24:26])[0]
titles = [entry(26 + 12 * i) for i in range(count)]
assert count == 16, count
assert [o for _, o in titles] == list(range(16)), titles
assert [t for t, _ in titles] == [0] * 5 + [1] * 11, titles

mobj = (root / "BDMV/MovieObject.bdmv").read_bytes()
assert mobj[:4] == b"MOBJ"
n_objects = struct.unpack(">H", mobj[48:50])[0]
assert n_objects == 22, n_objects
pos = 50
objects = []
for _ in range(n_objects):
    count = struct.unpack(">H", mobj[pos + 2:pos + 4])[0]
    pos += 4
    objects.append([mobj[pos + 12 * i:pos + 12 * (i + 1)] for i in range(count)])
    pos += 12 * count


def play_pl(pl):
    return bytes([0x22, 0x80, 0, 0]) + struct.pack(">II", pl, 0)


def jump_title(t):
    return bytes([0x21, 0x81, 0, 0]) + struct.pack(">II", t, 0)


def jump_object(o):
    return bytes([0x21, 0x80, 0, 0]) + struct.pack(">II", o, 0)


def play_mark(pl, mk):
    return bytes([0x42, 0xC2, 0, 0]) + struct.pack(">II", pl, mk)


def set_gpr0(v):
    return bytes([0x50, 0x40, 0x00, 0x01]) + struct.pack(">II", 0, v)


def if_gpr0_eq(v):
    return bytes([0x48, 0x40, 0x02, 0x00]) + struct.pack(">II", 0, v)


# Episodes 1..5: play, branch on GPR0==1, then the next episode or cleanup;
# with GPR0==0 the compare skips the jump and falls through to the page.
for i in range(5):
    page = 7 if i < 4 else 8
    onward = jump_title(i + 2) if i < 4 else jump_object(18)
    expected = [play_pl(i + 1), if_gpr0_eq(1), onward, jump_title(page)]
    assert objects[i] == expected, (i, [c.hex() for c in objects[i]])
# Series Main, both pages, all detail pages and scene grids play their menu.
for pl in range(6, 17):
    assert objects[pl - 1] == [play_pl(pl)], pl
# First Play, Top Menu and the Play All cleanup reset GPR0 and go to main.
reset = [set_gpr0(0), jump_title(6)]
for obj in (16, 17, 18):
    assert objects[obj] == reset, obj
# Scene 1 helpers for episodes 1..3 (mark 1) return to their detail pages.
for offset, (ep, detail) in enumerate([(1, 9), (2, 10), (3, 11)]):
    assert objects[19 + offset] == [play_mark(ep, 1), jump_title(detail)]
print("series bytecode graph ok")
PY
fi

if command -v hdmv-menus >/dev/null 2>&1; then
  hdmv-menus "$WORK/out" --explore > "$WORK/explore.txt" 2>&1
  test "$(grep -c ' reached: ' "$WORK/explore.txt")" -eq 11
  grep -q "^menu 00006 .*reached: first play > plays 00006" "$WORK/explore.txt"
  grep -q "^menu 00007 (und) reached:" "$WORK/explore.txt"
  grep -q "^menu 00008 (und) reached:" "$WORK/explore.txt"
  grep -q "^menu 00013 (und) reached:" "$WORK/explore.txt"
  grep -q "^menu 00016 (und) reached:" "$WORK/explore.txt"

  grep -q "page 0 button 4 > plays 00008" "$WORK/explore.txt"
  hdmv-menus "$WORK/out" --crawl all > "$WORK/crawl.txt" 2>&1
  grep -q "^  00013: 00008 p0 b0" "$WORK/crawl.txt"
  grep -q "^  00014: 00009 p0 b1" "$WORK/crawl.txt"
fi

if command -v bd_info >/dev/null 2>&1; then
  bd_info "$WORK/out.iso" | tee "$WORK/bd_info.txt"
  grep -q "HDMV titles         : 16" "$WORK/bd_info.txt"
fi

echo "series smoke test passed: $WORK"
