use anyhow::Result;

use crate::hdmv::{
    CODING_AC3, CODING_DTS, CODING_DTSHD, CODING_DTSHD_MA, CODING_EAC3, CODING_LPCM, CODING_TRUEHD,
};
use crate::media::AudioStreamInfo;
use crate::project::{AudioCodec, AudioMode, AudioTrackConfig};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncodeCodec {
    Ac3,
    Eac3,
    Dts,
    Lpcm,
}

impl EncodeCodec {
    pub fn ffmpeg_name(self) -> &'static str {
        match self {
            Self::Ac3 => "ac3",
            Self::Eac3 => "eac3",
            Self::Dts => "dca",
            Self::Lpcm => "pcm_bluray",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Ac3 => "AC-3",
            Self::Eac3 => "E-AC-3",
            Self::Dts => "DTS",
            Self::Lpcm => "LPCM",
        }
    }

    pub fn coding(self) -> u8 {
        match self {
            Self::Ac3 => CODING_AC3,
            Self::Eac3 => CODING_EAC3,
            Self::Dts => CODING_DTS,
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
        "eac3" => (rate == 48_000).then_some((CODING_EAC3, rate, channels, None)),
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
        EncodeCodec::Ac3 | EncodeCodec::Eac3 | EncodeCodec::Dts => 6,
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
    if target == EncodeCodec::Dts {
        append_warning(
            &mut warning,
            "FFmpeg's DTS encoder is experimental; AC-3 or LPCM are safer fallbacks",
        );
    }
    let default_for_target = if target == EncodeCodec::Dts {
        if channels > 2 { 1_536_000 } else { 768_000 }
    } else if channels > 2 {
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
) -> ResolvedAudio {
    let target = match cfg.codec {
        AudioCodec::Auto => {
            if source.is_some_and(|s| is_lossless(&s.codec.to_ascii_lowercase())) {
                EncodeCodec::Lpcm
            } else {
                EncodeCodec::Ac3
            }
        }
        AudioCodec::Ac3 => EncodeCodec::Ac3,
        AudioCodec::Eac3 => EncodeCodec::Eac3,
        AudioCodec::Dts => EncodeCodec::Dts,
        AudioCodec::Lpcm => EncodeCodec::Lpcm,
    };
    if target == EncodeCodec::Lpcm {
        encode_lpcm(source, source_index, language, None)
    } else {
        encode_lossy(
            target,
            cfg,
            source,
            source_index,
            language,
            default_bitrate,
            None,
        )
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
        AudioMode::Encode => Ok(resolve_encode(
            cfg,
            source,
            source_index,
            language,
            default_bitrate,
        )),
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

impl ResolvedAudio {
    pub fn action_bitrate(&self) -> Option<u64> {
        match self.action {
            AudioAction::Copy => None,
            AudioAction::Encode { bitrate, .. } => bitrate,
        }
    }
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
}
