LaserLab 0.7.1 "Applejack" (Linux x86_64 AppImage, early preview)
============================================================

EARLY PREVIEW: LaserLab is published as an early preview and is still under
active development. Features, project formats, and disc output may change.
Test discs on your own players and keep backups before relying on it.

Run the GUI
-----------
  chmod +x LaserLab-0.7.1-x86_64.AppImage
  ./LaserLab-0.7.1-x86_64.AppImage

A project file can be passed directly:
  ./LaserLab-0.7.1-x86_64.AppImage /path/to/project.toml

Run the CLI through the same AppImage by using a command as the first
argument:
  ./LaserLab-0.7.1-x86_64.AppImage --version
  ./LaserLab-0.7.1-x86_64.AppImage init mydisc
  ./LaserLab-0.7.1-x86_64.AppImage build mydisc/project.toml --iso
  ./LaserLab-0.7.1-x86_64.AppImage check mydisc/project.toml
  ./LaserLab-0.7.1-x86_64.AppImage --help

Bundled tools
-------------
The AppImage bundles static FFmpeg/FFprobe (GPL build N-130659-g2e805fa820) and tsMuxeR 2.7.0 binaries
so it does not need system FFmpeg or tsMuxeR installations. Menu and subtitle
rendering use the bundled DejaVu Sans fonts. A Linux desktop/OpenGL session is
still required for the GUI.

If FUSE is unavailable on your system, run with:
  ./LaserLab-0.7.1-x86_64.AppImage --appimage-extract-and-run

Disc features
-------------
- 1080p or 720p HDMV Blu-ray output (no Java/BD-J)
- v0.7.1 "Applejack" studio workstation GUI: cobalt-and-slate theme with
  amber/gold Applejack accents (APPLEJACK_AMBER / APPLEJACK_GOLD, plus
  historical Pinkie accents), top toolbar with clickable codename pill
  (Applejack studio quotes; right-click/double-click or tooltip link opens the
  Release Codenames modal with Applejack marked Current) and Presets menu,
  ~250px Disc Summary + Titles/Episodes + Special Features sidebar, live 16:9
  monitor preview with Special Features/Setup tabs + Scenes & Timeline deck,
  ~350px four-tab inspector (Title / Episode, Audio & Subtitles, Menu &
  Branding, Encode & Output) with background framing controls and Project
  Presets card, and bottom build action bar with completion-aware Open Output
  Folder button and collapsible log drawer; responsive down to 1280x720
- Multi-disc TV season splitter: Series mode + BD-25/BD-50, Split Season
  Across Discs writes <series>_disc1.toml, <series>_disc2.toml, ... with
  disc_number/total_discs, smart_bitrate enabled, isolated <output>/Disc_N
  folders, a 14 Mbps 1080p / 8 Mbps 720p quality floor, special features on
  the final disc, earlier-disc-first tie-break for equal-quality plans, and a
  per-disc-card summary modal (prepares projects; does not auto-encode)
- Project presets: toolbar Presets menu and Encode & Output -> Project Presets
  capture BD-25/BD-50 disc size, encoder, Smart Bitrate, menu template/theme
  overrides, and pop-up menu default; built-ins Single Movie BD-25, Double
  Feature BD-25, TV Season Box Set; user TOML presets in
  ~/.config/laserlab/presets/
- Pre-burn free-space preflight estimates cache + .work + output + optional
  ISO against the output volume, blocks when too large, and warns below 1 GiB
  headroom
- Open Output Folder after a build opens the folder containing the finished
  .iso (or the BDMV-only output folder)
- Toggleable Special Features menu: mark bonus clips `kind = "special_feature"`
  (up to 12), paginated 2x2 pages (4 clips/page) with thumbnails, titles,
  runtimes, Prev/Next/Main, return-to-page playback, excluded from main title
  lists/episode grids/Play All and counted by Smart Bitrate; sidebar
  `+ Add Special Feature` and clip type selector
- Interactive Audio & Subtitles Setup menu (`setup_menu = "auto" | "on" | "off"`):
  HDMV SetStream buttons select PSR1 audio (subtitles off) or PSR2 subtitles/off,
  re-enter Setup, and Back returns to the Main Menu; `auto` activates when a
  main feature/episode has >1 audio track or any subtitle track
- Background framing (`[menu] bg_scale`, `bg_offset_x`, `bg_offset_y`): 0.5-3.0
  zoom and normalized pan applied before dim/artwork in previews and burned
  menus; GUI sliders, Reset Framing, Pan Background toggle, and Shift-drag preview
- Movie mode (up to 9 main feature titles) and TV Series mode (up to 24 episodes)
- TV Series menus: Series Main (Play All + Episodes), paginated episode grids
  (4 or 6 per page) with thumbnails and runtimes, optional episode detail
  submenus (synopsis, Play Episode, Scenes/Chapters), episode scene grids, and
  GPR0-based Play All / single-episode navigation
- GUI Batch Add Episodes (natural sort, filename parsing, sidecar .srt/.sup
  matching) and Apply Track & Chapter Rules to All Episodes
- Multiple titles, scenes, audio tracks, and subtitles
- AC-3, DTS/DTS-HD, TrueHD/Atmos + generated AC-3 core, and Blu-ray-compliant
  DD+ (E-AC-3 with an embedded AC-3 core) passthrough, plus AC-3/LPCM
  encoding. Coreless E-AC-3 (core 0Kbps) uses per-track coreless_eac3_policy:
  dual_ac3_fallback (default; generated AC-3 Track 1 + untouched E-AC-3 Track
  2), keep_eac3_only (strict-player warning), or transcode_ac3 (single AC-3
  track); compliant DD+ passes through untouched. mode = "copy" +
  transcode_ac3 is rejected. DTS/DTS-HD and E-AC-3 are not encode targets
  (synthetic DTS encoding removed in v0.4.1; E-AC-3 encoding removed in v0.5.3
  because FFmpeg cannot produce BD DD+ with an AC-3 core)
- PGS .sup import, SRT-to-PGS subtitle authoring with styling, and embedded
  subtitle import from source videos (PGS → subtitles/*.sup; text formats →
  subtitles/*.srt with automatic language and source-title label wiring)
- Embedded MKV/MP4/MOV chapter import (`Import Chapters (N)` with Replace/Merge),
  editable scene titles rendered on Scenes menu buttons, wider scene cards
  with full-width title inputs and compact header controls, and paginated
  9-button Scenes menus (Prev Page / Next Page / Back) when >9 scenes exist
- Optional in-movie pop-up menu (`[menu] popup_menu`, per-title override):
  preloaded HDMV IG sub-path clip (`SubPath_type=3`, pop-up UI) with Resume,
  Next Chapter, Audio, Subtitles, and Main Menu commands;
  `laserlab init --popup-diagnostic <dir>` creates a BD-RE test preset
  (hardware-validated on all four reference players)
- Six menu templates and menu styling overrides
- Disc size targeting (BD-25/BD-50/BD-100/Custom) with Smart Bitrate calculator and live ISO size/warnings
- Interactive button-layout editor (Menu & Branding > Button Layout: drag
  Play/Scenes/Titles and Back; Special Features/Setup extras are template-positioned)
- Visual timeline/scene editor with Alt+Left/Right scene nudging
- Undo/redo (Ctrl+Z / Ctrl+Y), Ctrl+S, autosave recovery, and Recent projects
- ISO output for burning with K3b (tested Linux option) or ImgBurn (tested
  Windows option); same HL-DT-ST BD-RE WH16NS40 burner used for both; ISO
  packing includes only BDMV and CERTIFICATE (unrelated sibling files are
  ignored)
- Hardware H.264 Blu-ray encoding via NVENC, Intel QSV, or VA-API with strict
  closed-GOP/VBV/Level 4.1/IDR compliance flags and automatic fallback to x264
  (Auto or explicit selection in Encode & Output; --encoder on build/diagnostic)
- Smart 1080p filter bypass skips redundant CPU scale/pad/fps filters for
  exact 1920x1080 limited-range yuv420p sources; full-range (pc/jpeg) and
  10-bit SDR yuv420p10le sources normalize to limited-range BT.709 rather than
  relabeling, and missing frame-rate metadata uses the full filter graph
- Level 4.1 DPB/ref compliance: NVENC -dpb_size 4, QSV
  -max_dec_frame_buffering 4 -refs 2, VA-API -b_depth 1 -bf 2; 1080p output
  with refs > 4 is rejected and falls back to x264. Hardware encoding is gated
  to Blu-ray-valid 1080p23.976/24 and 720p50/59.94 cadences; other rates use x264
- Deterministic cancellation/clean shutdown: tsMuxeR muxing, ffmpeg children,
  cache renames, and BDMV staging check cancellation; closing the GUI kills
  active children and joins build/probe/thumbnail workers within bounds
- Windows-friendly startup: no-argument launch opens a blank studio state, a
  direct .toml path opens that project, bundled tools resolve relative to the
  executable before PATH, and Windows GUI startup errors/panics log to
  %LOCALAPPDATA%\LaserLab\startup.log plus a native message box
- Fast x264 encodes preserve High profile/Level 4.1 (veryfast preset),
  Encode & Output has a Re-detect GPU button, stale .movie-*.tmp cache files
  older than an hour are cleaned, and "laserlab info" reports detected hardware
  encoders plus the resolved encoder choice
- Output-folder guardrail rejects writing directly into Home, Desktop,
  Downloads, or Documents and offers a project-named subfolder in the GUI;
  audio Source selectors truncate long stream labels with full hover details,
  and Ready/build validation reports all concrete blockers consistently

Hardware validation
-------------------
Validated on hardware: original HDMV menu/Play/Scenes pipeline on Samsung
BD-J6300, Samsung UBD-KM85C, Sony BDP-BX37, and Panasonic DP-UB420; Setup menu
audio/subtitle selection with placeholder streams; commercial PGS and authored
SRT-to-PGS subtitles (1080p on Samsung/Sony/Panasonic; 720p on UBD-KM85C);
real DTS 5.1 core, DTS-HD MA 5.1, and DTS-HD HR 96 kHz passthrough (Sony core
only, its AVR lacks DTS-HD/MA); TrueHD/Atmos and TrueHD 7.1 with generated
AC-3 core (Sony played AC-3 core fallback); 5.1 24-bit LPCM; Special Features
menu pages and return routing; background framing; TV Series navigation and
GPR0 Play All back-to-back playback; classic styling overrides; Noir 1080p,
two-title Title List/Scenes, NVENC and x264 control, TV-range filter bypass,
and full-range 10-bit → TV BT.709 normalization on all four players (v0.5.2
Discs 1–3 also matched on Samsung BD-J6300); v0.5.5 VA-API 1080p and Forest
template stress disc passed on all four players; Cinema template/Setup on
UBD-KM85C; v0.5.4 coreless E-AC-3 policy disc on Samsung UBD-KM85C (Tracks 1
and 3 AC-3 play; untouched E-AC-3 Tracks 2/4 silent as expected; Setup
labels/navigation) and Panasonic DP-UB420 (all four tracks play including
preserved E-AC-3). Burning verified with ImgBurn (Windows, earlier test
discs) and K3b (Linux: Videos.iso, v0.5.4 policy disc, v0.5.5 VA-API and
Forest discs, and both v0.6.1 diagnostic discs on the same HL-DT-ST BD-RE
WH16NS40; every K3b burn matched its ISO's full SHA-256 on readback).
v0.6.1 diagnostic discs also passed on all four players: corrected preloaded
IG sub-path pop-up menu; Scenes pagination, custom scene titles, embedded
subtitle labels/playback. The GUI-only embedded chapter/subtitle import check
passed locally.

v0.7.0–0.7.1 validation status: v0.7.1 polishes the split summary cards and
partition tie-break found during live GUI testing. The multi-disc season
splitter, project presets,
free-space preflight, and completion-aware Open Output Folder action are
covered by automated tests and GUI wiring only; they have not been physically
validated on players or burners. Existing validated disc/audio paths are
unchanged.

Pending hardware validation: the v0.7.0–0.7.1 workflows above; Samsung BD-J6300 run
of the v0.5.4 policy disc; QSV playback (unavailable on the build machine);
and core+extension Blu-ray DD+ passthrough from a compliant source.
Minimal/Ocean templates and non-classic Series layouts are deferred until
after 0.6.0 features, before v1.0.0.

License
-------
LaserLab is MIT licensed. Bundled FFmpeg is GPLv3; bundled tsMuxeR is
Apache-2.0. Embedded DejaVu fonts use the Bitstream Vera/DejaVu license.
Full license texts and notices are in usr/share/doc/laserlab/licenses inside
the AppImage (or extract the AppImage to read them).
