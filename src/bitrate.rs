use anyhow::{Context, Result, bail};

use crate::audio::resolve_title_audio;
use crate::media::MediaInfo;
use crate::project::{DiscSize, Project};

pub const GIB: u64 = 1024 * 1024 * 1024;
/// Menus, navigation streams, UDF filesystem metadata and ISO padding.
pub const RESERVE_BYTES: u64 = 150 * 1024 * 1024;
/// `.m2ts` transport-stream packetization overhead.
pub const TS_OVERHEAD: f64 = 1.06;
pub const MIN_VIDEO_BITRATE_BPS: u64 = 4_000_000;
pub const MAX_VIDEO_BITRATE_BPS: u64 = 35_000_000;
pub const LOW_QUALITY_BITRATE_BPS: u64 = 8_000_000;
/// Maximum Blu-ray transport-stream rate.
pub const BD_MUX_LIMIT_BPS: u64 = 40_000_000;
/// Headroom kept below the 40 Mbps mux ceiling for PSI/PCR and scheduling.
pub const MUX_SAFETY_BPS: u64 = 500_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BitrateStatus {
    Ok,
    LowBitrate,
    Capped,
    Overflow,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TitleBudget {
    pub duration: f64,
    /// Sum of all audio track bitrates muxed into this title.
    pub audio_bps: u64,
    pub audio_tracks: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SmartBitrateEstimate {
    /// Chosen/recommended video bitrate (clamped for smart mode).
    pub video_bitrate: u64,
    /// Unclamped bitrate implied by the capacity budget (smart mode only).
    pub raw_video_bitrate_bps: i64,
    pub estimated_iso_bytes: u64,
    pub usable_bytes: Option<u64>,
    pub total_duration: f64,
    pub total_audio_bits: f64,
    pub peak_audio_bps: u64,
    pub audio_track_count: usize,
    pub status: BitrateStatus,
    pub fits: bool,
    pub mux_fits: bool,
    pub clamped_low: bool,
    pub clamped_high: bool,
    pub suggested_disc: Option<DiscSize>,
    pub warnings: Vec<String>,
}

pub fn usable_bytes(size: DiscSize) -> Option<u64> {
    match size {
        DiscSize::Bd25 => Some((22.2 * GIB as f64).round() as u64),
        DiscSize::Bd50 => Some((44.5 * GIB as f64).round() as u64),
        DiscSize::Bd100 => Some((89.0 * GIB as f64).round() as u64),
        DiscSize::Custom => None,
    }
}

fn totals(budgets: &[TitleBudget]) -> (f64, f64, u64, usize) {
    let mut total_duration = 0.0f64;
    let mut total_audio_bits = 0.0f64;
    let mut peak_audio_bps = 0u64;
    let mut audio_track_count = 0usize;
    for budget in budgets {
        let duration = budget.duration.max(0.0);
        total_duration += duration;
        total_audio_bits += budget.audio_bps as f64 * duration;
        peak_audio_bps = peak_audio_bps.max(budget.audio_bps);
        audio_track_count += budget.audio_tracks;
    }
    (
        total_duration,
        total_audio_bits,
        peak_audio_bps,
        audio_track_count,
    )
}

fn estimated_iso_bytes(total_duration: f64, total_audio_bits: f64, video_bps: u64) -> u64 {
    let stream_bits = video_bps as f64 * total_duration + total_audio_bits;
    let stream_bytes = (stream_bits.max(0.0) * TS_OVERHEAD / 8.0).ceil() as u64;
    RESERVE_BYTES.saturating_add(stream_bytes)
}

/// Maximum video bitrate that keeps `(video + peak audio) * 1.06` below the
/// 40 Mbps mux ceiling with safety headroom.
pub fn mux_video_cap(peak_audio_bps: u64) -> u64 {
    let payload_limit =
        ((BD_MUX_LIMIT_BPS - MUX_SAFETY_BPS) as f64 / TS_OVERHEAD) - peak_audio_bps as f64;
    if payload_limit <= 0.0 {
        0
    } else {
        payload_limit.floor() as u64
    }
}

fn mux_fits(video_bps: u64, peak_audio_bps: u64) -> bool {
    video_bps <= mux_video_cap(peak_audio_bps)
}

fn format_gb(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1_000_000_000.0)
}

fn format_gib(bytes: u64) -> String {
    format!("{:.1} GiB", bytes as f64 / GIB as f64)
}

fn next_disc(size: DiscSize) -> Option<DiscSize> {
    match size {
        DiscSize::Bd25 => Some(DiscSize::Bd50),
        DiscSize::Bd50 => Some(DiscSize::Bd100),
        DiscSize::Bd100 | DiscSize::Custom => None,
    }
}

fn suggest_larger_smart_disc(disc: DiscSize, budgets: &[TitleBudget]) -> Option<DiscSize> {
    let mut candidate = next_disc(disc);
    while let Some(size) = candidate {
        if let Ok(estimate) = calculate_smart_bitrate_from_budgets(size, budgets)
            && estimate.fits
            && estimate.mux_fits
        {
            return Some(size);
        }
        candidate = next_disc(size);
    }
    None
}

fn suggest_larger_manual_disc(
    disc: DiscSize,
    budgets: &[TitleBudget],
    video_bps: u64,
) -> Option<DiscSize> {
    let (total_duration, total_audio_bits, _, _) = totals(budgets);
    let mut candidate = next_disc(disc);
    while let Some(size) = candidate {
        if let Some(usable) = usable_bytes(size)
            && estimated_iso_bytes(total_duration, total_audio_bits, video_bps) <= usable
        {
            return Some(size);
        }
        candidate = next_disc(size);
    }
    None
}

pub fn calculate_smart_bitrate_from_budgets(
    disc: DiscSize,
    budgets: &[TitleBudget],
) -> Result<SmartBitrateEstimate> {
    let Some(usable) = usable_bytes(disc) else {
        bail!("smart bitrate requires BD-25, BD-50, or BD-100 (not a custom disc size)");
    };
    let (total_duration, total_audio_bits, peak_audio_bps, audio_track_count) = totals(budgets);
    if !total_duration.is_finite() || total_duration <= 0.0 {
        bail!("project has no video duration for the smart bitrate calculation");
    }

    let budget_bits = usable.saturating_sub(RESERVE_BYTES) as f64 * 8.0 / TS_OVERHEAD;
    let raw_f = (budget_bits - total_audio_bits) / total_duration;
    let raw_video_bitrate_bps = if raw_f.is_finite() {
        raw_f
            .floor()
            .clamp(i64::MIN as f64 / 2.0, i64::MAX as f64 / 2.0) as i64
    } else {
        0
    };

    let mux_cap = mux_video_cap(peak_audio_bps);
    let upper = MAX_VIDEO_BITRATE_BPS.min(mux_cap);
    let mut clamped_low = false;
    let mut clamped_high = false;
    let video_bitrate = if upper < MIN_VIDEO_BITRATE_BPS {
        MIN_VIDEO_BITRATE_BPS
    } else if raw_f < MIN_VIDEO_BITRATE_BPS as f64 {
        clamped_low = true;
        MIN_VIDEO_BITRATE_BPS
    } else if raw_f > upper as f64 {
        clamped_high = true;
        upper
    } else {
        raw_f.floor() as u64
    };

    let estimated_iso_bytes = estimated_iso_bytes(total_duration, total_audio_bits, video_bitrate);
    let fits = estimated_iso_bytes <= usable;
    let mux_fits = mux_fits(video_bitrate, peak_audio_bps);
    let suggested_disc = if fits {
        None
    } else {
        suggest_larger_smart_disc(disc, budgets)
    };

    let mut warnings = Vec::new();
    if !fits {
        let suggestion = suggested_disc
            .map(|size| format!(" Switch to {}.", size.label()))
            .unwrap_or_else(|| {
                " No standard Blu-ray size fits; shorten the content or reduce audio bitrates."
                    .to_string()
            });
        warnings.push(format!(
            "Estimated ISO ~{} exceeds the {} usable budget of {} even at {:.1} Mbps.{}",
            format_gb(estimated_iso_bytes),
            disc.label(),
            format_gib(usable),
            MIN_VIDEO_BITRATE_BPS as f64 / 1_000_000.0,
            suggestion
        ));
    }
    if !mux_fits {
        let cap = mux_cap as f64 / 1_000_000.0;
        warnings.push(format!(
            "Audio ({:.1} Mbps peak) plus video ({:.1} Mbps) exceeds the 40 Mbps BD-ROM mux limit; the safe video ceiling is {:.1} Mbps.",
            peak_audio_bps as f64 / 1_000_000.0,
            video_bitrate as f64 / 1_000_000.0,
            cap
        ));
    }
    if clamped_high && fits && mux_fits {
        if video_bitrate >= MAX_VIDEO_BITRATE_BPS {
            let use_pct = estimated_iso_bytes as f64 / usable as f64 * 100.0;
            warnings.push(format!(
                "Video bitrate is capped at 35.0 Mbps; estimated ISO ~{} uses only {:.0}% of the {} usable budget.",
                format_gb(estimated_iso_bytes),
                use_pct,
                disc.label()
            ));
        } else {
            warnings.push(format!(
                "Video bitrate is capped at {:.1} Mbps to keep peak audio + video under the 40 Mbps BD-ROM mux limit.",
                video_bitrate as f64 / 1_000_000.0
            ));
        }
    }
    if fits && mux_fits && video_bitrate < LOW_QUALITY_BITRATE_BPS {
        warnings.push(format!(
            "Calculated video bitrate is {:.1} Mbps, below 8.0 Mbps; video quality may suffer on long content.",
            video_bitrate as f64 / 1_000_000.0
        ));
    }

    let status = if !fits || !mux_fits {
        BitrateStatus::Overflow
    } else if clamped_high {
        BitrateStatus::Capped
    } else if video_bitrate < LOW_QUALITY_BITRATE_BPS {
        BitrateStatus::LowBitrate
    } else {
        BitrateStatus::Ok
    };

    Ok(SmartBitrateEstimate {
        video_bitrate,
        raw_video_bitrate_bps,
        estimated_iso_bytes,
        usable_bytes: Some(usable),
        total_duration,
        total_audio_bits,
        peak_audio_bps,
        audio_track_count,
        status,
        fits,
        mux_fits,
        clamped_low,
        clamped_high,
        suggested_disc,
        warnings,
    })
}

pub fn estimate_with_bitrate_from_budgets(
    disc: DiscSize,
    budgets: &[TitleBudget],
    video_bitrate: u64,
) -> Result<SmartBitrateEstimate> {
    let (total_duration, total_audio_bits, peak_audio_bps, audio_track_count) = totals(budgets);
    if !total_duration.is_finite() || total_duration <= 0.0 {
        bail!("project has no video duration for the size estimate");
    }
    let usable = usable_bytes(disc);
    let estimated_iso_bytes = estimated_iso_bytes(total_duration, total_audio_bits, video_bitrate);
    let fits = usable.is_none_or(|limit| estimated_iso_bytes <= limit);
    let mux_fits = mux_fits(video_bitrate, peak_audio_bps);
    let suggested_disc = if fits || usable.is_none() {
        None
    } else {
        suggest_larger_manual_disc(disc, budgets, video_bitrate)
    };

    let mut warnings = Vec::new();
    if let Some(usable) = usable {
        if !fits {
            let suggestion = suggested_disc
                .map(|size| format!(" Switch to {} or enable Smart Bitrate.", size.label()))
                .unwrap_or_else(|| {
                    " Enable Smart Bitrate or reduce the manual bitrate.".to_string()
                });
            warnings.push(format!(
                "Manual video bitrate {:.1} Mbps produces an estimated ISO of ~{}, exceeding the {} usable budget of {}.{}",
                video_bitrate as f64 / 1_000_000.0,
                format_gb(estimated_iso_bytes),
                disc.label(),
                format_gib(usable),
                suggestion
            ));
        }
    }
    if !mux_fits {
        warnings.push(format!(
            "Manual video bitrate {:.1} Mbps plus peak audio {:.1} Mbps exceeds the 40 Mbps BD-ROM mux limit (safe video ceiling {:.1} Mbps).",
            video_bitrate as f64 / 1_000_000.0,
            peak_audio_bps as f64 / 1_000_000.0,
            mux_video_cap(peak_audio_bps) as f64 / 1_000_000.0
        ));
    }
    if usable.is_some() && video_bitrate < LOW_QUALITY_BITRATE_BPS {
        warnings.push(format!(
            "Video bitrate is {:.1} Mbps, below 8.0 Mbps; video quality may suffer.",
            video_bitrate as f64 / 1_000_000.0
        ));
    }

    let status = if !fits || !mux_fits {
        BitrateStatus::Overflow
    } else if video_bitrate < LOW_QUALITY_BITRATE_BPS {
        BitrateStatus::LowBitrate
    } else if disc == DiscSize::Custom {
        BitrateStatus::Custom
    } else {
        BitrateStatus::Ok
    };

    Ok(SmartBitrateEstimate {
        video_bitrate,
        raw_video_bitrate_bps: video_bitrate as i64,
        estimated_iso_bytes,
        usable_bytes: usable,
        total_duration,
        total_audio_bits,
        peak_audio_bps,
        audio_track_count,
        status,
        fits,
        mux_fits,
        clamped_low: false,
        clamped_high: false,
        suggested_disc,
        warnings,
    })
}

/// Build disc budgets by resolving each title's audio tracks the same way the
/// encoder does.
pub fn project_budgets(project: &Project, infos: &[Option<MediaInfo>]) -> Result<Vec<TitleBudget>> {
    if infos.len() != project.titles.len() {
        bail!(
            "internal error: media info count ({}) does not match title count ({})",
            infos.len(),
            project.titles.len()
        );
    }
    let default_audio_bitrate = project.encoding.audio_bitrate.unwrap_or(192_000);
    let mut budgets = Vec::with_capacity(project.titles.len());
    for (index, title) in project.titles.iter().enumerate() {
        let info = infos
            .get(index)
            .and_then(|info| info.as_ref())
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "title {:?} needs a probed source video before the disc budget can be calculated",
                    title.name
                )
            })?;
        if !info.duration.is_finite() || info.duration <= 0.0 {
            bail!("title {:?} has an invalid duration", title.name);
        }
        let tracks = resolve_title_audio(title, info, default_audio_bitrate)
            .with_context(|| format!("title {:?} audio tracks for disc budget", title.name))?;
        let mut audio_bps = 0u64;
        for track in &tracks {
            let source = track
                .source
                .and_then(|source_index| info.audio_streams.get(source_index));
            audio_bps = audio_bps.saturating_add(track.estimated_bitrate(source));
        }
        budgets.push(TitleBudget {
            duration: info.duration,
            audio_bps,
            audio_tracks: tracks.len(),
        });
    }
    Ok(budgets)
}

pub fn calculate_smart_bitrate(
    project: &Project,
    infos: &[Option<MediaInfo>],
) -> Result<SmartBitrateEstimate> {
    let budgets = project_budgets(project, infos)?;
    calculate_smart_bitrate_from_budgets(project.encoding.disc_size, &budgets)
}

pub fn estimate_project_size(
    project: &Project,
    infos: &[Option<MediaInfo>],
    video_bitrate: u64,
) -> Result<SmartBitrateEstimate> {
    let budgets = project_budgets(project, infos)?;
    estimate_with_bitrate_from_budgets(project.encoding.disc_size, &budgets, video_bitrate)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn budget(duration: f64, audio_bps: u64) -> TitleBudget {
        TitleBudget {
            duration,
            audio_bps,
            audio_tracks: 1,
        }
    }

    fn test_info(duration: f64, streams: Vec<crate::media::AudioStreamInfo>) -> MediaInfo {
        MediaInfo {
            duration,
            width: 1920,
            height: 1080,
            fps: Some((24000, 1001)),
            avg_frame_rate: Some((24000, 1001)),
            sample_aspect_ratio: Some("1:1".to_string()),
            field_order: Some("progressive".to_string()),
            has_audio: !streams.is_empty(),
            audio_streams: streams,
            chapters: Vec::new(),
            subtitle_streams: Vec::new(),
            pix_fmt: "yuv420p".to_string(),
            color_range: Some("tv".to_string()),
            color_primaries: Some("bt709".to_string()),
            color_transfer: Some("bt709".to_string()),
            color_space: Some("bt709".to_string()),
            bits_per_raw_sample: None,
        }
    }

    fn test_stream(
        codec: &str,
        channels: u32,
        bit_rate: Option<u64>,
    ) -> crate::media::AudioStreamInfo {
        crate::media::AudioStreamInfo {
            codec: codec.to_string(),
            profile: None,
            channels,
            channel_layout: None,
            sample_rate: Some(48_000),
            bit_depth: (codec.starts_with("pcm") || codec == "flac").then_some(24),
            bit_rate,
            language: Some("eng".to_string()),
            title: None,
            eac3_core_kbps: None,
            has_ac3_core: false,
        }
    }

    #[test]
    fn project_budgets_use_default_lpcm_and_passthrough_rates() {
        use crate::project::{AudioCodec, AudioMode, AudioTrackConfig, Project, TitleConfig};
        let mut first = TitleConfig::new("AC-3 default", "one.mkv");
        first.audio.clear();
        let mut second = TitleConfig::new("LPCM", "two.mkv");
        second.audio.push(AudioTrackConfig {
            source: 0,
            language: "eng".to_string(),
            bitrate: None,
            mode: AudioMode::Encode,
            codec: AudioCodec::Lpcm,
            coreless_eac3_policy: Default::default(),
        });
        let project = Project {
            name: "Budget".to_string(),
            output: "/tmp/out".into(),
            menu: Default::default(),
            encoding: Default::default(),
            disc_mode: Default::default(),
            series: None,
            special_features: false,
            setup_menu: crate::project::SetupMenuMode::Auto,
            titles: vec![first, second],
        };
        let infos = vec![
            Some(test_info(100.0, vec![test_stream("ac3", 6, None)])),
            Some(test_info(50.0, vec![test_stream("flac", 6, Some(900_000))])),
        ];
        let budgets = project_budgets(&project, &infos).unwrap();
        assert_eq!(budgets.len(), 2);
        assert_eq!(budgets[0].duration, 100.0);
        assert_eq!(budgets[0].audio_bps, 640_000);
        assert_eq!(budgets[0].audio_tracks, 1);
        assert_eq!(budgets[1].audio_bps, 6 * 48_000 * 24);
        assert_eq!(budgets[1].audio_tracks, 1);
    }

    #[test]
    fn usable_capacities_match_spec() {
        assert_eq!(
            usable_bytes(DiscSize::Bd25),
            Some((22.2 * GIB as f64).round() as u64)
        );
        assert_eq!(
            usable_bytes(DiscSize::Bd50),
            Some((44.5 * GIB as f64).round() as u64)
        );
        assert_eq!(
            usable_bytes(DiscSize::Bd100),
            Some((89.0 * GIB as f64).round() as u64)
        );
        assert_eq!(usable_bytes(DiscSize::Custom), None);
    }

    #[test]
    fn bd25_and_bd50_targets_stay_within_budget() {
        // Two hours with 640 kbps audio should land near the upper bitrate cap
        // on BD-25 and well above it on BD-50.
        let budgets = [budget(7200.0, 640_000)];
        let bd25 = calculate_smart_bitrate_from_budgets(DiscSize::Bd25, &budgets).unwrap();
        assert!(bd25.fits && bd25.mux_fits);
        assert!(bd25.video_bitrate >= MIN_VIDEO_BITRATE_BPS);
        assert!(bd25.video_bitrate <= MAX_VIDEO_BITRATE_BPS);
        assert!(bd25.estimated_iso_bytes <= bd25.usable_bytes.unwrap());

        let bd50 = calculate_smart_bitrate_from_budgets(DiscSize::Bd50, &budgets).unwrap();
        assert!(bd50.fits && bd50.mux_fits);
        assert!(bd50.video_bitrate > bd25.video_bitrate);
        assert!(bd50.video_bitrate <= MAX_VIDEO_BITRATE_BPS);
        assert_eq!(bd50.status, BitrateStatus::Capped);
        assert!(
            bd50.warnings
                .iter()
                .any(|w| w.contains("capped at 35.0 Mbps"))
        );
    }

    #[test]
    fn multi_title_projects_sum_duration_and_audio() {
        let single =
            calculate_smart_bitrate_from_budgets(DiscSize::Bd25, &[budget(3600.0, 640_000)])
                .unwrap();
        let multi = calculate_smart_bitrate_from_budgets(
            DiscSize::Bd25,
            &[budget(1800.0, 640_000), budget(1800.0, 640_000)],
        )
        .unwrap();
        assert_eq!(multi.total_duration, 3600.0);
        assert_eq!(multi.audio_track_count, 2);
        assert!((multi.video_bitrate as i64 - single.video_bitrate as i64).abs() <= 64);
    }

    #[test]
    fn long_content_below_four_mbps_overflows_and_suggests_larger_disc() {
        // 20 hours cannot fit in BD-25 even at the 4 Mbps floor.
        let budgets = [budget(72_000.0, 640_000)];
        let bd25 = calculate_smart_bitrate_from_budgets(DiscSize::Bd25, &budgets).unwrap();
        assert_eq!(bd25.video_bitrate, MIN_VIDEO_BITRATE_BPS);
        assert!(bd25.clamped_low);
        assert_eq!(bd25.status, BitrateStatus::Overflow);
        assert!(!bd25.fits);
        assert_eq!(bd25.suggested_disc, Some(DiscSize::Bd50));
        assert!(bd25.warnings.iter().any(|w| w.contains("Switch to BD-50")));

        let bd50 = calculate_smart_bitrate_from_budgets(DiscSize::Bd50, &budgets).unwrap();
        assert!(bd50.fits);
        assert_ne!(bd50.status, BitrateStatus::Overflow);
    }

    #[test]
    fn low_quality_bitrate_is_flagged() {
        // ~15 hours on BD-25 yields roughly 2.6 Mbps before clamping? Use a
        // duration that yields between 4 and 8 Mbps.
        let budgets = [budget(9.0 * 3600.0, 640_000)];
        let estimate = calculate_smart_bitrate_from_budgets(DiscSize::Bd25, &budgets).unwrap();
        assert!(estimate.fits);
        assert!(estimate.video_bitrate >= MIN_VIDEO_BITRATE_BPS);
        assert!(estimate.video_bitrate < LOW_QUALITY_BITRATE_BPS);
        assert_eq!(estimate.status, BitrateStatus::LowBitrate);
        assert!(
            estimate
                .warnings
                .iter()
                .any(|w| w.contains("below 8.0 Mbps"))
        );
    }

    #[test]
    fn peak_audio_respects_mux_ceiling() {
        // Four 7.1 lossless tracks (~14 Mbps) must lower the video ceiling.
        let budgets = [budget(3600.0, 14_000_000)];
        let estimate = calculate_smart_bitrate_from_budgets(DiscSize::Bd100, &budgets).unwrap();
        let cap = mux_video_cap(14_000_000);
        assert!(cap < MAX_VIDEO_BITRATE_BPS);
        assert!(estimate.video_bitrate <= cap);
        assert_eq!(estimate.video_bitrate, cap);
        assert!(estimate.mux_fits);
        assert!(estimate.clamped_high);
        assert!(estimate.warnings.iter().any(|w| w.contains("40 Mbps")));
    }

    #[test]
    fn manual_estimate_reports_overflow_and_custom_has_no_cap() {
        let budgets = [budget(7200.0, 640_000)];
        let ok = estimate_with_bitrate_from_budgets(DiscSize::Bd25, &budgets, 20_000_000).unwrap();
        assert!(ok.fits);
        assert_eq!(ok.status, BitrateStatus::Ok);

        let over =
            estimate_with_bitrate_from_budgets(DiscSize::Bd25, &budgets, 35_000_000).unwrap();
        assert!(!over.fits);
        assert_eq!(over.status, BitrateStatus::Overflow);
        assert_eq!(over.suggested_disc, Some(DiscSize::Bd50));

        let custom =
            estimate_with_bitrate_from_budgets(DiscSize::Custom, &budgets, 35_000_000).unwrap();
        assert!(custom.fits);
        assert_eq!(custom.usable_bytes, None);
        assert_eq!(custom.status, BitrateStatus::Custom);
    }

    #[test]
    fn manual_estimate_reports_mux_limit() {
        let budgets = [budget(3600.0, 14_000_000)];
        let estimate =
            estimate_with_bitrate_from_budgets(DiscSize::Bd100, &budgets, 35_000_000).unwrap();
        assert!(!estimate.mux_fits);
        assert_eq!(estimate.status, BitrateStatus::Overflow);
        assert!(estimate.warnings.iter().any(|w| w.contains("mux limit")));
    }

    #[test]
    fn series_smart_bitrate_sums_every_episode_and_audio_track() {
        use crate::project::{
            AudioCodec, AudioMode, AudioTrackConfig, DiscMode, Project, SeriesConfig, TitleConfig,
        };

        fn cfg(source: usize, bitrate: u64) -> AudioTrackConfig {
            AudioTrackConfig {
                source,
                language: "eng".to_string(),
                bitrate: Some(bitrate),
                mode: AudioMode::Encode,
                codec: AudioCodec::Ac3,
                coreless_eac3_policy: Default::default(),
            }
        }

        let durations = [7200.0_f64, 10_800.0, 3600.0];
        let mut titles = Vec::new();
        let mut infos = Vec::new();
        for (i, duration) in durations.iter().copied().enumerate() {
            let mut title = TitleConfig::new(format!("Episode {}", i + 1), format!("ep{i}.mkv"));
            title.audio = if i == 1 {
                vec![cfg(0, 448_000)]
            } else {
                vec![cfg(0, 448_000), cfg(1, 192_000)]
            };
            titles.push(title);
            infos.push(Some(test_info(
                duration,
                vec![test_stream("ac3", 6, None), test_stream("ac3", 2, None)],
            )));
        }
        let project = Project {
            name: "Series Budget".to_string(),
            output: "/tmp/out".into(),
            menu: Default::default(),
            encoding: Default::default(),
            disc_mode: DiscMode::Series,
            series: Some(SeriesConfig::new("Show")),
            special_features: false,
            setup_menu: crate::project::SetupMenuMode::Auto,
            titles,
        };

        let budgets = project_budgets(&project, &infos).unwrap();
        assert_eq!(budgets.len(), 3);
        assert_eq!(budgets[0].audio_bps, 448_000 + 192_000);
        assert_eq!(budgets[0].audio_tracks, 2);
        assert_eq!(budgets[1].audio_bps, 448_000);
        assert_eq!(budgets[1].audio_tracks, 1);
        assert_eq!(budgets[2].audio_bps, 448_000 + 192_000);
        assert_eq!(budgets[2].audio_tracks, 2);

        let estimate = calculate_smart_bitrate(&project, &infos).unwrap();
        assert_eq!(estimate.total_duration, 21_600.0);
        assert_eq!(estimate.audio_track_count, 5);
        assert_eq!(estimate.peak_audio_bps, 640_000);
        let equivalent = calculate_smart_bitrate_from_budgets(
            DiscSize::Bd25,
            &[
                budget(7200.0, 640_000),
                budget(10_800.0, 448_000),
                budget(3600.0, 640_000),
            ],
        )
        .unwrap();
        assert_eq!(estimate.video_bitrate, equivalent.video_bitrate);
        assert_eq!(estimate.status, equivalent.status);
        // Summing episodes gives a lower bitrate than budgeting only Episode 1.
        let first_only =
            calculate_smart_bitrate_from_budgets(DiscSize::Bd25, &[budget(7200.0, 640_000)])
                .unwrap();
        assert!(estimate.video_bitrate < first_only.video_bitrate);
    }

    #[test]
    fn special_feature_clips_count_toward_smart_bitrate() {
        use crate::project::{
            AudioCodec, AudioMode, AudioTrackConfig, ClipKind, DiscMode, Project, SetupMenuMode,
            TitleConfig,
        };
        let mut title = TitleConfig::new("Feature", "feature.mp4");
        title.audio.push(AudioTrackConfig {
            source: 0,
            language: "eng".to_string(),
            bitrate: Some(640_000),
            mode: AudioMode::Encode,
            codec: AudioCodec::Ac3,
            coreless_eac3_policy: Default::default(),
        });
        let mut bonus = TitleConfig::new("Behind the Scenes", "bonus.mp4");
        bonus.kind = ClipKind::SpecialFeature;
        bonus.audio.push(AudioTrackConfig {
            source: 0,
            language: "eng".to_string(),
            bitrate: Some(192_000),
            mode: AudioMode::Encode,
            codec: AudioCodec::Ac3,
            coreless_eac3_policy: Default::default(),
        });
        let project = Project {
            name: "Feature + bonus".to_string(),
            output: "/tmp/out".into(),
            menu: Default::default(),
            encoding: Default::default(),
            disc_mode: DiscMode::Movie,
            series: None,
            special_features: true,
            setup_menu: SetupMenuMode::Auto,
            titles: vec![title, bonus],
        };
        let infos = vec![
            Some(test_info(7200.0, vec![test_stream("ac3", 6, None)])),
            Some(test_info(1800.0, vec![test_stream("ac3", 2, None)])),
        ];
        let budgets = project_budgets(&project, &infos).unwrap();
        assert_eq!(budgets.len(), 2);
        assert_eq!(budgets[0].duration + budgets[1].duration, 9000.0);
        let estimate = calculate_smart_bitrate(&project, &infos).unwrap();
        assert_eq!(estimate.total_duration, 9000.0);
        assert_eq!(estimate.audio_track_count, 2);
        let feature_only =
            calculate_smart_bitrate_from_budgets(DiscSize::Bd25, &[budget(7200.0, 640_000)])
                .unwrap();
        assert!(estimate.video_bitrate < feature_only.video_bitrate);
    }

    #[test]
    fn coreless_eac3_dual_fallback_adds_companion_ac3_to_budget() {
        use crate::project::{
            AudioCodec, AudioMode, AudioTrackConfig, DiscMode, Eac3CompatMode, Project,
            SetupMenuMode, TitleConfig,
        };
        fn eac3_stream(channels: u32, bit_rate: Option<u64>) -> crate::media::AudioStreamInfo {
            let mut stream = test_stream("eac3", channels, bit_rate);
            stream.eac3_core_kbps = Some(0);
            stream.has_ac3_core = false;
            stream
        }
        fn project_with_policy(policy: Eac3CompatMode) -> Project {
            let mut title = TitleConfig::new("Coreless", "coreless.mkv");
            let mut cfg = AudioTrackConfig::new(0, "eng", None);
            cfg.mode = AudioMode::Auto;
            cfg.codec = AudioCodec::Auto;
            cfg.coreless_eac3_policy = policy;
            title.audio.push(cfg);
            Project {
                name: "Coreless EAC3".to_string(),
                output: "/tmp/out".into(),
                menu: Default::default(),
                encoding: Default::default(),
                disc_mode: DiscMode::Movie,
                series: None,
                special_features: false,
                setup_menu: SetupMenuMode::Auto,
                titles: vec![title],
            }
        }

        // 5.1 coreless EAC-3 640k + generated AC-3 640k = 1.28 Mbps.
        let dual = project_with_policy(Eac3CompatMode::DualAc3Fallback);
        let infos = vec![Some(test_info(7200.0, vec![eac3_stream(6, Some(640_000))]))];
        let budgets = project_budgets(&dual, &infos).unwrap();
        assert_eq!(budgets[0].audio_bps, 1_280_000);
        assert_eq!(budgets[0].audio_tracks, 2);
        let estimate = calculate_smart_bitrate(&dual, &infos).unwrap();
        assert_eq!(estimate.peak_audio_bps, 1_280_000);
        assert_eq!(estimate.audio_track_count, 2);

        // Stereo coreless EAC-3 192k + generated stereo AC-3 384k = 576k.
        let infos_stereo = vec![Some(test_info(7200.0, vec![eac3_stream(2, Some(192_000))]))];
        let stereo = project_budgets(&dual, &infos_stereo).unwrap();
        assert_eq!(stereo[0].audio_bps, 576_000);
        assert_eq!(stereo[0].audio_tracks, 2);

        // Keep-only counts only the untouched EAC-3 bitrate.
        let keep = project_with_policy(Eac3CompatMode::KeepEac3Only);
        let keep_budget = project_budgets(&keep, &infos).unwrap();
        assert_eq!(keep_budget[0].audio_bps, 640_000);
        assert_eq!(keep_budget[0].audio_tracks, 1);

        // Transcode-only counts only the generated AC-3 compatibility track.
        let transcode = project_with_policy(Eac3CompatMode::TranscodeAc3);
        let transcode_budget = project_budgets(&transcode, &infos).unwrap();
        assert_eq!(transcode_budget[0].audio_bps, 640_000);
        assert_eq!(transcode_budget[0].audio_tracks, 1);

        // Mono mapping: 192 kbps companion AC-3.
        let infos_mono = vec![Some(test_info(7200.0, vec![eac3_stream(1, Some(96_000))]))];
        let mono = project_budgets(&dual, &infos_mono).unwrap();
        assert_eq!(mono[0].audio_bps, 96_000 + 192_000);
    }
}
