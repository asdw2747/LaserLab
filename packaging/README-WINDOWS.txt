LaserLab 0.3.0 "Twilight" (Windows portable, early preview)
================================================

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
5. Add one or more audio tracks (source stream, 3-letter language, mode:
   Auto / Copy passthrough / Convert, target codec/bitrate when converting).
   Auto copies compatible AC-3/E-AC-3/DTS/TrueHD bitstreams unchanged; FLAC/PCM
   convert losslessly to LPCM, and AAC/Opus/etc. convert to multichannel AC-3.
   Add subtitles per title: choose a .sup file (used unchanged) or a UTF-8 .srt
   file (converted to PGS during the build). For SRT tracks, adjust font size,
   position, outline, margin, and text/outline colors.
6. Pick a menu template (Classic, Minimal, Cinema, Noir, Ocean, or Forest), a
   background picture and optional background music, and edit menu
   headings/subtitles. Optionally override the accent color, heading color,
   background dim, heading scale, and button corner radius under "Menu
   styling"; "Reset styling to template defaults" clears those overrides.
7. Choose an output folder in the "Encode & Output" inspector tab.
8. The center monitor preview refreshes after edits settle; quick tabs switch
   between Main Menu, Scenes, and Title List (or Main Menu, Episode Grid, and
   Scenes in TV Series mode), and "Refresh" is in the preview header. The
   Scenes & Timeline deck below the monitor has the horizontal timeline
   scrubber and a horizontal strip of scene thumbnail cards. The right
   inspector groups everything into four tabs: Title / Episode, Audio &
   Subtitles, Menu & Branding, and Encode & Output. Enable "Edit button
   layout" under Menu & Branding > Button Layout to drag the Play/Scenes/
   Titles or Back buttons on the preview.
   The left sidebar has the Disc Summary (Movie/TV Series toggle, Disc Size,
   live Smart Bitrate/Estimated ISO with capacity bar) and the Titles/Episodes
   list. Undo/Redo (Ctrl+Z / Ctrl+Y), Ctrl+S save, autosave recovery, and the
   Recent menu are in the top toolbar; Alt+Left/Right nudges the selected
   scene by 1s (Shift = 0.1s). Click the v0.3.0 "Twilight" pill in the
   toolbar for a tiny studio quote (hover shows it too) — purely cosmetic.
9. Click "Build BDMV + ISO" (or "Build BDMV") in the bottom dock. Build
   progress and status appear inline; the Build Log drawer opens during a
   build and can be collapsed/expanded. Cancel Build stops an encode in
   progress while preserving the previous output.
10. Burn the completed .iso with ImgBurn (UDF 2.50 is built into the image) or
    use the BDMV folder directly.

Disc features
-------------
- 1080p or 720p H.264 video; passthrough for AC-3, E-AC-3, DTS/DTS-HD,
  TrueHD/Atmos with tsMuxeR Blu-ray primary-audio PES framing; lossless LPCM
  and multichannel AC-3/E-AC-3/DTS fallbacks
- Movie mode supports up to 9 titles; TV Series mode supports up to 24 episodes
  with paginated 4- or 6-card episode grids, optional episode detail pages
  (thumbnail, synopsis, Play Episode, Scenes/Chapters), and per-episode scene
  grids. Every title/episode supports up to 9 scene buttons.
- Visual timeline/scene editor with thumbnails, draggable markers, and inline
  validation (scene times at least 0.25s apart and before the title end)
- Up to 8 audio tracks and 8 PGS subtitle tracks per title
- Subtitles: import existing PGS .sup files unchanged, or convert UTF-8 .srt
  files to PGS at build time with wrapping, multi-line cues, outlines, position,
  margin, and color styling
- Six built-in menu templates: Classic, Minimal, Cinema, Noir, Ocean, Forest
- v0.3.0 "Twilight" studio workstation UI with named cobalt accents
  (TWILIGHT_COBALT / TRIXIE_COBALT / DJ_PON3_CYAN), track/readiness badges
  (COPY · DTS-HD MA, COPY · AC-3 5.1, ENCODE · AC-3, SRT → PGS, Ready/Blocked),
  and a clickable release-codename version pill with subtle studio quotes
- Menu styling overrides: accent color, heading color, background dim, heading
  scale, and button corner radius
- Audio/subtitle selection is done with the Blu-ray player's remote buttons;
  imported subtitles start in the off state on most players.
- Software-verified but pending hardware validation: SRT-to-PGS authored
  subtitles, new menu templates/branding, TV Series menus and GPR0 Play All
  navigation, TrueHD/Atmos, E-AC-3, DTS-HD HR, and multichannel LPCM.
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
