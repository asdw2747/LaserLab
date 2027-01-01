//! Pre-burn free-space estimation and preflight.
//!
//! A build keeps the title encode cache beside the output folder, writes
//! temporary menu assets into `<output>/.work`, builds the BDMV/CERTIFICATE
//! tree in a staging folder inside the output folder, and optionally writes
//! `<output>.iso` beside it. All of those paths live on the output volume, so
//! the preflight sums conservative estimates for cache + work + output + ISO
//! and compares them with the free space on that volume.

use std::io;
use std::path::{Path, PathBuf};

use crate::bitrate::TS_OVERHEAD;
use crate::progress::Reporter;

/// Conservative allowance for temporary menu artwork/clips and `.work` files.
pub const WORK_ESTIMATE_BYTES: u64 = 256 * 1024 * 1024;
/// Keep at least this much free after a build before warning the user.
pub const WARN_HEADROOM_BYTES: u64 = 1024 * 1024 * 1024;
const GIB: u64 = 1024 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SpaceRequirement {
    /// Persistent encoded-title cache beside the output folder.
    pub cache_bytes: u64,
    /// Temporary `.work` menu assets inside the output folder.
    pub work_bytes: u64,
    /// Staged/final BDMV + CERTIFICATE tree.
    pub output_bytes: u64,
    /// Optional ISO file beside the output folder.
    pub iso_bytes: u64,
}

impl SpaceRequirement {
    pub fn total(self) -> u64 {
        self.cache_bytes
            .saturating_add(self.work_bytes)
            .saturating_add(self.output_bytes)
            .saturating_add(self.iso_bytes)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpaceStatus {
    Ok,
    Warning,
    Blocked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpacePreflight {
    pub requirement: SpaceRequirement,
    pub available_bytes: Option<u64>,
    pub status: SpaceStatus,
    pub message: String,
}

impl SpacePreflight {
    pub fn is_blocked(&self) -> bool {
        self.status == SpaceStatus::Blocked
    }

    pub fn is_warning(&self) -> bool {
        self.status == SpaceStatus::Warning
    }
}

/// Estimate cache, work, output, and ISO storage from a Smart Bitrate/manual
/// size estimate and the chosen video bitrate.
pub fn requirement_from_estimate(
    total_duration: f64,
    total_audio_bits: f64,
    video_bitrate: u64,
    estimated_iso_bytes: u64,
    iso: bool,
) -> SpaceRequirement {
    let stream_bits = video_bitrate as f64 * total_duration.max(0.0) + total_audio_bits.max(0.0);
    let cache_bytes = (stream_bits.max(0.0) * TS_OVERHEAD / 8.0).ceil() as u64;
    SpaceRequirement {
        cache_bytes,
        work_bytes: WORK_ESTIMATE_BYTES,
        output_bytes: estimated_iso_bytes,
        iso_bytes: if iso { estimated_iso_bytes } else { 0 },
    }
}

/// Evaluate a requirement against available bytes. `None` means the volume
/// free-space probe was unavailable, which produces a warning rather than a
/// false block.
pub fn evaluate(requirement: SpaceRequirement, available_bytes: Option<u64>) -> SpacePreflight {
    let total = requirement.total();
    let (status, message) = match available_bytes {
        None => (
            SpaceStatus::Warning,
            format!(
                "Could not read free space for the output volume. The build needs about {} (cache {}, .work {}, output {}, ISO {}).",
                format_bytes(total),
                format_bytes(requirement.cache_bytes),
                format_bytes(requirement.work_bytes),
                format_bytes(requirement.output_bytes),
                format_bytes(requirement.iso_bytes),
            ),
        ),
        Some(available) if total > available => (
            SpaceStatus::Blocked,
            format!(
                "Not enough free space on the output volume: the build needs about {} but only {} is available (cache {}, .work {}, output {}, ISO {}). Free space, disable ISO output, lower the video bitrate, or choose an output folder on another drive.",
                format_bytes(total),
                format_bytes(available),
                format_bytes(requirement.cache_bytes),
                format_bytes(requirement.work_bytes),
                format_bytes(requirement.output_bytes),
                format_bytes(requirement.iso_bytes),
            ),
        ),
        Some(available) if available.saturating_sub(total) < WARN_HEADROOM_BYTES => (
            SpaceStatus::Warning,
            format!(
                "Tight disk space: the build needs about {} of the {} available (cache {}, .work {}, output {}, ISO {}), leaving less than {} free afterward.",
                format_bytes(total),
                format_bytes(available),
                format_bytes(requirement.cache_bytes),
                format_bytes(requirement.work_bytes),
                format_bytes(requirement.output_bytes),
                format_bytes(requirement.iso_bytes),
                format_bytes(WARN_HEADROOM_BYTES),
            ),
        ),
        Some(available) => (
            SpaceStatus::Ok,
            format!(
                "Free-space preflight passed: about {} needed of {} available (cache {}, .work {}, output {}, ISO {}).",
                format_bytes(total),
                format_bytes(available),
                format_bytes(requirement.cache_bytes),
                format_bytes(requirement.work_bytes),
                format_bytes(requirement.output_bytes),
                format_bytes(requirement.iso_bytes),
            ),
        ),
    };
    SpacePreflight {
        requirement,
        available_bytes,
        status,
        message,
    }
}

/// Run the preflight against the volume containing `output` (or its nearest
/// existing ancestor when the output folder has not been created yet).
pub fn preflight_output(
    output: &Path,
    total_duration: f64,
    total_audio_bits: f64,
    video_bitrate: u64,
    estimated_iso_bytes: u64,
    iso: bool,
) -> SpacePreflight {
    let requirement = requirement_from_estimate(
        total_duration,
        total_audio_bits,
        video_bitrate,
        estimated_iso_bytes,
        iso,
    );
    let available = volume_available_space(output).ok();
    evaluate(requirement, available)
}

/// Handle the preflight result in a build: warnings go to the reporter and a
/// blocked result stops before anything is written.
pub fn enforce(preflight: &SpacePreflight, reporter: &Reporter) -> anyhow::Result<()> {
    match preflight.status {
        SpaceStatus::Ok => {
            reporter.log(&preflight.message);
            Ok(())
        }
        SpaceStatus::Warning => {
            reporter.warn(&preflight.message);
            Ok(())
        }
        SpaceStatus::Blocked => anyhow::bail!("{}", preflight.message),
    }
}

pub fn format_bytes(bytes: u64) -> String {
    if bytes >= GIB {
        format!("{:.2} GiB", bytes as f64 / GIB as f64)
    } else {
        format!("{:.0} MiB", bytes as f64 / (1024.0 * 1024.0))
    }
}

/// Nearest existing ancestor of `path` (or `path` itself when it exists).
pub fn nearest_existing_ancestor(path: &Path) -> Option<PathBuf> {
    let mut current = Some(path);
    while let Some(candidate) = current {
        if candidate.exists() {
            return Some(candidate.to_path_buf());
        }
        current = candidate.parent();
    }
    None
}

/// Free bytes available to the current user on the filesystem containing
/// `path` (or its nearest existing ancestor).
pub fn volume_available_space(path: &Path) -> io::Result<u64> {
    let existing = nearest_existing_ancestor(path).unwrap_or_else(|| PathBuf::from("."));
    available_space_at(&existing)
}

#[cfg(unix)]
fn available_space_at(path: &Path) -> io::Result<u64> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let c_path = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path contains NUL"))?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    let block_size = if stat.f_frsize > 0 {
        stat.f_frsize as u64
    } else {
        stat.f_bsize as u64
    };
    Ok((stat.f_bavail as u64).saturating_mul(block_size))
}

#[cfg(windows)]
fn available_space_at(path: &Path) -> io::Result<u64> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(
            lpDirectoryName: *const u16,
            lpFreeBytesAvailableToCaller: *mut u64,
            lpTotalNumberOfBytes: *mut u64,
            lpTotalNumberOfFreeBytes: *mut u64,
        ) -> i32;
    }
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut available = 0u64;
    let mut total = 0u64;
    let mut free = 0u64;
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut available, &mut total, &mut free) };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(available)
    }
}

#[cfg(not(any(unix, windows)))]
fn available_space_at(_path: &Path) -> io::Result<u64> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "free-space query is not supported on this platform",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requirement_sums_cache_work_output_and_optional_iso() {
        let req =
            requirement_from_estimate(3600.0, 192_000.0 * 3600.0, 20_000_000, 23_000_000_000, true);
        assert!(req.cache_bytes > 9_000_000_000);
        assert_eq!(req.work_bytes, WORK_ESTIMATE_BYTES);
        assert_eq!(req.output_bytes, 23_000_000_000);
        assert_eq!(req.iso_bytes, 23_000_000_000);
        assert_eq!(
            req.total(),
            req.cache_bytes + req.work_bytes + req.output_bytes + req.iso_bytes
        );

        let no_iso = requirement_from_estimate(
            3600.0,
            192_000.0 * 3600.0,
            20_000_000,
            23_000_000_000,
            false,
        );
        assert_eq!(no_iso.iso_bytes, 0);
        assert!(no_iso.total() < req.total());
    }

    #[test]
    fn evaluate_blocks_warns_and_passes_at_boundaries() {
        let req = SpaceRequirement {
            cache_bytes: 10 * GIB,
            work_bytes: 1 * GIB,
            output_bytes: 20 * GIB,
            iso_bytes: 20 * GIB,
        };
        let total = req.total();
        assert_eq!(evaluate(req, Some(total - 1)).status, SpaceStatus::Blocked);
        assert_eq!(evaluate(req, Some(total)).status, SpaceStatus::Warning);
        assert_eq!(
            evaluate(req, Some(total + WARN_HEADROOM_BYTES - 1)).status,
            SpaceStatus::Warning
        );
        assert_eq!(
            evaluate(req, Some(total + WARN_HEADROOM_BYTES)).status,
            SpaceStatus::Ok
        );
        assert_eq!(evaluate(req, None).status, SpaceStatus::Warning);
        assert!(evaluate(req, Some(total - 1)).is_blocked());
        assert!(
            evaluate(req, None)
                .message
                .contains("Could not read free space")
        );
    }

    #[test]
    fn blocked_message_lists_breakdown_and_suggestions() {
        let req = SpaceRequirement {
            cache_bytes: 6 * GIB,
            work_bytes: 1 * GIB,
            output_bytes: 8 * GIB,
            iso_bytes: 8 * GIB,
        };
        let preflight = evaluate(req, Some(10 * GIB));
        assert_eq!(preflight.status, SpaceStatus::Blocked);
        assert!(preflight.message.contains("cache"));
        assert!(preflight.message.contains(".work"));
        assert!(preflight.message.contains("ISO"));
        assert!(preflight.message.contains("disable ISO"));
    }

    #[test]
    fn nearest_ancestor_skips_missing_output_folders() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("a").join("b").join("out");
        let ancestor = nearest_existing_ancestor(&missing).unwrap();
        assert_eq!(ancestor, dir.path());
    }

    #[test]
    fn format_bytes_uses_gib_and_mib() {
        assert_eq!(format_bytes(2 * GIB), "2.00 GiB");
        assert_eq!(format_bytes(256 * 1024 * 1024), "256 MiB");
    }
}
