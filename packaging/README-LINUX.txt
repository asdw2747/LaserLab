LaserLab 0.1.2 (Linux x86_64 AppImage, early preview)
====================================================

EARLY PREVIEW: LaserLab is published as an early preview and is still under
active development. Features, project formats, and disc output may change.
Test discs on your own players and keep backups before relying on it.

Run the GUI
-----------
  chmod +x LaserLab-0.1.2-x86_64.AppImage
  ./LaserLab-0.1.2-x86_64.AppImage

A project file can be passed directly:
  ./LaserLab-0.1.2-x86_64.AppImage /path/to/project.toml

Run the CLI through the same AppImage by using a command as the first
argument:
  ./LaserLab-0.1.2-x86_64.AppImage --version
  ./LaserLab-0.1.2-x86_64.AppImage init mydisc
  ./LaserLab-0.1.2-x86_64.AppImage build mydisc/project.toml --iso
  ./LaserLab-0.1.2-x86_64.AppImage check mydisc/project.toml
  ./LaserLab-0.1.2-x86_64.AppImage --help

Bundled tools
-------------
The AppImage bundles static FFmpeg/FFprobe (GPL build N-130659-g2e805fa820) and tsMuxeR 2.7.0 binaries
so it does not need system FFmpeg or tsMuxeR installations. Menu and subtitle
rendering use the bundled DejaVu Sans fonts. A Linux desktop/OpenGL session is
still required for the GUI.

If FUSE is unavailable on your system, run with:
  ./LaserLab-0.1.2-x86_64.AppImage --appimage-extract-and-run

Disc features
-------------
- 1080p or 720p HDMV Blu-ray output (no Java/BD-J)
- Multiple titles, scenes, audio tracks, and subtitles
- AC-3, E-AC-3, DTS/DTS-HD, TrueHD/Atmos passthrough and LPCM/AC-3/E-AC-3/DTS
  encoding (hardware validation pending for several formats)
- PGS .sup import and SRT-to-PGS subtitle authoring with styling
- Six menu templates and menu styling overrides
- Disc size targeting (BD-25/BD-50/BD-100/Custom) with Smart Bitrate calculator and live ISO size/warnings
- Interactive button-layout editor (drag Play/Scenes/Titles and Back)
- Visual timeline/scene editor with Alt+Left/Right scene nudging
- Undo/redo (Ctrl+Z / Ctrl+Y), Ctrl+S, autosave recovery, and Recent projects
- ISO output for burning with ImgBurn or another disc burner

Hardware validation
-------------------
Validated on hardware: original HDMV menu/Play/Scenes pipeline on Samsung
BD-J6300, Samsung UBD-KM85C, Sony BDP-BX37, and Panasonic DP-UB420; full-length
movie playback with DTS-HD MA passthrough.

Pending hardware validation: SRT-to-PGS subtitles, new templates/branding,
TrueHD/Atmos, E-AC-3, DTS-HD HR, and multichannel LPCM.

License
-------
LaserLab is MIT licensed. Bundled FFmpeg is GPLv3; bundled tsMuxeR is
Apache-2.0. Embedded DejaVu fonts use the Bitstream Vera/DejaVu license.
Full license texts and notices are in usr/share/doc/laserlab/licenses inside
the AppImage (or extract the AppImage to read them).
