#!/usr/bin/env bash
# End-to-end smoke test for LaserLab v0.4 "Rarity": background framing,
# Special Features pages + return routing, Play All exclusion, and the
# interactive Audio & Subtitles SetStream setup menu in Movie and Series modes.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
WORK="${TMPDIR:-/tmp}/laserlab-v04-smoke"
rm -rf "$WORK"
mkdir -p "$WORK"
cd "$ROOT"

ffmpeg -hide_banner -nostdin -v error -y \
  -f lavfi -i testsrc2=size=640x360:rate=24000/1001:duration=4 \
  -f lavfi -i sine=frequency=440:sample_rate=48000:duration=4 \
  -map 0:v:0 -map 1:a:0 \
  -c:v libx264 -preset ultrafast -crf 30 -pix_fmt yuv420p \
  -c:a aac -b:a 128k "$WORK/clip.mp4"
ffmpeg -hide_banner -nostdin -v error -y \
  -f lavfi -i "testsrc2=size=1280x720:rate=1:duration=1" -frames:v 1 \
  "$WORK/background.png"
printf '1\n00:00:00,500 --> 00:00:02,000\nSetup smoke subtitle\n' > "$WORK/sub.srt"

cat > "$WORK/movie.toml" <<EOF
name = "Rarity Movie Smoke"
output = "$WORK/out-movie"
special_features = true
setup_menu = "auto"

[menu]
background = "$WORK/background.png"
title = "Rarity Movie Smoke"
subtitle = "Framing, bonus clips and SetStream"
template = "classic"
bg_scale = 1.35
bg_offset_x = 0.25
bg_offset_y = -0.15

[encoding]
fps = "24000/1001"
resolution = "720p"
video_bitrate = 4000000
audio_bitrate = 192000
fast = true
disc_size = "bd25"
smart_bitrate = true

[[titles]]
name = "Feature One"
video = "$WORK/clip.mp4"
chapters = [0.0, 1.5]

[[titles.audio]]
source = 0
language = "eng"

[[titles.audio]]
source = 0
language = "spa"
bitrate = 192000

[[titles.subtitles]]
file = "$WORK/sub.srt"
language = "eng"

[[titles]]
name = "Feature Two"
video = "$WORK/clip.mp4"
chapters = [0.0]

[[titles.audio]]
source = 0
language = "eng"
EOF

for n in 1 2 3 4 5; do
  cat >> "$WORK/movie.toml" <<EOF

[[titles]]
name = "Bonus $n"
video = "$WORK/clip.mp4"
kind = "special_feature"

[[titles.audio]]
source = 0
language = "eng"
EOF
done

cat > "$WORK/series.toml" <<EOF
name = "Rarity Series Smoke"
output = "$WORK/out-series"
disc_mode = "series"
special_features = true
setup_menu = "auto"

[series]
series_title = "Rarity Show"
season_number = 1
disc_number = 1
episodes_per_page = 4
episode_submenus = false

[menu]
background = "$WORK/background.png"
bg_scale = 0.8
bg_offset_x = -0.3
bg_offset_y = 0.4

[encoding]
fps = "24000/1001"
resolution = "720p"
video_bitrate = 4000000
audio_bitrate = 192000
fast = true
disc_size = "bd25"
smart_bitrate = true

[[titles]]
name = "Pilot"
video = "$WORK/clip.mp4"
chapters = [0.0, 1.5]
episode_number = 1
episode_title = "Pilot"

[[titles.audio]]
source = 0
language = "eng"

[[titles.audio]]
source = 0
language = "spa"
bitrate = 192000

[[titles]]
name = "Second"
video = "$WORK/clip.mp4"
episode_number = 2
episode_title = "Second"

[[titles.audio]]
source = 0
language = "eng"

[[titles]]
name = "Bloopers"
video = "$WORK/clip.mp4"
kind = "special_feature"

[[titles.audio]]
source = 0
language = "eng"

[[titles]]
name = "Trailer"
video = "$WORK/clip.mp4"
kind = "special_feature"

[[titles.audio]]
source = 0
language = "eng"
EOF

echo "== Movie mode: Special Features + Setup =="
cargo run --quiet -- build "$WORK/movie.toml" > "$WORK/build-movie.log" 2>&1 || {
  cat "$WORK/build-movie.log" >&2
  exit 1
}
grep -q "7 title(s)" "$WORK/build-movie.log"
test -f "$WORK/out-movie/BDMV/index.bdmv"
# 2 features (play/main/scenes = 6), title list = 1, 5 special playback,
# 2 Special Features pages, Setup = 1 menu -> 15 playlists.
test "$(ls "$WORK/out-movie/BDMV/PLAYLIST" | wc -l | tr -d ' ')" -eq 15
test -f "$WORK/out-movie/BDMV/PLAYLIST/00015.mpls"
test ! -e "$WORK/out-movie/BDMV/PLAYLIST/00016.mpls"
# Setup menu clip carries placeholder streams matching its audio/subtitle options
# so strict players retain SetStream selections (2 audio + 1 PG here).
SETUP_CODECS="$(ffprobe -v error -show_entries stream=codec_name -of csv=p=0 "$WORK/out-movie/BDMV/STREAM/00015.m2ts")"
test "$(echo "$SETUP_CODECS" | grep -c '^ac3$')" -eq 2
test "$(echo "$SETUP_CODECS" | grep -c '^hdmv_pgs_subtitle$')" -eq 1

python3 - "$WORK/out-movie" movie <<'PY'
import struct
import sys
from pathlib import Path

root = Path(sys.argv[1])
mode = sys.argv[2]
idx = (root / "BDMV/index.bdmv").read_bytes()
assert idx[:4] == b"INDX"
index_start = struct.unpack(">I", idx[8:12])[0]
table = idx[index_start + 4:]


def entry(off):
    assert struct.unpack(">I", table[off:off + 4])[0] == 1 << 30
    typ = struct.unpack(">H", table[off + 4:off + 6])[0] >> 14
    obj = struct.unpack(">H", table[off + 6:off + 8])[0]
    return typ, obj


mobj = (root / "BDMV/MovieObject.bdmv").read_bytes()
assert mobj[:4] == b"MOBJ"
n_objects = struct.unpack(">H", mobj[48:50])[0]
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


if mode == "movie":
    # 2 features, 5 special clips, 1 setup menu.
    count = struct.unpack(">H", table[24:26])[0]
    assert count == 15, count
    assert entry(0) == (1, 15), "first play object"
    assert entry(12) == (1, 16), "top menu object"
    titles = [entry(26 + 12 * i) for i in range(count)]
    assert [o for _, o in titles] == list(range(15)), titles
    # Interactive: feature main/scenes (2..6), title list (7), special pages
    # (13,14) and setup (15); features/special playback are non-interactive.
    expect_interactive = {1, 2, 4, 5, 6, 12, 13, 14}
    assert [t for t, _ in titles] == [
        1 if i in expect_interactive else 0 for i in range(15)
    ], titles
    assert n_objects == 18, n_objects
    # Playlists 1..7 (features + title list) and 13..15 (pages/setup) are
    # plain movie objects.
    for pl in [1, 2, 3, 4, 5, 6, 7, 13, 14, 15]:
        assert objects[pl - 1] == [play_pl(pl)], pl
    # Special clip playback objects return to the page containing the clip.
    for pl in [8, 9, 10, 11]:
        assert objects[pl - 1] == [play_pl(pl), jump_title(13)], pl
    assert objects[11] == [play_pl(12), jump_title(14)]
    # Special clips never appear as Play All items or feature scenes.
    assert objects[15] == [jump_title(7)]
    assert objects[16] == [jump_title(7)]
    assert objects[17] == [play_mark(1, 1), jump_title(2)]
else:
    # 2 episodes, 2 special clips, 1 setup menu.
    count = struct.unpack(">H", table[24:26])[0]
    assert count == 8, count
    assert entry(0) == (1, 8), "first play object"
    assert entry(12) == (1, 9), "top menu object"
    titles = [entry(26 + 12 * i) for i in range(count)]
    assert [o for _, o in titles] == list(range(8)), titles
    assert [t for t, _ in titles] == [0, 0, 1, 1, 0, 0, 1, 1], titles
    assert n_objects == 11, n_objects
    # Episode 1 plays and chains via GPR0; episodes only contain episodes.
    assert objects[0] == [
        play_pl(1), if_gpr0_eq(1), jump_title(2), jump_title(4)
    ]
    assert objects[1] == [
        play_pl(2), if_gpr0_eq(1), jump_object(10), jump_title(4)
    ]
    assert objects[2] == [play_pl(3)]
    assert objects[3] == [play_pl(4)]
    # Special clip playback returns to the Special Features page.
    assert objects[4] == [play_pl(5), jump_title(7)]
    assert objects[5] == [play_pl(6), jump_title(7)]
    assert objects[6] == [play_pl(7)]
    assert objects[7] == [play_pl(8)]
    reset = [set_gpr0(0), jump_title(3)]
    assert objects[8] == reset
    assert objects[9] == reset
    assert objects[10] == reset
print(f"{mode} bytecode graph ok")
PY

echo "== Series mode: Special Features + Setup =="
cargo run --quiet -- build "$WORK/series.toml" > "$WORK/build-series.log" 2>&1 || {
  cat "$WORK/build-series.log" >&2
  exit 1
}
grep -q "4 title(s)" "$WORK/build-series.log"
grep -q "Series mode: 2 episode(s), 1 page(s), 4 per page, episode submenus false" "$WORK/build-series.log"
grep -q "special features: 2 clip(s), 1 page(s)" "$WORK/build-series.log"
grep -q "setup menu: Audio & Subtitles" "$WORK/build-series.log"
test "$(ls "$WORK/out-series/BDMV/PLAYLIST" | wc -l | tr -d ' ')" -eq 8
test -f "$WORK/out-series/BDMV/PLAYLIST/00008.mpls"
test ! -e "$WORK/out-series/BDMV/PLAYLIST/00009.mpls"
S_SETUP_CODECS="$(ffprobe -v error -show_entries stream=codec_name -of csv=p=0 "$WORK/out-series/BDMV/STREAM/00008.m2ts")"
test "$(echo "$S_SETUP_CODECS" | grep -c '^ac3$')" -eq 2
test "$(echo "$S_SETUP_CODECS" | grep -c '^hdmv_pgs_subtitle$')" -eq 0

python3 - "$WORK/out-series" series <<'PY'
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


mobj = (root / "BDMV/MovieObject.bdmv").read_bytes()
n_objects = struct.unpack(">H", mobj[48:50])[0]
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


def set_gpr0(v):
    return bytes([0x50, 0x40, 0x00, 0x01]) + struct.pack(">II", 0, v)


def if_gpr0_eq(v):
    return bytes([0x48, 0x40, 0x02, 0x00]) + struct.pack(">II", 0, v)


count = struct.unpack(">H", table[24:26])[0]
assert count == 8, count
assert entry(0) == (1, 8)
assert entry(12) == (1, 9)
titles = [entry(26 + 12 * i) for i in range(count)]
assert [o for _, o in titles] == list(range(8)), titles
assert [t for t, _ in titles] == [0, 0, 1, 1, 0, 0, 1, 1], titles
assert n_objects == 11, n_objects
assert objects[0] == [play_pl(1), if_gpr0_eq(1), jump_title(2), jump_title(4)]
assert objects[1] == [play_pl(2), if_gpr0_eq(1), jump_object(10), jump_title(4)]
assert objects[2] == [play_pl(3)]
assert objects[3] == [play_pl(4)]
assert objects[4] == [play_pl(5), jump_title(7)]
assert objects[5] == [play_pl(6), jump_title(7)]
assert objects[6] == [play_pl(7)]
assert objects[7] == [play_pl(8)]
reset = [set_gpr0(0), jump_title(3)]
assert objects[8] == reset and objects[9] == reset and objects[10] == reset
print("series bytecode graph ok")
PY

if command -v hdmv-menus >/dev/null 2>&1; then
  hdmv-menus "$WORK/out-movie" --out "$WORK/menus-movie" > "$WORK/menus-movie.txt"
  hdmv-menus "$WORK/out-movie" --explore > "$WORK/explore-movie.txt" 2>&1
  hdmv-menus "$WORK/out-series" --out "$WORK/menus-series" > "$WORK/menus-series.txt"
  hdmv-menus "$WORK/out-series" --explore > "$WORK/explore-series.txt" 2>&1

  grep -q "menu 00013 .*reached:" "$WORK/explore-movie.txt"
  grep -q "menu 00014 .*reached:" "$WORK/explore-movie.txt"
  grep -q "menu 00015 .*reached:" "$WORK/explore-movie.txt"
  grep -q "menu 00007 .*reached:" "$WORK/explore-series.txt"
  grep -q "menu 00008 .*reached:" "$WORK/explore-series.txt"

  python3 - "$WORK" <<'PY'
import json
import sys
from pathlib import Path

work = Path(sys.argv[1])


def buttons(path):
    data = json.loads(path.read_text())
    return [
        [c["raw"].lower() for c in button["commands"]]
        for group in data["composition"]["pages"][0]["groups"]
        for button in group["buttons"]
    ]


def jump(target):
    return "21810000" + f"{target:08x}" + "00000000"


def set_audio(stream):
    return "51c00001" + f"{0x80000000 | (stream << 16):08x}" + "00000000"


def set_sub(stream):
    operand = 0 if stream == 0 else (0xC000 | stream)
    return "51c00001" + f"{operand:08x}" + "00000000"


# Movie main menu (playlist 2): Play, Scenes, Titles, Special Features, Setup.
main = buttons(work / "menus-movie/menu_00002.json")
assert main == [
    [jump(1)],
    [jump(3)],
    [jump(7)],
    [jump(13)],
    [jump(15)],
], main
# Title list (playlist 7): two main features, then Special Features + Setup.
listing = buttons(work / "menus-movie/menu_00007.json")
assert listing == [[jump(2)], [jump(5)], [jump(13)], [jump(15)]], listing
# Special Features page 1: 4 cards, Next Page, Main Menu; page 2: 1 card, Prev, Main.
page1 = buttons(work / "menus-movie/menu_00013.json")
assert page1 == [
    [jump(8)], [jump(9)], [jump(10)], [jump(11)], [jump(14)], [jump(7)]
], page1
page2 = buttons(work / "menus-movie/menu_00014.json")
assert page2 == [[jump(12)], [jump(13)], [jump(7)]], page2
# Setup menu: audio 1/2, subtitles off/1, Back -> main root.
setup = buttons(work / "menus-movie/menu_00015.json")
assert setup == [
    [set_audio(1), jump(15)],
    [set_audio(2), jump(15)],
    [set_sub(0), jump(15)],
    [set_sub(1), jump(15)],
    [jump(7)],
], setup

# Series main menu: Play All, Episodes, Special Features, Setup.
series_main = buttons(work / "menus-series/menu_00003.json")
assert series_main == [
    ["504000010000000000000001", jump(1)],
    ["504000010000000000000000", jump(4)],
    ["504000010000000000000000", jump(7)],
    ["504000010000000000000000", jump(8)],
], series_main
set0 = "504000010000000000000000"
# Episode grid excludes bonus clips.
grid = buttons(work / "menus-series/menu_00004.json")
assert grid == [[set0, jump(1)], [set0, jump(2)], [set0, jump(3)]], grid
# Series Special Features page + Setup menu.
s_special = buttons(work / "menus-series/menu_00007.json")
assert s_special == [
    [set0, jump(5)], [set0, jump(6)], [set0, jump(3)]
], s_special
s_setup = buttons(work / "menus-series/menu_00008.json")
assert s_setup == [
    [set_audio(1), jump(8)],
    [set_audio(2), jump(8)],
    [set_sub(0), jump(8)],
    [jump(3)],
], s_setup
print("HDMV menu button commands + SetStream encoding ok")
PY
fi

if command -v bd_info >/dev/null 2>&1; then
  bd_info "$WORK/out-movie" | grep -q "HDMV titles         : 15"
  bd_info "$WORK/out-series" | grep -q "HDMV titles         : 8"
fi

echo "v0.4 Rarity smoke test passed: $WORK"
