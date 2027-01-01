use anyhow::{Context, Result, bail};

use crate::hdmv::{
    CODING_AC3, CODING_DTS, CODING_DTSHD, CODING_DTSHD_MA, CODING_EAC3, CODING_LPCM, CODING_TRUEHD,
};
use crate::media::{AudioStreamInfo, MediaInfo};
use crate::project::{
    AudioCodec, AudioMode, AudioTrackConfig, Eac3CompatMode, MAX_AUDIO_TRACKS, TitleConfig,
    normalize_lang,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedAudio {
    pub source: Option<usize>,
    pub source_codec: Option<String>,
    pub language: [u8; 3],
    pub action: AudioAction,
    pub coding: u8,
    pub channels: u32,
    pub sample_rate: u32,
    pub bit_depth: Option<u32>,
    /// Set only for streams produced by a coreless E-AC-3 policy; used for
    /// badges/labels, cache keys, and explaining companion/transcoded tracks.
    pub coreless_eac3_policy: Option<Eac3CompatMode>,
    pub warning: Option<String>,
    pub description: String,
}

/// Result of resolving one configured audio track rule. Most rules produce
/// one stream, while `DualAc3Fallback` expands a coreless E-AC-3 rule into a
/// generated AC-3 compatibility stream followed by the untouched E-AC-3.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedAudioPlan {
    pub streams: Vec<ResolvedAudio>,
    pub warning: Option<String>,
    pub description: String,
}

/// AC-3 channel count for a generated/transcoded compatibility track:
/// multichannel/5.1+ -> 5.1, stereo -> stereo, mono -> mono.
pub fn eac3_compat_ac3_channels(source_channels: u32) -> u32 {
    match source_channels.max(1) {
        1 => 1,
        2 => 2,
        _ => 6,
    }
}

/// AC-3 bitrate for a compatibility track, matching ffmpeg's `-b:a` mapping:
/// 5.1+ = 640 kbps, stereo = 384 kbps, mono = 192 kbps.
pub fn eac3_compat_ac3_bitrate(source_channels: u32) -> u64 {
    match eac3_compat_ac3_channels(source_channels) {
        1 => 192_000,
        2 => 384_000,
        _ => 640_000,
    }
}

pub fn audio_layout_name(channels: u32) -> &'static str {
    match channels {
        1 => "1.0",
        2 => "2.0",
        4 => "4.0",
        5 => "5.0",
        6 => "5.1",
        7 => "6.1",
        8 => "7.1",
        _ => "",
    }
}

fn audio_coding_name(coding: u8) -> &'static str {
    match coding {
        CODING_AC3 => "AC-3",
        CODING_EAC3 => "E-AC-3",
        CODING_DTS => "DTS",
        CODING_DTSHD => "DTS-HD HR",
        CODING_DTSHD_MA => "DTS-HD MA",
        CODING_TRUEHD => "TrueHD",
        CODING_LPCM => "LPCM",
        _ => "Audio",
    }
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
        // Coreless E-AC-3 is handled by `coreless_eac3_policy` before the
        // generic copy path; when the policy keeps it, copy it untouched.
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
        coreless_eac3_policy: None,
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
        coreless_eac3_policy: None,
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
        coreless_eac3_policy: None,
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

fn is_coreless_eac3(info: &AudioStreamInfo) -> bool {
    info.codec.eq_ignore_ascii_case("eac3") && !info.has_ac3_core
}

fn single_stream_plan(stream: ResolvedAudio) -> ResolvedAudioPlan {
    ResolvedAudioPlan {
        warning: stream.warning.clone(),
        description: stream.description.clone(),
        streams: vec![stream],
    }
}

fn compat_ac3_stream(
    source: &AudioStreamInfo,
    source_index: usize,
    language: [u8; 3],
    policy: Eac3CompatMode,
) -> ResolvedAudio {
    let src_channels = source.channels.max(1);
    let channels = eac3_compat_ac3_channels(src_channels);
    let bitrate = eac3_compat_ac3_bitrate(src_channels);
    let layout = audio_layout_name(channels);
    let verb = match policy {
        Eac3CompatMode::DualAc3Fallback => "generate AC-3 compatibility track",
        Eac3CompatMode::TranscodeAc3 => "transcode coreless E-AC-3 to AC-3 compatibility track",
        Eac3CompatMode::KeepEac3Only => "AC-3 compatibility track",
    };
    ResolvedAudio {
        source: Some(source_index),
        source_codec: Some(source.codec.clone()),
        language,
        action: AudioAction::Encode {
            codec: EncodeCodec::Ac3,
            bitrate: Some(bitrate),
        },
        coding: CODING_AC3,
        channels,
        sample_rate: 48_000,
        bit_depth: None,
        coreless_eac3_policy: Some(policy),
        warning: None,
        description: format!(
            "{verb} ({layout}, {} kbps) from {}",
            bitrate / 1000,
            source_label(Some(source))
        ),
    }
}

fn coreless_dual_plan(
    info: &AudioStreamInfo,
    source_index: usize,
    language: [u8; 3],
) -> Result<ResolvedAudioPlan> {
    let (coding, rate, channels, _) = copy_spec(info).ok_or_else(|| {
        anyhow::anyhow!(
            "coreless E-AC-3 source ({}, {}ch, {} Hz) cannot be carried untouched on Blu-ray; use coreless_eac3_policy = \"transcode_ac3\"",
            info.codec,
            info.channels,
            info.sample_rate.unwrap_or(0)
        )
    })?;
    let companion = compat_ac3_stream(
        info,
        source_index,
        language,
        Eac3CompatMode::DualAc3Fallback,
    );
    let mut original = copy_result(info, source_index, language, coding, rate, channels);
    original.coreless_eac3_policy = Some(Eac3CompatMode::DualAc3Fallback);
    original
        .description
        .push_str(" (track 2, untouched original)");
    let description = format!(
        "{} first + {} second",
        companion.stream_label(),
        original.stream_label()
    );
    Ok(ResolvedAudioPlan {
        streams: vec![companion, original],
        warning: None,
        description,
    })
}

fn coreless_keep_plan(
    info: &AudioStreamInfo,
    source_index: usize,
    language: [u8; 3],
) -> Result<ResolvedAudioPlan> {
    let (coding, rate, channels, _) = copy_spec(info).ok_or_else(|| {
        anyhow::anyhow!(
            "coreless E-AC-3 source ({}, {}ch, {} Hz) cannot be carried untouched on Blu-ray; use coreless_eac3_policy = \"transcode_ac3\"",
            info.codec,
            info.channels,
            info.sample_rate.unwrap_or(0)
        )
    })?;
    let mut original = copy_result(info, source_index, language, coding, rate, channels);
    original.coreless_eac3_policy = Some(Eac3CompatMode::KeepEac3Only);
    let warning = "Coreless E-AC-3 kept only; strict Blu-ray players such as Samsung UBD-KM85C may output silence".to_string();
    original.warning = Some(warning.clone());
    original.description.push_str(" (coreless E-AC-3 only)");
    Ok(ResolvedAudioPlan {
        description: original.description.clone(),
        streams: vec![original],
        warning: Some(warning),
    })
}

fn coreless_transcode_plan(
    info: &AudioStreamInfo,
    source_index: usize,
    language: [u8; 3],
) -> ResolvedAudioPlan {
    let mut stream = compat_ac3_stream(info, source_index, language, Eac3CompatMode::TranscodeAc3);
    let warning =
        "Coreless E-AC-3 transcoded to AC-3 for compatibility; original E-AC-3 is not preserved"
            .to_string();
    stream.warning = Some(warning.clone());
    let description = stream.description.clone();
    ResolvedAudioPlan {
        streams: vec![stream],
        warning: Some(warning),
        description,
    }
}

pub fn resolve_audio_track(
    cfg: &AudioTrackConfig,
    source: Option<&AudioStreamInfo>,
    source_index: Option<usize>,
    default_bitrate: u64,
) -> Result<ResolvedAudioPlan> {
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
            if is_coreless_eac3(info) {
                match cfg.coreless_eac3_policy {
                    Eac3CompatMode::DualAc3Fallback => {
                        return coreless_dual_plan(info, index, language);
                    }
                    Eac3CompatMode::KeepEac3Only => {
                        return coreless_keep_plan(info, index, language);
                    }
                    Eac3CompatMode::TranscodeAc3 => {
                        bail!(
                            "audio track {}: mode = \"copy\" cannot be combined with coreless_eac3_policy = \"transcode_ac3\"; use dual_ac3_fallback or keep_eac3_only, or switch to Auto/Convert",
                            cfg.source + 1
                        );
                    }
                }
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
            Ok(single_stream_plan(copy_result(
                info, index, language, coding, rate, channels,
            )))
        }
        AudioMode::Encode => Ok(single_stream_plan(resolve_encode(
            cfg,
            source,
            source_index,
            language,
            default_bitrate,
        )?)),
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
                return Ok(single_stream_plan(resolved));
            };
            let index = source_index.ok_or_else(|| {
                anyhow::anyhow!("audio track {} has no source stream index", cfg.source + 1)
            })?;
            if is_coreless_eac3(info) {
                match cfg.coreless_eac3_policy {
                    Eac3CompatMode::DualAc3Fallback => {
                        return coreless_dual_plan(info, index, language);
                    }
                    Eac3CompatMode::KeepEac3Only => {
                        return coreless_keep_plan(info, index, language);
                    }
                    Eac3CompatMode::TranscodeAc3 => {
                        return Ok(coreless_transcode_plan(info, index, language));
                    }
                }
            }
            if let Some((coding, rate, channels, _)) = copy_spec(info) {
                return Ok(single_stream_plan(copy_result(
                    info, index, language, coding, rate, channels,
                )));
            }
            let codec_lower = info.codec.to_ascii_lowercase();
            if is_lossless(&codec_lower) {
                Ok(single_stream_plan(encode_lpcm(
                    Some(info),
                    Some(index),
                    language,
                    None,
                )))
            } else {
                let warning = Some(format!(
                    "source {} is not Blu-ray compatible; converting to AC-3",
                    source_label(Some(info))
                ));
                Ok(single_stream_plan(encode_lossy(
                    EncodeCodec::Ac3,
                    cfg,
                    Some(info),
                    Some(index),
                    language,
                    default_bitrate,
                    warning,
                )))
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

    /// True for the generated compatibility AC-3 stream produced by the
    /// dual-fallback or transcode AC-3 policy.
    pub fn is_compat_ac3(&self) -> bool {
        self.coding == CODING_AC3
            && matches!(
                self.coreless_eac3_policy,
                Some(Eac3CompatMode::DualAc3Fallback | Eac3CompatMode::TranscodeAc3)
            )
    }

    /// Compact Blu-ray stream label such as `AC-3 5.1 (Compat)`,
    /// `E-AC-3 5.1`, `DTS-HD MA 7.1`, or `LPCM 5.1`.
    pub fn stream_label(&self) -> String {
        let coding = audio_coding_name(self.coding);
        let layout = audio_layout_name(self.channels);
        let base = if layout.is_empty() {
            coding.to_string()
        } else {
            format!("{coding} {layout}")
        };
        if self.is_compat_ac3() {
            format!("{base} (Compat)")
        } else {
            base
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
        let plan = resolve_audio_track(&cfg, source, source_index, default_bitrate)
            .with_context(|| format!("title {:?} default audio track", title.name))?;
        tracks.extend(plan.streams);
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
            let plan = resolve_audio_track(cfg, source, source_index, default_bitrate)
                .with_context(|| format!("title {:?} audio track {}", title.name, k + 1))?;
            tracks.extend(plan.streams);
        }
    }
    if tracks.len() > MAX_AUDIO_TRACKS {
        bail!(
            "title {:?} expands to {} Blu-ray audio streams; at most {MAX_AUDIO_TRACKS} are supported. Use coreless_eac3_policy = \"transcode_ac3\" or \"keep_eac3_only\" / fewer audio tracks",
            title.name,
            tracks.len()
        );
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
            eac3_core_kbps: None,
            has_ac3_core: false,
        }
    }

    fn cfg(mode: AudioMode, codec: AudioCodec) -> AudioTrackConfig {
        let mut cfg = AudioTrackConfig::new(0, "eng", None);
        cfg.mode = mode;
        cfg.codec = codec;
        cfg
    }

    fn resolve_one(
        cfg: &AudioTrackConfig,
        source: Option<&AudioStreamInfo>,
        source_index: Option<usize>,
        default_bitrate: u64,
    ) -> ResolvedAudio {
        let plan = resolve_audio_track(cfg, source, source_index, default_bitrate).unwrap();
        assert_eq!(plan.streams.len(), 1, "expected a single resolved stream");
        plan.streams.into_iter().next().unwrap()
    }

    fn coreless_eac3(channels: u32) -> AudioStreamInfo {
        let mut s = stream(
            "eac3",
            Some("Dolby Digital Plus + Dolby Atmos"),
            channels,
            48_000,
        );
        s.eac3_core_kbps = Some(0);
        s
    }

    #[test]
    fn auto_copies_compatible_ac3_51() {
        let s = stream("ac3", None, 6, 48_000);
        let r = resolve_one(
            &cfg(AudioMode::Auto, AudioCodec::Auto),
            Some(&s),
            Some(0),
            192_000,
        );
        assert_eq!(r.action, AudioAction::Copy);
        assert_eq!(r.coding, CODING_AC3);
        assert_eq!(r.channels, 6);
    }

    #[test]
    fn auto_copies_dts_hd_ma_with_master_coding() {
        let s = stream("dts", Some("DTS-HD MA"), 8, 96_000);
        let r = resolve_one(
            &cfg(AudioMode::Auto, AudioCodec::Auto),
            Some(&s),
            Some(0),
            192_000,
        );
        assert_eq!(r.action, AudioAction::Copy);
        assert_eq!(r.coding, CODING_DTSHD_MA);
    }

    #[test]
    fn auto_copies_truehd() {
        let s = stream("truehd", Some("Dolby TrueHD + Atmos"), 8, 48_000);
        let r = resolve_one(
            &cfg(AudioMode::Auto, AudioCodec::Auto),
            Some(&s),
            Some(0),
            192_000,
        );
        assert_eq!(r.action, AudioAction::Copy);
        assert_eq!(r.coding, CODING_TRUEHD);
    }

    #[test]
    fn auto_encodes_flac_to_lpcm_24_preserving_channels() {
        let mut s = stream("flac", None, 6, 48_000);
        s.bit_depth = Some(24);
        let r = resolve_one(
            &cfg(AudioMode::Auto, AudioCodec::Auto),
            Some(&s),
            Some(0),
            192_000,
        );
        assert_eq!(r.coding, CODING_LPCM);
        assert_eq!(r.channels, 6);
        assert_eq!(r.bit_depth, Some(24));
    }

    #[test]
    fn coreless_eac3_dual_fallback_expands_ac3_first_then_eac3() {
        let s = coreless_eac3(6);
        let plan = resolve_audio_track(
            &cfg(AudioMode::Auto, AudioCodec::Auto),
            Some(&s),
            Some(0),
            192_000,
        )
        .unwrap();
        assert_eq!(plan.streams.len(), 2);
        assert!(plan.warning.is_none());
        let ac3 = &plan.streams[0];
        assert_eq!(
            ac3.action,
            AudioAction::Encode {
                codec: EncodeCodec::Ac3,
                bitrate: Some(640_000)
            }
        );
        assert_eq!(ac3.coding, CODING_AC3);
        assert_eq!(ac3.channels, 6);
        assert_eq!(
            ac3.coreless_eac3_policy,
            Some(Eac3CompatMode::DualAc3Fallback)
        );
        assert_eq!(ac3.stream_label(), "AC-3 5.1 (Compat)");
        assert!(ac3.is_compat_ac3());

        let eac3 = &plan.streams[1];
        assert_eq!(eac3.action, AudioAction::Copy);
        assert_eq!(eac3.coding, CODING_EAC3);
        assert_eq!(eac3.channels, 6);
        assert_eq!(
            eac3.coreless_eac3_policy,
            Some(Eac3CompatMode::DualAc3Fallback)
        );
        assert_eq!(eac3.stream_label(), "E-AC-3 5.1");
        assert!(!eac3.is_compat_ac3());
        assert!(plan.description.contains("AC-3 5.1 (Compat)"));
        assert!(plan.description.contains("E-AC-3 5.1"));
    }

    #[test]
    fn coreless_eac3_compat_ac3_mapping_matches_channels() {
        assert_eq!(eac3_compat_ac3_channels(8), 6);
        assert_eq!(eac3_compat_ac3_bitrate(8), 640_000);
        assert_eq!(eac3_compat_ac3_channels(6), 6);
        assert_eq!(eac3_compat_ac3_bitrate(6), 640_000);
        assert_eq!(eac3_compat_ac3_channels(2), 2);
        assert_eq!(eac3_compat_ac3_bitrate(2), 384_000);
        assert_eq!(eac3_compat_ac3_channels(1), 1);
        assert_eq!(eac3_compat_ac3_bitrate(1), 192_000);

        for (src_channels, expected_channels, expected_bitrate) in [
            (8, 6, 640_000),
            (6, 6, 640_000),
            (2, 2, 384_000),
            (1, 1, 192_000),
        ] {
            let s = coreless_eac3(src_channels);
            let ac3 = &resolve_audio_track(
                &cfg(AudioMode::Auto, AudioCodec::Auto),
                Some(&s),
                Some(0),
                192_000,
            )
            .unwrap()
            .streams[0];
            assert_eq!(ac3.channels, expected_channels);
            assert_eq!(
                ac3.action,
                AudioAction::Encode {
                    codec: EncodeCodec::Ac3,
                    bitrate: Some(expected_bitrate)
                }
            );
        }
    }

    #[test]
    fn copy_mode_dual_and_keep_preserve_eac3_but_transcode_is_rejected() {
        let s = coreless_eac3(6);
        let mut copy = cfg(AudioMode::Copy, AudioCodec::Auto);
        let plan = resolve_audio_track(&copy, Some(&s), Some(0), 192_000).unwrap();
        assert_eq!(plan.streams.len(), 2);
        assert_eq!(plan.streams[0].coding, CODING_AC3);
        assert_eq!(plan.streams[1].coding, CODING_EAC3);
        assert_eq!(plan.streams[1].action, AudioAction::Copy);

        copy.coreless_eac3_policy = Eac3CompatMode::KeepEac3Only;
        let plan = resolve_audio_track(&copy, Some(&s), Some(0), 192_000).unwrap();
        assert_eq!(plan.streams.len(), 1);
        assert_eq!(plan.streams[0].coding, CODING_EAC3);
        assert_eq!(plan.streams[0].action, AudioAction::Copy);
        assert_eq!(
            plan.streams[0].coreless_eac3_policy,
            Some(Eac3CompatMode::KeepEac3Only)
        );

        copy.coreless_eac3_policy = Eac3CompatMode::TranscodeAc3;
        let err = resolve_audio_track(&copy, Some(&s), Some(0), 192_000).unwrap_err();
        let text = format!("{err:#}");
        assert!(
            text.contains("coreless_eac3_policy = \"transcode_ac3\""),
            "{text}"
        );
        assert!(text.contains("mode = \"copy\""), "{text}");
    }

    #[test]
    fn keep_eac3_only_keeps_coreless_stream_with_strict_player_warning() {
        let s = coreless_eac3(6);
        let mut cfg = cfg(AudioMode::Auto, AudioCodec::Auto);
        cfg.coreless_eac3_policy = Eac3CompatMode::KeepEac3Only;
        let plan = resolve_audio_track(&cfg, Some(&s), Some(0), 192_000).unwrap();
        assert_eq!(plan.streams.len(), 1);
        let r = &plan.streams[0];
        assert_eq!(r.action, AudioAction::Copy);
        assert_eq!(r.coding, CODING_EAC3);
        assert_eq!(r.coreless_eac3_policy, Some(Eac3CompatMode::KeepEac3Only));
        let warning = plan.warning.expect("strict-player warning");
        assert!(warning.contains("Samsung UBD-KM85C"), "{warning}");
        assert!(warning.contains("may output silence"), "{warning}");
        assert_eq!(r.warning.as_deref(), Some(warning.as_str()));
    }

    #[test]
    fn transcode_ac3_policy_outputs_single_compat_ac3() {
        let s = coreless_eac3(2);
        let mut cfg = cfg(AudioMode::Auto, AudioCodec::Auto);
        cfg.coreless_eac3_policy = Eac3CompatMode::TranscodeAc3;
        let plan = resolve_audio_track(&cfg, Some(&s), Some(0), 192_000).unwrap();
        assert_eq!(plan.streams.len(), 1);
        let r = &plan.streams[0];
        assert_eq!(
            r.action,
            AudioAction::Encode {
                codec: EncodeCodec::Ac3,
                bitrate: Some(384_000)
            }
        );
        assert_eq!(r.coding, CODING_AC3);
        assert_eq!(r.channels, 2);
        assert_eq!(r.coreless_eac3_policy, Some(Eac3CompatMode::TranscodeAc3));
        assert_eq!(r.stream_label(), "AC-3 2.0 (Compat)");
        assert!(r.warning.as_deref().unwrap().contains("transcoded"));
    }

    #[test]
    fn compliant_bluray_eac3_passes_through_untouched_for_every_policy() {
        let mut s = stream("eac3", Some("Blu-ray Disc"), 8, 48_000);
        s.eac3_core_kbps = Some(640);
        s.has_ac3_core = true;
        for policy in Eac3CompatMode::ALL {
            let mut cfg = cfg(AudioMode::Auto, AudioCodec::Auto);
            cfg.coreless_eac3_policy = policy;
            let plan = resolve_audio_track(&cfg, Some(&s), Some(0), 192_000).unwrap();
            assert_eq!(plan.streams.len(), 1);
            let r = &plan.streams[0];
            assert_eq!(r.action, AudioAction::Copy);
            assert_eq!(r.coding, CODING_EAC3);
            assert_eq!(r.channels, 8);
            assert_eq!(r.coreless_eac3_policy, None);
            assert_eq!(r.stream_label(), "E-AC-3 7.1");
        }
    }

    #[test]
    fn encode_mode_ignores_coreless_policy_and_never_keeps_eac3() {
        let s = coreless_eac3(6);
        let mut cfg = cfg(AudioMode::Encode, AudioCodec::Ac3);
        cfg.coreless_eac3_policy = Eac3CompatMode::KeepEac3Only;
        let r = resolve_one(&cfg, Some(&s), Some(0), 192_000);
        assert_eq!(r.coding, CODING_AC3);
        assert_eq!(r.coreless_eac3_policy, None);
        assert!(matches!(r.action, AudioAction::Encode { .. }));
    }

    #[test]
    fn title_resolution_flattens_dual_fallback_and_enforces_eight_stream_limit() {
        let s = coreless_eac3(6);
        let info = MediaInfo {
            duration: 10.0,
            width: 1920,
            height: 1080,
            fps: Some((24000, 1001)),
            avg_frame_rate: Some((24000, 1001)),
            sample_aspect_ratio: Some("1:1".to_string()),
            field_order: Some("progressive".to_string()),
            has_audio: true,
            audio_streams: vec![s.clone(), s.clone(), s.clone(), s.clone(), s],
            chapters: Vec::new(),
            subtitle_streams: Vec::new(),
            pix_fmt: "yuv420p".to_string(),
            color_range: Some("tv".to_string()),
            color_primaries: Some("bt709".to_string()),
            color_transfer: Some("bt709".to_string()),
            color_space: Some("bt709".to_string()),
            bits_per_raw_sample: None,
        };
        let mut title = TitleConfig::new("Coreless", "video.mkv");
        title.audio.push(AudioTrackConfig::new(0, "eng", None));
        let streams = resolve_title_audio(&title, &info, 192_000).unwrap();
        assert_eq!(streams.len(), 2);
        assert_eq!(streams[0].coding, CODING_AC3);
        assert_eq!(streams[1].coding, CODING_EAC3);

        // One dual-fallback expansion is fine; five configured rules expand
        // to ten streams and must be rejected.
        title.audio.clear();
        for i in 0..5 {
            title.audio.push(AudioTrackConfig::new(i, "eng", None));
        }
        let err = resolve_title_audio(&title, &info, 192_000).unwrap_err();
        let text = format!("{err:#}");
        assert!(text.contains("expands to 10"), "{text}");
        assert!(text.contains("at most 8"), "{text}");
    }

    #[test]
    fn auto_copies_bluray_eac3_with_ac3_core() {
        let mut s = stream("eac3", Some("Blu-ray Disc"), 8, 48_000);
        s.eac3_core_kbps = Some(640);
        s.has_ac3_core = true;
        let r = resolve_one(
            &cfg(AudioMode::Auto, AudioCodec::Auto),
            Some(&s),
            Some(0),
            192_000,
        );
        assert_eq!(r.action, AudioAction::Copy);
        assert_eq!(r.coding, CODING_EAC3);
        assert_eq!(r.channels, 8);
        assert_eq!(r.coreless_eac3_policy, None);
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
        let r = resolve_one(
            &cfg(AudioMode::Auto, AudioCodec::Auto),
            Some(&s),
            Some(0),
            192_000,
        );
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
        let r = resolve_one(
            &cfg(AudioMode::Auto, AudioCodec::Auto),
            Some(&ac3),
            Some(0),
            192_000,
        );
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
            coreless_eac3_policy: None,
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
            coreless_eac3_policy: None,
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
            coreless_eac3_policy: None,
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
        let kept = resolve_one(
            &cfg(AudioMode::Copy, AudioCodec::Dts),
            Some(&dts),
            Some(0),
            192_000,
        );
        assert_eq!(kept.action, AudioAction::Copy);
        assert_eq!(kept.coding, CODING_DTSHD_MA);
    }

    #[test]
    fn dual_fallback_bitrate_estimate_adds_companion_ac3() {
        let mut s = coreless_eac3(6);
        s.bit_rate = Some(640_000);
        let plan = resolve_audio_track(
            &cfg(AudioMode::Auto, AudioCodec::Auto),
            Some(&s),
            Some(0),
            192_000,
        )
        .unwrap();
        assert_eq!(plan.streams[0].estimated_bitrate(Some(&s)), 640_000);
        assert_eq!(plan.streams[1].estimated_bitrate(Some(&s)), 640_000);
        assert_eq!(
            plan.streams
                .iter()
                .map(|t| t.estimated_bitrate(Some(&s)))
                .sum::<u64>(),
            1_280_000
        );
        let stereo = coreless_eac3(2);
        let plan = resolve_audio_track(
            &cfg(AudioMode::Auto, AudioCodec::Auto),
            Some(&stereo),
            Some(0),
            192_000,
        )
        .unwrap();
        assert_eq!(plan.streams[0].estimated_bitrate(Some(&stereo)), 384_000);
        assert_eq!(
            plan.streams[1].estimated_bitrate(Some(&stereo)),
            passthrough_fallback_bitrate(CODING_EAC3, 2)
        );
    }
}
