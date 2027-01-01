LaserLab 0.7.1 "Applejack" (Windows portable, early preview)
====================================================

EARLY PREVIEW: LaserLab is published as an early preview and is still under
active development. Features, project formats, and disc output may change.
Test discs on your own players and keep backups before relying on it.

Start the app by running "LaserLab.exe".
No installation and no separate FFmpeg or tsMuxeR install is required:
ffmpeg.exe, ffprobe.exe, and tsmuxer.exe are included in the tools folder.

Quick start
-----------
1. Run "LaserLab.exe".
2. On the left, choose a video for the current title ("Choose video").
   1080p and 720p output are supported (select Resolution under Encoding).
3. Edit scenes with the visual timeline and scene cards (drag markers or type
   times; use -1s/+1s, + Add scene, Remove, Sort times, or Auto chapters).
4. Add more titles with "+ Add title". When there is more than one title,
   the disc's first menu is a title list; each title gets its own Play and
   Scenes menus. Under Encoding choose Disc size (BD-25/BD-50/BD-100/Custom)
   and keep Smart Bitrate enabled to auto-calculate a safe video bitrate and
   see the estimated ISO size/warnings live.
   For a TV series, change Disc mode to "TV Series": add episodes with
   "+ Add episode" or "Batch Add Episodes..." (natural filename sorting,
   episode number/title parsing, stream probing, and automatic same-basename
   .srt/.sup sidecar subtitles), fill in Series title plus optional
   Season/Disc, choose 4 or 6 episodes per page and optional Episode submenus,
   and edit each episode's Episode #, Episode title, and Synopsis. "Apply Track
   & Chapter Rules to All Episodes" copies Episode 1's audio setup, propagates
   subtitle language/style rules (keeping each episode's own subtitle files),
   and scales chapter points to each episode's runtime. The preview selector
   switches between Series Main, each episode page, and detail pages. Play All
   plays every episode through the HDMV GPR0 state machine.
   For bonus content, enable Special Features under Menu & Branding >
   Special Features & Setup, then use "+ Add Special Feature" in the sidebar
   or switch a clip's Clip type to Special feature in Title / Episode. Bonus
   clips (up to 12) are excluded from title lists, episode grids, and Play All,
   and play from paginated 2x2 Special Features pages. The same section's
   Setup Menu policy (Auto / On / Off) adds an interactive Audio & Subtitles
   page with HDMV SetStream audio/subtitle buttons when needed.
5. Add one or more audio tracks (source stream, 3-letter language, mode:
   Auto / Copy passthrough / Convert, target codec/bitrate when converting).
   Auto copies compatible AC-3/DTS/TrueHD and Blu-ray-compliant DD+ (E-AC-3
   with an embedded AC-3 core) unchanged. Coreless E-AC-3 follows
   coreless_eac3_policy: dual_ac3_fallback (default; generated AC-3 first +
   untouched E-AC-3 second), keep_eac3_only (strict players may be silent), or
   transcode_ac3 (single AC-3 track). FLAC/PCM converts losslessly to LPCM,
   and AAC/Opus/etc. converts to multichannel AC-3.
   Add subtitles per title: choose a .sup file (used unchanged) or a UTF-8 .srt
   file (converted to PGS during the build). For SRT tracks, adjust font size,
   position, outline, margin, and text/outline colors.
6. Pick a menu template (Classic, Minimal, Cinema, Noir, Ocean, or Forest), a
   background picture and optional background music, and edit menu
   headings/subtitles. Optionally override the accent color, heading color,
   background dim, heading scale, and button corner radius under "Menu
   styling"; "Reset styling to template defaults" clears those overrides.
   With a background picture selected, Background Framing sliders set Scale
   (0.5-3.0) and Horizontal/Vertical Pan (-1..1); Reset Framing restores cover
   fit, and Pan Background in Preview (or holding Shift) lets you drag the
   live preview to pan. Framing is applied before dim/artwork in previews and
   burned menus.
7. Choose an output folder in the "Encode & Output" inspector tab.
   Import embedded chapters from MKV/MP4/MOV sources with **Import Chapters
   (N)** in the Scenes & Timeline toolbar or Title / Episode inspector
   (Replace/Merge when scenes exist). Scene cards have editable title fields;
   blank titles display Scene N and real chapter names prefill. Scenes menus
   paginate in clean 9-button pages with Prev Page / Next Page / Back when a
   title has more than 9 scenes.
   Optional in-movie pop-up menu: enable **In-Movie Pop-Up Menu** under Menu &
   Branding (global `[menu] popup_menu`, default off) or override per title in
   Title / Episode. A template-styled preloaded IG sub-path clip
   (`SubPath_type=3`, pop-up UI) provides Resume, Next Chapter, Audio,
   Subtitles, and Main Menu. The corrected pop-up playback is hardware-validated
   on all four reference players; `laserlab init --popup-diagnostic <dir>`
   creates a two-audio/two-subtitle BD-RE test preset.
8. The center monitor preview refreshes after edits settle; quick tabs switch
   between Main Menu, Scenes, and Title List (plus Special Features and Setup
   when active; TV Series mode has Main Menu, Episode Grid, Scenes, Special
   Features, and Setup), and "Refresh" is in the preview header. The Scenes &
   Timeline deck below the monitor has the horizontal timeline scrubber and a
   horizontal strip of scene thumbnail cards (bonus clips show a compact
   placeholder). The right inspector groups everything into four tabs: Title /
   Episode, Audio & Subtitles, Menu & Branding, and Encode & Output. Enable
   "Edit button layout" under Menu & Branding > Button Layout to drag the
   Play/Scenes/Titles or Back buttons on the preview (Special Features/Setup
   extras are template-positioned).
   The left sidebar has the Disc Summary (Movie/TV Series toggle, Disc Size,
   live Smart Bitrate/Estimated ISO with capacity bar), the Titles/Episodes
   list, and the Special Features section. Undo/Redo (Ctrl+Z / Ctrl+Y), Ctrl+S
   save, autosave recovery, and the Recent menu are in the top toolbar;
   Alt+Left/Right nudges the selected scene by 1s (Shift = 0.1s). Left-click
   the v0.7.1 "Applejack" pill in the toolbar to cycle Applejack studio quotes in
   the dock status bar (hover shows the quote too); right-click or double-click
   the pill (or click Codename Timeline in the hover tooltip) to open the
   Release Codenames modal with past, current, and planned codenames. These
   touches are purely cosmetic and do not dirty the project. Use the Presets
   menu to apply/save reusable project presets. In TV Series mode, use
   "Split Season Across Discs..." in Title / Episode to create per-disc
   projects and Disc_N output folders.
9. Click "Build BDMV + ISO" (or "Build BDMV") in the bottom dock. A free-space
   preflight blocks when cache + .work + output + ISO exceed available space
   and asks for confirmation when less than 1 GiB would remain. Build progress
   and status appear inline; the Build Log drawer opens during a build and can
   be collapsed/expanded. Cancel Build stops an encode in progress while
   preserving the previous output. After completion, "Open Output Folder"
   opens the folder containing the finished .iso (or the BDMV output folder).
10. Burn the completed .iso with ImgBurn (tested Windows burning option; UDF
    2.50 is built into the image). K3b on Linux is also tested; the same
    HL-DT-ST BD-RE WH16NS40 burner was used for both tools. You can also use
    the BDMV folder directly.

Disc features
-------------
- 1080p or 720p H.264 video; passthrough for AC-3, DTS/DTS-HD, TrueHD/Atmos
  (with generated AC-3 core), and Blu-ray DD+ with an embedded AC-3 core,
  with tsMuxeR Blu-ray primary-audio PES framing; lossless LPCM and
  multichannel AC-3 fallbacks. Coreless E-AC-3 (core 0Kbps) uses per-track
  coreless_eac3_policy: dual_ac3_fallback (default; AC-3 compat Track 1, 0x81
  + untouched E-AC-3 Track 2, 0x84), keep_eac3_only (strict-player warning), or
  transcode_ac3 (single AC-3 compat track); compliant DD+ (core > 0Kbps)
  passes through untouched. mode = "copy" + transcode_ac3 is rejected. DTS/
  DTS-HD and E-AC-3 are not encode targets (synthetic DTS encoding removed in
  v0.4.1; E-AC-3 encoding removed in v0.5.3 because Blu-ray DD+ requires an
  AC-3 core that FFmpeg cannot produce)
- Movie mode supports up to 9 main feature titles; TV Series mode supports up
  to 24 episodes with paginated 4- or 6-card episode grids, optional episode
  detail pages (thumbnail, synopsis, Play Episode, Scenes/Chapters), and
  per-episode scene grids. Every title/episode supports up to 9 scene buttons.
  Up to 12 Special Feature bonus clips can be authored alongside either mode;
  they are excluded from main title lists, episode grids, and Play All, and
  play from paginated 2x2 Special Features pages (4 cards/page, return to page).
- Visual timeline/scene editor with wider cards, stacked timestamp/title rows
  (full-width editable scene title with `Scene N` hint), draggable markers,
  Import Chapters (Replace/Merge), paginated 9-button Scenes menu pages,
  compact header controls, and inline validation (scene times at least 0.25s
  apart and before the title end)
- Optional in-movie pop-up menu (`[menu] popup_menu`, per-title override):
  preloaded HDMV IG sub-path clip (`SubPath_type=3`, pop-up UI) with Resume,
  Next Chapter, Audio, Subtitles, and Main Menu; diagnostic preset via
  `laserlab init --popup-diagnostic` (hardware-validated on all four
  reference players)
- Up to 8 audio tracks and 8 PGS subtitle tracks per title
- Subtitles: import existing PGS .sup files unchanged, convert UTF-8 .srt
  files to PGS at build time with wrapping, multi-line cues, outlines, position,
  margin, and color styling, or import embedded source-video subtitles
  (PGS → subtitles/*.sup; text formats → subtitles/*.srt with automatic
  language and source-title label wiring)
- Six built-in menu templates: Classic, Minimal, Cinema, Noir, Ocean, Forest
- v0.7.1 "Applejack" studio workstation UI with named cobalt accents
  (TWILIGHT_COBALT / TRIXIE_COBALT / DJ_PON3_CYAN) plus amber/gold Applejack
  accents (APPLEJACK_AMBER / APPLEJACK_GOLD, with historical Pinkie accents),
  track/readiness badges (COPY · DTS-HD MA, COPY · AC-3 5.1, ENCODE · AC-3,
  SRT → PGS, Ready/Blocked), a clickable release-codename version pill with
  Applejack studio quotes, and the Release Codenames timeline modal (Applejack
  marked Current)
- Multi-disc TV season splitter (Series mode + BD-25/BD-50): writes
  <series>_disc1.toml, <series>_disc2.toml, ... with disc_number/total_discs,
  Smart Bitrate, isolated <output>/Disc_N folders, 14 Mbps 1080p / 8 Mbps
  720p quality floor, special features on the final disc, earlier-disc-first
  tie-break for equal-quality plans, and a per-disc-card summary modal
  (prepares projects; does not auto-encode)
- Project presets in the toolbar Presets menu and Encode & Output -> Project
  Presets card: capture BD-25/BD-50 disc size, encoder, Smart Bitrate, menu
  template/theme overrides, and pop-up menu default; built-ins Single Movie
  BD-25, Double Feature BD-25, TV Season Box Set; user TOML presets under
  %APPDATA%\LaserLab\presets\
- Pre-burn free-space preflight (cache + .work + output + optional ISO) with
  clear block/warn messaging, and a completion-aware Open Output Folder button
  that opens/selects the finished .iso (or the BDMV-only output folder)
- Toggleable Special Features menu (paginated 2x2 bonus-clip pages with
  thumbnails/titles/runtimes, Prev/Next/Main, return-to-page playback) and an
  interactive Audio & Subtitles Setup menu driven by HDMV SetStream (PSR1
  audio / PSR2 subtitles or off, Back to Main Menu; Auto/On/Off policy)
- Background framing: [menu] bg_scale (0.5-3.0) and bg_offset_x/bg_offset_y
  (-1..1) applied before dim/artwork in previews and burned menus
- Menu styling overrides: accent color, heading color, background dim, heading
  scale, and button corner radius
- With the Setup menu enabled, audio/subtitle streams can be changed in-disc
  with the player's remote/navigation buttons; otherwise selection uses the
  Blu-ray player's remote buttons (and imported subtitles start in the off
  state on most players).
- Hardware-validated: original HDMV menus/Play/Scenes on Samsung BD-J6300,
  Samsung UBD-KM85C, Sony BDP-BX37 and Panasonic DP-UB420; Setup menu
  audio/subtitle selection with placeholder streams; commercial PGS and
  authored SRT-to-PGS subtitles (1080p on Samsung/Sony/Panasonic; 720p on
  UBD-KM85C); real DTS 5.1 core, DTS-HD MA 5.1, and DTS-HD HR 96 kHz
  passthrough (Sony played DTS core fallback for DTS-HD); TrueHD/Atmos and
  TrueHD 7.1 with generated AC-3 core (Sony played AC-3 core fallback); 5.1
  24-bit LPCM; Special Features menu pages and return routing; background
  framing; TV Series navigation and GPR0 Play All back-to-back playback;
  classic styling overrides; Noir 1080p, two-title Title List/Scenes, NVENC
  and x264 control, TV-range filter bypass, and full-range 10-bit → TV
  BT.709 normalization on all four players (v0.5.2 Discs 1–3 also matched on
  Samsung BD-J6300); v0.5.5 VA-API 1080p and Forest template stress disc
  passed on all four players; Cinema template/Setup on UBD-KM85C; v0.5.4
  coreless E-AC-3 policy disc on Samsung UBD-KM85C (Tracks 1 and 3 AC-3 play;
  untouched E-AC-3 Tracks 2/4 silent as expected; Setup labels/navigation)
  and Panasonic DP-UB420 (all four tracks play including preserved E-AC-3).
  Both v0.6.1 diagnostic discs passed on all four players: corrected
  preloaded IG sub-path pop-up menu; Scenes pagination, custom scene titles,
  embedded subtitle labels/playback. The GUI-only embedded chapter/subtitle
  import check passed locally. Burning verified with ImgBurn on Windows
  (earlier test discs) and K3b on Linux (Videos.iso, v0.5.4 policy disc,
  v0.5.5 VA-API and Forest discs, and both v0.6.1 diagnostic discs on the
  same HL-DT-ST BD-RE WH16NS40 burner; every K3b burn matched its ISO's full
  SHA-256 on readback).
- Software-verified but pending hardware validation: the v0.7.0–0.7.1 multi-disc
  season splitter, presets, free-space preflight, and Open Output Folder
  workflows (automated tests/GUI wiring only); Samsung BD-J6300 run of the
  v0.5.4 policy disc; QSV playback (unavailable on the build machine); and
  core+extension Blu-ray DD+ passthrough from a compliant source.
  Minimal/Ocean templates and non-classic Series layouts are deferred until
  after 0.6.0 features, before v1.0.0.
- ISO output packs only the BDMV and CERTIFICATE folders, ignoring unrelated
  sibling files in shared output locations.
- Hardware H.264 Blu-ray encoding via NVENC, Intel QSV, or VA-API with strict
  closed-GOP/VBV/Level 4.1/IDR compliance flags and automatic fallback to x264
  (Auto or explicit selection in Encode & Output; --encoder on build/diagnostic).
- Smart 1080p filter bypass skips redundant CPU scale/pad/fps filters for
  exact 1920x1080 limited-range yuv420p sources; full-range (pc/jpeg) and
  10-bit SDR yuv420p10le sources normalize to limited-range BT.709 rather than
  relabeling, and missing frame-rate metadata uses the full filter graph.
- Level 4.1 DPB/ref compliance: NVENC -dpb_size 4, QSV
  -max_dec_frame_buffering 4 -refs 2, VA-API -b_depth 1 -bf 2; 1080p output
  with refs > 4 is rejected and falls back to x264. Hardware encoding is gated
  to Blu-ray-valid 1080p23.976/24 and 720p50/59.94 cadences; other rates use x264.
- Deterministic cancellation/clean shutdown: tsMuxeR muxing, ffmpeg children,
  cache renames, and BDMV staging check cancellation; closing the GUI kills
  active children and joins build/probe/thumbnail workers within bounds.
- Zero-argument LaserLab.exe launch opens the GUI directly (blank studio state),
  and LaserLab.exe path\to\project.toml opens that project. Bundled tools in
  the tools folder resolve relative to LaserLab.exe before PATH, and startup
  errors/panics write %LOCALAPPDATA%\LaserLab\startup.log and show a native
  Windows message box.
- Fast x264 encodes preserve High profile/Level 4.1, Encode & Output has a
  Re-detect GPU button, stale .movie-*.tmp cache files older than an hour are
  cleaned, and laserlab.exe info reports detected hardware encoders plus the
  resolved encoder choice.
- Output-folder guardrail rejects writing directly into Home, Desktop,
  Downloads, or Documents and offers a project-named subfolder in the GUI;
  audio Source selectors truncate long labels with full hover details, and
  Ready/build validation reports all concrete blockers consistently.
- Still menus are used (no infinite VM loop) for broad Blu-ray player support.

Projects
--------
"Save" writes a project.toml that can be reopened with "Open...".
Older single-title project files still open and are saved in the newer
multi-title format. Moving a project with a saved absolute path still works;
keep video/background/music/subtitle files at their saved paths.

Command line
------------
The folder also contains laserlab.exe for scripting:
  laserlab.exe init mydisc
  laserlab.exe build mydisc\project.toml --iso
  laserlab.exe check mydisc\project.toml
  laserlab.exe --help

Troubleshooting
---------------
- If the app reports missing tools, make sure the "tools" folder is next
  to "LaserLab.exe" and contains ffmpeg.exe, ffprobe.exe, and
  tsmuxer.exe. tsMuxeR can also be installed on PATH if preferred.
- If a build fails, the status line and log show the reason. Existing completed
  output is left untouched until the new build succeeds.
- Video files are encoded once and cached in a hidden folder next to the
  output folder; later menu/chapter changes reuse the cached title encode.
- For 720p, the menu graphics/IG coordinates and video are authored at
  1280x720; use the matching output resolution for all titles in the project.

License
-------
LaserLab is MIT licensed. Bundled FFmpeg is GPLv3; bundled tsMuxeR is
Apache-2.0. Menu and subtitle rendering use the embedded DejaVu Sans fonts,
distributed under the Bitstream Vera/DejaVu license. See the LICENSES folder
for full license texts and notices.
