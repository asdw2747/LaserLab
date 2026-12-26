//! Release metadata and LaserLab's Debian-style release-codename roadmap.
//!
//! LaserLab names each release after a My Little Pony character, following a
//! roadmap of 0.x codenames that leads up to `"Trixie"` for the planned 1.0.0
//! release. The 0.3.0 release is `"Twilight"`.

/// Release codename for this version (Debian-style, from our MLP roadmap
/// leading up to `"Trixie"` for 1.0.0).
pub const RELEASE_CODENAME: &str = "Twilight";

/// Planned 1.0.0 codename at the end of the MLP character roadmap.
pub const ROADMAP_FINAL_CODENAME: &str = "Trixie";

/// Cargo package version without a leading `v` (e.g. `0.3.0`).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Display form used by the CLI, GUI toolbar and docs: `v0.3.0 "Twilight"`.
pub const VERSION_DISPLAY: &str = concat!("v", env!("CARGO_PKG_VERSION"), " \"Twilight\"");

/// Full product version line used by `laserlab --version`.
pub const CLI_VERSION: &str = VERSION_DISPLAY;

/// Subtle studio easter eggs cycled by clicking the GUI version pill.
pub const EASTER_EGG_QUOTES: &[&str] = &[
    "Authoring discs by the book—100% HDMV spec-compliant.",
    "20% cooler Blu-ray menus.",
    "Saving 'Trixie' for v1.0.0!",
    "Twilight Sparkle approved this playlist layout.",
];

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
        assert_eq!(RELEASE_CODENAME, "Twilight");
        assert_eq!(ROADMAP_FINAL_CODENAME, "Trixie");
        assert_eq!(
            VERSION_DISPLAY,
            format!("v{VERSION} \"{RELEASE_CODENAME}\"")
        );
        assert!(CLI_VERSION.starts_with("v0.3.0"));
    }

    #[test]
    fn easter_egg_quotes_cycle_including_examples() {
        assert!(
            EASTER_EGG_QUOTES.contains(&"Authoring discs by the book—100% HDMV spec-compliant.")
        );
        assert!(EASTER_EGG_QUOTES.contains(&"20% cooler Blu-ray menus."));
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
}
