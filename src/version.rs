//! Release metadata and LaserLab's Debian-style release-codename roadmap.
//!
//! LaserLab names each release after a My Little Pony character, following a
//! roadmap of 0.x hero codenames that leads up to `"Trixie"` for the planned
//! 1.0.0 release, followed by the planned 2.x villain codename arc starting
//! with `"Starlight"`. The 0.4.0–0.4.3 releases are `"Rarity"`, the
//! 0.5.0–0.5.5 releases are `"Rainbow"`, 0.6.0–0.6.1 are `"Pinkie Pie"`, and
//! 0.7.0–0.7.1 are `"Applejack"`.

/// Release codename for this version (Debian-style, from our MLP roadmap
/// leading up to `"Trixie"` for 1.0.0).
pub const RELEASE_CODENAME: &str = "Applejack";

/// Planned 1.0.0 codename at the end of the MLP character roadmap.
pub const ROADMAP_FINAL_CODENAME: &str = "Trixie";

/// Cargo package version without a leading `v` (e.g. `0.7.1`).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Display form used by the CLI, GUI toolbar and docs: `v0.7.1 "Applejack"`.
pub const VERSION_DISPLAY: &str = concat!("v", env!("CARGO_PKG_VERSION"), " \"Applejack\"");

/// Full product version line used by `laserlab --version`.
pub const CLI_VERSION: &str = VERSION_DISPLAY;

/// Subtle studio easter eggs cycled by clicking the GUI version pill.
pub const EASTER_EGG_QUOTES: &[&str] = &[
    "Honest bitrates, zero filler—just pure 1080p Blu-ray muscle.",
    "Ain't no mountain of MKVs too tall to split cleanly across three BD-25s.",
    "Built tough enough to pass Samsung's pickiest decoder on the first spin.",
    "Measure twice, preflight once, and never burn a coaster.",
    "Save your favorite disc preset once and let hard work do the rest.",
    "Saving 'Trixie' for v1.0.0 and 'Starlight' for v2.0.0—steady as she goes!",
];

/// One row in the in-app / docs release-codename timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReleaseMilestone {
    pub version: &'static str,
    pub codename: &'static str,
    pub title: &'static str,
    pub summary: &'static str,
    pub planned: bool,
}

/// The full release-codename roadmap, keeping past character names visible as
/// new versions ship. `0.1.0`–`0.2.0` predate the public codenames and are
/// grouped as the core/series foundations.
pub const RELEASE_TIMELINE: &[ReleaseMilestone] = &[
    ReleaseMilestone {
        version: "0.1.0–0.2.0",
        codename: "Foundations",
        title: "Core & Series Foundations",
        summary: "HDMV authoring pipeline, menu templates, subtitle authoring, Smart Bitrate, multi-title discs and TV Series mode with GPR0 Play All navigation.",
        planned: false,
    },
    ReleaseMilestone {
        version: "0.3.0",
        codename: "Twilight",
        title: "Three-Pane Studio UI",
        summary: "Cobalt-and-slate workstation redesign with live preview, horizontal scene timeline, tabbed inspector, build dock and clickable codename pill.",
        planned: false,
    },
    ReleaseMilestone {
        version: "0.4.0–0.4.3",
        codename: "Rarity",
        title: "Setup Menu, Hardware Fixes, Reliability & UX Safety",
        summary: "Interactive Audio & Subtitles Setup menu with HDMV SetStream, background framing, Special Features menu, hardware-validated Setup/DTS/PGS fixes, v0.4.2 parsing/cache/transactional-output hardening, and v0.4.3 inspector/build/ISO/output safety fixes.",
        planned: false,
    },
    ReleaseMilestone {
        version: "0.5.0–0.5.5",
        codename: "Rainbow",
        title: "Hardware Encoding, Smart Filter Bypass & Compliance Hardening",
        summary: "NVENC, QSV, and VA-API hardware H.264 Blu-ray encoding with strict closed-GOP/VBV/Level 4.1 DPB flags, automatic x264 fallback, background hardware detection, smart 1080p filter bypass, TV-range BT.709 normalization, deterministic cancellation/clean shutdown, v0.5.1 compliance fixes, v0.5.2 Windows zero-argument GUI startup, bundled-tool resolution, startup error dialogs, and polish, v0.5.3 E-AC-3 compatibility guard, v0.5.4 coreless E-AC-3 policy (dual AC-3 fallback + untouched E-AC-3, keep E-AC-3 only, or AC-3 transcode) with tsMuxeR core probing and expanded Setup/bitrate/cache support, and v0.5.5 hardware/burning validation docs (coreless policies on Samsung/Panasonic; ImgBurn and K3b on the same WH16NS40 burner).",
        planned: false,
    },
    ReleaseMilestone {
        version: "0.6.0–0.6.1",
        codename: "Pinkie Pie",
        title: "Pinkie Pie Features & Scenes UI Polish",
        summary: "Version 0.6.0 embedded MKV/MP4 chapter import, editable scene titles, paginated Scenes menus, optional in-movie pop-up menu, Pinkie Pie identity/quotes/party-pink accents and timeline; 0.6.1 polishes the Scenes & Timeline scene-card title layout, dock height, and header button spacing.",
        planned: false,
    },
    ReleaseMilestone {
        version: "0.7.0–0.7.1",
        codename: "Applejack",
        title: "Multi-Disc Seasons, Presets, Preflight & Output Access",
        summary: "Applejack identity/quotes/amber-gold accents, multi-disc TV season splitting with per-disc projects and isolated outputs, reusable project presets, free-space build preflight, and one-click Open Output Folder after builds; v0.7.1 polishes the split summary with per-disc cards and balances ties by filling earlier discs first.",
        planned: false,
    },
    ReleaseMilestone {
        version: "0.8.0",
        codename: "Fluttershy",
        title: "Planned 0.8",
        summary: "Planned release on the road to 1.0.0 — gentle polish and quality-of-life work for the studio workflow.",
        planned: true,
    },
    ReleaseMilestone {
        version: "0.9.0",
        codename: "Spike",
        title: "Planned 0.9",
        summary: "Planned release on the road to 1.0.0 — finishing touches before the stable milestone.",
        planned: true,
    },
    ReleaseMilestone {
        version: "1.0.0",
        codename: "Trixie",
        title: "Planned 1.0",
        summary: "The grand finale of the My Little Pony hero codename roadmap — polishing LaserLab for its first stable release.",
        planned: true,
    },
    ReleaseMilestone {
        version: "1.1.0",
        codename: "Sunset Shimmer",
        title: "Planned 1.1",
        summary: "Planned post-1.0 refinement release before the 2.x arc.",
        planned: true,
    },
    ReleaseMilestone {
        version: "2.0.0",
        codename: "Starlight",
        title: "Planned 4K UHD Blu-ray",
        summary: "Planned 4K UHD Blu-ray support with HEVC, HDR, and next-generation audio authoring beyond the 1.0.0 stable milestone; starts the 2.x villain codename arc.",
        planned: true,
    },
];

/// Index of the release milestone matching the compiled crate version.
pub fn current_timeline_index() -> Option<usize> {
    RELEASE_TIMELINE.iter().position(|row| {
        row.version == VERSION
            || row
                .version
                .split(['–', '-'])
                .any(|part| part.trim() == VERSION)
    })
}

/// Return the next quote in the cycle and advance `cursor`.
pub fn next_easter_egg(cursor: &mut usize) -> &'static str {
    let len = EASTER_EGG_QUOTES.len();
    let index = *cursor % len;
    *cursor = (index + 1) % len;
    EASTER_EGG_QUOTES[index]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_codename_roadmap_is_stable() {
        assert_eq!(RELEASE_CODENAME, "Applejack");
        assert_eq!(ROADMAP_FINAL_CODENAME, "Trixie");
        assert_eq!(
            VERSION_DISPLAY,
            format!("v{VERSION} \"{RELEASE_CODENAME}\"")
        );
        assert_eq!(VERSION, "0.7.1");
        assert_eq!(CLI_VERSION, "v0.7.1 \"Applejack\"");
    }

    #[test]
    fn easter_egg_quotes_match_applejack_examples() {
        assert_eq!(
            EASTER_EGG_QUOTES,
            &[
                "Honest bitrates, zero filler—just pure 1080p Blu-ray muscle.",
                "Ain't no mountain of MKVs too tall to split cleanly across three BD-25s.",
                "Built tough enough to pass Samsung's pickiest decoder on the first spin.",
                "Measure twice, preflight once, and never burn a coaster.",
                "Save your favorite disc preset once and let hard work do the rest.",
                "Saving 'Trixie' for v1.0.0 and 'Starlight' for v2.0.0—steady as she goes!",
            ]
        );
        let mut cursor = 0;
        let first = next_easter_egg(&mut cursor);
        let second = next_easter_egg(&mut cursor);
        assert_eq!(first, EASTER_EGG_QUOTES[0]);
        assert_eq!(second, EASTER_EGG_QUOTES[1]);
        assert_eq!(cursor, 2);
        let mut cursor = EASTER_EGG_QUOTES.len() - 1;
        let last = next_easter_egg(&mut cursor);
        assert_eq!(last, *EASTER_EGG_QUOTES.last().unwrap());
        assert_eq!(cursor, 0);
    }

    #[test]
    fn release_timeline_keeps_past_and_upcoming_codenames() {
        let rows = RELEASE_TIMELINE;
        assert!(rows.iter().any(|row| row.version.contains("0.1.0")
            && row.version.contains("0.2.0")
            && row.title.contains("Foundations")));
        assert!(
            rows.iter()
                .any(|row| row.version == "0.3.0" && row.codename == "Twilight")
        );
        assert!(rows.iter().any(|row| {
            row.version.contains("0.4.0")
                && row.version.contains("0.4.3")
                && row.codename == "Rarity"
                && !row.planned
        }));
        assert!(rows.iter().any(|row| {
            row.version.contains("0.5.0")
                && row.version.contains("0.5.5")
                && row.codename == "Rainbow"
                && !row.planned
        }));
        assert!(rows.iter().any(|row| {
            row.version.contains("0.6.0")
                && row.version.contains("0.6.1")
                && row.codename == "Pinkie Pie"
                && !row.planned
        }));
        assert!(rows.iter().any(|row| {
            row.version.contains("0.7.0")
                && row.version.contains("0.7.1")
                && row.codename == "Applejack"
                && !row.planned
                && row.summary.contains("multi-disc")
                && row.summary.contains("v0.7.1")
        }));
        for (version, codename) in [
            ("0.8.0", "Fluttershy"),
            ("0.9.0", "Spike"),
            ("1.0.0", "Trixie"),
            ("1.1.0", "Sunset Shimmer"),
            ("2.0.0", "Starlight"),
        ] {
            assert!(
                rows.iter().any(|row| {
                    row.version == version && row.codename == codename && row.planned
                })
            );
        }
        assert_eq!(
            current_timeline_index().map(|i| rows[i].codename),
            Some("Applejack")
        );
    }
}
