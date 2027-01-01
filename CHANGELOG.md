# Changelog

All notable changes to LaserLab are documented here. The project is in an early
preview stage (0.7.1) and is published on GitHub as an early preview.

## Release codenames

| Version | Codename | Milestone | Status |
| --- | --- | --- | --- |
| 0.1.0–0.2.0 | Foundations | HDMV pipeline, Smart Bitrate, audio/subtitles, TV Series mode and `GPR0` Play All navigation | Shipped |
| 0.3.0 | "Twilight" | Studio workstation UI with live previews, scene timeline, tabbed inspector, and clickable codename pill | Shipped |
| 0.4.0–0.4.3 | "Rarity" | Interactive Audio & Subtitles Setup menu (`SetStream`), background framing, Special Features menu, Release Codenames modal, hardware-validated Setup/DTS/PGS fixes, v0.4.2 reliability hardening, and v0.4.3 inspector/build/ISO/output safety fixes | Shipped |
| 0.5.0–0.5.5 | "Rainbow" | GPU hardware H.264 Blu-ray encoding (NVENC/VA-API/QSV) with strict compliance flags, x264 fallback, background hardware detection, smart 1080p filter bypass, DPB/ref validation, TV-range BT.709 normalization, deterministic cancellation/clean shutdown, v0.5.2 Windows zero-argument GUI startup/tool resolution/startup error dialogs + polish, v0.5.3 E-AC-3 compatibility guard, v0.5.4 coreless E-AC-3 policy (dual AC-3 fallback + untouched E-AC-3, keep-only, or AC-3 transcode), and v0.5.5 hardware/burning validation docs (Samsung/Panasonic policy pass; ImgBurn + K3b) | Shipped |
| 0.6.0–0.6.1 | "Pinkie Pie" | Version 0.6.0 release identity, embedded chapter import, editable scene titles, paginated Scenes menus, optional in-movie IG pop-up menu, and Pop-Up Menu diagnostic preset; v0.6.1 scene-card polish, embedded subtitle import, and preloaded-pop-up fixes (hardware-validated on all four players) | Shipped |
| 0.7.0–0.7.1 | "Applejack" | Applejack identity/quotes and amber/gold accents; multi-disc TV season splitter with `Disc_N` projects/outputs and summary modal; reusable project presets (built-ins + user TOML presets); pre-burn free-space preflight; completion-aware Open Output Folder action; v0.7.1 per-disc summary cards and earlier-disc-first tie-break (automated tests only; no new hardware validation claimed) | Current |
| 0.8.0 | "Fluttershy" | Planned release on the road to 1.0.0 | Planned |
| 0.9.0 | "Spike" | Planned release on the road to 1.0.0 | Planned |
| 1.0.0 | "Trixie" | Planned first stable release — finale of the My Little Pony hero codename roadmap | Planned |
| 1.1.0 | "Sunset Shimmer" | Planned post-1.0 refinement release | Planned |
| 2.0.0 | "Starlight" | Planned 4K UHD Blu-ray support (HEVC/HDR/next-generation audio); starts the 2.x villain codename arc | Planned |

## 0.7.1 - 2027-01-01 — LaserLab v0.7.1 "Applejack" (split summary & partition polish)

LaserLab 0.7.1 is a focused validation follow-up to v0.7.0 under the same
**Applejack** codename (0.7.0–0.7.1). It fixes the two UI/partitioning polish
issues found during the first live GUI validation pass; the v0.7.0 feature set,
project format, and audio/disc-authoring invariants are unchanged.

### Season split summary polish

- Replaced the cramped six-column split summary table with one scrollable card
  per disc.
- Each disc card shows runtime, Smart Bitrate, and estimated ISO/usable capacity
  as badges, followed by a wrapped episode list and separate Project, Output,
  and ISO path lines. Long seasons scroll cleanly inside the modal.

### Balanced partition tie-break

- Added episode count on the most recent disc as the final tie-break in the
  multi-disc partitioner, after disc count, weakest-disc bitrate, and
  highest-disc bitrate.
- Equally optimal plans now fill earlier discs first. The live 3 × 78-minute
  BD-25 validation case now produces `Disc 1 = E1 + E2` (18.9 Mbps, 2:36:00)
  and `Disc 2 = E3` (35.0 Mbps, 1:18:00) instead of leaving two episodes on
  the final disc.
- Added a regression test for the equal-quality earlier-disc-first tie-break.

### Release bookkeeping

- Bumped the crate to `0.7.1` while keeping `RELEASE_CODENAME = "Applejack"`;
  `RELEASE_TIMELINE` now lists `0.7.0–0.7.1 "Applejack"` as current, and
  `laserlab --version` prints `LaserLab v0.7.1 "Applejack"`.
- Updated README, FEATURE_MAP, CHANGELOG, and packaging READMEs for v0.7.1.
- Validation: `cargo fmt`, 221 Rust tests (216 library + 5 CLI), and
  `./scripts/release-check.sh` (all eight smoke scripts) pass. v0.7.0–0.7.1
  new workflows remain automated-test/GUI-wiring validated only; no new
  physical-player or hardware-validation claims are made.

## 0.7.0 - 2026-12-31 — LaserLab v0.7.0 "Applejack" (multi-disc seasons, presets, preflight & output access)

### Release identity and theme

- Bumped the crate to `0.7.0`, set `RELEASE_CODENAME = "Applejack"`, and
  replaced the easter eggs with the six Applejack quotes.
- Updated `RELEASE_TIMELINE` with `0.6.0–0.6.1 "Pinkie Pie"` as shipped,
  `0.7.0 "Applejack"` as current, and planned `0.8.0 "Fluttershy"`,
  `0.9.0 "Spike"`, `1.0.0 "Trixie"`, `1.1.0 "Sunset Shimmer"`, and
  `2.0.0 "Starlight"`.
- Added `APPLEJACK_AMBER` (#F59E0B) / `APPLEJACK_GOLD` (#FBBF24) accents and a
  `Tone::Applejack` pill/badge style for the toolbar version pill, Release
  Codenames modal, and Current timeline row.

### Multi-disc TV season splitter

- Added `total_discs` to `[series]` (optional, validated against `disc_number`)
  and "Disc X of Y" series subtitles, with inspector controls for disc/total.
- Added `src/splitter.rs`: naturally orders episodes, checks every disc at a
  **14 Mbps 1080p / 8 Mbps 720p** Smart Bitrate floor against BD-25/BD-50
  capacity and the 40 Mbps mux limit, and partitions contiguous episodes with
  dynamic programming (fewest discs, then highest weakest-disc bitrate).
- Special features stay on the final disc and are included in its feasibility
  check. Oversized single episodes and infeasible special-feature loads report
  specific errors; a season that fits on one disc shows a no-split summary.
- **Split Season Across Discs…** in the Series inspector writes
  `<series>_disc1.toml`, `<series>_disc2.toml`, … next to the saved project.
  Each disc project sets `disc_number`/`total_discs`, enables Smart Bitrate,
  uses `<output>/Disc_1`, `<output>/Disc_2`, … and preserves season-wide
  episode numbers; the source project is unchanged.
- Added a summary modal with episodes, runtime, projected Smart Bitrate,
  estimated ISO/budget, project file, and output/ISO paths for each disc.
  Splitting prepares projects only; it does not auto-encode them.

### Reusable project presets

- Added `src/presets.rs` and a shared `util::config_dir()`. User presets are
  atomic TOML files under `<config>/presets/` (`~/.config/laserlab/presets/`
  on Linux, `%APPDATA%\LaserLab\presets\` on Windows, Application Support on
  macOS). Malformed files are skipped with a warning; built-in names are
  reserved.
- Presets capture BD-25/BD-50 disc size, encoder mode, Smart Bitrate, menu
  template plus theme overrides (accent/heading colors, background dim,
  heading scale, button radius), and the project-wide pop-up menu default.
  Media paths, titles, branding, menu media/layout, output path, disc mode,
  and per-title pop-up overrides are preserved when applying a preset.
- Built-ins: **Single Movie BD-25**, **Double Feature BD-25**, and
  **TV Season Box Set**.
- Toolbar **Presets** menu and **Encode & Output → Project Presets** card
  expose apply/save, with a naming modal and overwrite confirmation; user
  presets can be deleted from the inspector card.

### Free-space preflight

- Added `src/space.rs`, estimating encoded-title cache + `.work` allowance
  (256 MiB) + BDMV output + optional ISO against available bytes on the output
  volume (using `libc::statvfs` on Unix and `GetDiskFreeSpaceExW` on Windows,
  resolving the nearest existing ancestor when the output folder does not
  exist yet).
- Builds are **blocked** when the requirement exceeds free space and **warn**
  when less than 1 GiB would remain; unavailable probes warn rather than
  block. Messages show the cache/work/output/ISO breakdown and recovery
  options.
- The authoritative check runs in `build()` after probing/bitrate selection
  and before `prepare_output` clears or creates any folder; the GUI also runs
  a quick preflight before spawning the worker (block dialog or Yes/No
  warning confirmation).

### Open Output Folder after builds

- The dock button is now completion-aware: it is disabled with "Available
  after a build finishes" until a build succeeds, then opens the folder
  containing the finished `.iso` (selecting the ISO on Windows/macOS where
  supported, or opening the parent folder on Linux) or the BDMV output folder
  for BDMV-only builds. Launch failures are surfaced in status/log.

### Tests, docs, and validation status

- Added unit tests for Applejack metadata/quotes/timeline/theme, episode
  ordering and multi-disc partitioning/quality floors/special features/no-split/
  oversized-episode errors, generated project metadata/output paths and
  round-trips, preset capture/apply isolation/built-ins/save-load/delete/
  malformed files, free-space arithmetic and OK/warn/block boundaries, and
  dock output-target selection.
- Updated README, FEATURE_MAP, CHANGELOG, and packaging READMEs for v0.7.0.
- **Validation status:** v0.7.0 features are covered by automated tests and
  GUI wiring only; no physical player or disc-burning validation is claimed
  for the new multi-disc, preset, preflight, or dock workflows. Existing
  hardware-validated disc/audio paths and audio invariants (no DTS encoding,
  DTS/DTS-HD/MA passthrough only, E-AC-3 encoding rejected, coreless E-AC-3
  policy schema unchanged) remain intact.

## 0.6.1 - 2026-12-31 — LaserLab v0.6.1 "Pinkie Pie" (Scenes UI polish, embedded subtitle import & pop-up fixes)

### Scenes & Timeline scene cards

- Widened scene cards from 176 px to 244 px and stacked the card controls:
  the thumbnail sits above a timestamp row (`DragValue`, `-1s`, `+1s`, and
  delete), followed by a dedicated full-width editable scene-title `TextEdit`
  with the `Scene N` hint. Long chapter names are no longer squeezed beside
  the timestamp.
- Increased the scene strip height and reserved `MIN_HEIGHT = 330` for the
  timeline deck so the stacked cards, borders, and horizontal scrollbar fit
  comfortably without clipping.
- Tightened the `Import Chapters (N)`, `+ Add Scene`, `Auto Chapters`, and
  `Sort` header buttons (compact 22 px toolbar buttons, tighter padding and
  4 px spacing) with a small right inset so `Sort` stays clear of the panel
  border at 1920×1080.

### Embedded subtitle import

- `media::probe()` now probes embedded subtitle streams with `ffprobe
  -select_streams s` and exposes `MediaInfo.subtitle_streams` (stream index,
  codec, language, title), with normalization of common two/three-letter
  language tags.
- Added embedded-subtitle rows to the Audio & Subtitles inspector with
  codec/language/label badges and an **Import** action. PGS streams extract to
  `.sup`; text streams (SubRip/ASS/SSA/WebVTT/mov_text/etc.) convert to `.srt`
  with bundled FFmpeg. Unsupported bitmap codecs show as Unsupported.
- Extracted files are written to the project's `subtitles/` folder with
  sanitized, unique `<video>.<lang>.s<index>.<ext>` names; the new
  `SubtitleTrackConfig.label` field is prefilled from the source stream title
  alongside the normalized language, shown/editable in the inspector, and
  included in Setup menu subtitle labels when present.
- Added tests for subtitle stream JSON parsing/language normalization, safe
  unique extraction paths, and real FFmpeg text-subtitle extraction.

### Pop-Up menu hardware-test fixes (folded into v0.6.1)

- Reworked the in-movie pop-up from a multiplexed always-on IG stream inside
  the movie `.m2ts` into a **preloaded IG sub-path**: a standalone IG-only clip
  (`application_type = 5`) with PAT/PMT/SIT/PCR, IG PES packets padded to
  6,144-byte preload blocks, and a CLPI containing an IG EP_map
  (`EP_stream_type = 7`). Playlists now emit `SubPath_type = 3` with one
  SubPlayItem (`connection_condition = 1`) and a `STN_table` IG entry of
  stream-entry type 2 (`subpath_id=0`, `subclip_id=0`, PID `0x1400`); the movie
  clip stays unmodified. The IG interactive composition uses
  `stream_model = 1` + `ui_model = 1` (`0xC0`, pop-up UI, preloaded model) and
  omits the two multiplexed timeouts.
- **Resume** now executes `SETSYSTEM PopUpMenuOff` (`0x11 0x00 0x00 0x07`)
  instead of `Resume` (which only resumes a suspended MovieObject and left the
  popup visible). **Main Menu** runs `PopUpMenuOff` before `JumpTitle 0`.
- **Next Chapter** reads PSR5 (1-based current chapter, equal to the 0-based
  index of the next entry mark) into GPR23 and calls `LinkMK` only when
  `PSR5 < mark_count`, preventing the previous off-by-one jump and the
  end-of-track failure on the last chapter.
- **Audio/Subtitles** cycles now read the live PSR1/PSR2 state and apply
  changes through the correct packed-GPR non-immediate `SetStream` operand
  (audio-enable bit 31, audio-stream GPR in bits 27..16, PG-enable bit 15,
  display flag bit 14, PG-stream GPR in bits 11..0). Audio preserves the
  current subtitle stream/display flag; Subtitles preserves the current audio
  stream. The previous GPR-as-raw-bitfield encoding was ignored or turned
  subtitles off on players.
- Added a last-chapter no-op guard and HDMV VM simulation tests for audio,
  subtitle, next-chapter, and Resume command sequences; fixed ODS
  fragmentation headers and added preloaded sub-clip TS/CLPI/MPLS tests.
- Added `scripts/smoke-popup.sh` (wired into `scripts/release-check.sh`) to
  build the `--popup-diagnostic` preset and assert the preloaded IG sub-clip,
  CLPI EP_map, MPLS SubPath/STN type-2 registration, unchanged movie stream
  table, and optional libbluray/hdmv-menus output.
- Local libbluray playback verification passes for popup visibility
  (hidden until POPUP, visible on POPUP), Resume/Main Menu close, Next Chapter
  seek, Audio 1→2→1, and Subtitles Off→1→2→Off.
- **Hardware validation passed on all four players** (Samsung UBD-KM85C,
  Panasonic DP-UB420, Sony BDP-BX37, Samsung BD-J6300) with the corrected
  preloaded IG sub-path BD-RE diagnostic disc: POP-UP MENU opens the bar,
  Resume closes it, Next Chapter advances and no-ops safely on the last
  chapter, Audio cycles 1→2→1 preserving subtitles, Subtitles cycle
  Off→English→Spanish→Off preserving audio, and Main Menu returns cleanly.

### Hardware validation

- **Both v0.6.1 BD-RE diagnostic discs passed on all four players** — Samsung
  UBD-KM85C, Panasonic DP-UB420, Sony BDP-BX37, and Samsung BD-J6300 — after
  K3b burns with full-image readback SHA-256 matches:
  - **Disc 1 (Pop-Up Menu diagnostic, corrected preloaded IG sub-path):**
    popup stays hidden until POP-UP MENU, opens on POP-UP, Resume closes the
    overlay, Next Chapter advances and safely no-ops on the last chapter,
    Audio cycles 1→2→1 preserving subtitles, Subtitles cycle
    Off→English→Spanish→Off preserving audio, and Main Menu returns cleanly.
  - **Disc 2 (Scenes pagination, custom titles & embedded subtitles):**
    page 1 9-button layout including the long `Intermission Featurette` label,
    page 2 `Bonus`/`End`, Prev/Next/Back navigation, all 11 scene jumps and
    returns, Setup `Off` + `Full SDH`/`Forced` labels, English/Spanish
    captions and Off, with audio preserved.
- **GUI-only embedded import check passed locally:**
  `projects/import-ui/project.toml` showed 12 embedded chapters; **Import
  Chapters (12)** created 11 titled scenes (`Setup` → `End`); **Embedded
  Subtitles in Source (2)** imported `eng`/`Full SDH` and `spa`/`Forced` to
  `subtitles/chapter-subtitle-test.eng.s2.srt` and `.spa.s3.srt` and added
  them as SRT→PGS tracks; saving persisted chapters, scene titles, languages,
  and labels.

### Version and docs

- Bumped crate version to `0.6.1`, keeping `RELEASE_CODENAME = "Pinkie Pie"`.
- Updated `RELEASE_TIMELINE` to show `0.6.0–0.6.1` for Pinkie Pie, with
  `README.md`, `FEATURE_MAP.md`, and packaging READMEs updated for the
  v0.6.1 Scenes & Timeline polish.
- Verified locally with `cargo fmt --check`, `cargo test` (200 tests: 195
  library + 5 CLI), and `./scripts/release-check.sh` (all eight smoke scripts,
  including the new `smoke-popup.sh`); `laserlab --version` reports
  `LaserLab v0.6.1 "Pinkie Pie"`.
- v0.6.1 release notes and validation status updated across `README.md`,
  `FEATURE_MAP.md`, and packaging READMEs; changes committed, tagged, packaged,
  pushed, and published as GitHub release `v0.6.1`.

## 0.6.0 - 2026-12-30 — LaserLab v0.6.0 "Pinkie Pie" (chapters, scenes, pop-up menu & identity)

### Version, codename, and quotes

- Bumped the crate version to `0.6.0` and set
  `RELEASE_CODENAME = "Pinkie Pie"` while keeping `1.0.0 "Trixie"` and
  `2.0.0 "Starlight"` planned.
- Replaced the version-pill easter eggs with 8 Pinkie Pie studio quotes about
  chapter markers, pop-up menus, UDF 2.50 compliance, muxing, buffer underruns,
  Samsung player menus, PGS subtitles, and the Trixie/Starlight roadmap.

### Embedded MKV/MP4 chapter import and scene titles

- `media::probe()` now runs `ffprobe -show_chapters` and parses embedded
  `start_time` values and `tags.title` names into `MediaInfo.chapters`.
- Added **Import Chapters (N)** to the Scenes & Timeline toolbar and the
  Title / Episode inspector. Imported chapters are clamped inside the title's
  valid scene window, sorted, deduplicated at the 0.25 s minimum gap, and
  converted to scene entries; existing scenes prompt for Replace or Merge.
- Added backward-compatible `scene_titles` storage aligned with `chapters`
  (sorting/deduplication keeps titles paired). Every scene card has an
  editable title field; blank entries display `Scene N`, embedded chapter
  names are prefilled when real (generic `Chapter N` labels are treated as
  untitled), and Scenes menu buttons render the effective title with clean
  ellipsis fitting.

### Paginated Scenes menus

- Scene limits increased to 99 per title (`SCENES_PER_PAGE = 9`), with movie
  and series Scenes menus generating clean 9-button pages plus centered
  Prev Page / Next Page / Back navigation when more than 9 scenes exist.
- Extra page playlists are appended after legacy allocations so existing
  playlist/title numbers remain stable; all chapter points remain in the
  `.mpls` mark list and work with the existing keyframe-snapping playback
  helpers. Unpaginated (<=9) Scenes menus keep their existing layout/nav.

### Optional in-movie pop-up menu (HDMV IG)

- Added `[menu] popup_menu` (default `false`, omitted when saving) and optional
  per-title `popup_menu` overrides, with toggles in Menu & Branding and
  Title / Episode. Existing validated discs are unchanged while off.
- Added `src/popup.rs`: generates a lightweight template-styled IG bottom bar
  with **Resume** (`Resume`), **Next Chapter** (`PSR5+1` → `LinkMK` via GPR23),
  **Audio** (GPR20 cycle `1→…→N→1`), **Subtitles** (GPR21 bitfield cycle
  `Off→1→…→N→Off`), and **Main Menu** (`JumpTitle 0`) using HDMV
  `SetStream` + GPR commands (with temp GPR24 chains to avoid cascade during a
  single click).
- Added M2TS private-stream injection (`inject_ig_stream`) for PID `0x1400`
  (stream type `0x91`): patches every PMT to add the IG ES entry, packetizes
  each IG segment into a PES/TS sequence at the movie start PTS, and copies
  the cached movie into BDMV before injection. Playlists set `PlayItem.ig`,
  CLPI includes the IG stream entry, and `.mpls` registers IG in `STN_table`;
  clips are rescanned after injection so EP-map offsets stay correct.
- Added `laserlab init --popup-diagnostic <dir>` and
  `write_popup_diagnostic_project()`: generates a two-audio-track,
  two-subtitle-track (English/Spanish), titled-scene diagnostic project and
  media for BD-RE pop-up menu testing.
- Pop-up menu playback and command behavior were software-verified at v0.6.0
  release; the initial player failures were fixed in v0.6.1, whose corrected
  preloaded IG sub-path diagnostic disc passed on all four reference players.

### Tests and verification

- Added unit tests for ffprobe chapter JSON parsing, embedded chapter import
  clamping/titles/merging, scene-title sorting/alignment, scene pagination ID
  allocation and pop-up overrides, pop-up IG segment generation and HDMV
  command bytecode, MPLS/CLPI IG registration, and PMT/IG stream injection.
- Updated test suite: 193 tests (188 library + 5 CLI).
- `cargo fmt --check`, `cargo test --release`, and `./scripts/release-check.sh`
  (all seven smoke scripts) pass. A Pop-Up Menu diagnostic project was also
  generated with `laserlab init --popup-diagnostic` and built to ISO locally;
  real-player validation remains pending.

### Theme accents and timeline

- Added `PINKIE_PIE_PINK` (`#F472B6`) and `PINKIE_PIE_MAGENTA` (`#EC4899`)
  party pink accents alongside the cobalt/cyan studio palette, and applied them
  to the version pill and Current timeline badge.
- Updated `RELEASE_TIMELINE` to mark `0.6.0 "Pinkie Pie"` as Current alongside
  shipped `0.5.0–0.5.5 "Rainbow"`, `0.4.0–0.4.3 "Rarity"`, `0.3.0 "Twilight"`,
  and planned `1.0.0 "Trixie"` / `2.0.0 "Starlight"` (including the 2.x villain
  codename arc).
- Updated README, FEATURE_MAP, and packaging READMEs for the new version and
  release identity.

## 0.5.5 - 2026-12-30 — LaserLab v0.5.5 "Rainbow" (hardware & burning validation)

### Coreless E-AC-3 policy hardware validation

- The v0.5.4 diagnostic disc (`LaserLab-v0.5.4-DIAG-CorelessEAC3-Policy-720p.iso`,
  4 converted/untouched streams from a coreless DD+ Atmos source) passed as
  expected on both target players:
  - **Samsung UBD-KM85C:** Track 1 (`dual_ac3_fallback` generated AC-3 5.1
    Compat, default) and Track 3 (`transcode_ac3` AC-3 5.1 Compat) play;
    Track 2 (`dual_ac3_fallback` untouched original E-AC-3) and Track 4
    (`keep_eac3_only` untouched E-AC-3) are silent as designed for a strict
    player. The Setup page showed all four expanded labels and selections
    re-entered Setup.
  - **Panasonic DP-UB420:** all four tracks play, including the preserved
    untouched E-AC-3 Tracks 2 and 4.
- This confirms the v0.5.4 probing, dual-fallback expansion/order, untouched
  E-AC-3 preservation for tolerant players, `transcode_ac3`, `keep_eac3_only`,
  expanded Setup labels/`SetStream`/placeholder behavior on real hardware.

### Burning-tool validation

- **ImgBurn (Windows):** used for all earlier LaserLab hardware validation
  test-disc burns (through v0.5.2 Discs 1–3 and the prior policy-test burns).
- **K3b (Linux):** burned `Videos.iso` (24 GB) and the v0.5.4 policy test ISO
  on the same **HL-DT-ST BD-RE WH16NS40** burner. The v0.5.4 BD-RE burn at 2x
  used K3b with Verify written data enabled, reported Success, produced a
  finalized readable Blu-ray (`bd_info` valid), and a full 56,360,960-byte
  readback matched the ISO SHA-256 exactly
  (`7e0ffae8f846e42eade04ec2c16ead96653def5795ad8f5620d2bdff896e5c1e`).
- Documented ImgBurn as the tested Windows burning option and K3b as the
  tested Linux burning option; direct CLI `growisofs` was observed to fall
  back to ~0.3x on the same setup, so K3b is recommended on Linux.

### Additional Track A validation (documentation update)

- Finalized documentation for the remaining v0.5.5 Track A hardware checks
  without bumping the version or rebuilding packages:
  - **VA-API 1080p disc** (`LaserLab-v0.5.5-DIAG-VAAPI-1080p.iso`) passed on
    all four players: Samsung UBD-KM85C, Panasonic DP-UB420, Sony BDP-BX37,
    and Samsung BD-J6300. Build confirmed `h264_vaapi` with no x264 fallback;
    TV-range bypass and full-range 10-bit → TV BT.709 normalization had
    correct color/contrast.
  - **Forest template stress disc**
    (`LaserLab-v0.5.5-DIAG-Forest-1080p.iso`) passed on all four players:
    5-button Forest Main Menu reflow/D-pad reachability, Title List extras,
    Scenes with bottom-right Back, Special Features bonus-clip return routing,
    Setup page with two audio options, and all three clips with audio.
  - **Samsung BD-J6300:** v0.5.2 Discs 1–3 confirmed passing with the same
    results as UBD-KM85C; the v0.5.4 coreless policy disc remains pending on
    BD-J6300.
  - **K3b burning:** the VA-API and Forest ISO burns on the same HL-DT-ST
    BD-RE WH16NS40 reported Success and independent full-image SHA-256
    readback matched each ISO (Forest 45,416,448 bytes; VA-API 28,246,016
    bytes).
  - Updated README, FEATURE_MAP, packaging READMEs, and local Track A test
    sheets. `minimal`/`ocean` templates and non-classic Series layouts are
    explicitly deferred until after 0.6.0 features, before v1.0.0.

### Documentation and version

- Initial v0.5.5 documentation update marked coreless E-AC-3 policies
  hardware-validated, added ImgBurn/K3b burning compatibility, and listed the
  then-remaining pending items (Samsung BD-J6300, QSV/VA-API playback,
  `minimal`/`ocean`/`forest` templates, compliant core+extension DD+ source);
  the final Track A results are recorded in the documentation-update section
  above.
- Updated the local `dist/hardware-v054-eac3` test sheet with the pass results.
- Bumped version to `0.5.5` while keeping `RELEASE_CODENAME = "Rainbow"`
  (`RELEASE_TIMELINE` shows `0.5.0–0.5.5` `"Rainbow"`). No functional code
  changes beyond the version bump and validation tests.

## 0.5.4 - 2026-12-30 — LaserLab v0.5.4 "Rainbow" (coreless E-AC-3 policy)

### Coreless E-AC-3 compatibility policy

- Replaced the v0.5.3 coreless-E-AC-3 conversion-only behavior with a
  per-track `coreless_eac3_policy` for E-AC-3 sources whose probe reports
  `core 0Kbps` (no embedded AC-3 core). Existing `.toml` files load unchanged
  and default to the omitted `dual_ac3_fallback` policy:
  - **`dual_ac3_fallback` (default, omitted when saving):** generate an AC-3
    compatibility track as **Track 1 (`0x81`)** and keep the untouched
    original E-AC-3 stream as **Track 2 (`0x84`)**. Strict players such as
    Samsung UBD-KM85C get working audio by default, while tolerant players
    such as Panasonic DP-UB420 can still select the original E-AC-3.
  - **`keep_eac3_only`:** pass through only the untouched coreless E-AC-3;
    build log, UI badge, and inspector warn that strict players may output
    silence.
  - **`transcode_ac3`:** transcode the coreless E-AC-3 into a single AC-3
    compatibility stream (original E-AC-3 is not authored).
- Compliant Blu-ray DD+ (`core > 0Kbps`) always passes through untouched as a
  single stream regardless of policy.
- `mode = "copy"` + `transcode_ac3` is rejected as contradictory; Copy with
  `dual_ac3_fallback` or `keep_eac3_only` is allowed. E-AC-3 encoding remains
  rejected because FFmpeg cannot produce BD-compliant DD+ with a core.

### Probing, build pipeline, and metadata

- Audio probing now invokes the bundled `tsMuxeR` stream listing (no output
  path) and parses `Stream type: E-AC3 (DD+)` / `Stream info: ... (core N
  Kbps)` blocks. `AudioStreamInfo` stores `eac3_core_kbps: Option<u32>` and
  `has_ac3_core: bool`; `core 0Kbps` or a missing core token is treated as
  coreless. The existing raw-frame scan remains a fallback when tsMuxeR
  probing fails or E-AC-3 track counts do not line up.
- Resolved audio rules now expand to one or more Blu-ray streams. Generated
  AC-3 compatibility tracks use 5.1/640 kbps for >2 channel sources,
  2.0/384 kbps for stereo, and 1.0/192 kbps for mono (`-c:a ac3 -ar 48000 -ac
  6/2/1 -b:a ...` via FFmpeg); the original E-AC-3 is copied untouched.
- Audio `.meta` lines now include `lang=<code>`; the resolved stream order
  places generated AC-3 first (`0x81`) and untouched E-AC-3 second (`0x84`)
  with matching language tags. CLPI/MPLS attributes follow the expanded
  stream list.
- Titles expanding beyond the 8-audio-stream Blu-ray limit are rejected with
  actionable guidance.

### Setup menu, bitrate, cache, and GUI

- Setup menu (`Audio & Subtitles`) uses expanded stream counts and resolved
  labels such as `English — AC-3 5.1 (Compat)` and `English — E-AC-3 5.1`.
  `SetStream` indices 1..N and the Setup menu clip's silent AC-3 placeholder
  streams match the expanded stream list; auto Setup activates when a single
  coreless rule expands to two streams. Movie and Series previews use
  probe-aware options.
- Smart Bitrate/ISO estimation adds the generated AC-3 companion bitrate on
  top of the E-AC-3 bitrate in dual-fallback mode (e.g. 5.1 640k E-AC-3 +
  640k AC-3 = 1.28 Mbps; stereo 384k companion; mono 192k), while
  keep-only/transcode-only count one stream. Cache keys include the per-stream
  coreless policy and `CACHE_VERSION` is bumped to 18.
- The Audio & Subtitles inspector shows a `Coreless E-AC-3 detected (core
  0Kbps)` status and strict-player warning for coreless E-AC-3 sources, plus
  a `Coreless E-AC-3` dropdown with `Auto Fallback (AC-3 + E-AC-3)`,
  `Keep E-AC-3 Only`, and `AC-3 Only` labels. Compliant DD+ shows a pass-through
  status and hides the selector. Badges show expanded/dual labels and
  warning-tone `Keep E-AC-3 Only`.

### Tests, docs, and version

- Updated `smoke-audio.sh` to verify dual-fallback ordering (`0x81` AC-3 then
  `0x84` E-AC-3), `lang=` language descriptors, 5.1/640k mapping, untouched
  E-AC-3 bit-exact copy, keep-only/transcode-only builds, and Copy +
  `transcode_ac3` rejection.
- `cargo test` passes (180 tests: 176 library + 4 CLI), plus formatting,
  release-check, Windows cross-check, and packaged Windows Wine smoke.
- Updated README, FEATURE_MAP, and packaging READMEs for the new policy and
  `coreless_eac3_policy` TOML key; stayed on `RELEASE_CODENAME = "Rainbow"`
  (`0.5.0–0.5.4`). Bumped version to `0.5.4`.

## 0.5.3 - 2026-12-29 — LaserLab v0.5.3 "Rainbow" (E-AC-3 compatibility guard)

### Hardware finding that prompted the fix

- The v0.5.2 three-disc hardware kit was tested on physical players. Disc 1
  (NVENC 1080p) and Disc 2 (matching x264 control) passed on Samsung
  UBD-KM85C, Sony BDP-BX37, and Panasonic DP-UB420; Samsung BD-J6300 remains
  pending. These discs covered NVENC/x264 playback, TV-range `yuv420p` filter
  bypass, full-range 10-bit → TV BT.709 normalization, `noir`
  template/branding, and two-title Title List/Scenes navigation.
- On Disc 3, **Tracks 2 and 3 (both pure/coreless E-AC-3) played silently on
  Samsung UBD-KM85C** — through the ONN soundbar, through the Onkyo TX-RN555,
  and (for Track 2) direct to TV in both Bitstream and PCM modes. Panasonic
  DP-UB420 → Onkyo tolerated and played them; Sony BDP-BX37 was not a DD+
  path because its AVR lacks DD+ support. Every other Disc 3 audio track
  (AC-3, TrueHD/Atmos + generated AC-3 core, TrueHD, 5.1 24-bit LPCM,
  DTS-HD HR + DTS core) and the 720p authored subtitles/menus worked on the
  Samsung.
- Audit of Disc 3 and fresh tsMuxeR 2.6.16 vs bundled 2.7.0 muxes found the
  E-AC-3 payload, PES framing, PMT descriptors, and CLPI metadata intact and
  identical in both versions, but both E-AC-3 tracks had **no AC-3 core**
  (`core 0Kbps`). Standard Blu-ray Dolby Digital Plus is an AC-3 core plus
  E-AC-3 extension; pure/coreless E-AC-3 (FFmpeg E-AC-3 encodes and
  streaming/MKV DD+ Atmos) is not Blu-ray-compliant and some players,
  including the Samsung UBD-KM85C, output silence for it. Panasonic's
  tolerance of coreless DD+ masked the issue during the kit build.
- The rest of Disc 3 validated TrueHD/Atmos + generated AC-3 core, TrueHD,
  DTS-HD HR 96 kHz (with DTS core fallback on Sony), multichannel 24-bit
  LPCM, 720p authored SRT→PGS, and the `cinema` template/Setup on available
  players.

### E-AC-3 compatibility guard

- `probe()` now inspects E-AC-3 streams for interleaved AC-3 core frames and
  records `eac3_has_ac3_core`. Raw streams are scanned frame-by-frame
  (E-AC-3 `bsid` 11–16 vs AC-3 `bsid` ≤ 10) from a short copy-mode sample.
- **Auto:** pure/coreless E-AC-3 is converted to AC-3 5.1 640 kbps (stereo
  sources use the normal stereo AC-3 default) with a clear Build Log warning.
  Blu-ray-compliant E-AC-3/DD+ that contains an interleaved AC-3 core is
  still copied bit-for-bit.
- **Copy:** pure/coreless E-AC-3 is rejected with an actionable error
  explaining that Copy requires Blu-ray DD+ with an embedded AC-3 core and
  pointing to Auto/Convert to AC-3. Core+extension DD+ copy remains allowed.
- **Convert:** E-AC-3 is no longer an encode target in the GUI or validation
  (`mode = "encode"` + `codec = "eac3"` is rejected), because FFmpeg's E-AC-3
  encoder cannot produce Blu-ray DD+ with an AC-3 core. Legacy
  `codec = "eac3"` entries still load for `auto`/`copy` projects, matching the
  existing DTS legacy handling. Convert now offers Auto/AC-3/LPCM.
- Updated the Audio & Subtitles inspector hint, README, FEATURE_MAP, and
  packaging READMEs. Added unit tests for core detection, Auto fallback,
  core-carrying E-AC-3 passthrough, Copy rejection, and encode rejection;
  updated `smoke-audio.sh` to assert pure E-AC-3 becomes AC-3 (PES `0x71`)
  and that Copy rejects it.

### Validation and version

- `cargo test` passes (165 tests: 161 library + 4 CLI), `cargo fmt --check`,
  `./scripts/release-check.sh`, and the Windows cross-check pass. The packaged
  Windows CLI was smoke-tested under Wine (`--version` and a pure E-AC-3
  project build that auto-converted to AC-3 5.1 640 kbps using bundled tools).
- Built a follow-up 48 MB diagnostic ISO,
  `LaserLab-v0.5.3-DIAG-EAC3Fix-AC3-720p.iso`, whose three audio tracks are
  AC-3 5.1 (Track 1 copy 448 kbps; Tracks 2–3 are 640 kbps compatibility
  conversions of the previously silent sources) for retesting on Samsung
  UBD-KM85C. The ISO lives under `dist/` (gitignored) and is not part of the
  repository.
- Bumped version to `0.5.3` while keeping `RELEASE_CODENAME = "Rainbow"`
  (`RELEASE_TIMELINE` shows `0.5.0–0.5.3` `"Rainbow"`).

## 0.5.2 - 2026-12-29 — LaserLab v0.5.2 "Rainbow" (Windows startup fix & polish)

### Windows zero-argument startup and direct project launch

- `laserlab` / `LaserLab.exe` with no arguments now launches the GUI with a
  blank studio state instead of failing clap parsing with exit code 2 or
  trying to open a non-existent `samples/demo/project.toml`.
- A direct path argument (`LaserLab.exe path/to/project.toml`, "Open with", or
  drag-and-drop) opens that project in the GUI. `laserlab gui` accepts an
  optional project path; all existing subcommands (`build`, `init`, `info`,
  `check`, `diagnostic`, `gui`) and flags keep working.
- Added CLI parsing regression tests for zero args, direct `.toml` paths,
  `gui`, and `build ... --iso`.

### Bundled tools and Windows startup diagnostics

- Bundled tool discovery checks executable-relative paths first (`tools/` and
  sibling locations next to `current_exe()`, including canonicalized exe
  parent and parent folder variants) before cwd/`PATH`, so PrismaDock/Explorer
  launches find `tools\tsmuxer.exe` and companion binaries regardless of
  working directory.
- Added a Windows startup error/panic handler: failures from
  `eframe::run_native`/`gui::run` and panics are appended to
  `%LOCALAPPDATA%\LaserLab\startup.log` and shown in a native `MessageBoxW`
  dialog via `user32.dll` instead of silently exiting.

### Polish

- **Fast x264 compliance:** fast title/menu encodes now use the `veryfast`
  preset instead of `ultrafast`, preserving High profile / Level 4.1 (which
  `ultrafast` silently downgraded to Constrained Baseline).
- **GPU re-detection:** Encode & Output gained a **Re-detect GPU** button that
  restarts the background encoder probe, refreshes detected-GPU badges, and
  updates the cached support passed into builds.
- **Stale cache cleanup:** `.movie-*.tmp` leftovers older than one hour are
  removed during cache setup without touching fresh or real cache entries.
- **Hardware diagnostics in CLI:** `laserlab info` now prints detected hardware
  encoders and the resolved `auto`/configured backend choice (with fallback
  reason when applicable).

### Version and tests

- Bumped version to `0.5.2` while keeping `RELEASE_CODENAME = "Rainbow"`
  (`RELEASE_TIMELINE` shows `0.5.0–0.5.2` `"Rainbow"`).
- `cargo test` passes (159 tests: 155 library + 4 CLI), Windows cross-check
  passes, and `./scripts/release-check.sh` passes.

## 0.5.1 - 2026-12-28 — LaserLab v0.5.1 "Rainbow" (hardware compliance & stability)

### Level 4.1 DPB enforcement

- NVENC now passes `-dpb_size 4` alongside `-level:v 4.1`, `-bf 2`,
  `-b_ref_mode disabled`, and the existing `-forced-idr 1 -no-scenecut 1`
  closed-GOP flags. Added documentation clarifying that closed GOP comes from
  forced IDR/no-scenecut/bluray-compat flags rather than `-strict_gop` (which
  only stabilizes GOP-level rate control).
- QSV now passes `-max_dec_frame_buffering 4 -refs 2` with `-level:v 4.1` and
  `-bf 2`; VA-API retains conservative `-b_depth 1 -bf 2`.
- `validate_encoded_video` now inspects `ffprobe` `refs` and `has_b_frames`
  and rejects 1080p hardware output with `refs > 4`, automatically triggering
  the existing x264 fallback instead of producing non-compliant discs.

### Color range and strict cadence gates

- `MediaInfo`/`probe` now reads `color_range`, `color_primaries`, and
  `color_space` and represents missing/invalid frame rates as unknown instead
  of guessing `23.976`.
- Every output encode signals `-color_range tv`. Full-range (`pc`/`jpeg`) and
  10-bit SDR `yuv420p10le` sources go through explicit
  `scale=in_range=full:out_range=tv:out_color_matrix=bt709` conversion plus
  BT.709 `setparams` metadata instead of being relabeled as limited range.
- Filter bypass now requires reliable matching `r_frame_rate` and
  `avg_frame_rate`; missing/0/0 rates force the full filter graph.
- GPU encoding is gated to Blu-ray-valid cadences: 1080p23.976/24 and
  720p50/59.94; other 720p/1080p cadences fall back to x264 with a log line.

### Cancellation, cache reuse, and clean shutdown

- When a GPU cache key misses, `cached_movie` also checks the equivalent x264
  cache key and reuses a valid cached x264 fallback instead of retrying the
  failing GPU every build. `CACHE_VERSION` bumped to 17.
- GUI builds pass startup-detected `HardwareSupport` through `BuildOptions`, so
  builds skip redundant 6-second hardware probe runs.
- Added tracked/cancellable child-process handling in `util.rs`
  (`run_cancellable`, `terminate_active_children`, tracked `run_ffmpeg`);
  tsMuxeR title muxing and silent-menu audio are now cancellable and killed
  cleanly on cancel/exit.
- Added `check_cancel()` immediately before muxed-title installation, cache
  renaming, and BDMV staging commits (including `build_no_menu`).
- Added `GuiApp::on_exit`/`Drop` shutdown: sets build cancellation, terminates
  active ffmpeg/tsMuxeR children, performs bounded joins on the build thread
  and probe/thumbnail workers, and signals probe workers to stop.
- Routed CLI `check()` subprocesses (`bd_info`, `hdmv-menus`) through the
  shared hidden-console runner.

### Tests and version

- Added regression tests for NVENC/QSV DPB args, 1080p `refs > 4` rejection,
  full-range `yuv420p10le` normalization and `-color_range tv`, missing
  `avg_frame_rate` forcing `Full`, hardware cadence gates, cached x264 fallback
  reuse, cancellable child termination, and cancelled mux install preserving
  existing output. `cargo test` passes (152 tests) and
  `./scripts/release-check.sh` passes.
- Bumped version to `0.5.1` while keeping `RELEASE_CODENAME = "Rainbow"`
  (`RELEASE_TIMELINE` shows `0.5.0–0.5.1` `"Rainbow"`).

## 0.5.0 - 2026-12-28 — LaserLab v0.5.0 "Rainbow" (hardware encoding & 1080p filter bypass)

### Hardware H.264 Blu-ray encoding

- Added `encoder` to `[encoding]`: `auto`, `x264` (default, best compression
  efficiency), `nvenc`, `qsv`, or `vaapi`.
- Added `src/encode.rs` with background hardware probing (`h264_nvenc`,
  `h264_qsv`, `h264_vaapi`), encoder resolution, strict Blu-ray command
  argument generation, stream validation, and graceful fallback to x264.
- GPU encodes enforce High profile / Level 4.1, 8-bit 4:2:0 output, closed GOP,
  1-second keyframe intervals (`-g 24` for 23.976/24p, `-g 30` for 29.97p,
  `-g 60` for 59.94p), forced IDR flags for chapter keyframes, VBV rate
  control capped at 35 Mbps (`-bufsize 30000k`), and BT.709 color tags.
- NVENC uses `-bluray-compat 1`, `-strict_gop 1`, `-forced-idr 1`,
  `-no-scenecut 1`, `-bf 2`, and `-b_ref_mode disabled`. QSV/VA-API use
  hardware upload/filter setup with strict IDR (`-forced-idr 1`,
  `-idr_interval 0`, `-flags +cgop`) and VBR rate control.
- `auto` picks NVENC → QSV → VA-API when available, else x264. Explicitly
  selected unavailable encoders or runtime initialization/encode failures log
  a clear warning and fall back to x264 instead of failing the build.
  Hardware output is validated before caching/muxing; menus stay x264.
- 1080p 25/29.97 fake-interlaced cadence keeps x264 for Blu-ray compliance
  until GPU interlaced output is hardware-validated.
- Added **Encode & Output → Encoder** selector with detected-GPU badges,
  selection warnings, and background startup probing; added `--encoder` to
  `build` and `diagnostic` CLI commands and `encoder` output to `laserlab info`.
- Cache version bumped to 16; encode cache keys include the resolved backend
  and filter plan. Runtime fallback commits under the actual x264 cache key.

### Smart 1080p filter bypass

- `MediaInfo` now probes `sample_aspect_ratio`, `field_order`, and
  `avg_frame_rate`.
- Exact 1920×1080, square-pixel, progressive, yuv420p sources at the target
  frame rate skip the redundant CPU `scale`/`pad`/`setsar`/`fps` filter graph
  entirely (for x264/NVENC; GPU upload filters remain where required).
- Exact 1080p `yuv420p10le` SDR sources use only the 8-bit `format=yuv420p`
  conversion path; HDR and other high-bit-depth formats remain rejected.
- Bypass is disabled for mismatched size/fps, non-square SAR, interlaced or
  unknown field order, and active source transforms.

### Version, quotes, and roadmap

- Bumped package version to `0.5.0` and `RELEASE_CODENAME = "Rainbow"`.
- Added Rainbow speed quotes (20% cooler, closed-GOP VBV at sonic speed,
  double-feature waits, and saving Trixie/Starlight for v1.0.0/v2.0.0).
- `RELEASE_TIMELINE` now shows `0.5.0 "Rainbow"` alongside shipped
  `0.4.0–0.4.3 "Rarity"`, `0.3.0 "Twilight"`, planned `1.0.0 "Trixie"`, and
  planned `2.0.0 "Starlight"` (noting the 2.x villain codename arc).

### Tests

- Added tests for 1080p filter-bypass detection, NVENC/VA-API/QSV argument
  generation (`-g`, `-maxrate`, `-bufsize 30000k`, `-level:v 4.1`,
  `-forced-idr 1`, closed-GOP/rate caps), auto/explicit/runtime fallback
  behavior, encoder-list parsing, cache-key isolation, and Rainbow timeline
  metadata. `cargo test` passes (145 tests) and `./scripts/release-check.sh`
  passes.

## 0.4.3 - 2026-12-28 — LaserLab v0.4.3 "Rarity" (UX & safety fixes)

### Inspector audio-source selector

- Constrained the **Audio & Subtitles** `Source` ComboBox to the remaining
  inspector width instead of letting long stream descriptions expand the right
  inspector past its 350px panel.
- Displayed source labels are truncated with an ellipsis; hovering the selector
  shows the full `S#: <stream summary>` description, while the dropdown list
  still shows complete stream labels.

### Consistent validation and build blockers

- Unified `build_blockers()`, `can_build()`, and `start_build()` around one
  validation pass in `GuiState` covering global project checks plus every
  title, episode, and Special Feature (including pending background probes,
  missing media, scene/chapter validation, audio source mapping, and subtitle
  checks). `revalidate_all()` publishes the per-title errors and blockers used
  by the inspector, sidebar, toolbar readiness pill, and dock.
- `start_build()` now revalidates without resetting in-flight
  `TitleProbeWorker` probes. Blocked builds log every concrete blocker and show
  the first blocker in dock status (`Cannot build — …`), replacing the generic
  `"Fix the validation errors before building."` message. Background probe
  results refresh the same blockers immediately.

### ISO packing scope

- UDF/Blu-ray ISO packing is allowlisted to the top-level `BDMV` and
  `CERTIFICATE` directories. Sibling files/folders (or stale `.bak` folders)
  in a shared output location are never swept into the ISO.

### Output-folder guardrail

- Added shared-root detection for `Home`, `Desktop`, `Downloads`, and
  `Documents` (canonicalizing existing paths/symlinks and resolving the longest
  existing ancestor), rejecting direct-root output paths in
  `Project::validate_for_build()` and before `prepare_output()` with a clear
  project-named subfolder suggestion.
- **Encode & Output** now shows the guardrail warning and a **Use project
  subfolder** button that resolves `output` to `<shared-root>/<project-name>`.

### Version and docs

- Bumped package version to `0.4.3` while keeping
  `RELEASE_CODENAME = "Rarity"` (`RELEASE_TIMELINE` now shows `0.4.0–0.4.3`
  `"Rarity"`).
- Added regression tests for ISO sibling exclusion (comparing against a control
  tree), `build_blockers()`/`can_build()`/`start_build()` parity and refresh
  after background probe results, long audio-source label formatting/truncation,
  and shared output-root detection/project-subfolder suggestions.
  `cargo test` passes (136 tests) and `./scripts/release-check.sh` passes.

## 0.4.2 - 2026-12-27 — LaserLab v0.4.2 "Rarity" (reliability & hardening)

### Hardened M2TS/PES parsing and cache self-heal

- Made `parse_pts` fallible and added bounds validation before indexing into
  188/192-byte transport packets: adaptation-field lengths (`<= 183`), PSI
  pointer offsets, PSI section lengths (`>= 4`), and PES header lengths
  (`>= 5` for PTS, `>= 10` for PTS+DTS).
- Applied the same checked parsing to `scan`, `stream_pids`, `fix_separate_pcr`,
  `rewrite_audio_pes`, `set_stream_types`, PMT descriptor rewriting, and audio
  PES header handling.
- Corrupted cache clips now return `Err(...)` cleanly instead of panicking, so
  the existing cache self-heal path re-encodes automatically.

### Transactional output replacement

- `commit_staging` now keeps sibling backups (`BDMV.bak`, `CERTIFICATE.bak`)
  through the whole install transaction and restores them on any backup/install
  failure (including Windows Explorer/AV locks).
- ISO installation now keeps `<name>.iso.bak` until installation succeeds and
  restores the old ISO on failure.
- Normalized audio `.m2ts` replacement uses the same `.bak` backup-and-restore
  pattern on failure.

### Background GUI media probing

- Added a `TitleProbeWorker` background thread/channel for `ffprobe`, mirroring
  the scene-thumbnail worker. Loading projects and batch-adding up to 24
  episodes no longer blocks the egui UI thread.
- Results are matched by title index, path, and request generation so stale
  results are ignored after edits/removals; titles show a subtle `Probing…`
  indicator/status until streams are ready, then validation and bitrate update.

### Cache keys and partial-read safety

- `movie_cache_key` now hashes full nanosecond modification times (`as_nanos()`)
  for source video and subtitle files, preventing stale reuse after same-second
  edits (CACHE_VERSION bumped to 15).
- Added `read_full_chunk` looping over short reads in `m2ts::scan`,
  `fix_separate_pcr`, and `set_stream_types`, so valid BDAV streams on NAS/SMB
  shares are not falsely rejected on partial reads.

### Version and roadmap

- Bumped package version to `0.4.2` while keeping `RELEASE_CODENAME = "Rarity"`
  (`RELEASE_TIMELINE` now shows `0.4.0–0.4.2` `"Rarity"`).
- Added planned `2.0.0` `"Starlight"` milestone for 4K UHD Blu-ray, after
  planned `1.0.0` `"Trixie"`.

### GUI polish

- Status-bar Easter-egg quotes now render their full text in a wrapping
  right-aligned label instead of truncating longer Rarity quotes with `...`.

### Tests

- Added regression tests for corrupt M2TS/PES packet bounds and error handling,
  partial-read chunk loops, transactional `BDMV`/`CERTIFICATE`/ISO/M2TS rollback,
  and nanosecond cache keys. `cargo test` passes (131 tests) and
  `./scripts/release-check.sh` passes.

## 0.4.1 - 2026-12-27 — LaserLab v0.4.1 "Rarity" (hardware validation fixes: Setup, real DTS, PGS)

### Hardware-validated fixes

- **Setup menu placeholder streams:** menu clips now carry silent AC-3
  placeholder streams matching the Setup audio options and empty PGS
  placeholder streams matching the Setup subtitle options, with matching
  MPLS/CLPI/PMT stream entries. Strict players now retain Setup PSR1/PSR2
  selections; Setup Audio 2 (660 Hz) and Setup Audio 3 (real DTS) were
  validated on Samsung BD-J6300 and UBD-KM85C.
- **SRT→PGS authoring strictness and timing:** every PGS RLE scanline
  (including the last row) now ends with the required `00 00` marker; SRT→PGS
  streams no longer start with an unnecessary empty epoch-start clear display
  set; PGS segments now carry HDMV graphics decode timestamps (PTS/DTS decode
  lead based on plane/window/object sizes). Authored SRT→PGS subtitles were
  validated on Samsung BD-J6300/UBD-KM85C, Sony BDP-BX37, and Panasonic
  DP-UB420, alongside a commercial PGS control track.
- **Real DTS / DTS-HD MA validation:** real 48 kHz commercial DTS 5.1 core and
  DTS-HD MA 5.1 passthrough streams played cleanly on Samsung (both players),
  Panasonic DP-UB420 → Onkyo TX-RN555 (both), and Sony BDP-BX37 (DTS core;
  its AVR supports DTS but not DTS-HD/MA). Synthetic DTS fixtures caused
  crashes/silence on hardware and are no longer used for hardware validation.

### Changed / Removed

- **Removed synthetic FFmpeg DTS encoding.** The GUI Convert codec list no
  longer offers DTS, and `mode = "encode"` with `codec = "dts"` is rejected
  with a clear validation error. DTS, DTS-HD, and DTS-HD MA passthrough
  remains supported via `auto` / `copy`; legacy project files using
  `codec = "dts"` with auto/copy still load.
- Version bumped to `0.4.1`; `RELEASE_TIMELINE` now groups `0.4.0–0.4.1` as
  `"Rarity"`. Updated README/FEATURE_MAP/packaging docs and release codename
  table.

### Tests

- Added unit coverage for PGS decode-lead timing, final RLE `00 00` markers,
  and removal of the leading empty clear display set; extended
  `smoke-subtitles.sh` to assert strict PGS structure and
  `smoke-v04.sh` already checks Setup placeholder stream counts.
- Added audio planning/project validation tests rejecting synthetic DTS
  encoding while keeping DTS/DTS-HD passthrough copy; `cargo test` passes
  (120 tests) and `./scripts/release-check.sh` passes.

## 0.4.0 - 2026-12-26 — LaserLab v0.4.0 "Rarity" (Setup menu, background framing & Special Features)

### Release codenames and timeline

- Updated `src/version.rs` to `RELEASE_CODENAME = "Rarity"` and
  `VERSION_DISPLAY = v0.4.0 "Rarity"` leading toward the planned 1.0.0
  `"Trixie"` finale, with new Rarity-themed studio quotes (including
  `"Darlings, every disc deserves immaculate audio and darling typography."`,
  `"Simply divine HDMV stream selection—not a single rough edge."`,
  `"A true masterpiece of optical couture."`, and
  `"Saving 'Trixie' for v1.0.0!"`).
- Added structured `RELEASE_TIMELINE` keeping past, current, and planned
  codenames visible (`Foundations` for 0.1.0–0.2.0, `"Twilight"` for 0.3.0,
  `"Rarity"` for 0.4.0, planned `"Trixie"` for 1.0.0).
- Added the in-app **Release Codenames** modal: right-click or double-click
  the version pill, or click **Codename Timeline** in its hover tooltip. The
  modal highlights the current release/status and keeps previous codenames
  listed. Left-click still cycles short studio quotes in the dock status.
- Documented the full Release Codenames table in README/CHANGELOG.

### Project format (`src/project.rs`)

- Added disc-level `special_features: bool` (default `false`) and
  `setup_menu: "auto" | "on" | "off"` (default `"auto"`), plus per-clip
  `kind: "feature" | "special_feature"` (default `"feature"`). Defaults are
  serde-defaulted and skipped when saving so legacy project files keep their
  shape.
- Added `[menu] bg_scale` (default `1.0`, range `0.5..=3.0`),
  `bg_offset_x` and `bg_offset_y` (default `0.0`, range `-1.0..=1.0`), with
  validation rejecting out-of-range/non-finite values and defaults skipped
  when saving.
- Added feature/special helpers (`feature_count`, `special_feature_count`,
  `MAX_SPECIAL_FEATURES = 12`) and feature-aware validation: marking clips as
  `special_feature` while `special_features = false` is rejected; features
  must satisfy the Movie (≤9) or Series (≤24) limits; bonus clips are limited
  to 12 separately and do not count as main titles/episodes.

### Background framing

- Added pure `background_transform`, `framed_background_image`, and
  `Canvas::framed_background` in `src/imagegen.rs`: deterministic cover-fit
  scaling × `bg_scale`, normalized pan offsets, exposed canvas fill `#10131A`
  when zoomed out, and default values matching the legacy cover crop.
- Routed live previews, burned Movie/Series menus, Setup/Special Features
  pages, and diagnostic menus through shared `menu::base_canvas(project)` so
  framing is applied before `background_dim`, headings, cards, and buttons.
- Added **Menu & Branding → Background Framing** sliders (Scale, Horizontal
  Pan, Vertical Pan), **Reset Framing**, and **Preview Framing → Pan Background
  in Preview**; Shift-drag in the preview pans temporarily, while
  layout-editor handles retain priority for button layout editing.

### Special Features

- Added toggleable Special Features authoring: enable **Special Features** in
  Menu & Branding, use sidebar **+ Add Special Feature**, or change a clip's
  **Clip type** in Title / Episode. Bonus clips are listed in a separate
  sidebar section and their timeline deck shows a bonus-clip placeholder
  instead of scene authoring.
- Added paginated Special Features menus (4 cards per 2×2 page, independent of
  series `episodes_per_page`) with cached thumbnails, title, runtime,
  Prev/Next Page when valid, and Main Menu; page 2 / multi-page navigation is
  wired for Movie and Series graphs.
- Bonus clips are excluded from main title lists, episode grids, episode
  counts, and Play All, and are never used as Play All/`GPR0` chain targets.
  Playback objects play the clip and return to the Special Features page that
  contains it (Movie and Series). Bonus clips remain counted by Smart Bitrate
  and are validated/encoded like other title media. Special feature pages and
  Main Menu/Main feature extras are positioned via deterministic layout
  helpers with geometry-derived D-pad navigation.

### Audio & Subtitles setup menu

- Added HDMV `SetStream` helpers in `src/hdmv.rs`: `select_audio` (PSR1 audio
  + subtitles off) and `select_subtitle` (PSR2 off/1..N without changing
  PSR1), with exact bytecode tests matching libbluray operand semantics.
- Added disc-level `setup_menu` policy: `auto` includes the screen when any
  main feature/episode has more than one audio track or at least one subtitle
  track; `on` always includes it; `off` excludes it; bonus clips do not trigger
  `auto`.
- Added an interactive **Audio & Subtitles** Setup page with audio buttons
  (stream 1..N), subtitle buttons (`Subtitles Off` + tracks 1..N), and
  **Back to Main Menu**. Audio buttons perform `SetStream` audio select
  (subtitles off) then re-enter Setup; subtitle buttons perform `SetStream`
  subtitle select/off then re-enter Setup; Back jumps to the Main Menu root.
  Movie and Series Main Menus get an Audio & Subtitles button when active.
- Added Setup and Special Features preview tabs (Movie and Series), option
  summaries, and SetStream context hints in the GUI.

### GUI and tests

- Extended the workstation UI with Special Features sidebar management,
  clip-type selector, Special Features/Setup checkbox and policy selector,
  framing sliders/toggle/drag panning, Special Features page chips,
  Setup/Special Features preview renderers, and the Release Codenames modal.
- Added unit tests for background transform clamping/legacy cover match,
  SetStream bytecode, Movie/Series Special Features graph and Play All
  exclusion/return routing, `RELEASE_TIMELINE`, project schema defaults and
  validation, single-feature menu text with bonus clips, template reflow and
  extra-button navigation, and Smart Bitrate inclusion of bonus clips
  (116 Rust tests total).
- Added `scripts/smoke-v04.sh` covering Movie and Series builds with
  background framing, Special Features pagination/return routing, SetStream
  Setup menus, HDMV menu button commands, bytecode graphs, and optional
  `hdmv-menus`/`bd_info` checks; added it to `scripts/release-check.sh`.
- GUI visually verified in Movie and Series modes at 1440×900 and 1280×720.
- Software-verified only; Special Features, Setup `SetStream`, and background
  framing still need validation on physical players.

### Release packages

- Bumped Cargo/package version and docs to `0.4.0` ("Rarity") and rebuilt the
  Linux x86_64 AppImage, Windows portable ZIP, and checksum manifests.

## 0.3.0 - 2026-12-25 — LaserLab v0.3.0 "Twilight" (studio workstation UI)

### Release codenames

- Added `src/version.rs` with `pub const RELEASE_CODENAME: &str = "Twilight"`
  and a documented Debian-style release-codename roadmap drawn from My Little
  Pony characters leading up to `"Trixie"` for the planned 1.0.0 release.
- `laserlab --version` now prints `LaserLab v0.3.0 "Twilight"`; the GUI top
  toolbar shows a `v0.3.0 "Twilight"` pill, and README/CHANGELOG display the
  same version label.
- Added the clickable/hoverable version-badge Easter egg: clicking the pill
  cycles subtle studio quotes (for example `"Authoring discs by the book—100%
  HDMV spec-compliant."`, `"20% cooler Blu-ray menus."`, and `"Saving 'Trixie'
  for v1.0.0!"`) in the status bar/tooltip without touching undo/redo or the
  project dirty state.

### Studio workstation GUI redesign (UI-only)

- Replaced the single-column scrolling settings page with a three-pane
  workstation built in new modules under `src/ui/`: `theme.rs`, `widgets.rs`,
  `toolbar.rs`, `sidebar.rs`, `preview.rs`, `timeline.rs`, `inspector.rs`,
  `dock.rs`, and `mod.rs`. Backend modules (encoding, tsMuxeR muxing, Smart
  Bitrate, HDMV/menu generation, UDF/ISO) are unchanged.
- **Custom cobalt-and-slate theme**: canvas `#10131A`, panels/cards `#171C26`,
  interactive widgets `#1E2533`, hover `#273042`, hairline stroke `#2A3344`,
  primary accent `TWILIGHT_COBALT` (`#2563EB`) with hover `TRIXIE_COBALT`
  (`#3B82F6`) and secondary highlight `DJ_PON3_CYAN` (`#22D3EE`), crisp
  `#F1F5F9`/`#94A3B8` text hierarchy, consistent 6px corners and card padding.
- **Top toolbar**: LaserLab wordmark, clickable codename pill, New, Open,
  Save, Save As, Undo, Redo, Recent, active project filename, dirty dot,
  autosave hint, build-readiness pill (`Ready` / `Blocked · N` / `Building…`)
  and building spinner.
- **Left sidebar (~250px)**: compact Disc Summary card (Movie/TV Series
  segmented toggle, Disc Size dropdown, live Smart Bitrate / Manual bitrate,
  Estimated ISO, inline capacity bar and warning) above a scrollable
  Titles/Episodes navigator with status dots, `+ Add`, `Remove`, and in TV
  Series mode `Batch Add...` and `Apply Rules to All`.
- **Center stage**: live 16:9 menu preview framed in a dark monitor bezel with
  quick tabs (Movie: Main Menu / Scenes / Title List; Series: Main Menu /
  Episode Grid with page chips + Detail toggle / Scenes), Refresh button and
  stale pill, preserving the interactive button-layout overlay. Below it, a
  dedicated Scenes & Timeline deck with draggable timeline scrubber, `+ Add
  Scene` / `Auto Chapters` / `Sort`, and a horizontal strip of cached scene
  thumbnail cards with time/±1s/remove controls and inline validation.
- **Right inspector (~350px)**: 2×2 tab header showing one focused panel at a
  time: `Title / Episode` (source picker, stream badges, identity, episode
  metadata, movie title menu text, checks), `Audio & Subtitles` (track cards
  with colored pills such as `COPY · DTS-HD MA`, `COPY · AC-3 5.1`, `ENCODE ·
  AC-3`, `SRT → PGS`, source/mode/codec/bitrate/language controls and SRT
  styling), `Menu & Branding` (disc/series identity, template/background/
  music, styling overrides + reset, button layout editor), and `Encode &
  Output` (output folder, resolution/FPS/fast encode, disc size, Smart
  Bitrate, manual bitrate override, full bitrate estimate/warnings).
- **Bottom action & log dock**: persistent `Build BDMV + ISO`, `Build BDMV`,
  `Open Output Folder` (and `Cancel Build` while building), inline progress
  bar/status, blocker count with warning summary, and a collapsible Build Log
  drawer that auto-opens on build start.
- Responsive/scrolling layout tuned down to a `1280×720` minimum window;
  default window size is `1440×900`.
- Added unit tests for release codename/quotes, theme palette constants, track
  and subtitle badge labels, and 16:9 preview fitting.

### Release packages

- Bumped version to `0.3.0` ("Twilight") across Cargo metadata and docs and
  rebuilt the Linux AppImage, Windows portable ZIP, and checksum manifests.

## 0.2.0 - 2026-12-25 (TV Series disc authoring)

### Project format

- Added `disc_mode = "movie" | "series"` (default `"movie"`, omitted when
  saving movie projects so existing project files keep their pre-0.2.0 shape).
- Added optional `[series]` settings: `series_title`, `season_number`,
  `disc_number`, `episodes_per_page` (`4` or `6`, default `4`), and
  `episode_submenus` (default `false`).
- Added optional per-episode `[[titles]]` fields: `episode_number`,
  `episode_title`, and `synopsis`.
- Movie mode keeps its 9-title limit and unchanged playlist/object graph;
  series mode supports up to 24 episodes (`MAX_SERIES_EPISODES = 24`).

### Series menus and navigation

- Added Series Main menu with `series_title`, a `Season X · Disc Y` subtitle
  (missing parts omitted), project background/music, template/branding, and
  `Play All` + `Episodes` buttons.
- Added paginated episode grids: 4 cards (2x2) or 6 cards (3x2) per page with
  cached thumbnails, `E01 · Episode Title`, `MM:SS` runtime, Prev/Next only
  when available, Main Menu, and D-pad neighbor wiring across cards and
  navigation buttons.
- Added optional episode detail submenus with thumbnail, title, runtime,
  synopsis, `Play Episode`, `Scenes / Chapters` (when the episode has scene
  points), and `Back to Episodes`. Scene grids reuse the existing scene-card
  layout and return to the episode's detail page.
- Added HDMV `GPR0` navigation: `0` = single-episode playback, `1` = Play All.
  Play All sets `GPR0 = 1` and jumps to Episode 1; an episode object plays its
  playlist then uses `cmp_eq GPR0, 1` plus a skipped jump to continue to the
  next episode (or, after the final episode, a cleanup object that resets
  `GPR0 = 0` and returns to Series Main). With `GPR0 = 0` the episode returns
  to its own Episode Select page. First Play, Top Menu, Main Menu, grid cards,
  and detail Play/Scenes/Back buttons reset or set `GPR0` accordingly.

### Editor workflow

- Added **Disc mode** selector (`Movie` / `TV Series`), Series settings UI, and
  per-episode metadata fields (`Episode #`, `Episode title`, `Synopsis`).
- Added **Batch Add Episodes...**: natural filename sorting, episode-number
  and cleaned title parsing (e.g. `Show.S01E02.Name.1080p...`), stream
  probing, and automatic same-basename `.srt`/`.sup` sidecar subtitle matching
  (including `.en.srt`-style language suffixes).
- Added **Apply Track & Chapter Rules to All Episodes**: copies Episode 1's
  audio track configuration to every episode, propagates subtitle language
  and style rules while preserving each episode's own subtitle files, and
  scales Episode 1's chapter points proportionally by each episode's runtime.
- Added series preview selector for Series Main, each episode grid page, and
  episode detail pages; Smart Bitrate and size estimates sum every episode and
  audio track.
- Added series metadata to `laserlab info` output.

### Tests and packaging

- Added unit tests for `GPR0` bytecode encodings, series object graphs and
  pagination (1, 4, 6, 10, 24 episodes), navigation/layout geometry, natural
  sorting, filename parsing, sidecar matching, rule propagation, series
  project loading/round-trip/limits, legacy movie loading, and series Smart
  Bitrate.
- Added `scripts/smoke-series.sh` (5 episodes across 2 pages with detail
  submenus and scene grids, bytecode graph check, optional `hdmv-menus` /
  `bd_info` checks) and included it in `scripts/release-check.sh`.
- Rebuilt Linux AppImage and Windows portable ZIP with updated docs and
  checksums.
- TV Series menus and `GPR0` navigation are software-verified; hardware
  validation on physical players is still pending.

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
