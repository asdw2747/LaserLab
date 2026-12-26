# LaserLab

**LaserLab v0.3.0 "Twilight" — early preview.** LaserLab is published as an
early preview and is still under active development. Features, project-file
options, generated disc layouts, and packaging may still change. Test discs on
your own players and keep backups before relying on a build.

LaserLab is a small, cross-platform **HDMV** Blu-ray authoring tool written in
Rust: movie and TV-series discs, video titles/episodes, chapter/scene menus, a
background picture, background music, multiple audio tracks, imported PGS
subtitles or authored SRT-to-PGS subtitles, and Play / Scenes / Titles buttons.
It does not use Java or BD-J.

## Status

LaserLab v0.3.0 "Twilight" is an early-preview release. Releases follow a
Debian-style My Little Pony codename roadmap leading up to `"Trixie"` for
1.0.0; `RELEASE_CODENAME` lives in `src/version.rs` and is shown by
`laserlab --version` and the GUI toolbar. See [CHANGELOG.md](CHANGELOG.md) for
what is included and [FEATURE_MAP.md](FEATURE_MAP.md) for the complete picture
of implemented, hardware-validated, pending, and planned work.

**Validated on hardware**

- Original HDMV menu / Play / Scenes pipeline on Samsung BD-J6300, Samsung
  UBD-KM85C, Sony BDP-BX37, and Panasonic DP-UB420.
- Full-length movie playback with DTS-HD MA passthrough.
- Imported PGS `.sup` subtitle playback (earlier test disc).

**Implemented and software-verified, pending hardware validation**

- SRT-to-PGS authored subtitles (rendering, colors, positioning, switching).
- New menu templates/branding and title-list menus.
- TV Series mode: Series Main menu, paginated episode grids (4 or 6 per page),
  Play All and episode-end navigation through the HDMV `GPR0` state machine,
  episode detail submenus, and per-episode scene grids.
- TrueHD/Atmos with generated AC-3 core, E-AC-3, DTS-HD HR/plain DTS, and
  multichannel LPCM playback on target players/receivers.

## Features

- **1080p or 720p** H.264 output, with AC-3 stereo audio
- **Disc size targeting and Smart Bitrate**: choose BD-25, BD-50, BD-100, or
  Custom; Smart Bitrate calculates a safe 4–35 Mbps video bitrate from total
  title duration, audio tracks, and a 150 MB menu/UDF reserve, keeping the
  40 Mbps mux ceiling and estimating ISO size before building
- Blu-ray-compatible PMT descriptors, dedicated PCR PID with valid timestamps,
  and `fake-interlaced` 25/29.97 1080p output
- **Multiple titles**, each with its own video, chapters/scenes, audio tracks,
  subtitles, and menu text; a shared title-selection menu appears when there
  is more than one title
- **TV Series discs** (`disc_mode = "series"`): up to 24 episodes with a Series
  Main menu (`Play All` + `Episodes`), paginated episode grids of 4 (2×2) or 6
  (3×2) cards showing cached thumbnails, `E01 · Title` and `MM:SS` runtime,
  Prev/Next/Main navigation, and optional episode detail submenus with
  thumbnail, synopsis, Play Episode, Scenes/Chapters, and Back to Episodes.
  Play All chains every episode through an HDMV `GPR0` state machine; a single
  episode returns to its own page, and Top Menu/First Play reset to Series Main
- **Multiple audio tracks** per title, selectable with the player's Audio button:
  - **Auto passthrough** copies compatible streams bit-for-bit: AC-3, E-AC-3,
    DTS / DTS-HD MA/HR, and TrueHD/Atmos
  - **Copy** forces passthrough and fails cleanly if the source cannot be
    carried on Blu-ray
  - **Convert** encodes to AC-3, E-AC-3, DTS, or lossless LPCM
  - Auto fallback keeps channels: FLAC/PCM/TrueHD → lossless Blu-ray LPCM
    (up to 7.1), lossy AAC/Opus/Vorbis/etc. → multichannel AC-3 (up to 5.1,
    640 kbps) rather than forced stereo
- **Subtitles**: import PGS `.sup` streams unchanged, or author PGS streams
  directly from UTF-8 SubRip `.srt` files with the bundled font, wrapping,
  multi-line cues, and optional size/position/outline/margin/color styling
  (language-tagged, selectable with the player's Subtitle button)
- **Six menu templates**: `classic`, `minimal`, `cinema`, `noir`, `ocean`,
  and `forest`
- **Menu styling overrides**: accent color, heading color, background dimming,
  heading scale, and button corner radius, all applied consistently to the
  main, Scenes, and title-list menus. Long headings wrap to at most two lines
  and shrink to stay clear of the subtitle/buttons, and long button labels
  shrink to fit.
- **Visual scene/timeline editor** with draggable markers, thumbnail cards,
  editable times, ±1s nudges, add/remove/sort, auto chapters, and inline
  validation before building
- chapter marks and a scene-menu grid with thumbnails
- a main menu with a background picture and optional background music
- still HDMV menus that hold their last picture instead of running an infinite
  HDMV VM loop, which strict hardware players handle better. Background music
  plays for the menu clip's length.
- BDMV folder output
- **native UDF 2.50 ISO writer in Rust** (no Python `udfkit` or `genisoimage`
  dependency)
- **Studio workstation editor** (`laserlab-gui` / `LaserLab.exe`): cobalt-and-
  slate theme (`TWILIGHT_COBALT` / `TRIXIE_COBALT` / `DJ_PON3_CYAN` palette), top
  toolbar with clickable `v0.3.0 "Twilight"` release badge, three-pane layout
  (Disc Summary + Titles/Episodes navigator, center live 16:9 menu monitor with
  preview tabs and a horizontal Scenes & Timeline deck, right 2x2-tab
  inspector), and bottom build-action/log dock. Tabs: **Title / Episode**,
  **Audio & Subtitles**, **Menu & Branding**, **Encode & Output**. Responsive
  down to 1280×720. Includes project open/save, recent projects, undo/redo,
  autosave crash recovery, native file pickers, source probing, validation,
  template/resolution selection, menu styling, interactive button-layout
  editing, visual scene editing, multi-title and TV-series editing (Disc mode
  toggle, Series settings, per-episode metadata, Batch Add Episodes with
  natural sort/filename parsing/sidecar matching, Apply Track & Chapter Rules,
  Series Main/Episode Grid/Scenes previews), SRT subtitle styling, colored
  track/readiness badges, live build log, progress and cancellation. Clicking
  the version pill cycles subtle studio quotes without touching project state.
- portable Windows ZIP packaging with bundled `ffmpeg.exe`, `ffprobe.exe`, and `tsmuxer.exe`

Burning is intentionally left to ImgBurn (or another reliable burner): LaserLab
writes the BDMV folder and ISO, and does not drive an optical drive.
The title is encoded once and cached next to the output folder
(`.out-cache/`). Changing chapters, menus, templates, background or music
rebuilds the menus and navigation without re-encoding the movies. Chapter
points snap to the nearest key frame (roughly one second). A cached title is
validated before reuse and replaced atomically if it is damaged.

A build is written to a staging folder and only swapped into the output
folder after it succeeds, so a failed or cancelled rebuild does not destroy
the previous working disc. ISO output is written to a temporary file and
moved into place only after the writer succeeds.

## Requirements

For development/source builds:

- Rust 1.95+
- `ffmpeg` and `ffprobe` with libx264 and AC-3 support
- `tsmuxer` (tsMuxeR CLI) on `PATH` for title `.m2ts` multiplexing
- on Linux for the GUI: a working desktop/OpenGL environment

The Windows portable ZIP includes `ffmpeg.exe`, `ffprobe.exe`, and
`tsmuxer.exe`; Windows users do not need to install Rust, Python, FFmpeg,
tsMuxeR, or `udfkit`.

## Usage

Create a demo project with generated test media:

```bash
cargo run -- init samples/demo
cargo run -- build samples/demo/project.toml --fast --iso
```

Open the editor:

```bash
cargo run -- gui samples/demo/project.toml
```

or, for the Windows package, run `LaserLab.exe` (optionally with a
project file as its argument). On Linux, release binaries are built at
`target/release/laserlab-gui` and `target/release/laserlab`.

Build from the command line:

```bash
cargo run -- build path/to/project.toml
cargo run -- build path/to/project.toml --iso
cargo run -- build path/to/project.toml --fast --keep-work
cargo run -- check path/to/project.toml
```

For hardware troubleshooting, build a no-menu diagnostic disc:

```bash
cargo run -- build samples/demo/project.toml \
  --no-menu --output samples/demo/out-nomenu --iso
```

There is also a one-disc, multi-path playback diagnostic:

```bash
cargo run --release -- diagnostic samples/demo/project.toml --iso
```

## Editor shortcuts and layout editing

- **Undo / Redo**: `Ctrl+Z`, `Ctrl+Y` or `Ctrl+Shift+Z` (buttons are in the toolbar).
- **Save**: `Ctrl+S`.
- **Scene nudging**: select a scene, then `Alt+Left` / `Alt+Right` moves it by
  1 second; add `Shift` for 0.1 second steps.
- **Autosave**: unsaved edits are backed up to the LaserLab config folder after
  a short idle delay; if the app closes unexpectedly, the next launch offers to
  recover the autosaved project. Recent projects are listed under **Recent**.
- **Smart Bitrate**: use the **Disc Summary** in the left sidebar (mode toggle,
  Disc size, live Smart Bitrate/Estimated ISO readout with capacity bar and
  warning) or the full **Encode & Output** inspector tab. Keep **Smart
  Bitrate** checked to let LaserLab recalculate the video bitrate whenever
  titles, durations, audio tracks, or disc size change. Editing the video
  bitrate field manually switches Smart Bitrate off. The live summary shows
  the chosen bitrate, estimated ISO size, and overflow/quality warnings; build
  logs list the same details.
- **Button layout editor**: open **Menu & Branding → Button Layout**, enable
  **Edit button layout**, then drag the highlighted **Play**, **Scenes**, and
  **Titles** buttons on the Main Menu preview or the **Back** button on the
  Scenes preview. **Reset layout** removes custom positions. Title-list buttons
  keep the automatic template grid, and dragging moves buttons without resizing
  them. Custom positions are saved in 1080p logical coordinates under
  `[menu.layout]` and apply to authored menus as well as previews.
- **Preview tabs**: Movie mode offers **Main Menu**, **Scenes**, and **Title
  List** (when multiple titles exist); TV Series mode offers **Main Menu**,
  **Episode Grid** (page chips plus a **Detail** toggle), and **Scenes** (the
  selected episode's scene grid).
- **Studio quotes**: clicking the `v0.3.0 "Twilight"` pill in the top toolbar
  cycles a short status-bar quote (also previewed on hover) without creating
  undo history or dirtying the project.

## Tests

Run everything (formatting check, unit tests, and all smoke scripts):

```bash
./scripts/release-check.sh
```

Or run individual checks:

```bash
cargo test
./scripts/smoke.sh          # single-title demo build + native UDF ISO
./scripts/smoke-features.sh # 720p, movie, multi-audio, PGS, two titles
./scripts/smoke-audio.sh    # tsMuxeR title mux: AC-3/E-AC-3/DTS/TrueHD copy, FLAC->LPCM, AAC->AC-3
./scripts/smoke-menus.sh    # all six menu templates with branding overrides
./scripts/smoke-subtitles.sh # SRT -> PGS authoring, tsMuxeR mux, FFmpeg decode check
./scripts/smoke-series.sh   # TV Series: pagination, detail submenus, scene grids, GPR0 graph, Smart Bitrate
```

`cargo test` also covers the release codename/quotes (`src/version.rs`), theme
palette constants, track/subtitle badge labels, and 16:9 preview fitting. The
GUI is visually checked in Movie and TV Series modes down to `1280×720`.

The output is a `BDMV` folder; with `--iso`, a UDF 2.50 image is written next
to it. `--keep-work` keeps the menu images, `.sup` IG streams and encoded
clips in `out/.work`. Title encodes use FFmpeg for raw elementary streams
(H.264 `.264`, audio `.ac3`/`.eac3`/`.dts`/`.thd`/`.wav`, PGS `.sup`) and
tsMuxeR for Blu-ray `.m2ts` multiplexing; raw intermediates live temporarily
inside `.out-cache/` and are removed after the title clip is muxed.

## Linux AppImage

Build a portable x86_64 AppImage (requires `appimagetool` plus `curl`, `tar`,
`xz`, and `unzip`):

```bash
./scripts/package-appimage.sh
```

This produces `dist/LaserLab-<version>-x86_64.AppImage`. The AppImage bundles
the GUI and CLI plus static FFmpeg/FFprobe (GPL build N-130659-g2e805fa820) and tsMuxeR 2.7.0, with full
license files under `usr/share/doc/laserlab/licenses`. Running it without
arguments opens the GUI; passing a CLI command (`--version`, `init`, `build`,
`info`, `check`, `diagnostic`, `gui`, `--help`) runs the CLI using the bundled
tools. No system FFmpeg/tsMuxeR is required; a Linux desktop/OpenGL session is
needed for the GUI. If FUSE is unavailable, use `--appimage-extract-and-run`.

## Windows portable build

Build the ZIP (from Linux or Windows with the `x86_64-pc-windows-gnu` target
or an MSVC toolchain):

```bash
./scripts/package-windows.sh
```

This produces:

```text
dist/LaserLab-<version>-win64.zip
dist/LaserLab-<version>-win64.zip.sha256
dist/LaserLab-<version>-checksums.txt   # covers all built release archives
```

containing:

```text
LaserLab/
  LaserLab.exe               GUI (Windows subsystem, no console window)
  laserlab.exe               CLI
  tools/
    ffmpeg.exe
    ffprobe.exe
    tsmuxer.exe
  LICENSES/
    LaserLab-MIT.txt
    FFMPEG-LICENSE.txt
    FFMPEG-NOTICE.txt
    TSMUXER-LICENSE.txt
    TSMUXER-NOTICE.txt
    DEJAVU-LICENSE.txt
    DEJAVU-NOTICE.txt
  README.txt
```

`scripts/fetch-windows-tools.sh` downloads the pinned FFmpeg 9.1 essentials
build and tsMuxeR 2.7.0 and checks their SHA-256 hashes. The app looks for
`tools\ffmpeg.exe`, `tools\ffprobe.exe`, and `tools\tsmuxer.exe` beside the
executable before falling back to `PATH`; `FFMPEG`/`FFPROBE`/`TSMUXER`
environment variables can override the paths. On Linux, `tsmuxer` is resolved
from `PATH` (or `TSMUXER`).

The FFmpeg build is GPLv3 (it includes x264); tsMuxeR is Apache-2.0; the
embedded DejaVu fonts use the Bitstream Vera/DejaVu license. See `LICENSES/`
in the package for full texts and notices.

## Project file

```toml
name = "My Disc"
output = "out"

[menu]
background = "background.png"
music = "music.ac3"
title = "My Disc"
subtitle = "A personal Blu-ray"
template = "cinema"        # classic | minimal | cinema | noir | ocean | forest
# Optional menu styling overrides (unset values use the template defaults):
# accent_color = [206, 150, 82]
# heading_color = [255, 242, 214]
# background_dim = 0.10    # 0.0 to 0.75
# heading_scale = 1.0      # 0.75 to 1.35
# button_radius = 8        # 0 to 40 pixels

# Optional custom button positions in 1080p logical pixels [x, y, w, h]:
# [menu.layout]
# play = [750, 535, 420, 84]
# scenes = [750, 645, 420, 84]
# titles = [750, 755, 420, 84]
# back = [810, 985, 300, 70]

[encoding]
fps = "24000/1001"
resolution = "1080p"       # 1080p | 720p
video_bitrate = 20000000     # updated automatically when smart_bitrate = true
audio_bitrate = 192000
fast = false
disc_size = "bd25"           # bd25 | bd50 | bd100 | custom
smart_bitrate = true         # auto-target the selected disc capacity

[[titles]]
name = "Main Feature"
video = "feature.mp4"
chapters = [0.0, 60.0, 120.0]
menu_title = "Main Feature"
menu_subtitle = "A personal Blu-ray"

[[titles.audio]]
source = 0                 # 0-based source audio stream index
language = "eng"
mode = "auto"              # auto | copy | encode
codec = "auto"             # auto | ac3 | eac3 | dts | lpcm (used when encoding)
# bitrate = 640000         # optional for encoded lossy targets (default 192k stereo / 640k 5.1)

[[titles.audio]]
source = 1
language = "spa"
mode = "copy"              # require untouched passthrough

[[titles.subtitles]]
file = "feature_en.sup"    # imported PGS .sup stream, or an .srt to author PGS
language = "eng"
# Optional SRT authoring style (ignored for .sup):
# font_size = 52           # 20-120, in 1080p logical pixels
# position = "bottom"      # bottom | top | middle
# outline = 3              # 0-10, in 1080p logical pixels
# margin = 64              # 0-400, safe-area margin in 1080p logical pixels
# text_color = [255, 255, 255]
# outline_color = [0, 0, 0]

[[titles]]
name = "Bonus Feature"
video = "bonus.mp4"
chapters = [0.0, 30.0]
```

- `chapters` are seconds; the first point is the start of the title. Movie
  mode supports up to 9 titles, TV Series mode supports up to 24 episodes, and
  up to 9 scene buttons per title/episode are supported. Scene markers must be
  at least 0.25s apart and before the end of the title; the editor timeline and
  scene cards enforce and display these rules.
- If a title has no `audio` entries, its first source audio track is used in
  Auto mode (or a silent AC-3 track if the video has no audio).
- Audio modes: `auto` copies compatible streams unchanged and otherwise uses
  LPCM for lossless sources (FLAC/PCM/TrueHD) or multichannel AC-3 for lossy
  sources; `copy` demands bitstream passthrough; `encode` converts to the
  selected `codec` (`ac3`, `eac3`, `dts`, or `lpcm`). Channel counts are
  preserved up to each codec's limit; 7.1 downmixes to 5.1 for AC-3 with a
  warning.
- DTS-HD MA/HR, DTS, E-AC-3 and TrueHD/Atmos are copied bit-for-bit and
  muxed by tsMuxeR with Blu-ray primary-audio PES framing (`0xFD` extended
  stream IDs; TrueHD/Atmos is paired with a generated AC-3 compatibility core
  in the same elementary stream so it is carried as `0x76`/`0x72` PES).
  Full-length DTS-HD MA playback has been validated on hardware; the same
  pipeline handles TrueHD/Atmos, which remains to be confirmed on specific
  players/receivers.
- `subtitles` accepts either an imported HDMV PGS `.sup` stream (used
  unchanged) or a UTF-8 `.srt` file. SRT cues are converted to PGS bitmaps at
  build time with the bundled DejaVu Sans font, automatic safe-area wrapping,
  anti-aliased outlines, and configurable size/position/outline/margin/colors.
  Overlapping cues, empty files, and cues outside the title duration are
  rejected with a clear validation error. Basic SRT formatting tags
  (`<i>`, `<b>`, `<font>`, `{...}`) are stripped to plain text; `<br>` and line
  breaks are honored. Generated PGS streams are cached in `.out-cache/subs/`.
- `template` supports `classic`, `minimal`, `cinema`, `noir`, `ocean`, and
  `forest`.
- Optional menu branding keys: `accent_color` and `heading_color` (`[r, g, b]`
  with 0–255 values), `background_dim` (0.0–0.75), `heading_scale`
  (0.75–1.35), and `button_radius` (0–40). Optional `[menu.layout]` keys
  (`play`, `scenes`, `titles`, `back`) take `[x, y, w, h]` rectangles inside
  the 1920×1080 logical frame (minimum 40×24). Invalid values are rejected
  before building.
- `disc_size` selects `bd25` (22.2 GiB usable), `bd50` (44.5 GiB), `bd100`
  (89.0 GiB), or `custom`. With `smart_bitrate = true` (default for BD-25/50/100),
  the GUI and CLI calculate the video bitrate from total runtime and audio
  bitrates so the estimated ISO stays inside the usable budget; the GUI updates
  it live and shows size/warnings. Legacy projects with an explicit
  `video_bitrate` but no `disc_size` load with Smart Bitrate off. `custom` uses
  a manual bitrate with no capacity limit.
- `resolution` is project-wide and supports `1080p` (1920x1080) and `720p`
  (1280x720).
- `fps` supports 24000/1001, 24/1, 25/1 and 30000/1001. 25/29.97 at 1080p are
  authored as 1080i with x264's Blu-ray-compatible fake-interlaced/pic-struct
  settings; 720p output stays progressive.
- Input video must be 8-bit SDR; HDR/10-bit sources are rejected.
- Video bitrate must be 1–40 Mbit/s; AC-3 audio bitrate must be
  32–640 kbit/s.
- Old single-title project files with top-level `video` and `chapters` fields
  are still loaded automatically and converted to the new format when saved.

### TV Series projects

Set `disc_mode = "series"` and add a `[series]` block to author a TV-series
disc instead of a movie disc. Movie projects keep the exact pre-0.2.0 file
shape and title limit; `disc_mode` defaults to `"movie"` and is omitted when
saving movie projects.

```toml
disc_mode = "series"        # movie (default) | series

[series]
series_title = "My Show"
season_number = 1            # optional; shown as "Season 1"
disc_number = 1              # optional; shown as "Disc 1"
episodes_per_page = 4        # 4 (2x2) or 6 (3x2); default 4
episode_submenus = true      # optional episode detail pages + scene grids

[[titles]]
name = "Pilot"
video = "Show.S01E01.mp4"
chapters = [0.0, 60.0, 300.0]
episode_number = 1           # optional; defaults to list position
episode_title = "Pilot"      # optional; defaults to the title name
synopsis = "The crew wakes up."  # optional; shown on detail pages
```

- The **Series Main** menu shows `series_title`, a `Season X · Disc Y`
  subtitle (missing parts are omitted), the project background/music, the
  selected template and styling, and **Play All** + **Episodes** buttons.
- **Episodes** opens paginated grids of 4 cards (2x2) or 6 cards (3x2). Each
  card shows a cached thumbnail, `E01 · Episode Title`, and `MM:SS` runtime;
  **Prev Page**/**Next Page** appear only when a previous/next page exists,
  and **Main Menu** is always available. D-pad neighbor wiring follows the
  card grid and navigation bar.
- `episode_submenus = true` adds a detail page per episode with thumbnail,
  title, runtime, synopsis, **Play Episode**, **Scenes / Chapters** (when the
  episode has scene markers), and **Back to Episodes**. Scene buttons reuse
  the episode scene grid and return to the detail page.
- **HDMV `GPR0` navigation**: Play All sets `GPR0 = 1` and starts Episode 1;
  episode cards and detail/Play Episode/Scenes buttons set `GPR0 = 0`. When an
  episode ends, `GPR0 = 1` continues to the next episode (after the final
  episode a cleanup object resets `GPR0 = 0` and returns to Series Main) while
  `GPR0 = 0` returns to the Episode Select page containing that episode. First
  Play, Top Menu, and every Main Menu button reset `GPR0 = 0`.
- In the **GUI**, switch **Disc mode** to **TV Series**, fill in Series
  settings and per-episode metadata, or use **Batch Add Episodes...** to pick
  multiple videos: filenames are sorted naturally, episode numbers/titles are
  parsed and cleaned, streams are probed, and same-basename `.srt`/`.sup`
  sidecars (including `.en.srt`-style language suffixes) are attached
  automatically. **Apply Track & Chapter Rules to All Episodes** copies
  Episode 1's audio configuration, propagates subtitle language/style rules
  while keeping each episode's subtitle files, and scales chapter points
  proportionally to each episode's runtime. The preview selector switches
  between Series Main, each episode page, and episode detail pages.
- Smart Bitrate and disc-size estimates sum every episode and its audio tracks,
  exactly like multiple movie titles.

## What is implemented

- Title `.m2ts` output: FFmpeg/x264 produces raw elementary streams and
  tsMuxeR multiplexes the Blu-ray transport stream (separate `0x1001` PCR,
  HDMV PMT descriptors, and `0xFD` primary-audio PES framing for AC-3,
  E-AC-3, DTS/DTS-HD, TrueHD/Atmos, and LPCM); the Rust pipeline writes the
  HDMV navigation and menu BDMV on top
- `index.bdmv`, `MovieObject.bdmv`, playlists (`MPLS`), clip info (`CLPI`)
- HDMV Interactive Graphics (ICS/PDS/ODS, RLE, palette, button commands)
- chapter EP-map/key-frame selection
- first play and top menu
- BDMV backup files
- project-wide 1080p/720p and six built-in templates, plus per-project menu
  styling overrides (accent/heading colors, background dimming, heading scale,
  button corner radius)
- visual scene/timeline editor with thumbnail cards, draggable timeline
  markers, add/remove/sort times, ±1s nudges, auto chapters, and validation
- multiple titles with per-title main/scenes menus and a title-selection menu
- Studio workstation GUI (v0.3.0): cobalt-and-slate theme with named
  `TWILIGHT_COBALT` / `TRIXIE_COBALT` / `DJ_PON3_CYAN` accents, top toolbar,
  250px Disc Summary + Titles/Episodes navigator, live 16:9 monitor preview,
  horizontal Scenes & Timeline deck, 350px four-tab inspector, bottom build
  action bar with collapsible log drawer, track/readiness pills, and a
  clickable release-codename version badge with subtle studio quotes
- Debian-style release-codename system (`src/version.rs`): 0.3.0 is
  `"Twilight"` on the MLP-character roadmap leading to `"Trixie"` for 1.0.0
- TV Series mode with up to 24 episodes: Series Main, paginated episode grids
  (4 or 6 per page), optional episode detail submenus and per-episode scene
  grids, and `GPR0`-driven Play All / single-episode navigation
- GUI TV-series workflow: Batch Add Episodes (natural sort, filename parsing,
  sidecar matching) and Apply Track & Chapter Rules (audio configs, subtitle
  styling/languages, proportional chapters)
- multiple AC-3 / E-AC-3 / DTS / TrueHD / LPCM audio tracks with bit-exact
  passthrough for compatible codecs and multichannel lossless/lossy fallbacks
- subtitle tracks from imported PGS `.sup` files or authored from `.srt` text
  (bundled-font rendering, wrapping, outlines, position, margin, and color overrides)
- native UDF 2.50 ISO writer with metadata partition and mirror
- portable Windows packaging with bundled FFmpeg, tsMuxeR, and icon/version
  resources

## Roadmap

See [FEATURE_MAP.md](FEATURE_MAP.md) for the detailed feature map, including:

- **Next validation work**: SRT-to-PGS playback, new menu templates, and remaining
  audio formats on physical players.
- **Subtitle upgrades**: GUI preview, bold/italic/font choices, overlap handling,
  timing offsets, forced subtitles, and richer text subtitle formats.
- **Menus and navigation**: custom layouts, per-title backgrounds, popup/setup
  pages, motion menus, and movie-mode pagination beyond 9 titles/scenes (TV
  Series pagination up to 24 episodes is implemented in 0.3.0).
- **Platform work**: Linux packaging, macOS, Windows installer/signing, and
  eventual UHD/HDR and BD-J considerations.
- **Release work**: GitHub publication and CI, packaging and release automation,
  documentation, localization, and accessibility.

## License

LaserLab is MIT licensed; see [LICENSE](LICENSE). Bundled FFmpeg is GPLv3,
bundled tsMuxeR is Apache-2.0, and the embedded DejaVu fonts are distributed
under the Bitstream Vera/DejaVu license (see `packaging/DEJAVU-LICENSE.txt` and
the `LICENSES/` folder in the Windows package).
