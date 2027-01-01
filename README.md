# LaserLab

**LaserLab v0.7.1 "Applejack" — early preview.** LaserLab is published as an
early preview and is still under active development. Features, project-file
options, generated disc layouts, and packaging may still change. Test discs on
your own players and keep backups before relying on a build.

LaserLab is a small, cross-platform **HDMV** Blu-ray authoring tool written in
Rust: movie and TV-series discs, video titles/episodes, chapter/scene menus, a
background picture with pan/zoom framing, background music, multiple audio
tracks, imported PGS subtitles or authored SRT-to-PGS subtitles, Play / Scenes /
Titles buttons, a toggleable Special Features bonus-clip menu, and an
interactive Audio & Subtitles setup screen driven by HDMV `SetStream`.
It does not use Java or BD-J.

## Status

LaserLab v0.7.1 "Applejack" is an early-preview release. Releases follow a
Debian-style My Little Pony codename roadmap leading up to `"Trixie"` for
1.0.0; `RELEASE_CODENAME` lives in `src/version.rs` and is shown by
`laserlab --version` and the GUI toolbar. The 0.4.0–0.4.3 releases are
`"Rarity"`, 0.5.0–0.5.5 are `"Rainbow"`, 0.6.0–0.6.1 are `"Pinkie Pie"`,
0.7.0–0.7.1 are `"Applejack"`, and 0.3.0 was `"Twilight"`. Planned milestones are
0.8.0 `"Fluttershy"`, 0.9.0 `"Spike"`, 1.0.0 `"Trixie"`, 1.1.0
`"Sunset Shimmer"`, and 2.0.0 `"Starlight"` (4K UHD Blu-ray, starting the 2.x
villain codename arc). All past/current/planned codenames stay
visible in the in-app **Release Codenames** timeline (right-click or
double-click the version pill, or use the hover tooltip link). See
[CHANGELOG.md](CHANGELOG.md) for what is included and
[FEATURE_MAP.md](FEATURE_MAP.md) for the complete picture of implemented,
hardware-validated, pending, and planned work.

**v0.7.0–0.7.1 validation status:** the multi-disc season splitter, reusable presets,
free-space preflight, and completion-aware **Open Output Folder** action are
covered by automated tests and live GUI checks, but the new workflows have not
been physically validated on players. v0.7.1 polishes the split summary into
per-disc cards and fills earlier discs first on equal-quality tie-breaks.
Existing hardware-validated disc paths are unchanged; v0.7.0–0.7.1 does not add
any new DTS, E-AC-3, or hardware-encoder claims.

**Validated on hardware**

- Original HDMV menu / Play / Scenes pipeline on Samsung BD-J6300, Samsung
  UBD-KM85C, Sony BDP-BX37, and Panasonic DP-UB420.
- Interactive Audio & Subtitles Setup menu with placeholder streams: Setup
  Audio 2 (660 Hz), Setup Audio 3 (real DTS), and subtitle selections retained
  on Samsung.
- Real commercial DTS 5.1 core and DTS-HD MA 5.1 passthrough on Samsung
  (both players), Panasonic DP-UB420 → Onkyo TX-RN555 (both), and Sony
  BDP-BX37 (DTS core; its AVR supports DTS but not DTS-HD/MA).
- Commercial PGS `.sup` and authored SRT→PGS subtitles (timing, colors,
  positioning, switching): 1080p on Samsung, Sony, and Panasonic; 720p
  authored PGS (10 yellow cues) on Samsung UBD-KM85C (v0.5.2 Disc 3).
- Special Features menu (paginated 2×2 bonus-clip pages, return-to-page
  routing), custom background framing/pan/zoom, and classic-template styling
  overrides.
- TV Series mode navigation (Series Main, paginated episode grids, optional
  detail pages and scene grids) and the `GPR0` **Play All** chain: all episodes
  played back-to-back without dropping to menus.
- Full-length movie playback with DTS-HD MA passthrough (earlier disc).
- **v0.5.2 three-disc validation kit (Discs 1–2, 1080p):** NVENC hardware
  encoding and the matching x264 control both passed on Samsung
  UBD-KM85C, Samsung BD-J6300, Sony BDP-BX37, and Panasonic DP-UB420. Covered
  TV-range `yuv420p` filter bypass, full-range 10-bit → TV BT.709
  normalization, `noir` template/branding, and two-title Title List/Scenes
  navigation.
- **v0.5.2 Disc 3 (720p audio matrix / `cinema` / PGS):** TrueHD/Atmos and
  TrueHD with generated AC-3 core, DTS-HD HR with DTS core, multichannel
  24-bit LPCM, and AC-3 passed on Panasonic DP-UB420 → Onkyo TX-RN555 and
  Samsung UBD-KM85C; Sony BDP-BX37 → AVR (which lacks DD+ and DTS-HD) showed
  the AC-3/DTS core fallbacks. `cinema` template/Setup and 720p authored PGS
  passed on Samsung UBD-KM85C; the v0.5.2 Disc 3 results were also matched on
  Samsung BD-J6300. Pure/coreless E-AC-3 tracks were silent on Samsung
  UBD-KM85C (both ONN and Onkyo paths) while Panasonic tolerated
  them; see the coreless E-AC-3 policy below.
- **Samsung BD-J6300 coverage:** v0.5.2 Discs 1–3 passed with the same results
  as UBD-KM85C. The v0.5.4 coreless E-AC-3 policy disc has not yet been run on
  the BD-J6300 (it passed on UBD-KM85C and Panasonic DP-UB420).
- **v0.5.4 coreless E-AC-3 policy disc (720p, BD-RE):** passed on Samsung
  UBD-KM85C and Panasonic DP-UB420. On Samsung, Track 1 (`dual_ac3_fallback`
  AC-3 compat, default) and Track 3 (`transcode_ac3` AC-3) play, while
  Tracks 2 and 4 (untouched coreless E-AC-3) are silent as expected; on
  Panasonic all four tracks play, including the preserved original E-AC-3
  Tracks 2 and 4. Setup showed the four expanded labels and selections
  re-entered Setup.
- **v0.5.5 VA-API 1080p disc:** passed on all four players — Samsung
  UBD-KM85C, Samsung BD-J6300, Sony BDP-BX37, and Panasonic DP-UB420. Build
  confirmed `h264_vaapi` with no x264 fallback; playback covered TV-range
  `yuv420p` filter bypass and full-range 10-bit → TV BT.709 normalization with
  correct color/contrast.
- **v0.5.5 Forest template stress disc:** passed on all four players.
  Validated the 5-button Forest Main Menu (Play/Scenes/Titles/Special
  Features/Audio & Subtitles) reflow and D-pad reachability, Title List
  extras, Scenes with bottom-right Back, Special Features bonus-clip return
  routing, and the Setup page with two audio options.
- **v0.6.1 in-movie pop-up menu (corrected preloaded IG sub-path disc):**
  passed on all four players — Samsung UBD-KM85C, Samsung BD-J6300, Sony
  BDP-BX37, and Panasonic DP-UB420. Validated pop-up visibility on POP-UP
  MENU, Resume closing the overlay, Next Chapter advancing (and safely
  no-oping on the last chapter), Audio cycling tracks while preserving
  subtitles, Subtitles cycling Off→English→Spanish→Off while preserving
  audio, and Main Menu returning cleanly.
- **v0.6.1 Scenes pagination, custom scene titles, embedded subtitle labels
  & import (Disc 2):** passed on all four players — Samsung UBD-KM85C,
  Samsung BD-J6300, Sony BDP-BX37, and Panasonic DP-UB420. Validated page 1
  (9 named scene buttons including the long `Intermission Featurette`
  label), page 2 (`Bonus`, `End`), Prev/Next/Back navigation, correct 1–11 s
  scene jumps and returns, Setup `Off` + `Full SDH` / `Forced` labels,
  English/Spanish captions and Off without losing audio. The GUI-only import
  check also passed locally: **Import Chapters (12)** created 11 titled
  scenes, and importing both embedded subtitle streams extracted them to
  `subtitles/*.srt` and added SRT→PGS tracks with `eng`/`Full SDH` and
  `spa`/`Forced`.
- **ISO burning tools:** verified with **ImgBurn** on Windows (used for all
  earlier hardware test discs) and **K3b** on Linux (burned `Videos.iso`, the
  v0.5.4 policy disc, the v0.5.5 VA-API disc, and the v0.5.5 Forest disc on
  the same HL-DT-ST BD-RE WH16NS40 burner; every K3b image burn matched its
  full readback SHA-256).

**Implemented and software-verified, pending hardware validation**

- Remaining menu templates (`minimal`, `ocean`) and non-classic Series
  layouts are deferred until after 0.6.0 features, before v1.0.0. `classic`,
  `noir`, `cinema`, and `forest` are hardware-validated (Forest and Noir on
  all four players; Cinema on UBD-KM85C; Classic on older test discs).
- QSV hardware-encoded Blu-ray playback (QSV was unavailable on the build
  machine; NVENC, x264, and VA-API are hardware-validated).
- Samsung BD-J6300 validation of the v0.5.4 coreless policy disc only (the
  existing ISO is kept in `dist/hardware-v054-eac3/`).
- Core+extension Blu-ray DD+ passthrough from a compliant commercial source
  (software/smoke-verified with the AC-3-core test path; coreless policy modes
  are hardware-validated).

**Coreless E-AC-3 / Dolby Digital Plus compatibility**

Blu-ray Dolby Digital Plus is an AC-3 core plus E-AC-3 extension. Pure
E-AC-3 streams (FFmpeg E-AC-3 encodes and streaming/MKV DD+ Atmos without an
AC-3 core, reported by tsMuxeR as `core 0Kbps`) are not Blu-ray-compliant and
can play silently on some players: on v0.5.2 Disc 3, the two pure E-AC-3
tracks were silent on Samsung UBD-KM85C while Panasonic tolerated them.
v0.5.4 probes E-AC-3 streams for the tsMuxeR core bitrate and exposes a
per-track `coreless_eac3_policy` for coreless tracks only (compliant DD+ with
`core > 0Kbps` always passes through untouched as one stream):

- `dual_ac3_fallback` (default, omitted in saved TOML): generate an AC-3
  compatibility track as **Track 1 (`0x81`)** and keep the untouched original
  E-AC-3 as **Track 2 (`0x84`)** so strict players boot with working audio
  while tolerant players can still select the original stream.
- `keep_eac3_only`: pass through only the untouched coreless E-AC-3 with a
  warning that strict players such as Samsung UBD-KM85C may output silence.
- `transcode_ac3`: transcode the coreless E-AC-3 into a single AC-3
  compatibility track (no untouched E-AC-3 authored).

Hardware validation (v0.5.4 policy disc): Samsung UBD-KM85C plays the generated
AC-3 compat Track 1 and transcode Track 3 and outputs silence for untouched
coreless E-AC-3 Tracks 2/4 as designed; Panasonic DP-UB420 plays all four
tracks. Samsung BD-J6300 has not yet been tested with the policy disc. E-AC-3
encoding remains rejected because FFmpeg only produces coreless DD+.

## Release codenames

| Version | Codename | Milestone | Status |
| --- | --- | --- | --- |
| 0.1.0–0.2.0 | Foundations | Core HDMV pipeline, Smart Bitrate, audio/subtitles, and TV Series mode with `GPR0` Play All navigation | Shipped |
| 0.3.0 | "Twilight" | Studio workstation UI: cobalt-and-slate three-pane editor, live previews, scene timeline, inspector tabs, and clickable codename pill | Shipped |
| 0.4.0–0.4.3 | "Rarity" | Interactive Audio & Subtitles Setup menu (`SetStream`), background pan/zoom framing, Special Features menu, Release Codenames modal, hardware-validated Setup/DTS/PGS fixes, v0.4.2 reliability hardening, and v0.4.3 inspector/build/ISO/output safety fixes | Shipped |
| 0.5.0–0.5.5 | "Rainbow" | NVENC/VA-API/QSV hardware H.264 Blu-ray encoding with strict compliance flags, x264 fallback, background hardware detection, smart 1080p filter bypass, TV-range/BT.709 normalization, DPB validation, deterministic cancellation/clean shutdown, v0.5.2 Windows zero-argument GUI startup, bundled-tool resolution, startup error dialogs, and polish, v0.5.3 E-AC-3 compatibility guard, v0.5.4 coreless E-AC-3 policy (dual AC-3 fallback + untouched E-AC-3, keep-only, or AC-3 transcode) with tsMuxeR core probing, expanded Setup/bitrate/cache support, and GUI policy controls, plus v0.5.5 hardware/burning validation docs (Samsung/Panasonic policy pass; ImgBurn + K3b on the same WH16NS40 burner) | Shipped |
| 0.6.0–0.6.1 | "Pinkie Pie" | Pinkie Pie identity (codename/quotes, #F472B6 / #EC4899 accents), embedded chapter/subtitle import, editable scene titles, paginated Scenes menus, optional in-movie IG pop-up menu, and hardware-validated pop-up fixes | Shipped |
| 0.7.0–0.7.1 | "Applejack" | Applejack identity (amber #F59E0B / gold #FBBF24 accents), multi-disc TV season splitter (`Disc_N` projects and outputs), reusable project presets, pre-burn free-space preflight, and post-build **Open Output Folder** action; v0.7.1 per-disc split summary cards and earlier-disc-first tie-break (automated/live GUI checks only; no new hardware validation claimed) | Current |
| 0.8.0 | "Fluttershy" | Planned release on the road to 1.0.0 — studio workflow polish | Planned |
| 0.9.0 | "Spike" | Planned release on the road to 1.0.0 — finishing touches before stable | Planned |
| 1.0.0 | "Trixie" | Planned first stable release — the finale of the My Little Pony codename roadmap | Planned |
| 1.1.0 | "Sunset Shimmer" | Planned post-1.0 refinement release | Planned |
| 2.0.0 | "Starlight" | Planned 4K UHD Blu-ray support (HEVC, HDR, next-generation audio) | Planned |

## Features

- **1080p or 720p** H.264 output, with AC-3 stereo audio
- **Disc size targeting and Smart Bitrate**: choose BD-25, BD-50, BD-100, or
  Custom; Smart Bitrate calculates a safe 4–35 Mbps video bitrate from total
  title duration, audio tracks, and a 150 MB menu/UDF reserve, keeping the
  40 Mbps mux ceiling and estimating ISO size before building
- **Multi-disc TV season splitter** (v0.7.0): in Series mode with a BD-25 or
  BD-50 target, **Split Season Across Discs…** naturally sorts episodes,
  partitions contiguous groups with a 14 Mbps 1080p / 8 Mbps 720p Smart Bitrate
  floor, and writes `<series>_disc1.toml`, `<series>_disc2.toml`, … next to the
  source project. Each generated project sets `disc_number`/`total_discs`,
  enables Smart Bitrate, uses an isolated `<output>/Disc_N` folder, keeps
  special features on the final disc, and gets a per-disc-card summary modal.
  v0.7.1 adds an earlier-disc-first tie-break for equal-quality plans and the
  scrollable card layout. The source project is unchanged. Automated/live GUI
  tests only; not hardware-validated.
- **Reusable project presets** (v0.7.0): save/load project-wide presets from
  the toolbar **Presets** menu or **Encode & Output → Project Presets**.
  Presets capture BD-25/BD-50 disc size, encoder mode, Smart Bitrate, menu
  template and theme overrides, and the pop-up menu default; media, titles,
  layout, and disc mode stay untouched. User presets are TOML files under the
  platform LaserLab config directory (`~/.config/laserlab/presets/` on Linux),
  alongside built-ins *Single Movie BD-25*, *Double Feature BD-25*, and
  *TV Season Box Set*.
- **Free-space preflight** (v0.7.0): before clearing or creating build
  folders, the builder estimates cache + `.work` + BDMV output + optional ISO
  on the output volume, blocks when the requirement exceeds available space,
  and warns when less than 1 GiB would remain. The GUI surfaces the same check
  with clear breakdown and recovery suggestions.
- **Open Output Folder after builds** (v0.7.0): after a build completes, the
  dock button opens the folder containing the finished `.iso` (selecting it
  where the platform supports it) or the BDMV output folder; tooltip names the
  exact artifact.
- Blu-ray-compatible PMT descriptors, dedicated PCR PID with valid timestamps,
  and `fake-interlaced` 25/29.97 1080p output
- **Multiple titles**, each with its own video, chapters/scenes, audio tracks,
  subtitles, and menu text; a shared title-selection menu appears when there
  is more than one main title
- **Special Features menu**: set top-level `special_features = true` and mark
  bonus clips with `kind = "special_feature"` (up to 12, separate from the main
  feature/episode limit). Bonus clips are excluded from main title lists,
  episode grids, episode counts, and Play All, and open a dedicated paginated
  Special Features menu (4 cards per page in a 2×2 grid with thumbnail, title,
  runtime, Prev/Next Page, and Main Menu) from the Main Menu when at least one
  clip exists. Playing a bonus clip returns to the Special Features page that
  contains it, and bonus clips still count toward Smart Bitrate.
- **Interactive Audio & Subtitles Setup menu**: top-level
  `setup_menu = "auto" | "on" | "off"` (default `auto`) adds an Audio &
  Subtitles button to the Main Menu when enabled. `auto` enables it when any
  main feature/episode has more than one audio track or at least one subtitle
  track. The dedicated screen offers HDMV `SetStream` buttons for each audio
  stream (selects PSR1 audio and turns subtitles off) and subtitle option
  (PSR2 off or 1..N without disturbing audio), re-enters the Setup page after
  each selection, and provides Back to Main Menu.
- **Background framing**: `[menu] bg_scale` (0.5–3.0, default 1.0 cover fit)
  and normalized `bg_offset_x` / `bg_offset_y` (−1.0–1.0, positive moves the
  image right/down) pan and zoom the background before `bg_dim`, text, cards,
  and buttons in both live previews and burned menus. When zoomed out below
  cover size the exposed area uses the `#10131A` canvas color. Adjust with
  Menu & Branding sliders, Reset Framing, the Pan Background in Preview
  toggle, or Shift-drag in the preview.
- **TV Series discs** (`disc_mode = "series"`): up to 24 episodes with a Series
  Main menu (`Play All` + `Episodes`), paginated episode grids of 4 (2×2) or 6
  (3×2) cards showing cached thumbnails, `E01 · Title` and `MM:SS` runtime,
  Prev/Next/Main navigation, and optional episode detail submenus with
  thumbnail, synopsis, Play Episode, Scenes/Chapters, and Back to Episodes.
  Play All chains every episode through an HDMV `GPR0` state machine; a single
  episode returns to its own page, and Top Menu/First Play reset to Series Main
- **Multiple audio tracks** per title, selectable with the player's Audio button:
  - **Auto passthrough** copies compatible streams bit-for-bit: AC-3,
    DTS / DTS-HD MA/HR, TrueHD/Atmos (with generated AC-3 core), and
    Blu-ray-compliant E-AC-3/DD+ that contains an embedded AC-3 core
  - **Coreless E-AC-3 policy** (`coreless_eac3_policy`): for coreless E-AC-3
    sources only, default `dual_ac3_fallback` generates an AC-3 5.1/2.0/1.0
    compatibility track first (640/384/192 kbps) and keeps the untouched
    E-AC-3 original second; `keep_eac3_only` keeps only the untouched
    E-AC-3 with a strict-player warning; `transcode_ac3` outputs a single
    AC-3 compatibility track. Compliant DD+ (`core > 0Kbps`) passes through
    untouched as one track.
  - **Copy** forces passthrough and fails cleanly if the source cannot be
    carried on Blu-ray (pure/coreless E-AC-3 is allowed with
    `dual_ac3_fallback` or `keep_eac3_only`, but `mode = "copy"` +
    `transcode_ac3` is rejected as contradictory)
  - **Convert** encodes to AC-3 or lossless LPCM (DTS/DTS-HD and E-AC-3 are
    passthrough-only; synthetic DTS encoding was removed in v0.4.1 and E-AC-3
    encoding was removed in v0.5.3 because FFmpeg cannot produce BD DD+ with
    an AC-3 core)
  - Auto fallback keeps channels: FLAC/PCM/TrueHD → lossless Blu-ray LPCM
    (up to 7.1), lossy AAC/Opus/Vorbis/etc. → multichannel AC-3 (up to 5.1,
    640 kbps) rather than forced stereo
- **Subtitles**: import PGS `.sup` streams unchanged, author PGS streams
  directly from UTF-8 SubRip `.srt` files with the bundled font, wrapping,
  multi-line cues, and optional size/position/outline/margin/color styling
  (language-tagged, selectable with the player's Subtitle button), or import
  **embedded subtitle streams from the source video**. Audio & Subtitles lists
  detected embedded tracks with codec/language/title; **Import** extracts PGS
  to `subtitles/*.sup` or converts text streams (SRT/ASS/WebVTT/mov_text/etc.)
  to `subtitles/*.srt` and automatically fills the track language and optional
  label. Unsupported bitmap formats (DVD/DVB subtitles) are shown as
  unsupported.
- **Embedded chapter import and editable scene titles**: `ffprobe -show_chapters`
  reads embedded chapter start timestamps, names, and titles from `.mkv`,
  `.mp4`, `.m4v`, `.mov`, and other containers that expose chapters. When the
  selected title has source chapters, **Import Chapters (N)** appears in the
  Scenes & Timeline toolbar and Title / Episode inspector; imports are sorted,
  clamped inside the title duration, deduplicated at the 0.25 s scene gap, and
  use Replace / Merge when scenes already exist. Each scene has an editable
  title field (shown on the thumbnail card) and blank titles render as
  `Scene N`; real embedded chapter names prefill automatically and scene titles
  are rendered on Scenes menu buttons with clean ellipsis fitting. Scenes menus
  paginate clean 9-button pages with Prev Page / Next Page / Back when a title
  has more than 9 scenes, while every chapter mark stays in the `.mpls` mark list.
- **Optional in-movie pop-up menu**: `[menu] popup_menu = true` (default
  `false`, with an optional per-title `popup_menu = true|false` override and
  checkboxes in Menu & Branding / Title / Episode) writes a lightweight HDMV
  Interactive Graphics pop-up bar as a preloaded `SubPath_type=3` IG sub-clip
  (`stream_model=1`, `ui_model=1`, `application_type=5`) referenced from the
  movie playlist's `STN_table` (PID `0x1400`, stream type `0x91`, sub-path
  entry type 2). The sub-clip has its own CLPI with an IG EP_map, and the movie
  clip is left unchanged. The bottom bar is styled with the active menu
  template and has **Resume** (`PopUpMenuOff`), **Next Chapter** (`LinkMK` from
  PSR5 with a last-chapter guard), **Audio** (cycle `1→…→N→1` preserving
  subtitles), **Subtitles** (`Off→1→…→N→Off` preserving audio), and **Main
  Menu** (`PopUpMenuOff` + `JumpTitle 0`) buttons using HDMV `SetStream` + GPR
  commands. Existing discs are unchanged while the option is off. The
  corrected preloaded sub-path pop-up passed on all four reference players
  (Samsung UBD-KM85C, Panasonic DP-UB420, Sony BDP-BX37, Samsung BD-J6300);
  use `laserlab init --popup-diagnostic <dir>` to generate a two-audio,
  two-subtitle BD-RE diagnostic preset.
- **Six menu templates**: `classic`, `minimal`, `cinema`, `noir`, `ocean`,
  and `forest`
- **Menu styling overrides**: accent color, heading color, background dimming,
  heading scale, and button corner radius, all applied consistently to the
  main, Scenes, and title-list menus. Long headings wrap to at most two lines
  and shrink to stay clear of the subtitle/buttons, and long button labels
  shrink to fit.
- **Visual scene/timeline editor** with draggable markers, wider thumbnail
  cards with stacked timestamp controls and full-width editable scene-title
  inputs, **Import Chapters (N)** with Replace/Merge, ±1s nudges,
  add/remove/sort, auto chapters, paginated Scenes menu previews, tighter
  header action spacing, and inline validation before building
- chapter marks and a scene-menu grid with thumbnails
- a main menu with a background picture and optional background music
- still HDMV menus that hold their last picture instead of running an infinite
  HDMV VM loop, which strict hardware players handle better. Background music
  plays for the menu clip's length.
- BDMV folder output; ISO packing is limited to the `BDMV` and `CERTIFICATE`
  folders so shared output locations never sweep unrelated sibling files into
  the image
- **Output-folder guardrail**: `Home`, `Desktop`, `Downloads`, and `Documents`
  cannot be used directly as the build output; validation explains the issue
  and the inspector offers a one-click project-named subfolder
- **native UDF 2.50 ISO writer in Rust** (no Python `udfkit` or `genisoimage`
  dependency)
- **Hardware H.264 Blu-ray encoding**: **Encode & Output → Encoder** offers
  **Auto (GPU if available)**, **x264 (Software — Best Quality)**, **NVIDIA
  NVENC**, **Intel QSV**, and **VA-API**, with background hardware detection
  and status badges. GPU encodes enforce High profile / Level 4.1, closed GOP,
  1-second keyframe intervals, strict IDR/forced keyframes for chapter
  seeking, VBV rate control below 40 Mbps (30,000k buffer), and BT.709 color
  tags, `-color_range tv`, and Level 4.1 DPB bounds (NVENC `-dpb_size 4`;
  QSV `-max_dec_frame_buffering 4 -refs 2`; VA-API `-b_depth 1 -bf 2`), with
  post-encode `refs > 4` rejection for 1080p. **Auto** and unavailable/failed
  explicit hardware encoders fall back cleanly to x264 with a Build Log line;
  cached x264 fallback encodes are reused on subsequent builds. GPU encoding
  is limited to Blu-ray-valid cadences (1080p23.976/24 and 720p50/59.94);
  other rates use x264. `--encoder` overrides the setting from `build` and
  `diagnostic` CLI commands. **Re-detect GPU** in Encode & Output re-probes
  hardware after driver changes. Fast x264 encodes use the `veryfast` preset,
  preserving High profile / Level 4.1 instead of downgrading to Constrained
  Baseline.
- **Smart 1080p filter bypass**: when a title is already exact 1920×1080
  square-pixel progressive limited-range `yuv420p` with matching
  `r_frame_rate`/`avg_frame_rate` (and no active source transform), encoders
  skip the redundant CPU `scale`/`pad`/`fps` filter graph. Full-range
  (`pc`/`jpeg`) and 10-bit SDR `yuv420p10le` sources get explicit
  limited-range BT.709 normalization (`in_range=full:out_range=tv`, no
  scale/pad) instead of metadata relabeling; missing frame-rate metadata falls
  back to the full filter graph. Short menu clips remain x264.
- **Deterministic cancellation & clean shutdown**: tsMuxeR muxing, ffmpeg
  encodes, cache installs, and BDMV staging check cancellation before
  committing/renaming; GUI exit sets cancel, kills tracked ffmpeg/tsMuxeR
  children, stops probe/thumbnail workers, and performs bounded joins so
  Windows cache temp files are never left locked. Stale `.movie-*.tmp` files
  older than an hour are cleaned automatically during cache setup.
- **Windows-friendly startup & bundled tools**: running `laserlab` /
  `LaserLab.exe` with no arguments opens a blank studio state instead of
  failing clap parsing; passing a `.toml` path directly opens that project in
  the GUI, and `laserlab gui` accepts an optional project path. Bundled tools
  (`ffmpeg`, `ffprobe`, `tsmuxer`) resolve relative to the running executable
  before `PATH`, so Explorer/PrismaDock launches from any working directory
  find `tools\tsmuxer.exe`. Windows GUI-subsystem startup errors and panics
  are written to `%LOCALAPPDATA%\LaserLab\startup.log` and shown in a native
  `MessageBoxW` dialog instead of exiting silently. `laserlab info` reports
  detected hardware encoders and the resolved encoder choice.
- **Studio workstation editor** (`laserlab-gui` / `LaserLab.exe`, v0.7.1
  "Applejack"): cobalt-and-slate theme (`TWILIGHT_COBALT` / `TRIXIE_COBALT` /
  `DJ_PON3_CYAN` palette plus `APPLEJACK_AMBER` / `APPLEJACK_GOLD` release
  accents and historical Pinkie accents), top toolbar with clickable
  `v0.7.1 "Applejack"` release badge, **Presets** menu, and **Open Output
  Folder** action,
  three-pane layout (Disc Summary + Titles/Episodes navigator with a
  Special Features section and `+ Add Special Feature`, center live 16:9 menu
  monitor with preview tabs and a horizontal Scenes & Timeline deck, right
  2x2-tab inspector), and bottom build-action/log dock. Tabs: **Title /
  Episode**, **Audio & Subtitles**, **Menu & Branding**, **Encode & Output**.
  Responsive down to 1280×720. Includes project open/save, recent projects,
  undo/redo, autosave crash recovery, native file pickers, source probing,
  validation, template/resolution selection, menu styling, background framing
  controls, interactive button-layout editing, visual scene editing,
  multi-title and TV-series editing (Disc mode toggle, Series settings,
  per-episode metadata, Batch Add Episodes with natural sort/filename
  parsing/sidecar matching, Apply Track & Chapter Rules, Series Main/Episode
  Grid/Scenes previews), Special Features and Setup preview tabs, bonus-clip
  type selection, SRT subtitle styling, colored track/readiness badges, live
  build log, progress and cancellation, project presets, multi-disc season
  splitting, free-space preflight dialogs, plus the Encoder selector with
  detected-GPU badges and fallback warnings. The version pill cycles Applejack
  studio quotes on click; right-click or double-click (or the hover-tooltip
  Codename Timeline link) opens the Release Codenames modal without touching
  project state.
- portable Windows ZIP packaging with bundled `ffmpeg.exe`, `ffprobe.exe`, and `tsmuxer.exe`

Burning is intentionally left to an external disc burner: LaserLab writes the
BDMV folder and ISO and does not drive an optical drive. The ISO workflow has
been tested with **ImgBurn** on Windows (all earlier hardware test discs) and
**K3b** on Linux (`Videos.iso` and the v0.5.4 policy disc, on the same
HL-DT-ST BD-RE WH16NS40 burner; K3b's full policy-disc readback SHA-256 matched
the ISO). K3b is the tested Linux burning option; ImgBurn is the tested
Windows option.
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
- optional hardware H.264 encoding: `ffmpeg` built with `h264_nvenc`,
  `h264_qsv`, or `h264_vaapi` plus a supported GPU/driver (Auto falls back to
  x264 when unavailable)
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
# With no arguments, laserlab / LaserLab.exe opens a blank studio state;
# a single .toml path opens that project directly in the GUI:
cargo run --
cargo run -- samples/demo/project.toml
```

or, for the Windows package, run `LaserLab.exe` (optionally with a
project file as its argument). On Linux, release binaries are built at
`target/release/laserlab-gui` and `target/release/laserlab`.

Build from the command line:

```bash
cargo run -- build path/to/project.toml
cargo run -- build path/to/project.toml --iso
cargo run -- build path/to/project.toml --fast --keep-work
cargo run -- build path/to/project.toml --encoder auto   # or x264|nvenc|qsv|vaapi
cargo run -- diagnostic path/to/project.toml --encoder nvenc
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
  `[menu.layout]` and apply to authored menus as well as previews. When
  Special Features / Audio & Subtitles buttons are present, the Main Menu
  reflows and those extra buttons are template/geometry-positioned rather than
  dragged.
- **Background framing**: with a background picture selected, use **Menu &
  Branding → Background Framing** sliders (Scale, Horizontal Pan, Vertical
  Pan) and **Reset Framing**. Enable **Pan Background in Preview** or hold
  **Shift** and drag inside the live preview monitor to pan; layout-editor
  handles keep priority while editing buttons.
- **Preview tabs**: Movie mode offers **Main Menu**, **Scenes**, **Title
  List** (when more than one main title exists), plus **Special Features**
  and **Setup** when those menus are enabled and authored; TV Series mode
  offers **Main Menu**, **Episode Grid** (page chips plus a **Detail** toggle),
  **Scenes** (the selected episode's scene grid), plus **Special Features**
  and **Setup** when active. Special Features previews include page chips for
  the 2×2 bonus-clip pages.
- **Special Features authoring**: enable **Special Features** in **Menu &
  Branding → Special Features & Setup**, then use the sidebar's **+ Add
  Special Feature** picker or switch a clip's **Clip type** between **Main
  feature/episode** and **Special feature** in **Title / Episode**. Selecting a
  bonus clip shows a compact clip placeholder in the timeline deck (scenes are
  authored only for main features/episodes).
- **Studio quotes and Release Codenames**: left-clicking the `v0.7.1 "Applejack"`
  pill cycles a short Applejack status-bar quote (also previewed on hover) without
  creating undo history or dirtying the project. Right-click or double-click
  the pill — or click **Codename Timeline** in the hover tooltip — to open the
  **Release Codenames** modal, showing past, current, and planned codenames.
- **Multi-disc TV seasons**: in Series mode, open **Title / Episode → Multi-Disc
  Season** and click **Split Season Across Discs…**. The splitter shows a clear
  no-split summary if the season fits on one disc, or writes per-disc project
  files and shows a summary modal with episodes, runtime, Smart Bitrate,
  estimated ISO/budget, project file, and output folder for each disc.
- **Project presets**: use the toolbar **Presets** menu or **Encode & Output →
  Project Presets** to apply built-in/user presets, save the current settings,
  or delete user presets. **Save Current…** opens a naming modal with overwrite
  confirmation.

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
./scripts/smoke-audio.sh    # tsMuxeR mux: AC-3/DTS/TrueHD copy, coreless E-AC-3 dual AC-3+E-AC-3/keep/transcode, language tags, FLAC->LPCM, AAC->AC-3
./scripts/smoke-menus.sh    # all six menu templates with branding overrides
./scripts/smoke-subtitles.sh # SRT -> PGS authoring, tsMuxeR mux, FFmpeg decode check
./scripts/smoke-series.sh   # TV Series: pagination, detail submenus, scene grids, GPR0 graph, Smart Bitrate
./scripts/smoke-popup.sh    # preloaded IG pop-up sub-path build, SubPath/STN/CLPI/EP-map checks, libbluray/hdmv-menus
./scripts/smoke-v04.sh      # v0.4.0 Movie + Series: Special Features pagination/return routing, Setup SetStream menus, background framing, bytecode graph
```

`cargo test` (200 tests: 195 library + 5 CLI) covers the release codename quotes and
`RELEASE_TIMELINE` (`src/version.rs`), embedded `ffprobe` chapter parsing,
embedded subtitle stream parsing/normalization, sanitized unique extraction
paths, real FFmpeg text-subtitle extraction into `subtitles/`,
scene title alignment/import clamping, paginated Scenes playlist allocation,
in-movie pop-up IG generation, preloaded sub-clip CLPI/MPLS and STN-table
registration, HDMV command bytecode and simulated audio/subtitle/next-chapter
cycles (PopUpMenuOff/LinkMK/SetStream/JumpTitle), background transform clamping/math,
`SetStream` bytecode, Movie and Series Special Features/Play All exclusion and
navigation graphs, project schema defaults/validation/round-trips (including
shared output-root guardrails), template reflow and extra-button navigation,
theme palette constants, track/subtitle badge labels, strict PGS
authoring/timing/RLE invariants, DTS-passthrough vs removed synthetic DTS-encode
validation, tsMuxeR E-AC-3 core parsing and probe metadata, coreless E-AC-3
policy expansion/ordering/labels/warnings/bitrate calculation, Copy +
`transcode_ac3` rejection, 8-stream expansion limit, cache-key policy
isolation, M2TS/PES bounds/partial-read safety, transactional output rollback,
nanosecond cache keys, ISO packing filtered to `BDMV`/`CERTIFICATE`, GUI
build-blocker/probe validation parity, long audio-source label truncation,
1080p filter-bypass decisions, NVENC/VA-API/QSV Blu-ray command flags,
DPB/refs validation, TV-range/BT.709 normalization, fallback/cache reuse,
cancellable process/mux install behavior, fast x264 High-profile presets,
bundled-tool lookup, zero-argument/direct-path CLI invocation, stale cache-temp
cleanup, and 16:9 preview fitting.
The GUI is visually checked in Movie and TV Series modes down to `1280×720` (including Special Features, Setup,
framing sliders/drag, and the Release Codenames modal).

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
# Optional v0.4.0 disc-level extras (defaults omit them when saving):
special_features = true    # author Special Features menu when bonus clips exist
setup_menu = "auto"        # auto | on | off (interactive Audio & Subtitles page)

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
# Optional background framing (defaults = legacy cover fit):
# bg_scale = 1.0           # 0.50 to 3.00; 1.0 = cover fit
# bg_offset_x = 0.0        # -1.0 to 1.0; positive moves image right
# bg_offset_y = 0.0        # -1.0 to 1.0; positive moves image down
# Optional in-movie pop-up menu (IG stream; default false):
# popup_menu = true        # per-title override: popup_menu = true|false under [[titles]]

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
encoder = "x264"             # auto | x264 | nvenc | qsv | vaapi

[[titles]]
name = "Main Feature"
video = "feature.mp4"
chapters = [0.0, 60.0, 120.0]
# Optional scene titles aligned with chapters (blank entries show "Scene N"):
scene_titles = ["", "Opening", "Act 2"]
# popup_menu = false        # optional per-title override of [menu] popup_menu
menu_title = "Main Feature"
menu_subtitle = "A personal Blu-ray"

[[titles.audio]]
source = 0                 # 0-based source audio stream index
language = "eng"
mode = "auto"              # auto | copy | encode
codec = "auto"             # auto | ac3 | lpcm (used when encoding; DTS and E-AC-3 are not encode targets)
# coreless_eac3_policy = "dual_ac3_fallback" # dual_ac3_fallback (default) | keep_eac3_only | transcode_ac3
# bitrate = 640000         # optional for encoded lossy targets (default 192k stereo / 640k 5.1)

[[titles.audio]]
source = 1
language = "spa"
mode = "copy"              # require untouched passthrough

[[titles.subtitles]]
file = "feature_en.sup"    # imported PGS .sup stream, or an .srt to author PGS
language = "eng"
# label = "Full SDH"       # optional display label (prefilled from embedded streams)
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
kind = "special_feature"   # "feature" (default) | "special_feature"
```

- `chapters` are seconds; the first point is the start of the title. Movie
  mode supports up to 9 main feature titles, TV Series mode supports up to 24
  main episodes, and each title/episode supports up to 99 scene markers
  (`MAX_SCENES = 99`). Scenes menus author clean 9-button pages with Prev Page /
  Next Page / Back when a title has more than 9 scenes; all chapter points stay
  in the `.mpls` marks list. `scene_titles` is an optional parallel array
  aligned with `chapters` (index 0 is the start marker); blank/missing entries
  display `Scene N`, and template rendering ellipsizes long titles to fit the
  button. Embedded source chapters can be imported from the Scenes & Timeline
  toolbar or Title inspector. Special Features clips are tracked separately
  (up to 12, `MAX_SPECIAL_FEATURES`) and do not count against the main
  feature/episode limits. Scene markers must be at least 0.25s apart and before
  the end of the title; the editor timeline and scene cards enforce and display
  these rules.
- `[menu] popup_menu` defaults to `false` (existing projects/discs are
  unchanged). Set it to `true` to add the optional preloaded in-movie HDMV IG
  pop-up sub-path to feature/episode/movie playlists, or override per title with
  `popup_menu = true|false` under `[[titles]]`. The corrected pop-up bar
  passed hardware validation on all four reference players;
  `laserlab init --popup-diagnostic <dir>` generates the two-audio/two-subtitle
  BD-RE diagnostic preset.
- `special_features` defaults to `false`; `kind` on each `[[titles]]` entry
  defaults to `"feature"` and accepts `"feature"` or `"special_feature"`.
  Marking any clip `"special_feature"` while `special_features = false` is a
  validation error. Bonus clips are excluded from the Main title list, episode
  grids/counts, and Play All, appear on paginated Special Features pages (4
  cards per 2×2 page with thumbnail, title, runtime, Prev/Next Page, and Main
  Menu) reachable from the Main Menu only when the feature is enabled and at
  least one bonus clip exists, return to their Special Features page after
  playback, and are included in Smart Bitrate duration/audio budgets.
- `setup_menu` defaults to `"auto"` (`"auto" | "on" | "off"`). `auto` includes
  the **Audio & Subtitles** Setup menu when any main feature/episode has more
  than one audio track or at least one subtitle track; `on` always includes it
  and `off` never does. Bonus clips do not trigger `auto`. Setup buttons encode
  HDMV `SetStream`: audio buttons select PSR1 audio (streams 1..N) and turn
  subtitles off; subtitle buttons select PSR2 subtitles (0 = off, 1..N) without
  changing PSR1 audio. Each selection returns to the Setup page; **Back to Main
  Menu** jumps to the Main Menu root. The Main Menu gets an Audio & Subtitles
  button when the Setup page is active.
- Background framing keys under `[menu]`: `bg_scale` (0.5–3.0, default 1.0;
  1.0 matches the legacy cover fit), `bg_offset_x` and `bg_offset_y` (−1.0–1.0,
  default 0.0, positive moves the image right/down). The deterministic
  transform runs before `background_dim`, headings, cards, and buttons in both
  previews and burned menu clips; zooming below cover size exposes the
  `#10131A` canvas color. Out-of-range or non-finite values are rejected. All
  v0.4.0 defaults are omitted when saving so legacy projects keep their shape.
- If a title has no `audio` entries, its first source audio track is used in
  Auto mode (or a silent AC-3 track if the video has no audio).
- Audio modes: `auto` copies compatible streams unchanged and otherwise uses
  LPCM for lossless sources (FLAC/PCM/TrueHD) or multichannel AC-3 for lossy
  sources; for coreless E-AC-3, `auto`/`copy` honor `coreless_eac3_policy`
  (default `dual_ac3_fallback`: generated AC-3 compatibility track first,
  untouched E-AC-3 second; `keep_eac3_only`: untouched E-AC-3 only with a
  strict-player warning; `transcode_ac3`: single AC-3 compatibility track).
  `copy` demands bitstream passthrough, allows dual-fallback/keep-only on
  coreless E-AC-3, and rejects `transcode_ac3` as contradictory; `encode`
  converts to the selected `codec` (`ac3` or `lpcm`) and ignores the coreless
  policy. DTS/DTS-HD/DTS-HD MA and E-AC-3 are passthrough-only: synthetic DTS
  encoding was removed in v0.4.1 and E-AC-3 encoding was removed in v0.5.3
  (FFmpeg cannot produce Blu-ray DD+ with an embedded AC-3 core).
  `mode = "encode"` with `codec = "dts"` or `codec = "eac3"` is rejected with
  a clear validation error. Legacy `codec = "dts"` / `codec = "eac3"` entries
  in `auto`/`copy` project files still load. Channel counts are preserved up
  to each codec's limit; 7.1 downmixes to 5.1 for AC-3 with a warning.
- DTS-HD MA/HR, DTS, TrueHD/Atmos, and Blu-ray-compliant E-AC-3/DD+ (with an
  interleaved AC-3 core) are copied bit-for-bit and muxed by tsMuxeR with
  Blu-ray primary-audio PES framing (`0xFD` extended stream IDs; TrueHD/Atmos
  is paired with a generated AC-3 compatibility core in the same elementary
  stream so it is carried as `0x76`/`0x72` PES). E-AC-3 sources are probed
  with tsMuxeR for `core N Kbps`; compliant DD+ (`core > 0Kbps`) passes
  through untouched, while coreless E-AC-3 (`core 0Kbps`) follows
  `coreless_eac3_policy`. Audio meta lines carry `lang=<code>`; dual-fallback
  order puts generated AC-3 first (PID/stream type `0x81`) and untouched
  E-AC-3 second (`0x84`) with the same language. The Setup menu's expanded
  audio options/labels (`English — AC-3 5.1 (Compat)`, `English — E-AC-3
  5.1`), `SetStream` indices, and silent placeholder streams follow the
  expanded stream list; Smart Bitrate and ISO estimates include the companion
  AC-3 bitrate. Real DTS 5.1 core, DTS-HD MA/HR, TrueHD/Atmos with generated
  AC-3 core, and multichannel LPCM have been validated on target
  players/receivers; see the hardware notes above.
- `subtitles` accepts either an imported HDMV PGS `.sup` stream (used
  unchanged) or a UTF-8 `.srt` file, plus an optional `label`. Embedded
  subtitle streams can also be imported from the source video in Audio &
  Subtitles: extracted tracks are written to the project's `subtitles/`
  folder with their normalized language and source title label prefilled.
  SRT cues are converted to PGS bitmaps at build time with the bundled DejaVu Sans font, automatic safe-area wrapping,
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
  settings; 720p output stays progressive. GPU encoding falls back to x264 for
  that 1080p fake-interlaced cadence; GPU is used for 1080p23.976/24 and 720p.
- `encoder` selects `auto`, `x264` (default; best compression efficiency),
  `nvenc`, `qsv`, or `vaapi`. Auto uses the best detected GPU encoder
  (NVENC → QSV → VA-API) and falls back to x264 when none is available or GPU
  initialization/encoding fails. CLI `build`/`diagnostic` accept
  `--encoder auto|x264|nvenc|qsv|vaapi`.
- Input video authors 8-bit SDR Blu-ray H.264. HDR and >8-bit formats are
  rejected except 10-bit SDR 4:2:0 (`yuv420p10le`), which is converted to
  8-bit `yuv420p` (no scale/pad when already exact 1080p).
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
total_discs = 3              # optional; shown as "Disc 1 of 3"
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

- The **Series Main** menu shows `series_title`, a `Season X · Disc Y [of Z]`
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
- Smart Bitrate and disc-size estimates sum every episode, bonus clip, and
  their audio tracks, exactly like multiple movie titles.
- Special Features and the Setup menu work in Series mode too. Bonus clips
  (`kind = "special_feature"`) are excluded from the episode grid, detail
  pages, episode counts, and Play All; Series Main gets Special Features /
  Audio & Subtitles buttons, bonus-clip playback returns to the Special
  Features page, and Setup `auto` considers only main episodes.

## What is implemented

- Title `.m2ts` output: FFmpeg/x264 produces raw elementary streams and
  tsMuxeR multiplexes the Blu-ray transport stream (separate `0x1001` PCR,
  HDMV PMT descriptors, and `0xFD` primary-audio PES framing for AC-3,
  E-AC-3, DTS/DTS-HD, TrueHD/Atmos, and LPCM); the Rust pipeline writes the
  HDMV navigation and menu BDMV on top
- Coreless E-AC-3 compatibility policy: tsMuxeR probe detects `core 0Kbps`
  vs `core > 0Kbps`; compliant DD+ passes through untouched, while coreless
  E-AC-3 supports `coreless_eac3_policy = "dual_ac3_fallback"` (AC-3 compat
  first + untouched E-AC-3 second), `"keep_eac3_only"` (with strict-player
  warning), and `"transcode_ac3"` (single AC-3 track). Generated AC-3 uses
  6ch/640k, 2ch/384k, or 1ch/192k; expanded streams are counted by Smart
  Bitrate, appear in Setup labels/`SetStream`/placeholder streams, and are
  included in the cache key; E-AC-3 remains unavailable as an encode target
- `index.bdmv`, `MovieObject.bdmv`, playlists (`MPLS`), clip info (`CLPI`)
- HDMV Interactive Graphics (ICS/PDS/ODS, RLE, palette, button commands)
- chapter EP-map/key-frame selection
- first play and top menu
- BDMV backup files
- project-wide 1080p/720p and six built-in templates, plus per-project menu
  styling overrides (accent/heading colors, background dimming, heading scale,
  button corner radius)
- visual scene/timeline editor with thumbnail cards, stacked full-width
  editable scene-title inputs, editable times, **Import Chapters (N)** from
  embedded source chapters (Replace/Merge), draggable timeline markers,
  add/remove/sort times, ±1s nudges, auto chapters, paginated 9-button Scenes
  menu pages, compact header toolbar spacing, and validation
- optional in-movie pop-up IG menu (`[menu] popup_menu` / per-title override):
  bottom-bar Resume / Next Chapter / Audio / Subtitles / Main Menu commands in
  a preloaded `SubPath_type=3` IG sub-clip with MPLS/CLPI/STN registration and
  the `init --popup-diagnostic` BD-RE diagnostic preset (hardware-validated
  on all four players)
- multiple titles with per-title main/scenes menus and a title-selection menu
- Studio workstation GUI (v0.7.1 "Applejack", building on the v0.3.0 three-pane
  redesign): cobalt-and-slate theme with named `TWILIGHT_COBALT` /
  `TRIXIE_COBALT` / `DJ_PON3_CYAN` accents plus amber/gold
  `APPLEJACK_AMBER` / `APPLEJACK_GOLD` release accents (and historical Pinkie
  accents), top toolbar with Presets menu, 250px Disc Summary +
  Titles/Episodes + Special Features navigator, live 16:9 monitor preview with
  Special Features/Setup tabs and background panning, horizontal Scenes &
  Timeline deck (with bonus-clip placeholder), 350px four-tab inspector with
  clip-type, Special Features/Setup policy, and background framing controls,
  bottom build action bar with collapsible log drawer, track/readiness pills,
  clickable release-codename version badge with Applejack studio quotes,
  multi-disc season splitting, project presets, free-space preflight,
  completion-aware Open Output Folder, and the Release Codenames timeline
  modal, plus hardware-encoder selection and background detected-GPU badges
- Debian-style release-codename system (`src/version.rs`): 0.4.0–0.4.3 are
  `"Rarity"`, 0.5.0–0.5.5 are `"Rainbow"`, 0.6.0–0.6.1 are `"Pinkie Pie"`,
  0.7.0–0.7.1 are `"Applejack"`, and 0.3.0 was `"Twilight"`. Planned milestones are
  0.8.0 `"Fluttershy"`, 0.9.0 `"Spike"`, 1.0.0 `"Trixie"`, 1.1.0
  `"Sunset Shimmer"`, and 2.0.0 `"Starlight"` (4K UHD Blu-ray, starting the
  2.x villain codename arc); past codenames stay listed in
  `RELEASE_TIMELINE` and the in-app modal/docs tables
- Toggleable Special Features menu with paginated 2×2 bonus-clip cards,
  Prev/Next/Main navigation, return-to-page playback routing, exclusion from
  main title lists/episode grids/Play All, and Smart Bitrate inclusion
- Interactive Audio & Subtitles Setup menu with HDMV `SetStream` buttons for
  PSR1 audio and PSR2 subtitles/off plus Back to Main Menu, controlled by
  `setup_menu = "auto" | "on" | "off"`
- Deterministic background framing (`bg_scale`, `bg_offset_x`, `bg_offset_y`)
  shared by previews and burned menus, with GUI sliders, Reset Framing, and
  Pan Background toggle/Shift-drag
- TV Series mode with up to 24 episodes: Series Main, paginated episode grids
  (4 or 6 per page), optional episode detail submenus and per-episode scene
  grids, and `GPR0`-driven Play All / single-episode navigation; v0.7.0 adds
  multi-disc season splitting into `Disc_N` projects/outputs with
  `total_discs` and "Disc X of Y" series subtitles
- GUI TV-series workflow: Batch Add Episodes (natural sort, filename parsing,
  sidecar matching) and Apply Track & Chapter Rules (audio configs, subtitle
  styling/languages, proportional chapters)
- multiple AC-3 / E-AC-3 / DTS / TrueHD / LPCM audio tracks with bit-exact
  passthrough for compatible codecs and multichannel lossless/lossy fallbacks
- subtitle tracks from imported PGS `.sup` files, authored from `.srt` text
  (bundled-font rendering, wrapping, outlines, position, margin, and color
  overrides), or imported from embedded video subtitle streams into
  `subtitles/` with automatic language/label wiring
- native UDF 2.50 ISO writer with metadata partition and mirror, transactional
  BDMV/CERTIFICATE/ISO/M2TS replacement with `.bak` rollback, bounds-checked
  M2TS/PES parsing, partial-read-safe BDAV scanning on network shares, and
  nanosecond-resolution encode cache keys
- portable Windows packaging with bundled FFmpeg, tsMuxeR, and icon/version
  resources

## Roadmap

See [FEATURE_MAP.md](FEATURE_MAP.md) for the detailed feature map, including:

- **Next validation work**: Samsung BD-J6300 run of the v0.5.4 coreless
  policy disc, QSV hardware playback, and core+extension Blu-ray DD+
  passthrough from a compliant source. `minimal`/`ocean` templates and
  non-classic Series layouts are deferred until after 0.6.0 features, before
  v1.0.0.
  NVENC/x264/VA-API 1080p, `noir`/`cinema`/`forest` templates, coreless
  E-AC-3 policies, TrueHD/Atmos + AC-3 core, DTS-HD HR, multichannel LPCM,
  720p authored PGS, and ImgBurn/K3b burning have passed on available
  hardware (see above).
- **Subtitle upgrades**: GUI preview, bold/italic/font choices, overlap handling,
  timing offsets, forced subtitles, and richer text subtitle formats.
- **Menus and navigation**: per-title backgrounds, deeper custom layouts,
  motion menus, and movie-mode pagination beyond 9 main titles (the interactive
  Setup and Special Features pages landed in 0.4.0; scene pagination in clean
  9-button pages landed in 0.6.0; TV Series pagination up to 24 episodes landed
  in 0.2.0/0.3.0).
- **Platform work**: Linux packaging, macOS, Windows installer/signing, and
  eventual UHD/HDR and BD-J considerations.
- **Release work**: GitHub publication and CI, packaging and release automation,
  documentation, localization, and accessibility.

## License

LaserLab is MIT licensed; see [LICENSE](LICENSE). Bundled FFmpeg is GPLv3,
bundled tsMuxeR is Apache-2.0, and the embedded DejaVu fonts are distributed
under the Bitstream Vera/DejaVu license (see `packaging/DEJAVU-LICENSE.txt` and
the `LICENSES/` folder in the Windows package).
