//! Release metadata and LaserLab's Debian-style release-codename roadmap.
//!
//! LaserLab names each release after a My Little Pony character, following a
//! roadmap of 0.x codenames that leads up to `"Trixie"` for the planned 1.0.0
//! release. The 0.4.0–0.4.3 releases are `"Rarity"`.

/// Release codename for this version (Debian-style, from our MLP roadmap
/// leading up to `"Trixie"` for 1.0.0).
pub const RELEASE_CODENAME: &str = "Rarity";

/// Planned 1.0.0 codename at the end of the MLP character roadmap.
pub const ROADMAP_FINAL_CODENAME: &str = "Trixie";

/// Cargo package version without a leading `v` (e.g. `0.4.3`).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Display form used by the CLI, GUI toolbar and docs: `v0.4.3 "Rarity"`.
pub const VERSION_DISPLAY: &str = concat!("v", env!("CARGO_PKG_VERSION"), " \"Rarity\"");

/// Full product version line used by `laserlab --version`.
pub const CLI_VERSION: &str = VERSION_DISPLAY;

/// Subtle studio easter eggs cycled by clicking the GUI version pill.
pub const EASTER_EGG_QUOTES: &[&str] = &[
    "Darlings, every disc deserves immaculate audio and darling typography.",
    "Simply divine HDMV stream selection—not a single rough edge.",
    "A true masterpiece of optical couture.",
    "Saving 'Trixie' for v1.0.0!",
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
        version: "1.0.0",
        codename: "Trixie",
        title: "Planned 1.0",
        summary: "The grand finale of the My Little Pony codename roadmap — polishing LaserLab for its first stable release.",
        planned: true,
    },
    ReleaseMilestone {
        version: "2.0.0",
        codename: "Starlight",
        title: "Planned 4K UHD Blu-ray",
        summary: "Planned 4K UHD Blu-ray support with HEVC, HDR, and next-generation audio authoring beyond the 1.0.0 stable milestone.",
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
        assert_eq!(RELEASE_CODENAME, "Rarity");
        assert_eq!(ROADMAP_FINAL_CODENAME, "Trixie");
        assert_eq!(
            VERSION_DISPLAY,
            format!("v{VERSION} \"{RELEASE_CODENAME}\"")
        );
        assert!(CLI_VERSION.starts_with("v0.4.3"));
    }

    #[test]
    fn easter_egg_quotes_cycle_including_examples() {
        assert!(
            EASTER_EGG_QUOTES.contains(
                &"Darlings, every disc deserves immaculate audio and darling typography."
            )
        );
        assert!(
            EASTER_EGG_QUOTES
                .contains(&"Simply divine HDMV stream selection—not a single rough edge.")
        );
        assert!(EASTER_EGG_QUOTES.contains(&"A true masterpiece of optical couture."));
        assert!(EASTER_EGG_QUOTES.contains(&"Saving 'Trixie' for v1.0.0!"));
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
        assert!(
            rows.iter()
                .any(|row| row.version == "1.0.0" && row.codename == "Trixie" && row.planned)
        );
        assert!(
            rows.iter()
                .any(|row| row.version == "2.0.0" && row.codename == "Starlight" && row.planned)
        );
        assert_eq!(
            current_timeline_index().map(|i| rows[i].codename),
            Some("Rarity")
        );
    }
}
