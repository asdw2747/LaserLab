# Changelog

All notable changes to LaserLab are documented here. The project is in an early
preview stage (0.1.2) and is published on GitHub as an early preview.

## 0.1.2 - 2026-12-25 (early-preview disc size targeting and smart bitrate)

### Disc size targeting and smart bitrate

- Added `[encoding] disc_size = "bd25" | "bd50" | "bd100" | "custom"` and
  `smart_bitrate` project settings with backward-compatible legacy loading.
- Added shared smart-bitrate calculator: sums all title durations and audio
  bit budgets (including exact LPCM and conservative lossless fallbacks),
  reserves 150 MB for menus/UDF, accounts for 1.06x TS overhead, clamps video
  to 4–35 Mbps, and keeps peak audio + video under the 40 Mbps mux ceiling.
- CLI builds automatically apply the calculated bitrate, log the estimate and
  warnings, and refuse smart-mode builds that cannot fit even at 4 Mbps.
- GUI adds Disc Size selector, Smart Bitrate toggle, auto-updating Video
  Bitrate field, and live calculated-bitrate/ISO-size summary with amber/red
  warnings. Manual bitrate edits uncheck Smart Bitrate; Custom disc size is
  manual with no capacity limit.
- Rebuilt Linux AppImage and Windows portable ZIP for 0.1.2 with updated docs
  and checksums.

## 0.1.1 - 2026-12-24 (early-preview editor and menu polish)

### Editor and menu polish

- Undo/redo history with toolbar buttons and keyboard shortcuts (`Ctrl+Z`,
  `Ctrl+Y` / `Ctrl+Shift+Z`); changes are coalesced while dragging/typing.
- Autosave to the user config folder with startup crash-recovery prompt.
- Recent-projects menu persisted between sessions.
- Keyboard scene nudging with `Alt+Left`/`Alt+Right` (±1s, Shift for ±0.1s).
- Interactive menu layout editor: drag Play/Scenes/Titles buttons and the
  Scenes Back button on the preview; positions stored under `[menu.layout]`.
- Preview/layout refresh improvements and clearer autosave status.
- Rebuilt Linux AppImage and Windows portable ZIP with updated docs and checksums.

## 0.1.0 - 2026-12-24 (initial early-preview baseline)

Initial baseline of LaserLab (formerly developed under the working name
"Blu-ray Studio").

### Authoring pipeline

- HDMV-only Blu-ray authoring in Rust (no Java/BD-J backend).
- 1080p and 720p H.264 output at 23.976, 24, 25, and 29.97 fps.
- Title transport streams muxed by tsMuxeR after FFmpeg produces raw elementary
  streams; compliant `0x1001` PCR, HDMV PMT descriptors, and `0xFD` primary-audio
  PES framing for AC-3, E-AC-3, DTS/DTS-HD, TrueHD/Atmos, and LPCM.
- Rust-authored `index.bdmv`, `MovieObject.bdmv`, MPLS playlists, HDMV IG menus,
  CLPI clip info, and native UDF 2.50 ISO writer.
- Staged output with atomic swap so failed/cancelled rebuilds preserve the
  previous working disc.

### Titles, audio, and subtitles

- Multiple titles (up to 9) with automatic title-list menu when more than one
  title is present.
- Multiple audio tracks (up to 8 per title): passthrough copy, forced copy, or
  conversion to AC-3, E-AC-3, DTS, or lossless LPCM; multichannel fallbacks.
- TrueHD/Atmos passthrough paired with a generated AC-3 compatibility core.
- PGS `.sup` subtitle import and SRT-to-PGS subtitle authoring (up to 8 tracks
  per title), with bundled DejaVu Sans rendering, safe-area wrapping, multi-line
  cues, outlines, positioning, margins, and colors.
- Cached title encodes and generated subtitle streams under `.out-cache/`.

### Menus and scene editing

- Six menu templates: Classic, Minimal, Cinema, Noir, Ocean, and Forest.
- Menu styling overrides: accent color, heading color, background dimming,
  heading scale, and button corner radius.
- Responsive heading/button fitting so long titles remain legible without
  overlapping subtitles or being clipped.
- Scene menu with thumbnails, background picture, and optional background music.
- Visual scene/timeline editor with draggable markers, cached thumbnails,
  ±1s nudges, add/remove/sort times, auto chapters, and inline validation.

### GUI, CLI, and packaging

- Desktop editor with project open/save, native pickers, source probing,
  validation summaries, previews, live build log, progress, and cancellation.
- CLI with `init`, `build`, `info`, `check`, `diagnostic`, and `gui` commands.
- Portable Windows ZIP with bundled FFmpeg 9.1 and tsMuxeR 2.7.0, MIT/FFmpeg/
  tsMuxeR/DejaVu license files, and checksum manifest.
- Portable Linux x86_64 AppImage with bundled static FFmpeg/FFprobe (GPL build N-130659-g2e805fa820) and
  tsMuxeR 2.7.0, CLI/GUI launcher, licenses, and checksums.
- Windows GUI subsystem build with icon/version resources.

### Validation status

- Hardware-validated: original HDMV menu/Play/Scenes pipeline on Samsung
  BD-J6300, Samsung UBD-KM85C, Sony BDP-BX37, and Panasonic DP-UB420; full-length
  movie with DTS-HD MA passthrough.
- Software-validated but pending hardware confirmation: SRT→PGS subtitles, new
  menu templates/branding, TrueHD/Atmos, E-AC-3, DTS-HD HR, and multichannel
  LPCM.

See `FEATURE_MAP.md` for implemented, pending, and planned functionality.
