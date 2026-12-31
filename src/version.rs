//! Release metadata and LaserLab's Debian-style release-codename roadmap.
//!
//! LaserLab names each release after a My Little Pony character, following a
//! roadmap of 0.x hero codenames that leads up to `"Trixie"` for the planned
//! 1.0.0 release, followed by the planned 2.x villain codename arc starting
//! with `"Starlight"`. The 0.4.0–0.4.3 releases are `"Rarity"` and the
//! 0.5.0–0.5.5 releases are `"Rainbow"`.

/// Release codename for this version (Debian-style, from our MLP roadmap
/// leading up to `"Trixie"` for 1.0.0).
pub const RELEASE_CODENAME: &str = "Rainbow";

/// Planned 1.0.0 codename at the end of the MLP character roadmap.
pub const ROADMAP_FINAL_CODENAME: &str = "Trixie";

/// Cargo package version without a leading `v` (e.g. `0.5.5`).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Display form used by the CLI, GUI toolbar and docs: `v0.5.5 "Rainbow"`.
pub const VERSION_DISPLAY: &str = concat!("v", env!("CARGO_PKG_VERSION"), " \"Rainbow\"");

/// Full product version line used by `laserlab --version`.
pub const CLI_VERSION: &str = VERSION_DISPLAY;

/// Subtle studio easter eggs cycled by clicking the GUI version pill.
pub const EASTER_EGG_QUOTES: &[&str] = &[
    "20% cooler—and 10x faster—with hardware Blu-ray encoding.",
    "Closed-GOP VBV compliance at sonic speed.",
    "No need to wait all night for a double feature.",
    "Saving 'Trixie' for v1.0.0 and 'Starlight' for v2.0.0!",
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
        version: "1.0.0",
        codename: "Trixie",
        title: "Planned 1.0",
        summary: "The grand finale of the My Little Pony hero codename roadmap — polishing LaserLab for its first stable release.",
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
        assert_eq!(RELEASE_CODENAME, "Rainbow");
        assert_eq!(ROADMAP_FINAL_CODENAME, "Trixie");
        assert_eq!(
            VERSION_DISPLAY,
            format!("v{VERSION} \"{RELEASE_CODENAME}\"")
        );
        assert!(CLI_VERSION.starts_with("v0.5.5"));
    }

    #[test]
    fn easter_egg_quotes_cycle_including_examples() {
        assert!(
            EASTER_EGG_QUOTES
                .contains(&"20% cooler—and 10x faster—with hardware Blu-ray encoding.")
        );
        assert!(EASTER_EGG_QUOTES.contains(&"Closed-GOP VBV compliance at sonic speed."));
        assert!(EASTER_EGG_QUOTES.contains(&"No need to wait all night for a double feature."));
        assert!(
            EASTER_EGG_QUOTES.contains(&"Saving 'Trixie' for v1.0.0 and 'Starlight' for v2.0.0!")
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
                && row.summary.contains("NVENC")
                && row.summary.contains("v0.5.2")
                && row.summary.contains("v0.5.3")
                && row.summary.contains("v0.5.4")
                && row.summary.contains("v0.5.5")
        }));
        assert!(
            rows.iter()
                .any(|row| row.version == "1.0.0" && row.codename == "Trixie" && row.planned)
        );
        assert!(rows.iter().any(|row| {
            row.version == "2.0.0"
                && row.codename == "Starlight"
                && row.planned
                && row.summary.contains("villain")
        }));
        assert_eq!(
            current_timeline_index().map(|i| rows[i].codename),
            Some("Rainbow")
        );
    }
}
