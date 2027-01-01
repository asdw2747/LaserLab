#!/usr/bin/env bash
# End-to-end smoke test for the optional preloaded IG sub-path pop-up menu.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
WORK="${TMPDIR:-/tmp}/laserlab-popup-smoke"
rm -rf "$WORK"
mkdir -p "$WORK"
cd "$ROOT"

cargo run --quiet -- init --popup-diagnostic "$WORK/diag"
cargo run --quiet -- build "$WORK/diag/project.toml" --fast --iso

BDMV="$WORK/diag/out-popup-diagnostic/BDMV"
ISO="$WORK/diag/out-popup-diagnostic.iso"
MOVIE="$BDMV/STREAM/00001.m2ts"
IGCLIP="$BDMV/STREAM/00005.m2ts"
IGCLPI="$BDMV/CLIPINF/00005.clpi"
MPLS="$BDMV/PLAYLIST/00001.mpls"

for f in "$ISO" "$MOVIE" "$IGCLIP" "$IGCLPI" "$MPLS" "$BDMV/CLIPINF/00001.clpi"; do
  test -f "$f" || { echo "missing expected popup file: $f" >&2; exit 1; }
done

python3 - "$BDMV" <<'PY'
from pathlib import Path
import sys

bdmv = Path(sys.argv[1])
movie = (bdmv / "STREAM" / "00001.m2ts").read_bytes()
igclip = (bdmv / "STREAM" / "00005.m2ts").read_bytes()
igclpi = (bdmv / "CLIPINF" / "00005.clpi").read_bytes()
mpls = (bdmv / "PLAYLIST" / "00001.mpls").read_bytes()

def pids(data: bytes):
    out = set()
    for off in range(0, len(data), 192):
        ts = data[off + 4 : off + 192]
        assert len(ts) == 188 and ts[0] == 0x47, "bad M2TS sync"
        out.add(((ts[1] & 0x1F) << 8) | ts[2])
    return out

# The movie clip must remain untouched: no multiplexed IG PID.
assert 0x1400 not in pids(movie), "IG stream was multiplexed into the movie clip"
assert len(igclip) % 6144 == 0, "IG sub-clip is not padded to 6144-byte preload blocks"
ig_pids = pids(igclip)
for pid in (0x0000, 0x0100, 0x001F, 0x1001, 0x1400):
    assert pid in ig_pids, f"IG sub-clip missing PID {pid:#06x}"

# IG sub-clip CLPI: application_type 5, IG program stream, EP_map for IG.
assert igclpi[46] == 1, "IG clip_stream_type must be 1"
assert igclpi[47] == 5, "IG application_type must be 5"
assert b"\x14\x00\x15\x91und\x00" in igclpi, "IG CLPI program stream missing"
cpi = int.from_bytes(igclpi[16:20], "big")
assert int.from_bytes(igclpi[cpi : cpi + 4], "big") > 0, "IG CPI missing"
assert igclpi[cpi + 4 : cpi + 6] == b"\x00\x01", "IG CPI type must be EP_map"
assert ((igclpi[cpi + 11] >> 2) & 0x0F) == 7, "IG EP_stream_type must be 7"

# Playlist: one sub-path, STN IG entry type 2 referencing sub-path/sub-clip 0.
list_pos = int.from_bytes(mpls[8:12], "big")
assert int.from_bytes(mpls[list_pos + 8 : list_pos + 10], "big") == 1, "missing SubPath"
stn_entry = bytes([9, 2, 0, 0, 0x14, 0x00, 0, 0, 0, 0, 5, 0x91, ord("u"), ord("n"), ord("d"), 0])
assert stn_entry in mpls, "STN IG entry is not a type-2 sub-path entry"
mainpath_entry = bytes([9, 1, 0x14, 0x00, 0, 0, 0, 0, 0, 5, 0x91, ord("u"), ord("n"), ord("d"), 0])
assert mainpath_entry not in mpls, "STN still references a main-path multiplexed IG stream"
subpath_prefix = bytes([0, 0, 0, 0x24, 0, 3, 0, 0, 0, 1, 0, 0x1C]) + b"00005M2TS"
assert subpath_prefix in mpls, "SubPath_type=3 SubPlayItem for 00005 missing"
assert mpls.find(stn_entry) > 0 and mpls.find(subpath_prefix) > 0
PY

# Movie ffprobe streams: H.264 + 2 AC-3 + 2 PGS only (no IG stream).
IDS="$(ffprobe -v error -show_entries stream=id -of csv=p=0 "$MOVIE")"
if echo "$IDS" | grep -qi '0x1400'; then
  echo "movie ffprobe still reports an IG stream" >&2
  exit 1
fi
STREAMS="$(ffprobe -v error -show_entries stream=codec_name -of csv=p=0 "$MOVIE")"
test "$(echo "$STREAMS" | grep -c '^ac3$')" -eq 2
test "$(echo "$STREAMS" | grep -c '^hdmv_pgs_subtitle$')" -eq 2
echo "$STREAMS" | grep -q '^h264$'

if command -v bd_info >/dev/null 2>&1; then
  bd_info "$ISO" | tee "$WORK/bd_info.txt"
  grep -q "HDMV titles         : 4" "$WORK/bd_info.txt"
fi
if command -v hdmv-menus >/dev/null 2>&1; then
  hdmv-menus "$WORK/diag/out-popup-diagnostic" --out "$WORK/menus" | tee "$WORK/menus.txt"
  grep -q "menu 00005" "$WORK/menus.txt"
  grep -q "closes the pop-up" "$WORK/menus.txt"
  grep -q "moves within 00001" "$WORK/menus.txt"
  grep -q "plays 00002" "$WORK/menus.txt"
fi

echo "popup smoke test passed: $WORK"
