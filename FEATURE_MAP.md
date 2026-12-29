# LaserLab Feature Map

**Status: early preview (0.5.2 "Rainbow").** LaserLab is published as an
early preview on GitHub. This file tracks what is implemented, what has been validated on
real players, and what remains to be built.

Legend:

- **Done** — implemented and covered by automated tests/smoke checks.
- **Hardware-validated** — confirmed by playback on physical Blu-ray players.
- **Needs hardware validation** — implemented and software-verified, but not yet
  checked on physical players/receivers.
- **Planned** — not implemented yet.

## 1. Core Blu-ray authoring

| Area | Status | Notes |
| --- | --- | --- |
| HDMV-only authoring (no Java/BD-J) | Done + Hardware-validated | Original menu/Play/Scenes pipeline validated on Samsung BD-J6300, Samsung UBD-KM85C, Sony BDP-BX37, and Panasonic DP-UB420. |
| 1080p / 720p H.264 | Done + Hardware-validated | 23.976, 24, 25, and 29.97 fps; 25/29.97 at 1080p use fake-interlaced BD-compatible settings. |
| Title `.m2ts` multiplexing with tsMuxeR | Done + Hardware-validated | FFmpeg produces raw elementary streams; tsMuxeR writes the Blu-ray transport stream. Full-length movie with DTS-HD MA passed hardware playback. |
| `index.bdmv`, `MovieObject.bdmv`, MPLS, CLPI | Done + Hardware-validated | Rust-authored navigation and clip metadata. |
| Native UDF 2.50 ISO writer | Done | Pure Rust, no Python/`udfkit` dependency. ISO packing is allowlisted to top-level `BDMV` and `CERTIFICATE` directories; unrelated sibling files/folders in shared output locations are ignored (regression test compares an ISO built beside stray siblings to a control tree). |
| Hardware H.264 encoding (NVENC/QSV/VA-API) | Done, needs target-player validation | `[encoding] encoder = "auto" | "x264" | "nvenc" | "qsv" | "vaapi"` (default x264). Background/preflight probes run real tiny encodes with the production compliance flags; GUI builds reuse startup-detected support. NVENC/QSV/VA-API enforce High profile/Level 4.1, 8-bit 4:2:0, closed GOP, 1-second GOP, forced IDR/chapter keyframes, VBV (30,000k buffer, maxrate capped at 35 Mbps), `-color_range tv`, and Level 4.1 DPB bounds (NVENC `-dpb_size 4`; QSV `-max_dec_frame_buffering 4 -refs 2`; VA-API `-b_depth 1 -bf 2`), with post-encode `refs > 4` rejection for 1080p. Unavailable/failed GPU paths fall back to x264 with Build Log warnings; cached x264 fallback encodes are reused. Hardware output is validated before mux/cache; cache keys include backend/filter plan (CACHE_VERSION 17). Menus remain x264; GPU cadence gate allows 1080p23.976/24 and 720p50/59.94; other cadences use x264. Local NVENC/VA-API smokes verified; Samsung/Sony/Panasonic GPU-bitstream validation pending BD-RW. |
| Smart 1080p filter bypass | Done | `src/encode.rs` inspects probed dimensions, SAR, field order, required matching `r_frame_rate`/`avg_frame_rate`, pixel format, and color metadata. Exact 1920×1080 square-pixel progressive limited-range `yuv420p` skips CPU scale/pad/setsar/fps filters entirely (x264/NVENC) or keeps only GPU upload filters (VA-API/QSV). Full-range (`pc`/`jpeg`) and 10-bit SDR `yuv420p10le` sources use explicit `scale=in_range=full:out_range=tv:out_color_matrix=bt709` normalization plus BT.709 `setparams` rather than relabeling; HDR/other high-bit-depth formats stay rejected. Missing/failed average or r frame rate, mismatched size/fps/SAR, interlaced/unknown field order, and source transforms use the full filter graph. |
| BDMV staging and atomic output swap | Done | Failed/cancelled rebuilds leave the previous output intact. |
| Multi-title discs and title-list menu | Done + Hardware-validated | Up to 9 main feature titles in movie mode; special feature clips are excluded from main title lists and counts. Classic-template title-list layout validated on the older test discs; non-classic template variants pending BD-RW checks. |
| TV Series mode (up to 24 episodes) | Done + Hardware-validated | `disc_mode = "series"` + `[series]`; Series Main (`Play All` + `Episodes`, plus optional `Special Features` / `Audio & Subtitles`), paginated 4-card (2x2) or 6-card (3x2) episode grids with thumbnails, `E01 · Title`, `MM:SS` runtime and Prev/Next/Main navigation, optional episode detail submenus (thumbnail, synopsis, Play Episode, Scenes/Chapters, Back to Episodes), per-episode scene grids, `Season X · Disc Y` subtitle. Bonus clips are excluded from episode grids, counts, and Play All. Series navigation/buttons validated on the older hardware test discs (classic template); non-classic template layouts pending BD-RW checks. |
| Series `GPR0` playback state machine | Done + Hardware-validated | `GPR0 = 1` Play All chains every episode and resets after the finale; `GPR0 = 0` returns to the episode's own page; First Play, Top Menu, Main Menu and Play/Scenes buttons reset/set `GPR0 = 0`. Bytecode, graph, simulator and smoke checks pass; hardware playback confirmed that Play All played all episodes back-to-back without visiting menus. |
| Series authoring workflow | Done | GUI Disc mode selector, Series settings, per-episode metadata, Batch Add Episodes (natural sort, filename parsing/cleaning, probing, same-basename `.srt`/`.sup` sidecar matching), Apply Track & Chapter Rules (Episode 1 audio configs; subtitle language/style while keeping files; proportional chapter points; bonus clips untouched), Series Main/page/detail/Special Features/Setup previews; Smart Bitrate sums all episodes, bonus clips, and audio tracks. |
| Bounds-checked M2TS/PES parsing & cache self-heal | Done | Fallible `parse_pts`, adaptation/pointer/section/PES header bounds checks; corrupt cached clips return clean errors and re-encode automatically. |
| Transactional output replacement | Done | `BDMV.bak`/`CERTIFICATE.bak`, `<name>.iso.bak`, and M2TS `.bak` backup/restore transactions with rollback on rename failure; covered by regression tests. |
| Partial-read-safe BDAV I/O & nanosecond cache keys | Done | `read_full_chunk` loops short reads on NAS/SMB shares for scan/PCR/PMT paths; cache keys use full nanosecond mtimes (`CACHE_VERSION 15`). |
| Background GUI media probing | Done | `TitleProbeWorker` probes sources off the egui UI thread with generation/path stale-result guards and per-title Probing indicators. Results flow into the shared validation pass that drives row errors, readiness pill, dock status, and build start. `EncoderProbeWorker` detects GPU encoders at startup with a stop flag; its cached support is passed into GUI builds to skip redundant preflight probes. GUI shutdown signals/joins probe and thumbnail workers. |
| Deterministic cancellation & clean shutdown | Done | `util.rs` tracks active child processes; tsMuxeR muxing and ffmpeg encodes run through cancellable/tracked helpers that kill and reap children on cancel. Cancellation is checked immediately before muxed-title install, cache rename, and every BDMV staging commit (including no-menu). `GuiApp::on_exit`/Drop cancels the build, terminates active ffmpeg/tsMuxeR children, and performs bounded joins so Windows cache temp files are not left locked. Stale `.movie-*.tmp` files older than one hour are cleaned during cache setup. |
| Windows zero-arg GUI startup & bundled tools | Done | `laserlab`/`LaserLab.exe` with no arguments opens a blank studio state; a direct `.toml` path opens that project; `laserlab gui [PROJECT]` keeps optional project support and all subcommands/flags are unchanged. Bundled tools resolve from `current_exe()` relative paths before cwd/`PATH` so PrismaDock/Explorer launches find `tools\tsmuxer.exe`. Windows GUI startup errors/panics write `%LOCALAPPDATA%\LaserLab\startup.log` and show a native `MessageBoxW` dialog; CLI parsing covered by 4 main-binary tests. |
| Fast x264 profile & CLI hardware diagnostics | Done | Fast title/menu encodes use `veryfast` instead of `ultrafast`, preserving High profile / Level 4.1; the Encode & Output panel has a **Re-detect GPU** button; `laserlab info` reports detected hardware encoders and the resolved backend/fallback. |
| Unified GUI build validation | Done | `revalidate_all()` runs one concrete validation pass over global project settings plus every title/episode/special-feature (including pending probes, missing media, audio source mapping, chapter checks, and validation errors). `build_blockers()`, `can_build()`, and `start_build()` all consume that same result; blocked build clicks log every blocker and show the first blocker in dock status instead of resetting probes or showing a generic message. |
| Shared output-folder guardrail | Done | `Project::validate_output_folder()` rejects outputs pointing directly at Home, Desktop, Downloads, or Documents (after canonicalizing/symlink resolution) with a project-named subfolder suggestion; enforced by CLI/build validation and surfaced in **Encode & Output** with a one-click **Use project subfolder** action. Project subfolders and other locations remain allowed. |
| 4K UHD Blu-ray (HEVC, HDR10/HLG/Dolby Vision) | Planned (2.0.0 "Starlight") | Requires 2160p pipeline, HDR handling, and AACS licensing considerations. |
| 3D Blu-ray / MVC | Planned | Not started. |
| 50/60 fps, interlaced sources, deinterlacing | Planned | Current fps set is limited and source handling assumes 8-bit SDR progressive-compatible input. |
| Smart disc-size targeting (BD-25/50/100/Custom) | Done | GUI + CLI smart bitrate calculator uses total runtime, exact/estimated audio rates, 150 MB reserve, 1.06 TS overhead, 4–35 Mbps clamp, and 40 Mbps mux headroom; live ISO estimate and warnings. Hardware validation pending. |
| Multi-angle / seamless branching playlists | Planned | Playlists are currently one play item per title. |

## 2. Audio

| Area | Status | Notes |
| --- | --- | --- |
| AC-3 copy/encode | Done + Hardware-validated | Hardware playback exercised in earlier discs; smoke tests cover copy and encode. |
| DTS / DTS-HD MA/HR copy | Done + Hardware-validated | Real 48 kHz DTS 5.1 core and DTS-HD MA 5.1 commercial passthrough validated on Samsung BD-J6300/UBD-KM85C, Panasonic DP-UB420 → Onkyo TX-RN555, and Sony BDP-BX37 (DTS core; AVR lacks DTS-HD/MA). DTS-HD HR still needs explicit player coverage. |
| TrueHD/Atmos copy with generated AC-3 core | Done, needs hardware validation | Correct `0xFD 0x76/0x72` framing and bit-exact TrueHD verified in software. |
| E-AC-3 copy/encode | Done, needs hardware validation | Software/bit-exact checks pass; player/receiver validation pending. |
| LPCM encoding (16/24-bit, multichannel) | Done, needs hardware validation | Lossless fallback path; multichannel LPCM playback pending hardware test. |
| DTS encode | Removed | Synthetic FFmpeg DTS encoder removed in v0.4.1 after hardware tests showed crashes/silence; `mode="encode"` + `codec="dts"` is rejected, while DTS/DTS-HD/MA passthrough copy remains. GUI no longer offers DTS as a Convert target. |
| Audio delay/trim, gains, custom downmix | Planned | Auto fallback downmixes only when a codec limit is exceeded. |
| Explicit default-audio-track selection | Planned | Player/order behavior could be made user-configurable. |
| Audio/subtitle setup menu page | Done + Hardware-validated | Top-level `setup_menu = "auto" / "on" / "off"` (default `auto`): `auto` includes it when any main feature/episode has more than one audio track or at least one subtitle track; bonus clips do not trigger `auto`. Dedicated **Audio & Subtitles** page adds a Main Menu button, HDMV `SetStream` buttons for PSR1 audio (selects audio + subtitles off) and PSR2 subtitles/off (`0` or 1..N without disturbing PSR1), re-enters Setup after each choice, and **Back to Main Menu**. Menu clips carry matching silent AC-3 and empty PGS placeholder streams so strict players retain PSR1/PSR2 selections. Validated on Samsung (Setup Audio 2/3 and subtitle switching); Movie + Series GUI/tests/`smoke-v04.sh` cover it. |

## 3. Subtitles and captions

| Area | Status | Notes |
| --- | --- | --- |
| PGS `.sup` import | Done + Hardware-validated | Commercial PGS streams display on Samsung BD-J6300/UBD-KM85C, Sony BDP-BX37, and Panasonic DP-UB420. |
| SRT → PGS authoring | Done + Hardware-validated | Pure Rust PGS writer with bundled DejaVu Sans, wrapping, multi-line cues, anti-aliased outlines, palette/RLE, 720p/1080p, top/middle/bottom positions, margins, and colors. Strict PGS fixes in v0.4.1: every RLE row (including last) ends with `00 00`, no leading empty epoch-start clear, HDMV graphics decode PTS/DTS lead. Validated on Samsung, Sony, and Panasonic; FFmpeg/tsMuxeR checks pass. |
| Subtitle style controls | Done | Font size, position, outline, margin, text color, outline color; GUI + TOML. |
| Subtitle preview in the editor | Planned | GUI currently has no rendered subtitle preview frame. |
| Bold/italic/font selection | Planned | Formatting tags are stripped; bundled regular DejaVu Sans is used for rendering. |
| Overlapping SRT cues | Planned | Currently rejected with a clear validation error; future options could merge, split, or shift them. |
| Timing offset / stretch, per-cue positioning | Planned | Track-wide timing offset and SRT position tags (`{\an8}`, etc.) are not implemented. |
| Forced subtitle flag / SDH styling | Planned | No forced flag or closed-caption styling support yet. |
| ASS/SSA and WebVTT input | Planned | Only `.srt` and PGS `.sup` are supported. |
| Large-SRT progress/cancel | Planned | Conversion is fast for normal files; very large subtitle files would benefit from progress and cancellation inside the encoder. |

## 4. Menus and navigation

| Area | Status | Notes |
| --- | --- | --- |
| Six menu templates | Done, partially hardware-validated | Classic validated on hardware. Minimal, Cinema, Noir, Ocean, and Forest are software/layout-tested and pending BD-RW checks. |
| Menu branding overrides | Done + Hardware-validated | Accent/heading colors, background dimming, heading scale, button radius; responsive heading and button fitting. Classic-template discs with these overrides passed hardware playback; non-classic template variants remain to be checked. |
| Scenes menu with thumbnails | Done + Hardware-validated | Original grid validated on hardware; new template layouts pending hardware check. |
| Visual scene/timeline editor | Done | Draggable timeline markers, cached thumbnails, ±1s nudges, add/remove/sort, auto chapters, inline validation. |
| Background picture + menu music | Done + Hardware-validated | Original pipeline validated; new templates pending check. |
| Background framing (`bg_scale`, `bg_offset_x/y`) | Done + Hardware-validated | Deterministic cover-fit × scale (0.5–3.0) plus normalized pan (−1..1, positive moves right/down), applied before `background_dim`/text/buttons in previews, burned Movie/Series menus, Setup/Special Features pages, and diagnostic builds; zoom-out exposes `#10131A`. Default `1.0/0.0/0.0` matches legacy cover crop. GUI sliders, Reset Framing, Pan Background toggle, and Shift-drag preview panning; passed on the older hardware test discs (`smoke-v04.sh` builds framed Movie/Series discs). |
| Special Features menu + bonus clips | Done + Hardware-validated | Top-level `special_features = true`, `kind = "special_feature"` on up to 12 bonus clips (separate from feature/episode limits). Bonus clips are excluded from main title lists, episode grids/counts, and Play All, still count toward Smart Bitrate, and play from paginated Special Features pages (4 cards/page, 2×2 grid, thumbnail/title/runtime, Prev/Next/Main). Playback returns to the clip's page (Movie and Series, no `GPR0` chain). Main Menu gets Special Features when enabled with clips; GUI sidebar section/`+ Add Special Feature`, clip type selector, timeline placeholder, preview tabs. Special Features menu and return routing passed on the older hardware test discs. |
| Still HDMV menus | Done + Hardware-validated | Stops after the menu clip instead of running an infinite VM loop. |
| Custom button layout editor | Done | Drag Play/Scenes/Titles on the Main preview and Back on the Scenes preview; saved as `[menu.layout]` logical rects; Reset restores template positions. Moving only (no resize); title-list buttons and v0.4.0 Special Features / Audio & Subtitles extras stay template/geometry-positioned. |
| TV Series menus | Done + Hardware-validated | Series Main (title + `Season X · Disc Y`), paginated episode grid (4 or 6 cards per page, cached thumbnails, `E01 · Title`, `MM:SS` runtime, Prev/Next only when valid, Main Menu), optional episode detail pages (thumbnail, runtime, synopsis, Play Episode, Scenes/Chapters, Back to Episodes) and per-episode scene grids. D-pad wiring covered by layout/graph tests; Series mode buttons/navigation and Play All passed on the older hardware test discs (classic template). Non-classic template layouts pending BD-RW checks. |
| Per-title backgrounds/styles | Planned | Menu settings are currently project-wide. |
| Motion/animated menus, looping/fades | Planned | Menus are still-image clips with optional music. |
| Pagination beyond movie limits | Planned | TV Series mode paginates up to 24 episodes in 4- or 6-card pages and Special Features paginate 4 clips per page (up to 12 bonus clips). Movie mode still allows at most 9 main feature titles and every title/episode still allows at most 9 scene buttons (8 audio tracks, 8 subtitle tracks). |
| Chapter/scene names and custom thumbnails | Planned | Scenes are shown as “Scene N” with automatic thumbnails. |

## 5. Editor and workflow

| Area | Status | Notes |
| --- | --- | --- |
| Studio workstation UI (v0.5.2 "Rainbow") | Done | Three-pane workstation built in `src/ui/` (theme, widgets, toolbar, sidebar, preview, timeline, inspector, modal, dock). Cobalt-and-slate palette with named `TWILIGHT_COBALT` / `TRIXIE_COBALT` / `DJ_PON3_CYAN` accents, 6px corners, generous card padding. Top toolbar, ~250px Disc Summary + Titles/Episodes + Special Features navigator (`+ Add Special Feature`), flexible 16:9 monitor preview (Main/Scenes/Title List/Episode Grid/Special Features/Setup tabs, page chips) + Scenes & Timeline deck (bonus-clip placeholder), ~350px 2x2-tab inspector (clip type, Special Features/Setup policy, background framing sliders, Pan Background toggle, output-folder guardrail warning/action, hardware Encoder selector with detected-GPU badges, **Re-detect GPU** button, and fallback warnings), bottom Action + collapsible Build Log dock, and Release Codenames modal. Audio & Subtitles `Source` selectors constrain width to the inspector, truncate long labels with an ellipsis, and show the full stream description on hover. Visually checked in Movie and TV Series modes at 1440×900 and 1280×720. |
| Track & readiness badges | Done | Colored pills for audio (`COPY · DTS-HD MA`, `COPY · AC-3 5.1`, `ENCODE · AC-3`, etc.), subtitles (`SRT → PGS`, `PGS · .sup`), and build readiness (`Ready`, `Blocked · N`, `Building…`) derived from existing resolved audio plans and validation results. |
| Clickable release badge + codename modal | Done | Top-toolbar `v0.5.2 "Rainbow"` pill cycles Rainbow speed quotes on left-click without creating undo history or dirtying the project; hover shows the quote plus a clickable **Codename Timeline** link, and right-click or double-click opens the **Release Codenames** modal. The modal lists past/current/planned milestones (`Foundations`, `"Twilight"`, `"Rarity"`, `"Rainbow"`, planned `"Trixie"`, planned `"Starlight"`) with Shipped/Current/Planned badges. |
| Desktop GUI (New/Open/Save/Save As) | Done | Native file pickers, probing, validation, previews, progress, cancellation. Toolbar shows project filename, dirty dot, autosave hint, and readiness pill. |
| Menu previews | Done | Dark monitor bezel framing 16:9 previews using the same framing transform as burned menus; quick tabs (Movie: Main Menu / Scenes / Title List / Special Features / Setup; Series: Main Menu / Episode Grid with page chips + Detail toggle / Scenes / Special Features / Setup), with tabs shown only when applicable; Refresh + stale pill; pan-background drag in preview; interactive layout editor overlays draggable button handles. Special Features previews include page chips; Setup previews show audio/subtitle SetStream options. |
| Scene timeline deck | Done | Horizontal scrubber with draggable markers plus a horizontal strip of cached thumbnail cards (time drag, ±1s, remove) and `+ Add Scene` / `Auto Chapters` / `Sort` controls with inline validation. Selecting a Special Feature clip shows a compact bonus-clip placeholder instead of scene editing controls. |
| TV Series workflow | Done | Sidebar Movie/TV Series segmented toggle and navigator actions, Series settings + layout options in Menu & Branding, per-episode metadata in Title / Episode, Batch Add Episodes (natural sort, filename parsing/cleaning, probing, sidecar subtitles), Apply Track & Chapter Rules, and series preview tabs. |
| Scene thumbnail cache | Done | Background worker avoids blocking the UI. |
| Undo/redo and editor shortcuts | Done | Snapshot undo/redo (Ctrl+Z / Ctrl+Y / Ctrl+Shift+Z), Ctrl+S save, Alt+Left/Right scene nudging (Shift for 0.1s). |
| Autosave, recent projects, crash recovery | Done | Debounced autosave to config dir, recovery prompt on startup, Recent menu (8 entries). |
| Cache management UI and disk-space checks | Planned | `.out-cache/` is managed automatically, but there is no cleanup/size UI. |
| Burning integration | Deferred | ImgBurn is intentionally the recommended burning step. |
| Batch/queue CLI builds | Planned | CLI builds one project at a time. |

## 6. Platforms, packaging, and release

| Area | Status | Notes |
| --- | --- | --- |
| Windows portable ZIP with bundled tools | Done | FFmpeg 9.1, tsMuxeR 2.7.0, licenses, and README included; Wine smoke-tested. |
| Linux AppImage (x86_64) | Done | Bundles GUI/CLI, static FFmpeg/FFprobe (N-130659-g2e805fa820), tsMuxeR 2.7.0, and license files. Requires a desktop/OpenGL session for the GUI. |
| Linux source build | Done | Requires FFmpeg/FFprobe and tsMuxeR on PATH. |
| Other Linux packages (.deb/tar/Flatpak) | Planned | AppImage is the current packaged Linux artifact. |
| macOS build and packaging | Planned | Not tested/packaged. |
| Windows installer and code signing | Planned | Current distribution is a portable ZIP. |
| DejaVu font license in package | Done | Full license and notice included in `LICENSES/`. |
| Release codenames | Done | Debian-style MLP-character roadmap in `src/version.rs`: 0.4.0–0.4.3 are `"Rarity"`, 0.5.0–0.5.2 are `RELEASE_CODENAME = "Rainbow"` (0.3.0 was `"Twilight"`, 0.1.0–0.2.0 grouped as `Foundations`), planned 1.0.0 is `"Trixie"` and planned 2.0.0 is `"Starlight"` (4K UHD Blu-ray), which begins the 2.x villain codename arc. `RELEASE_TIMELINE` drives the in-app **Release Codenames** modal; `laserlab --version` prints `LaserLab v0.5.2 "Rainbow"`; GUI toolbar pill and README/CHANGELOG tables match. |
| GitHub publication and releases | Done | Public repository at https://github.com/asdw2747/LaserLab; early-preview releases v0.1.0, v0.1.1, v0.1.2, v0.2.0, v0.3.0, v0.4.0, v0.4.1, v0.4.2, v0.4.3, v0.5.0, v0.5.1, and v0.5.2 include Windows ZIP and Linux AppImage assets with checksums. |
| GitHub Actions CI and automated releases | Planned | Release builds are currently produced by local scripts. |
| Localization and accessibility | Planned | UI is English-only; keyboard navigation/accessibility review pending. |

## 7. Testing and validation

| Area | Status | Notes |
| --- | --- | --- |
| Unit tests | Done | 159 Rust tests (155 library + 4 CLI) cover project validation (including legacy, TV Series, v0.4 framing/Special Features/Setup schemas, shared output-root guardrails, and project-subfolder suggestions), HDMV bits (including `GPR0` set/compare, navigation encodings, and `SetStream` PSR1/PSR2 bytecode), Movie/Series graphs and pagination (including Special Features return routing and Play All exclusion), background transform clamping/legacy cover match, template reflow/extra-button nav, natural sorting/sidecar matching/rule propagation (skipping bonus clips), Smart Bitrate (including bonus clips), audio planning, PGS/SRT, layout/theme fitting, UDF/ISO allowlist packing, GUI build-blocker/start-build/probe validation parity, long audio-source label truncation, 1080p filter-bypass decisions, NVENC/VA-API/QSV Blu-ray argument flags (GOP/VBV/Level 4.1/forced IDR/rate cap/DPB/refs), post-encode refs rejection, TV-range BT.709 normalization, strict frame-rate cadence gating, encoder fallback behavior and parsing, cache-key backend/filter isolation, cached x264 fallback reuse, cancelling tracked children and mux installs, fast x264 High-profile presets, bundled-tool lookup, zero-arg/direct-path CLI dispatch, stale cache-temp cleanup, Rainbow `RELEASE_TIMELINE`/quotes, palette constants, badge labels, and 16:9 preview fitting. |
| Smoke scripts | Done | `smoke.sh`, `smoke-features.sh`, `smoke-audio.sh`, `smoke-menus.sh`, `smoke-subtitles.sh`, `smoke-series.sh` (two pages, detail submenus, scene grids, bytecode graph), and `smoke-v04.sh` (Movie + Series with background framing, 5 bonus clips over 2 pages, Special Features return routing, Setup `SetStream` menus, bytecode/menu command checks, optional libbluray/hdmv-menus checks). |
| Release check script | Done | `scripts/release-check.sh` runs formatting, tests (including strict PGS RLE/display-set, DTS-encode-removal, M2TS/PES bounds, partial-read, nanosecond cache-key, transactional rollback, ISO pack-scope, GUI validation parity, source-label truncation, output-guardrail, filter-bypass, hardware encoder flag/fallback/DPB/color/cadence, cache-key, cached fallback, cancellation, CLI dispatch, and bundled-tool tests), and all seven smoke scripts. GUI visually verified in Movie and TV Series modes at 1440×900 and 1280×720 (inspector tabs, new Special Features/Setup previews, framing sliders/drag, codename quotes/modal, build log, blocked state). |
| Hardware matrix for new features | In progress | Validated: Setup `SetStream` PSR1/PSR2 retention and placeholder streams; commercial PGS and 1080p authored SRT→PGS display; real DTS/DTS-HD MA passthrough on Samsung/Sony/Panasonic; Special Features pages/return routing; background framing; classic-template styling overrides; TV Series navigation and `GPR0` Play All back-to-back playback. Pending (BD-RW): non-classic templates/branding, 720p authored PGS sanity, and GPU-encoded (NVENC/QSV/VA-API) Blu-ray playback on Samsung/Sony/Panasonic. Local NVENC hardware smoke passed. |
| Audio hardware matrix | In progress | DTS core/DTS-HD MA validated on target hardware; TrueHD/Atmos + AC-3 core, E-AC-3, DTS-HD HR, and multichannel LPCM pending on receivers/players (BD-RW). |
| Stress/fuzz testing | Planned | Large projects, long subtitles, malformed inputs, disk-full/IO errors. |

## Current known limitations

- Early-stage 0.5.2 ("Rainbow") software; project formats and behavior may change.
- HDMV only: no BD-J, no Java applications, no UHD/HDR, no 3D.
- HDMV menus are still-image clips with optional music; no motion/animated menus. Interactive Setup (`SetStream`), Special Features pages/return routing, background framing, and TV Series navigation/Play All are hardware-validated. Non-classic menu templates remain to be checked on hardware (BD-RW planned).
- Layout editing moves main-menu Play/Scenes/Titles buttons and the Scenes Back button only; title-list/series grids, Special Features/Setup extras, and button sizes are template/geometry-controlled.
- Movie mode supports up to 9 main feature titles; TV Series mode supports up to 24 episodes (4 or 6 per page) and up to 12 Special Feature bonus clips can be authored alongside either mode. Every title/episode supports up to 9 scene buttons, 8 audio tracks, and 8 subtitle tracks; bonus clips play from the Special Features menu rather than authored scene submenus.
- SRT authoring supports plain text styling only (tags stripped); overlapping cues are rejected.
- Burning is external via ImgBurn.
- Hardware validation is still pending for non-classic menu templates/branding, 720p authored SRT→PGS sanity, and several audio formats (TrueHD/Atmos + AC-3 core, E-AC-3, DTS-HD HR, multichannel LPCM).
