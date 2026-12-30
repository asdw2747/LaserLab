use anyhow::{Context, Result, bail};

use crate::hdmv::{
    CODING_AC3, CODING_DTS, CODING_DTSHD, CODING_DTSHD_MA, CODING_EAC3, CODING_LPCM, CODING_TRUEHD,
};
use crate::media::{AudioStreamInfo, MediaInfo};
use crate::project::{
    AudioCodec, AudioMode, AudioTrackConfig, MAX_AUDIO_TRACKS, TitleConfig, normalize_lang,
};

/// Conservative fallback bitrate for lossless passthrough streams when
/// ffprobe does not report a usable bitrate.
pub const LOSSLESS_AUDIO_FALLBACK_BPS: u64 = 3_500_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncodeCodec {
    Ac3,
    Lpcm,
}

impl EncodeCodec {
    pub fn ffmpeg_name(self) -> &'static str {
        match self {
            Self::Ac3 => "ac3",
            Self::Lpcm => "pcm_bluray",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Ac3 => "AC-3",
            Self::Lpcm => "LPCM",
        }
    }

    pub fn coding(self) -> u8 {
        match self {
            Self::Ac3 => CODING_AC3,
            Self::Lpcm => CODING_LPCM,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioAction {
    Copy,
    Encode {
        codec: EncodeCodec,
        bitrate: Option<u64>,
    },
}

#[derive(Debug, Clone)]
pub struct ResolvedAudio {
    pub source: Option<usize>,
    pub source_codec: Option<String>,
    pub language: [u8; 3],
    pub action: AudioAction,
    pub coding: u8,
    pub channels: u32,
    pub sample_rate: u32,
    pub bit_depth: Option<u32>,
    pub warning: Option<String>,
    pub description: String,
}

fn json_lower(s: Option<&str>) -> String {
    s.unwrap_or("").to_ascii_lowercase()
}

fn copy_spec(source: &AudioStreamInfo) -> Option<(u8, u32, u32, Option<u32>)> {
    let codec = source.codec.to_ascii_lowercase();
    let profile = json_lower(source.profile.as_deref());
    let channels = source.channels;
    let rate = source.sample_rate.unwrap_or(0);
    if channels == 0 || channels > 8 {
        return None;
    }
    match codec.as_str() {
        "ac3" => (rate == 48_000 && channels <= 6).then_some((CODING_AC3, rate, channels, None)),
        // Blu-ray Dolby Digital Plus is an AC-3 core plus E-AC-3 extension.
        // Pure/coreless E-AC-3 (FFmpeg encodes and MKV/streaming DD+ Atmos)
        // is not valid Blu-ray primary audio and some players play it silently.
        "eac3" => (rate == 48_000 && source.eac3_has_ac3_core).then_some((
            CODING_EAC3,
            rate,
            channels,
            None,
        )),
        "dts" => {
            if profile.contains("express") {
                return None;
            }
            if profile.contains("master") || profile.contains("ma") {
                ([48_000, 96_000, 192_000].contains(&rate)).then_some((
                    CODING_DTSHD_MA,
                    rate,
                    channels,
                    None,
                ))
            } else if profile.contains("hra") || profile.contains("hr") || profile.contains("hd") {
                ([48_000, 96_000, 192_000].contains(&rate)).then_some((
                    CODING_DTSHD,
                    rate,
                    channels,
                    None,
                ))
            } else {
                (rate == 48_000 && channels <= 6).then_some((CODING_DTS, rate, channels, None))
            }
        }
        "truehd" | "mlp" => ([48_000, 96_000, 192_000].contains(&rate)).then_some((
            CODING_TRUEHD,
            rate,
            channels,
            None,
        )),
        _ => None,
    }
}

fn is_lossless(codec: &str) -> bool {
    matches!(
        codec,
        "flac" | "alac" | "wavpack" | "ape" | "truehd" | "mlp" | "pcm_bluray"
    ) || codec.starts_with("pcm_")
}

fn source_label(source: Option<&AudioStreamInfo>) -> String {
    match source {
        Some(s) => {
            let mut parts = vec![s.codec.clone()];
            if let Some(profile) = &s.profile {
                if !profile.is_empty() && profile != "unknown" {
                    parts.push(profile.clone());
                }
            }
            parts.push(format!("{}ch", s.channels));
            if let Some(rate) = s.sample_rate {
                parts.push(format!("{} Hz", rate));
            }
            if let Some(bits) = s.bit_depth {
                parts.push(format!("{bits}-bit"));
            }
            parts.join(" ")
        }
        None => "silence".to_string(),
    }
}

fn encode_lpcm(
    source: Option<&AudioStreamInfo>,
    source_index: Option<usize>,
    language: [u8; 3],
    mut warning: Option<String>,
) -> ResolvedAudio {
    let src_channels = source.map(|s| s.channels).filter(|c| *c > 0).unwrap_or(2);
    let channels = src_channels.clamp(1, 8);
    if src_channels > 8 {
        append_warning(
            &mut warning,
            "more than 8 channels cannot fit in Blu-ray LPCM; using 7.1",
        );
    }
    let src_rate = source.and_then(|s| s.sample_rate).unwrap_or(48_000);
    let sample_rate = if [48_000, 96_000, 192_000].contains(&src_rate) {
        src_rate
    } else {
        append_warning(
            &mut warning,
            format!("LPCM requires 48/96/192 kHz; resampling {src_rate} Hz to 48000 Hz"),
        );
        48_000
    };
    let src_bits = source.and_then(|s| s.bit_depth).unwrap_or(16);
    let bit_depth = if src_bits > 16 { 24 } else { 16 };
    let description = format!(
        "encode {} -> LPCM {}ch {} Hz {}-bit (lossless)",
        source_label(source),
        channels,
        sample_rate,
        bit_depth
    );
    ResolvedAudio {
        source: source_index,
        source_codec: source.map(|s| s.codec.clone()),
        language,
        action: AudioAction::Encode {
            codec: EncodeCodec::Lpcm,
            bitrate: None,
        },
        coding: CODING_LPCM,
        channels,
        sample_rate,
        bit_depth: Some(bit_depth),
        warning,
        description,
    }
}

fn encode_lossy(
    target: EncodeCodec,
    cfg: &AudioTrackConfig,
    source: Option<&AudioStreamInfo>,
    source_index: Option<usize>,
    language: [u8; 3],
    default_bitrate: u64,
    mut warning: Option<String>,
) -> ResolvedAudio {
    let src_channels = source.map(|s| s.channels).filter(|c| *c > 0).unwrap_or(2);
    let max_channels = match target {
        EncodeCodec::Ac3 => 6,
        EncodeCodec::Lpcm => 8,
    };
    let channels = src_channels.min(max_channels).max(1);
    if src_channels > max_channels {
        append_warning(
            &mut warning,
            format!(
                "{} channels downmixed to {} channels for {}",
                src_channels,
                channels,
                target.label()
            ),
        );
    }
    let default_for_target = if channels > 2 {
        640_000
    } else {
        default_bitrate
    };
    let bitrate = cfg.bitrate.unwrap_or(default_for_target);
    let sample_rate = 48_000;
    let description = format!(
        "encode {} -> {} {}ch {} Hz {} kbps",
        source_label(source),
        target.label(),
        channels,
        sample_rate,
        bitrate / 1000
    );
    ResolvedAudio {
        source: source_index,
        source_codec: source.map(|s| s.codec.clone()),
        language,
        action: AudioAction::Encode {
            codec: target,
            bitrate: Some(bitrate),
        },
        coding: target.coding(),
        channels,
        sample_rate,
        bit_depth: None,
        warning,
        description,
    }
}

fn append_warning(slot: &mut Option<String>, message: impl Into<String>) {
    let message = message.into();
    match slot {
        Some(existing) => {
            existing.push_str("; ");
            existing.push_str(&message);
        }
        None => *slot = Some(message),
    }
}

fn copy_result(
    source: &AudioStreamInfo,
    source_index: usize,
    language: [u8; 3],
    coding: u8,
    rate: u32,
    channels: u32,
) -> ResolvedAudio {
    let mut description = format!("copy {} {}ch {} Hz untouched", source.codec, channels, rate);
    if let Some(profile) = &source.profile {
        if !profile.is_empty() && profile != "unknown" {
            description = format!(
                "copy {} ({}) {}ch {} Hz untouched",
                source.codec, profile, channels, rate
            );
        }
    }
    if let Some(bitrate) = source.bit_rate {
        description.push_str(&format!(" ({} kbps)", bitrate / 1000));
    }
    ResolvedAudio {
        source: Some(source_index),
        source_codec: Some(source.codec.clone()),
        language,
        action: AudioAction::Copy,
        coding,
        channels,
        sample_rate: rate,
        bit_depth: None,
        warning: None,
        description,
    }
}

fn resolve_encode(
    cfg: &AudioTrackConfig,
    source: Option<&AudioStreamInfo>,
    source_index: Option<usize>,
    language: [u8; 3],
    default_bitrate: u64,
) -> Result<ResolvedAudio> {
    let target = match cfg.codec {
        AudioCodec::Auto => {
            if source.is_some_and(|s| is_lossless(&s.codec.to_ascii_lowercase())) {
                EncodeCodec::Lpcm
            } else {
                EncodeCodec::Ac3
            }
        }
        AudioCodec::Ac3 => EncodeCodec::Ac3,
        AudioCodec::Eac3 => bail!(
            "E-AC-3 encoding is not supported for Blu-ray: Dolby Digital Plus requires an embedded AC-3 core, and FFmpeg only produces pure E-AC-3 that can play silently on some players. Use AC-3 or LPCM; pure E-AC-3 sources convert to AC-3 in Auto"
        ),
        AudioCodec::Dts => bail!(
            "DTS encoding is not supported; DTS, DTS-HD, and DTS-HD MA sources are preserved with passthrough (Auto or Copy), or choose AC-3/LPCM"
        ),
        AudioCodec::Lpcm => EncodeCodec::Lpcm,
    };
    if target == EncodeCodec::Lpcm {
        Ok(encode_lpcm(source, source_index, language, None))
    } else {
        Ok(encode_lossy(
            target,
            cfg,
            source,
            source_index,
            language,
            default_bitrate,
            None,
        ))
    }
}

pub fn resolve_audio_track(
    cfg: &AudioTrackConfig,
    source: Option<&AudioStreamInfo>,
    source_index: Option<usize>,
    default_bitrate: u64,
) -> Result<ResolvedAudio> {
    let language = crate::project::language_bytes(&cfg.language);
    match cfg.mode {
        AudioMode::Copy => {
            let info = source.ok_or_else(|| {
                anyhow::anyhow!(
                    "audio track {} is set to Copy but the source has no audio stream",
                    cfg.source + 1
                )
            })?;
            let index = source_index.ok_or_else(|| {
                anyhow::anyhow!("audio track {} has no source stream index", cfg.source + 1)
            })?;
            if info.codec.eq_ignore_ascii_case("eac3") && !info.eac3_has_ac3_core {
                bail!(
                    "audio source {} is pure E-AC-3 without an embedded AC-3 core; pure E-AC-3 is not Blu-ray-compliant and can play silently on some players (e.g. Samsung). Use Auto or Convert to AC-3 instead",
                    cfg.source + 1
                );
            }
            let (coding, rate, channels, _) = copy_spec(info).ok_or_else(|| {
                anyhow::anyhow!(
                    "audio source {} ({}, {}ch, {} Hz) cannot be copied to Blu-ray as-is; use Auto or Convert",
                    cfg.source + 1,
                    info.codec,
                    info.channels,
                    info.sample_rate.unwrap_or(0)
                )
            })?;
            Ok(copy_result(info, index, language, coding, rate, channels))
        }
        AudioMode::Encode => resolve_encode(cfg, source, source_index, language, default_bitrate),
        AudioMode::Auto => {
            let Some(info) = source else {
                let mut resolved = encode_lossy(
                    EncodeCodec::Ac3,
                    cfg,
                    None,
                    None,
                    language,
                    default_bitrate,
                    None,
                );
                resolved.description = format!(
                    "encode silence -> AC-3 {}ch 48000 Hz {} kbps",
                    resolved.channels,
                    resolved.action_bitrate().unwrap_or(default_bitrate) / 1000
                );
                return Ok(resolved);
            };
            let index = source_index.ok_or_else(|| {
                anyhow::anyhow!("audio track {} has no source stream index", cfg.source + 1)
            })?;
            if let Some((coding, rate, channels, _)) = copy_spec(info) {
                return Ok(copy_result(info, index, language, coding, rate, channels));
            }
            let codec_lower = info.codec.to_ascii_lowercase();
            if codec_lower == "eac3" {
                let warning = Some(format!(
                    "{} has no embedded AC-3 core; pure E-AC-3 is not Blu-ray-compliant and can play silently on some players (e.g. Samsung). Converting to AC-3 for compatibility",
                    source_label(Some(info))
                ));
                return Ok(encode_lossy(
                    EncodeCodec::Ac3,
                    cfg,
                    Some(info),
                    Some(index),
                    language,
                    default_bitrate,
                    warning,
                ));
            }
            if is_lossless(&codec_lower) {
                Ok(encode_lpcm(Some(info), Some(index), language, None))
            } else {
                let warning = Some(format!(
                    "source {} is not Blu-ray compatible; converting to AC-3",
                    source_label(Some(info))
                ));
                Ok(encode_lossy(
                    EncodeCodec::Ac3,
                    cfg,
                    Some(info),
                    Some(index),
                    language,
                    default_bitrate,
                    warning,
                ))
            }
        }
    }
}

fn passthrough_fallback_bitrate(coding: u8, channels: u32) -> u64 {
    match coding {
        CODING_AC3 => 640_000,
        CODING_EAC3 => 1_500_000,
        CODING_DTS => 1_536_000,
        CODING_DTSHD => 3_000_000,
        CODING_DTSHD_MA | CODING_TRUEHD => LOSSLESS_AUDIO_FALLBACK_BPS,
        _ if channels > 0 => channels as u64 * 1_000_000,
        _ => 1_000_000,
    }
}

impl ResolvedAudio {
    pub fn action_bitrate(&self) -> Option<u64> {
        match self.action {
            AudioAction::Copy => None,
            AudioAction::Encode { bitrate, .. } => bitrate,
        }
    }

    /// Best available encoded bitrate estimate for disc-size calculations.
    ///
    /// Encoded lossy tracks use their configured target, LPCM uses the exact
    /// uncompressed rate, and passthrough tracks use ffprobe's reported stream
    /// bitrate when available, falling back to conservative codec defaults.
    pub fn estimated_bitrate(&self, source: Option<&AudioStreamInfo>) -> u64 {
        match self.action {
            AudioAction::Encode {
                codec: EncodeCodec::Lpcm,
                ..
            } => {
                let bits = self.bit_depth.unwrap_or(16) as u64;
                (self.channels as u64)
                    .saturating_mul(self.sample_rate as u64)
                    .saturating_mul(bits)
            }
            AudioAction::Encode {
                bitrate: Some(bitrate),
                ..
            } => bitrate,
            AudioAction::Encode { codec, .. } => match codec {
                EncodeCodec::Ac3 => 640_000,
                EncodeCodec::Lpcm => 0,
            },
            AudioAction::Copy => source
                .and_then(|stream| stream.bit_rate)
                .filter(|bitrate| *bitrate > 0)
                .unwrap_or_else(|| passthrough_fallback_bitrate(self.coding, self.channels)),
        }
    }
}

/// Resolve all audio tracks for a title using the same planning rules as the
/// build pipeline (including the implicit default track when none are listed).
pub fn resolve_title_audio(
    title: &TitleConfig,
    info: &MediaInfo,
    default_bitrate: u64,
) -> Result<Vec<ResolvedAudio>> {
    let mut tracks = Vec::new();
    if title.audio.is_empty() {
        let source = info.audio_streams.first();
        let language = source
            .and_then(|s| s.language.as_deref())
            .and_then(|l| normalize_lang(l).ok())
            .unwrap_or_else(|| "eng".to_string());
        let cfg = AudioTrackConfig::new(0, language, None);
        let source_index = source.map(|_| 0usize);
        let resolved = resolve_audio_track(&cfg, source, source_index, default_bitrate)
            .with_context(|| format!("title {:?} default audio track", title.name))?;
        tracks.push(resolved);
    } else {
        if title.audio.len() > MAX_AUDIO_TRACKS {
            bail!("title {:?} has too many audio tracks", title.name);
        }
        for (k, cfg) in title.audio.iter().enumerate() {
            let source = if info.has_audio {
                if cfg.source >= info.audio_streams.len() {
                    bail!(
                        "title {:?} audio track {} selects source audio stream {}, but the video only has {} audio stream(s)",
                        title.name,
                        k + 1,
                        cfg.source + 1,
                        info.audio_streams.len()
                    );
                }
                Some(&info.audio_streams[cfg.source])
            } else {
                None
            };
            let source_index = if info.has_audio {
                Some(cfg.source)
            } else {
                None
            };
            let resolved = resolve_audio_track(cfg, source, source_index, default_bitrate)
                .with_context(|| format!("title {:?} audio track {}", title.name, k + 1))?;
            tracks.push(resolved);
        }
    }
    Ok(tracks)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(codec: &str, profile: Option<&str>, channels: u32, rate: u32) -> AudioStreamInfo {
        AudioStreamInfo {
            codec: codec.to_string(),
            profile: profile.map(str::to_string),
            channels,
            channel_layout: None,
            sample_rate: Some(rate),
            bit_depth: Some(16),
            bit_rate: None,
            language: Some("eng".to_string()),
            title: None,
            eac3_has_ac3_core: false,
        }
    }

    fn cfg(mode: AudioMode, codec: AudioCodec) -> AudioTrackConfig {
        let mut cfg = AudioTrackConfig::new(0, "eng", None);
        cfg.mode = mode;
        cfg.codec = codec;
        cfg
    }

    #[test]
    fn auto_copies_compatible_ac3_51() {
        let s = stream("ac3", None, 6, 48_000);
        let r = resolve_audio_track(
            &cfg(AudioMode::Auto, AudioCodec::Auto),
            Some(&s),
            Some(0),
            192_000,
        )
        .unwrap();
        assert_eq!(r.action, AudioAction::Copy);
        assert_eq!(r.coding, CODING_AC3);
        assert_eq!(r.channels, 6);
    }

    #[test]
    fn auto_copies_dts_hd_ma_with_master_coding() {
        let s = stream("dts", Some("DTS-HD MA"), 8, 96_000);
        let r = resolve_audio_track(
            &cfg(AudioMode::Auto, AudioCodec::Auto),
            Some(&s),
            Some(0),
            192_000,
        )
        .unwrap();
        assert_eq!(r.action, AudioAction::Copy);
        assert_eq!(r.coding, CODING_DTSHD_MA);
    }

    #[test]
    fn auto_copies_truehd() {
        let s = stream("truehd", Some("Dolby TrueHD + Atmos"), 8, 48_000);
        let r = resolve_audio_track(
            &cfg(AudioMode::Auto, AudioCodec::Auto),
            Some(&s),
            Some(0),
            192_000,
        )
        .unwrap();
        assert_eq!(r.action, AudioAction::Copy);
        assert_eq!(r.coding, CODING_TRUEHD);
    }

    #[test]
    fn auto_encodes_flac_to_lpcm_24_preserving_channels() {
        let mut s = stream("flac", None, 6, 48_000);
        s.bit_depth = Some(24);
        let r = resolve_audio_track(
            &cfg(AudioMode::Auto, AudioCodec::Auto),
            Some(&s),
            Some(0),
            192_000,
        )
        .unwrap();
        assert_eq!(r.coding, CODING_LPCM);
        assert_eq!(r.channels, 6);
        assert_eq!(r.bit_depth, Some(24));
    }

    #[test]
    fn auto_converts_coreless_eac3_to_ac3_with_warning() {
        let s = stream("eac3", Some("Dolby Digital Plus + Dolby Atmos"), 6, 48_000);
        let r = resolve_audio_track(
            &cfg(AudioMode::Auto, AudioCodec::Auto),
            Some(&s),
            Some(0),
            192_000,
        )
        .unwrap();
        assert_eq!(
            r.action,
            AudioAction::Encode {
                codec: EncodeCodec::Ac3,
                bitrate: Some(640_000)
            }
        );
        assert_eq!(r.coding, CODING_AC3);
        let warning = r.warning.expect("coreless E-AC-3 conversion warning");
        assert!(warning.contains("AC-3 core"), "{warning}");
        assert!(warning.contains("Converting to AC-3"), "{warning}");
    }

    #[test]
    fn auto_copies_bluray_eac3_with_ac3_core() {
        let mut s = stream("eac3", Some("Blu-ray Disc"), 8, 48_000);
        s.eac3_has_ac3_core = true;
        let r = resolve_audio_track(
            &cfg(AudioMode::Auto, AudioCodec::Auto),
            Some(&s),
            Some(0),
            192_000,
        )
        .unwrap();
        assert_eq!(r.action, AudioAction::Copy);
        assert_eq!(r.coding, CODING_EAC3);
        assert_eq!(r.channels, 8);
    }

    #[test]
    fn copy_rejects_coreless_eac3_but_allows_bluray_eac3_with_core() {
        let pure = stream("eac3", Some("Dolby Digital Plus + Dolby Atmos"), 6, 48_000);
        let err = resolve_audio_track(
            &cfg(AudioMode::Copy, AudioCodec::Auto),
            Some(&pure),
            Some(0),
            192_000,
        )
        .unwrap_err();
        let text = format!("{err:#}");
        assert!(text.contains("pure E-AC-3"), "{text}");
        assert!(text.contains("AC-3 core"), "{text}");

        let mut bluray = stream("eac3", Some("Blu-ray Disc"), 8, 48_000);
        bluray.eac3_has_ac3_core = true;
        let kept = resolve_audio_track(
            &cfg(AudioMode::Copy, AudioCodec::Eac3),
            Some(&bluray),
            Some(0),
            192_000,
        )
        .unwrap();
        assert_eq!(kept.action, AudioAction::Copy);
        assert_eq!(kept.coding, CODING_EAC3);
    }

    #[test]
    fn encode_to_eac3_is_rejected() {
        let ac3 = stream("ac3", None, 6, 48_000);
        let err = resolve_audio_track(
            &cfg(AudioMode::Encode, AudioCodec::Eac3),
            Some(&ac3),
            Some(0),
            192_000,
        )
        .unwrap_err();
        let text = format!("{err:#}");
        assert!(text.contains("E-AC-3 encoding is not supported"), "{text}");
        assert!(text.contains("AC-3 core"), "{text}");
    }

    #[test]
    fn auto_encodes_aac_51_to_ac3_51_640k() {
        let s = stream("aac", None, 6, 48_000);
        let r = resolve_audio_track(
            &cfg(AudioMode::Auto, AudioCodec::Auto),
            Some(&s),
            Some(0),
            192_000,
        )
        .unwrap();
        assert_eq!(
            r.action,
            AudioAction::Encode {
                codec: EncodeCodec::Ac3,
                bitrate: Some(640_000)
            }
        );
        assert_eq!(r.channels, 6);
    }

    #[test]
    fn copy_rejects_flac_and_441k_ac3() {
        let flac = stream("flac", None, 6, 48_000);
        assert!(
            resolve_audio_track(
                &cfg(AudioMode::Copy, AudioCodec::Auto),
                Some(&flac),
                Some(0),
                192_000
            )
            .is_err()
        );
        let ac3 = stream("ac3", None, 6, 44_100);
        assert!(
            resolve_audio_track(
                &cfg(AudioMode::Copy, AudioCodec::Auto),
                Some(&ac3),
                Some(0),
                192_000
            )
            .is_err()
        );
        let r = resolve_audio_track(
            &cfg(AudioMode::Auto, AudioCodec::Auto),
            Some(&ac3),
            Some(0),
            192_000,
        )
        .unwrap();
        assert!(matches!(
            r.action,
            AudioAction::Encode {
                codec: EncodeCodec::Ac3,
                ..
            }
        ));
    }

    #[test]
    fn estimated_bitrate_handles_lpcm_passthrough_and_fallbacks() {
        let mut truehd = stream("truehd", Some("TrueHD"), 8, 48_000);
        let copy_truehd = ResolvedAudio {
            source: Some(0),
            source_codec: Some("truehd".to_string()),
            language: *b"eng",
            action: AudioAction::Copy,
            coding: CODING_TRUEHD,
            channels: 8,
            sample_rate: 48_000,
            bit_depth: None,
            warning: None,
            description: String::new(),
        };
        assert_eq!(
            copy_truehd.estimated_bitrate(Some(&truehd)),
            LOSSLESS_AUDIO_FALLBACK_BPS
        );
        truehd.bit_rate = Some(4_200_000);
        assert_eq!(copy_truehd.estimated_bitrate(Some(&truehd)), 4_200_000);

        let ac3_copy = ResolvedAudio {
            source: Some(0),
            source_codec: Some("ac3".to_string()),
            language: *b"eng",
            action: AudioAction::Copy,
            coding: CODING_AC3,
            channels: 6,
            sample_rate: 48_000,
            bit_depth: None,
            warning: None,
            description: String::new(),
        };
        let ac3_source = stream("ac3", None, 6, 48_000);
        assert_eq!(ac3_copy.estimated_bitrate(Some(&ac3_source)), 640_000);

        let lpcm = ResolvedAudio {
            source: Some(0),
            source_codec: Some("flac".to_string()),
            language: *b"eng",
            action: AudioAction::Encode {
                codec: EncodeCodec::Lpcm,
                bitrate: None,
            },
            coding: CODING_LPCM,
            channels: 6,
            sample_rate: 48_000,
            bit_depth: Some(24),
            warning: None,
            description: String::new(),
        };
        assert_eq!(lpcm.estimated_bitrate(None), 6 * 48_000 * 24);

        let encoded = ResolvedAudio {
            action: AudioAction::Encode {
                codec: EncodeCodec::Ac3,
                bitrate: Some(448_000),
            },
            coding: CODING_AC3,
            bit_depth: None,
            ..lpcm
        };
        assert_eq!(encoded.estimated_bitrate(None), 448_000);
    }

    #[test]
    fn encode_to_dts_is_rejected_but_passthrough_remains() {
        let ac3 = stream("ac3", None, 6, 48_000);
        let err = resolve_audio_track(
            &cfg(AudioMode::Encode, AudioCodec::Dts),
            Some(&ac3),
            Some(0),
            192_000,
        )
        .unwrap_err();
        assert!(format!("{err:#}").contains("DTS encoding is not supported"));

        let dts = stream("dts", Some("DTS-HD MA"), 6, 48_000);
        let kept = resolve_audio_track(
            &cfg(AudioMode::Copy, AudioCodec::Dts),
            Some(&dts),
            Some(0),
            192_000,
        )
        .unwrap();
        assert_eq!(kept.action, AudioAction::Copy);
        assert_eq!(kept.coding, CODING_DTSHD_MA);
    }
}
