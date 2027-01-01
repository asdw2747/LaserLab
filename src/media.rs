use anyhow::{Context, Result, bail};
use image::RgbaImage;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::audio::{AudioAction, EncodeCodec, ResolvedAudio};
use crate::hdmv::{
    CODING_AC3, CODING_DTS, CODING_DTSHD, CODING_DTSHD_MA, CODING_EAC3, CODING_LPCM, CODING_TRUEHD,
};
use crate::progress::Reporter;
use crate::project::OutputResolution;
use crate::util::{ffmpeg, ffprobe, run_cancellable, run_capture, run_ffmpeg, tsmuxer};

pub const WIDTH: u32 = 1920;
pub const HEIGHT: u32 = 1080;
pub const VIDEO_PID: u16 = 0x1011;
pub const AUDIO_PID: u16 = 0x1100;
pub const PG_PID: u16 = 0x1200;
pub const IG_PID: u16 = 0x1400;
pub const PMT_PID: u16 = 0x0100;
/// Blu-ray carries PCR on its own PID, separate from the video PID.
pub const PCR_PID: u16 = 0x1001;

pub const MAX_VIDEO_BPS: u64 = 40_000_000;
pub const VBV_BUFFER: u64 = 30_000_000;

#[derive(Debug, Clone)]
pub struct AudioStreamInfo {
    pub codec: String,
    pub profile: Option<String>,
    pub channels: u32,
    pub channel_layout: Option<String>,
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u32>,
    pub bit_rate: Option<u64>,
    pub language: Option<String>,
    pub title: Option<String>,
    /// AC-3 core bitrate reported for an E-AC-3 stream by tsMuxeR
    /// (`core <N>Kbps`), or `Some(0)` for a detected coreless E-AC-3 stream.
    /// `None` for non-E-AC-3 streams or when only the bool fallback was used.
    pub eac3_core_kbps: Option<u32>,
    /// True only when an E-AC-3 stream contains interleaved AC-3 core frames
    /// with `core > 0Kbps`, i.e. Blu-ray-compliant Dolby Digital Plus.
    /// Coreless E-AC-3 (`core 0Kbps`) is handled by `coreless_eac3_policy`.
    pub has_ac3_core: bool,
}

impl AudioStreamInfo {
    pub fn summary(&self) -> String {
        let mut parts = vec![self.codec.clone()];
        if let Some(profile) = &self.profile {
            if !profile.is_empty() && profile != "unknown" {
                parts.push(profile.clone());
            }
        }
        parts.push(format!("{}ch", self.channels));
        if let Some(rate) = self.sample_rate {
            parts.push(format!("{} Hz", rate));
        }
        if let Some(bits) = self.bit_depth {
            parts.push(format!("{bits}-bit"));
        }
        if let Some(rate) = self.bit_rate {
            if rate > 0 {
                parts.push(format!("{} kbps", rate / 1000));
            }
        }
        if let Some(lang) = &self.language {
            parts.push(lang.clone());
        }
        if let Some(title) = &self.title {
            if !title.is_empty() {
                parts.push(format!("{title:?}"));
            }
        }
        if self.codec.eq_ignore_ascii_case("eac3") {
            if self.has_ac3_core {
                if let Some(core) = self.eac3_core_kbps {
                    parts.push(format!("core {core}Kbps"));
                } else {
                    parts.push("AC-3 core".to_string());
                }
            } else if let Some(core) = self.eac3_core_kbps {
                parts.push(format!("coreless (core {core}Kbps)"));
            }
        }
        parts.join(" ")
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct EmbeddedChapter {
    pub start_time: f64,
    pub title: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmbeddedSubtitleKind {
    /// HDMV PGS bitmap subtitles, extracted unchanged as `.sup`.
    Pgs,
    /// Text subtitles (SubRip/ASS/WebVTT/mov_text/etc.) converted to `.srt`.
    Text,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmbeddedSubtitleInfo {
    /// Absolute ffprobe stream index used with FFmpeg `-map 0:<index>`.
    pub stream_index: usize,
    pub codec: String,
    pub language: Option<String>,
    pub title: Option<String>,
}

impl EmbeddedSubtitleInfo {
    pub fn kind(&self) -> Option<EmbeddedSubtitleKind> {
        let codec = self.codec.to_ascii_lowercase();
        if matches!(
            codec.as_str(),
            "hdmv_pgs_subtitle" | "pgssub" | "pgs" | "sup"
        ) {
            Some(EmbeddedSubtitleKind::Pgs)
        } else if matches!(
            codec.as_str(),
            "subrip"
                | "srt"
                | "ass"
                | "ssa"
                | "webvtt"
                | "mov_text"
                | "text"
                | "microdvd"
                | "jacosub"
                | "sami"
                | "realtext"
                | "subviewer"
                | "subviewer1"
                | "vplayer"
                | "pjs"
                | "stl"
                | "mpl2"
        ) {
            Some(EmbeddedSubtitleKind::Text)
        } else {
            None
        }
    }

    pub fn is_extractable(&self) -> bool {
        self.kind().is_some()
    }

    pub fn format_label(&self) -> String {
        match self.kind() {
            Some(EmbeddedSubtitleKind::Pgs) => "PGS".to_string(),
            _ => match self.codec.to_ascii_lowercase().as_str() {
                "subrip" | "srt" => "SRT".to_string(),
                "ass" | "ssa" => "ASS".to_string(),
                "webvtt" => "WebVTT".to_string(),
                "mov_text" => "MP4 text".to_string(),
                other => other.to_ascii_uppercase(),
            },
        }
    }

    /// Three-letter Blu-ray language code, normalized from common ffprobe
    /// tags (`en`/`eng`, `spa`, etc.). Missing tags default to `eng`.
    pub fn language_code(&self) -> String {
        normalize_embedded_language(self.language.as_deref())
    }

    pub fn clean_label(&self) -> Option<String> {
        self.title
            .as_deref()
            .map(clean_stream_tag)
            .filter(|label| !label.is_empty())
    }

    pub fn summary(&self) -> String {
        let mut parts = vec![self.format_label(), self.language_code()];
        if let Some(label) = self.clean_label() {
            parts.push(label);
        }
        parts.push(format!("stream {}", self.stream_index));
        parts.join(" · ")
    }
}

/// Normalize ffprobe language tags to the three-letter codes LaserLab
/// validates. Two-letter ISO 639-1 tags are mapped; unknown/missing tags
/// default to `eng`.
pub fn normalize_embedded_language(raw: Option<&str>) -> String {
    let lang = raw.unwrap_or("").trim().to_ascii_lowercase();
    if lang.is_empty() {
        return "eng".to_string();
    }
    if lang.len() == 3 && lang.bytes().all(|b| b.is_ascii_alphabetic()) {
        return lang;
    }
    let mapped = match lang.as_str() {
        "en" => "eng",
        "es" => "spa",
        "fr" => "fra",
        "de" => "deu",
        "it" => "ita",
        "pt" => "por",
        "nl" => "nld",
        "sv" => "swe",
        "no" | "nb" => "nor",
        "da" => "dan",
        "fi" => "fin",
        "pl" => "pol",
        "cs" => "ces",
        "sk" => "slk",
        "hu" => "hun",
        "ro" => "ron",
        "tr" => "tur",
        "ru" => "rus",
        "uk" => "ukr",
        "el" => "ell",
        "he" => "heb",
        "ar" => "ara",
        "hi" => "hin",
        "ja" => "jpn",
        "ko" => "kor",
        "zh" => "zho",
        _ => "eng",
    };
    mapped.to_string()
}

fn clean_stream_tag(raw: &str) -> String {
    let mut cleaned = String::with_capacity(raw.len());
    let mut pending_space = false;
    for ch in raw.chars() {
        if ch.is_control() || ch.is_whitespace() {
            pending_space = !cleaned.is_empty();
            continue;
        }
        if pending_space {
            cleaned.push(' ');
            pending_space = false;
        }
        cleaned.push(ch);
    }
    cleaned.trim().chars().take(120).collect()
}

#[derive(Debug, Clone)]
pub struct MediaInfo {
    pub duration: f64,
    pub width: u32,
    pub height: u32,
    /// Source frame rate from `r_frame_rate`; None when missing or `0/0`.
    pub fps: Option<(u32, u32)>,
    /// Average frame rate reported by ffprobe (None when unavailable/0/0).
    pub avg_frame_rate: Option<(u32, u32)>,
    /// Sample aspect ratio as reported by ffprobe (e.g. "1:1").
    pub sample_aspect_ratio: Option<String>,
    /// Field order as reported by ffprobe (e.g. "progressive", "tt", "bb").
    pub field_order: Option<String>,
    pub has_audio: bool,
    pub audio_streams: Vec<AudioStreamInfo>,
    /// Embedded container chapters reported by `ffprobe -show_chapters`.
    pub chapters: Vec<EmbeddedChapter>,
    /// Embedded subtitle streams reported by `ffprobe -select_streams s`.
    pub subtitle_streams: Vec<EmbeddedSubtitleInfo>,
    pub pix_fmt: String,
    /// Video range reported by ffprobe (`tv`/`pc`/`jpeg` etc.).
    pub color_range: Option<String>,
    pub color_primaries: Option<String>,
    pub color_transfer: Option<String>,
    pub color_space: Option<String>,
    pub bits_per_raw_sample: Option<u32>,
}

impl MediaInfo {
    /// LaserLab authors 8-bit SDR Blu-ray video. HDR and higher-bit-depth
    /// sources must be converted first; 10-bit SDR 4:2:0 (yuv420p10le) is
    /// accepted only because it can be cleanly converted to 8-bit yuv420p.
    pub fn check_supported_range(&self) -> Result<()> {
        let pix = self.pix_fmt.to_ascii_lowercase();
        let ten_bit_sdr_420 = matches!(pix.as_str(), "yuv420p10le" | "yuv420p10be");
        let bits = self
            .bits_per_raw_sample
            .unwrap_or(if ten_bit_sdr_420 { 10 } else { 8 });
        let high_bit = if ten_bit_sdr_420 {
            bits > 10
        } else {
            bits > 8
                || pix.contains("10le")
                || pix.contains("10be")
                || pix.ends_with("10")
                || pix.contains("12le")
                || pix.contains("12be")
                || pix.ends_with("12")
                || pix.contains("16le")
                || pix.contains("16be")
                || pix.ends_with("16")
                || pix.starts_with("p010")
                || pix.starts_with("p016")
                || pix.starts_with("p210")
                || pix.starts_with("p216")
        };
        let hdr = matches!(
            self.color_transfer.as_deref(),
            Some("smpte2084") | Some("arib-std-b67")
        );
        if high_bit || hdr {
            bail!(
                "the source is {}-bit/HDR ({}); this version authors 8-bit SDR only. \
                 Convert it to 8-bit SDR H.264/AC-3 first.",
                self.bits_per_raw_sample.unwrap_or(10),
                self.color_transfer.as_deref().unwrap_or(&pix)
            );
        }
        Ok(())
    }
}

pub fn is_interlaced_fps(fps: (u32, u32)) -> bool {
    matches!(fps, (25, 1) | (30000, 1001))
}

/// AC-3 frame sizes in 16-bit words, indexed by `frmsizecod` and `fscod`
/// (0 = 48 kHz, 1 = 44.1 kHz, 2 = 32 kHz). Matches tsMuxeR/FFmpeg's table.
const AC3_FRAME_SIZES: [[usize; 3]; 38] = [
    [64, 69, 96],
    [64, 70, 96],
    [80, 87, 120],
    [80, 88, 120],
    [96, 104, 144],
    [96, 105, 144],
    [112, 121, 168],
    [112, 122, 168],
    [128, 139, 192],
    [128, 140, 192],
    [160, 174, 240],
    [160, 175, 240],
    [192, 208, 288],
    [192, 209, 288],
    [224, 243, 336],
    [224, 244, 336],
    [256, 278, 384],
    [256, 279, 384],
    [320, 348, 480],
    [320, 349, 480],
    [384, 417, 576],
    [384, 418, 576],
    [448, 487, 672],
    [448, 488, 672],
    [512, 557, 768],
    [512, 558, 768],
    [640, 696, 960],
    [640, 697, 960],
    [768, 835, 1152],
    [768, 836, 1152],
    [896, 975, 1344],
    [896, 976, 1344],
    [1024, 1114, 1536],
    [1024, 1115, 1536],
    [1152, 1253, 1728],
    [1152, 1254, 1728],
    [1280, 1393, 1920],
    [1280, 1394, 1920],
];

/// Scan a raw E-AC-3 stream for interleaved AC-3 core frames (`bsid <= 10`).
/// Blu-ray Dolby Digital Plus is carried as AC-3 core + E-AC-3 extension;
/// FFmpeg E-AC-3 encodes and streaming/MKV DD+ are pure E-AC-3 (`bsid == 16`)
/// without a core, which is not compliant and plays silently on some players.
pub(crate) fn eac3_stream_has_ac3_core(data: &[u8]) -> bool {
    let mut pos = 0usize;
    let mut saw_ac3 = false;
    let mut saw_eac3 = false;
    while pos + 6 <= data.len() {
        if data[pos] != 0x0B || data[pos + 1] != 0x77 {
            pos += 1;
            continue;
        }
        let bsid = data[pos + 5] >> 3;
        if (11..=16).contains(&bsid) {
            let words = ((((data[pos + 2] & 0x07) as usize) << 8) | data[pos + 3] as usize) + 1;
            let frame_size = words * 2;
            if frame_size < 8 || pos + frame_size > data.len() {
                pos += 2;
                continue;
            }
            saw_eac3 = true;
            pos += frame_size;
        } else if bsid <= 10 {
            let fscod = (data[pos + 4] >> 6) as usize;
            let frmsizecod = (data[pos + 4] & 0x3F) as usize;
            if fscod >= 3 || frmsizecod > 37 {
                pos += 2;
                continue;
            }
            let frame_size = AC3_FRAME_SIZES[frmsizecod][fscod] * 2;
            if pos + frame_size > data.len() {
                pos += 2;
                continue;
            }
            saw_ac3 = true;
            pos += frame_size;
        } else {
            pos += 2;
        }
    }
    saw_ac3 && saw_eac3
}

/// Inspect the first half-second of one E-AC-3 stream for an interleaved
/// AC-3 core. Used as a fallback when tsMuxeR probing is unavailable or its
/// E-AC-3 track count does not match. Failures conservatively report `false`.
fn probe_eac3_ac3_core(path: &Path, audio_index: usize) -> bool {
    let mut cmd = Command::new(ffmpeg());
    cmd.args(["-hide_banner", "-nostdin", "-v", "error", "-i"])
        .arg(path)
        .args([
            "-map",
            &format!("0:a:{audio_index}"),
            "-t",
            "0.5",
            "-vn",
            "-sn",
            "-dn",
            "-c:a",
            "copy",
            "-f",
            "eac3",
            "pipe:1",
        ]);
    let Ok(bytes) = run_capture(&mut cmd, "ffmpeg E-AC-3 core probe") else {
        return false;
    };
    eac3_stream_has_ac3_core(&bytes)
}

fn parse_core_kbps(line: &str) -> Option<u32> {
    let lower = line.to_ascii_lowercase();
    let rest = lower.split("core").nth(1)?;
    let rest = rest.trim_start_matches(|c: char| c == ':' || c.is_whitespace());
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

/// Parse `Stream type: E-AC3 (DD+)` blocks from `tsmuxeR <source>` probe
/// output. Each E-AC-3 block contributes one entry: its `(core N Kbps)` value,
/// or 0 when the core token is missing (conservatively treated as coreless).
pub(crate) fn parse_tsmuxer_eac3_core_kbps(output: &str) -> Vec<u32> {
    let mut result = Vec::new();
    let mut in_eac3 = false;
    let mut pushed = false;
    for line in output.lines() {
        let line = line.trim();
        if let Some(stream_type) = line.strip_prefix("Stream type:") {
            if in_eac3 && !pushed {
                result.push(0);
            }
            let upper = stream_type.to_ascii_uppercase();
            in_eac3 = upper.contains("E-AC3") || upper.contains("EAC3");
            pushed = false;
        } else if line.starts_with("Stream info:") && in_eac3 && !pushed {
            result.push(parse_core_kbps(line).unwrap_or(0));
            pushed = true;
        }
    }
    if in_eac3 && !pushed {
        result.push(0);
    }
    result
}

/// Probe all E-AC-3 tracks in a source with tsMuxeR's normal stream listing
/// (`tsmuxer <source>` without an output path exits after printing tracks).
fn probe_tsmuxer_eac3_core_kbps(path: &Path) -> Option<Vec<u32>> {
    let mut cmd = Command::new(tsmuxer());
    cmd.arg(path);
    let output = run_capture(&mut cmd, "tsMuxeR E-AC-3 core probe").ok()?;
    let text = String::from_utf8_lossy(&output);
    Some(parse_tsmuxer_eac3_core_kbps(&text))
}

enum Eac3CoreProbe {
    TsMuxer(Vec<u32>),
    Fallback(Vec<bool>),
}

fn probe_eac3_cores(path: &Path, audio_streams: &[AudioStreamInfo]) -> Option<Eac3CoreProbe> {
    let eac3_streams: Vec<usize> = audio_streams
        .iter()
        .enumerate()
        .filter(|(_, stream)| stream.codec.eq_ignore_ascii_case("eac3"))
        .map(|(index, _)| index)
        .collect();
    if eac3_streams.is_empty() {
        return None;
    }
    if let Some(core_kbps) = probe_tsmuxer_eac3_core_kbps(path) {
        if core_kbps.len() == eac3_streams.len() {
            return Some(Eac3CoreProbe::TsMuxer(core_kbps));
        }
    }
    Some(Eac3CoreProbe::Fallback(
        eac3_streams
            .iter()
            .map(|&index| probe_eac3_ac3_core(path, index))
            .collect(),
    ))
}

pub fn probe(path: &Path) -> Result<MediaInfo> {
    let mut cmd = Command::new(ffprobe());
    cmd.args([
        "-v",
        "error",
        "-select_streams",
        "v:0",
        "-show_entries",
        "stream=width,height,r_frame_rate,avg_frame_rate,duration,pix_fmt,sample_aspect_ratio,field_order,color_range,color_primaries,color_transfer,color_space,bits_per_raw_sample",
        "-show_entries",
        "format=duration",
        "-of",
        "json",
    ])
    .arg(path);
    let out = run_capture(&mut cmd, "ffprobe")?;
    let value: serde_json::Value = serde_json::from_slice(&out)?;
    let stream = value
        .get("streams")
        .and_then(|v| v.as_array())
        .and_then(|v| v.first())
        .ok_or_else(|| anyhow::anyhow!("{} has no video stream", path.display()))?;
    let width = stream.get("width").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
    let height = stream.get("height").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
    if width == 0 || height == 0 {
        bail!("{} has an unknown video size", path.display());
    }
    let parse_positive_ratio = |value: Option<&serde_json::Value>| -> Option<(u32, u32)> {
        let (num, den) = value?.as_str()?.split_once('/')?;
        let num: u32 = num.trim().parse().ok()?;
        let den: u32 = den.trim().parse().ok()?;
        (num > 0 && den > 0).then_some((num, den))
    };
    let fps = parse_positive_ratio(stream.get("r_frame_rate"));
    let avg_frame_rate = parse_positive_ratio(stream.get("avg_frame_rate"));
    let sample_aspect_ratio = stream
        .get("sample_aspect_ratio")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let field_order = stream
        .get("field_order")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let color_range = stream
        .get("color_range")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let color_primaries = stream
        .get("color_primaries")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let color_transfer = stream
        .get("color_transfer")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let color_space = stream
        .get("color_space")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let stream_duration = stream
        .get("duration")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<f64>().ok());
    let format_duration = value
        .get("format")
        .and_then(|v| v.get("duration"))
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<f64>().ok());
    let duration = stream_duration.or(format_duration).unwrap_or(0.0);
    if duration <= 0.0 {
        bail!("could not determine the duration of {}", path.display());
    }

    let mut cmd = Command::new(ffprobe());
    cmd.args([
        "-v",
        "error",
        "-select_streams",
        "a",
        "-show_entries",
        "stream=index,codec_name,profile,channels,channel_layout,sample_rate,bits_per_raw_sample,bits_per_sample,bit_rate:stream_tags=language,title",
        "-show_entries",
        "format=duration",
        "-of",
        "json",
    ])
    .arg(path);
    let out = run_capture(&mut cmd, "ffprobe audio")?;
    let audio_value: serde_json::Value = serde_json::from_slice(&out)?;
    let json_u64 = |value: Option<&serde_json::Value>| -> Option<u64> {
        match value? {
            serde_json::Value::Number(n) => n.as_u64(),
            serde_json::Value::String(s) => s.parse::<u64>().ok(),
            _ => None,
        }
    };
    let mut audio_streams = Vec::new();
    if let Some(streams) = audio_value.get("streams").and_then(|v| v.as_array()) {
        for stream in streams {
            let tags = stream.get("tags");
            let raw_bits = json_u64(stream.get("bits_per_raw_sample"))
                .filter(|b| *b > 0)
                .or_else(|| json_u64(stream.get("bits_per_sample")).filter(|b| *b > 0));
            audio_streams.push(AudioStreamInfo {
                codec: stream
                    .get("codec_name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown")
                    .to_string(),
                profile: stream
                    .get("profile")
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
                channels: json_u64(stream.get("channels")).unwrap_or(0) as u32,
                channel_layout: stream
                    .get("channel_layout")
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
                sample_rate: json_u64(stream.get("sample_rate")).map(|r| r as u32),
                bit_depth: raw_bits.map(|b| b as u32),
                bit_rate: json_u64(stream.get("bit_rate")),
                language: tags
                    .and_then(|t| t.get("language"))
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
                title: tags
                    .and_then(|t| t.get("title"))
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
                eac3_core_kbps: None,
                has_ac3_core: false,
            });
        }
    }
    if let Some(cores) = probe_eac3_cores(path, &audio_streams) {
        match cores {
            Eac3CoreProbe::TsMuxer(values) => {
                for (stream, kbps) in audio_streams
                    .iter_mut()
                    .filter(|stream| stream.codec.eq_ignore_ascii_case("eac3"))
                    .zip(values)
                {
                    stream.eac3_core_kbps = Some(kbps);
                    stream.has_ac3_core = kbps > 0;
                }
            }
            Eac3CoreProbe::Fallback(values) => {
                for (stream, has_core) in audio_streams
                    .iter_mut()
                    .filter(|stream| stream.codec.eq_ignore_ascii_case("eac3"))
                    .zip(values)
                {
                    stream.has_ac3_core = has_core;
                    if !has_core {
                        stream.eac3_core_kbps = Some(0);
                    }
                }
            }
        }
    }
    let has_audio = !audio_streams.is_empty();
    let pix_fmt = stream
        .get("pix_fmt")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string();
    let bits_per_raw_sample = stream.get("bits_per_raw_sample").and_then(|v| {
        v.as_u64()
            .map(|n| n as u32)
            .or_else(|| v.as_str().and_then(|s| s.parse::<u32>().ok()))
    });
    let chapters = probe_chapters(path).unwrap_or_default();
    let subtitle_streams = probe_subtitle_streams(path).unwrap_or_default();

    Ok(MediaInfo {
        duration,
        width,
        height,
        fps,
        avg_frame_rate,
        sample_aspect_ratio,
        field_order,
        has_audio,
        audio_streams,
        chapters,
        subtitle_streams,
        pix_fmt,
        color_range,
        color_primaries,
        color_transfer,
        color_space,
        bits_per_raw_sample,
    })
}

/// Parse `ffprobe -show_chapters -of json` output into timestamped embedded
/// chapters. Malformed entries without a finite non-negative start timestamp
/// are skipped; empty or missing `chapters` arrays return an empty list.
pub fn parse_chapters_json(bytes: &[u8]) -> Result<Vec<EmbeddedChapter>> {
    let value: serde_json::Value = serde_json::from_slice(bytes)?;
    let Some(items) = value.get("chapters").and_then(|v| v.as_array()) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for item in items {
        let start_time = item
            .get("start_time")
            .and_then(|v| {
                v.as_str()
                    .and_then(|s| s.trim().parse::<f64>().ok())
                    .or_else(|| v.as_f64())
            })
            .filter(|t| t.is_finite() && *t >= 0.0);
        let Some(start_time) = start_time else {
            continue;
        };
        let tags = item.get("tags");
        let title = tags
            .and_then(|t| {
                t.get("title")
                    .or_else(|| t.get("TITLE"))
                    .and_then(|v| v.as_str())
            })
            .map(clean_chapter_title)
            .filter(|t| !t.is_empty());
        out.push(EmbeddedChapter { start_time, title });
    }
    out.sort_by(|a, b| {
        a.start_time
            .partial_cmp(&b.start_time)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    Ok(out)
}

fn clean_chapter_title(raw: &str) -> String {
    let mut cleaned = String::with_capacity(raw.len());
    let mut pending_space = false;
    for ch in raw.chars() {
        if ch.is_control() || ch.is_whitespace() {
            pending_space = !cleaned.is_empty();
            continue;
        }
        if pending_space {
            cleaned.push(' ');
            pending_space = false;
        }
        cleaned.push(ch);
    }
    while cleaned.len() > 120 {
        if let Some((idx, _)) = cleaned.char_indices().nth(120) {
            cleaned.truncate(idx);
            break;
        }
        break;
    }
    cleaned.trim().to_string()
}

fn probe_chapters(path: &Path) -> Result<Vec<EmbeddedChapter>> {
    let mut cmd = Command::new(ffprobe());
    cmd.args(["-v", "error", "-show_chapters", "-of", "json"])
        .arg(path);
    let out = run_capture(&mut cmd, "ffprobe chapters")?;
    parse_chapters_json(&out)
}

/// Parse `ffprobe -select_streams s -of json` output into embedded subtitle
/// metadata. Missing/empty stream lists return an empty vector.
pub fn parse_subtitle_streams_json(bytes: &[u8]) -> Result<Vec<EmbeddedSubtitleInfo>> {
    let value: serde_json::Value = serde_json::from_slice(bytes)?;
    let Some(items) = value.get("streams").and_then(|v| v.as_array()) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for item in items {
        let Some(index) = item
            .get("index")
            .and_then(|v| v.as_u64())
            .and_then(|v| usize::try_from(v).ok())
        else {
            continue;
        };
        let codec = item
            .get("codec_name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if codec.is_empty() {
            continue;
        }
        let tags = item.get("tags");
        let tag = |name: &str| {
            tags.and_then(|t| t.get(name).or_else(|| t.get(&name.to_ascii_uppercase())))
                .and_then(|v| v.as_str())
                .map(clean_stream_tag)
                .filter(|s| !s.is_empty())
        };
        out.push(EmbeddedSubtitleInfo {
            stream_index: index,
            codec,
            language: tag("language"),
            title: tag("title"),
        });
    }
    out.sort_by_key(|info| info.stream_index);
    Ok(out)
}

fn probe_subtitle_streams(path: &Path) -> Result<Vec<EmbeddedSubtitleInfo>> {
    let mut cmd = Command::new(ffprobe());
    cmd.args([
        "-v",
        "error",
        "-select_streams",
        "s",
        "-show_entries",
        "stream=index,codec_name:stream_tags=language,title",
        "-of",
        "json",
    ])
    .arg(path);
    let out = run_capture(&mut cmd, "ffprobe subtitles")?;
    parse_subtitle_streams_json(&out)
}

fn sanitize_subtitle_stem(path: &Path) -> String {
    let raw = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let mut stem = String::new();
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
            stem.push(ch);
        } else {
            stem.push('_');
        }
    }
    let stem = stem.trim_matches(['.', '_', '-']);
    if stem.is_empty() {
        "subtitle".to_string()
    } else {
        stem.chars().take(48).collect()
    }
}

/// Choose a unique, safe output path under `dir` for an embedded subtitle
/// stream, e.g. `subtitles/Movie.eng.s3.srt` (with `-2`, `-3` suffixes when a
/// file already exists).
pub fn unique_embedded_subtitle_path(
    dir: &Path,
    video: &Path,
    info: &EmbeddedSubtitleInfo,
) -> Result<PathBuf> {
    let Some(kind) = info.kind() else {
        bail!(
            "embedded subtitle stream {} uses unsupported codec {:?}",
            info.stream_index,
            info.codec
        );
    };
    let ext = match kind {
        EmbeddedSubtitleKind::Pgs => "sup",
        EmbeddedSubtitleKind::Text => "srt",
    };
    let base = format!(
        "{}.{}.s{}",
        sanitize_subtitle_stem(video),
        info.language_code(),
        info.stream_index
    );
    let mut candidate = dir.join(format!("{base}.{ext}"));
    let mut suffix = 2u32;
    while candidate.exists() {
        candidate = dir.join(format!("{base}-{suffix}.{ext}"));
        suffix += 1;
    }
    Ok(candidate)
}

/// Extract one embedded subtitle stream with FFmpeg. PGS streams are copied
/// unchanged to a `.sup`; text streams are converted to UTF-8 `.srt`.
pub fn extract_embedded_subtitle(
    video: &Path,
    info: &EmbeddedSubtitleInfo,
    dest: &Path,
) -> Result<()> {
    let Some(kind) = info.kind() else {
        bail!(
            "embedded subtitle stream {} uses unsupported codec {:?}",
            info.stream_index,
            info.codec
        );
    };
    if !video.is_file() {
        bail!("video file does not exist: {}", video.display());
    }
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("could not create {}", parent.display()))?;
    }
    let file_name = dest
        .file_name()
        .ok_or_else(|| anyhow::anyhow!("invalid subtitle destination {}", dest.display()))?
        .to_string_lossy();
    let tmp = dest.with_file_name(format!("{file_name}.part"));
    if tmp.exists() {
        let _ = std::fs::remove_file(&tmp);
    }
    let mut cmd = Command::new(ffmpeg());
    cmd.args(["-hide_banner", "-nostdin", "-v", "error", "-y", "-i"])
        .arg(video)
        .args(["-map", &format!("0:{}", info.stream_index)]);
    match kind {
        EmbeddedSubtitleKind::Pgs => {
            cmd.args(["-c:s", "copy", "-f", "sup"]);
        }
        EmbeddedSubtitleKind::Text => {
            cmd.args(["-c:s", "srt", "-f", "srt"]);
        }
    }
    cmd.arg(&tmp);
    let reporter = Reporter::quiet();
    let result = (|| -> Result<()> {
        run_cancellable(&mut cmd, "ffmpeg subtitle extraction", &reporter)?;
        let len = std::fs::metadata(&tmp)
            .with_context(|| format!("FFmpeg did not create subtitle file {}", tmp.display()))?
            .len();
        if len == 0 {
            bail!(
                "FFmpeg extracted no subtitle packets from stream {}",
                info.stream_index
            );
        }
        if kind == EmbeddedSubtitleKind::Pgs {
            validate_sup(&tmp)?;
        }
        std::fs::rename(&tmp, dest)
            .with_context(|| format!("could not install extracted subtitle {}", dest.display()))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Extract an embedded subtitle into `dir` and return its chosen output path.
pub fn export_embedded_subtitle(
    video: &Path,
    info: &EmbeddedSubtitleInfo,
    dir: &Path,
) -> Result<PathBuf> {
    std::fs::create_dir_all(dir)
        .with_context(|| format!("could not create subtitle folder {}", dir.display()))?;
    let dest = unique_embedded_subtitle_path(dir, video, info)?;
    extract_embedded_subtitle(video, info, &dest)?;
    Ok(dest)
}

/// Verify that an imported subtitle file is a readable PGS `.sup` stream.
pub fn validate_sup(path: &Path) -> Result<()> {
    if !path.is_file() {
        bail!("subtitle file does not exist: {}", path.display());
    }
    let mut cmd = Command::new(ffprobe());
    cmd.args([
        "-v",
        "error",
        "-f",
        "sup",
        "-show_entries",
        "stream=codec_name",
        "-of",
        "json",
    ])
    .arg(path);
    let out = run_capture(&mut cmd, "ffprobe PGS subtitle")?;
    let value: serde_json::Value = serde_json::from_slice(&out)?;
    let has_stream = value
        .get("streams")
        .and_then(|v| v.as_array())
        .is_some_and(|s| !s.is_empty());
    if !has_stream {
        bail!("{} has no PGS subtitle stream", path.display());
    }
    Ok(())
}

pub fn duration(path: &Path) -> Result<f64> {
    let mut cmd = Command::new(ffprobe());
    cmd.args([
        "-v",
        "error",
        "-show_entries",
        "format=duration",
        "-of",
        "csv=p=0",
    ])
    .arg(path);
    let out = run_capture(&mut cmd, "ffprobe duration")?;
    let text = String::from_utf8_lossy(&out);
    let value = text
        .trim()
        .parse::<f64>()
        .with_context(|| format!("could not read the duration of {}", path.display()))?;
    Ok(value)
}

pub struct MovieEncode<'a> {
    pub source: &'a Path,
    pub source_info: &'a MediaInfo,
    pub out: &'a Path,
    pub fps: (u32, u32),
    pub resolution: OutputResolution,
    pub chapters: &'a [f64],
    pub duration: f64,
    pub audio_tracks: &'a [ResolvedAudio],
    pub subtitle_tracks: &'a [PathBuf],
    pub video_bitrate: Option<u64>,
    pub fast: bool,
    pub encoder: &'a crate::encode::ResolvedEncoder,
    pub source_override: bool,
    pub reporter: &'a Reporter,
    pub progress_base: f32,
    pub progress_span: f32,
    pub progress_label: &'a str,
}

struct AudioMetaEntry {
    codec: String,
    path: PathBuf,
    lang: String,
}

fn meta_quote(path: &Path) -> String {
    format!("\"{}\"", path.to_string_lossy().replace('"', ""))
}

fn install_muxed_title(muxed_path: &Path, out: &Path, reporter: &Reporter) -> Result<()> {
    reporter.check_cancel()?;
    if out.exists() {
        std::fs::remove_file(out)
            .with_context(|| format!("could not replace {}", out.display()))?;
    }
    std::fs::rename(muxed_path, out)
        .with_context(|| format!("could not install title stream {}", out.display()))?;
    Ok(())
}

/// Return `(file extension, FFmpeg raw muxer, tsMuxeR track codec)` for one
/// resolved audio track.
fn audio_raw_plan(track: &ResolvedAudio) -> Result<(&'static str, &'static str, &'static str)> {
    let (ext, ffmpeg_format) = match track.action {
        AudioAction::Copy => match track.coding {
            CODING_AC3 => ("ac3", "ac3"),
            CODING_EAC3 => ("eac3", "eac3"),
            CODING_DTS | CODING_DTSHD | CODING_DTSHD_MA => ("dts", "dts"),
            CODING_TRUEHD => {
                if track
                    .source_codec
                    .as_deref()
                    .is_some_and(|c| c.eq_ignore_ascii_case("mlp"))
                {
                    ("mlp", "mlp")
                } else {
                    ("thd", "truehd")
                }
            }
            other => bail!(
                "audio track coding {other:#04x} cannot be extracted as a raw elementary stream"
            ),
        },
        AudioAction::Encode { codec, .. } => match codec {
            EncodeCodec::Ac3 => ("ac3", "ac3"),
            EncodeCodec::Lpcm => ("wav", "wav"),
        },
    };
    let tsmuxer_codec = match track.coding {
        CODING_AC3 | CODING_EAC3 => "A_AC3",
        CODING_DTS | CODING_DTSHD | CODING_DTSHD_MA => "A_DTS",
        // TrueHD/MLP is interleaved with an AC-3 compatibility core and
        // written through tsMuxeR's A_AC3 reader (0xFD 0x76/0x72 PES).
        CODING_TRUEHD => "A_AC3",
        CODING_LPCM => "A_LPCM",
        other => bail!("unsupported audio coding {other:#04x} for tsMuxeR"),
    };
    Ok((ext, ffmpeg_format, tsmuxer_codec))
}

pub fn encode_movie(job: &MovieEncode<'_>) -> Result<crate::encode::EncoderOutcome> {
    job.reporter.check_cancel()?;
    let parent = job
        .out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let out_name = job
        .out
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("movie.tmp");
    let streams_dir = parent.join(format!("{out_name}.streams"));
    if streams_dir.exists() {
        std::fs::remove_dir_all(&streams_dir)
            .with_context(|| format!("could not clear {}", streams_dir.display()))?;
    }
    std::fs::create_dir_all(&streams_dir)
        .with_context(|| format!("could not create {}", streams_dir.display()))?;

    let result = (|| -> Result<crate::encode::EncoderOutcome> {
        let (num, den) = job.fps;
        let fps_value = format!("{:.6}", num as f64 / den as f64);
        let duration = format!("{:.3}", job.duration);

        let video_weight = 5.0f32;
        let audio_weights: Vec<f32> = job
            .audio_tracks
            .iter()
            .map(|track| {
                if matches!(track.action, AudioAction::Copy) {
                    if track.coding == CODING_TRUEHD {
                        2.25
                    } else {
                        0.25
                    }
                } else {
                    2.0
                }
            })
            .collect();
        let mux_weight = 0.5f32;
        let total_weight = video_weight + audio_weights.iter().sum::<f32>() + mux_weight;
        let span_for = |weight: f32| job.progress_span * weight / total_weight;
        let mut cursor = job.progress_base;

        // 1. Encode video to a raw H.264 elementary stream. FFmpeg only
        //    encodes; tsMuxeR builds the Blu-ray transport stream below.
        let video_path = streams_dir.join("video.264");
        let video_span = span_for(video_weight);
        let filter_plan = crate::encode::plan_filter(
            job.source_info,
            job.resolution,
            job.fps,
            job.source_override,
        );
        if filter_plan == crate::encode::FilterPlan::Bypass {
            job.reporter.log(
                "1080p filter bypass active: exact 1920x1080 yuv420p source; skipping scale/pad",
            );
        } else if filter_plan == crate::encode::FilterPlan::FormatOnly {
            job.reporter.log(
                "1080p filter bypass active: exact 1920x1080 source; converting only to yuv420p",
            );
        }
        let outcome = crate::encode::encode_with_fallback(
            job.encoder,
            job.reporter,
            |backend, vaapi_device| {
                job.reporter.check_cancel()?;
                if video_path.exists() {
                    std::fs::remove_file(&video_path).with_context(|| {
                        format!("could not remove partial encode {}", video_path.display())
                    })?;
                }
                let mut vcmd = Command::new(ffmpeg());
                vcmd.args([
                    "-hide_banner",
                    "-nostdin",
                    "-v",
                    "error",
                    "-progress",
                    "pipe:1",
                    "-y",
                ]);
                vcmd.args(crate::encode::pre_input_args(backend, vaapi_device)?);
                vcmd.arg("-i").arg(job.source);
                let plan = crate::encode::MovieVideoPlan {
                    source_info: job.source_info,
                    target: job.resolution,
                    fps: job.fps,
                    duration: job.duration,
                    chapters: job.chapters,
                    video_bitrate: job.video_bitrate,
                    fast: job.fast,
                    backend,
                    vaapi_device,
                    source_override: job.source_override,
                    out: &video_path,
                };
                vcmd.args(crate::encode::movie_video_args(&plan)?);
                run_ffmpeg(
                    &mut vcmd,
                    "ffmpeg video encode",
                    job.duration,
                    job.reporter,
                    job.progress_label,
                    cursor,
                    video_span,
                )?;
                if backend.is_hardware() {
                    crate::encode::validate_encoded_video(
                        &video_path,
                        job.resolution.width(),
                        job.resolution.height(),
                    )?;
                }
                Ok(())
            },
        )?;
        cursor += video_span;
        job.reporter.check_cancel()?;

        // 2. Extract or encode each audio track to its raw elementary stream.
        let mut audio_entries: Vec<AudioMetaEntry> = Vec::new();
        for (i, track) in job.audio_tracks.iter().enumerate() {
            job.reporter.check_cancel()?;
            let (ext, raw_format, tsmuxer_codec) = audio_raw_plan(track)
                .with_context(|| format!("audio track {} raw format", i + 1))?;
            let path = streams_dir.join(format!("audio-{i}.{ext}"));
            let mut acmd = Command::new(ffmpeg());
            acmd.args([
                "-hide_banner",
                "-nostdin",
                "-v",
                "error",
                "-progress",
                "pipe:1",
                "-y",
            ]);
            match track.action {
                AudioAction::Copy => {
                    let source = track.source.ok_or_else(|| {
                        anyhow::anyhow!("audio track {} cannot copy a missing source stream", i + 1)
                    })?;
                    acmd.arg("-i").arg(job.source);
                    acmd.args([
                        "-map",
                        &format!("0:a:{source}"),
                        "-vn",
                        "-sn",
                        "-dn",
                        "-c:a",
                        "copy",
                        "-t",
                        &duration,
                        "-f",
                        raw_format,
                    ])
                    .arg(&path);
                }
                AudioAction::Encode { codec, bitrate } => {
                    if let Some(source) = track.source {
                        acmd.arg("-i").arg(job.source);
                        acmd.args(["-map", &format!("0:a:{source}"), "-af", "apad"]);
                    } else {
                        acmd.args([
                            "-f",
                            "lavfi",
                            "-i",
                            "anullsrc=channel_layout=stereo:sample_rate=48000",
                            "-map",
                            "0:a:0",
                        ]);
                    }
                    let channels = track.channels.to_string();
                    let rate = track.sample_rate.to_string();
                    match codec {
                        EncodeCodec::Ac3 => {
                            let enc = codec.ffmpeg_name();
                            let kbps = bitrate.unwrap_or(if track.channels > 2 {
                                640_000
                            } else {
                                192_000
                            });
                            acmd.args([
                                "-c:a",
                                enc,
                                "-b:a",
                                &kbps.to_string(),
                                "-ar",
                                &rate,
                                "-ac",
                                &channels,
                            ]);
                        }
                        EncodeCodec::Lpcm => {
                            let sample_fmt = if track.bit_depth.unwrap_or(16) > 16 {
                                "pcm_s24le"
                            } else {
                                "pcm_s16le"
                            };
                            acmd.args(["-c:a", sample_fmt, "-ar", &rate, "-ac", &channels]);
                        }
                    }
                    acmd.args(["-t", &duration, "-f", raw_format]).arg(&path);
                }
            }
            let audio_span = span_for(audio_weights[i]);
            let truehd_combo =
                track.coding == CODING_TRUEHD && matches!(track.action, AudioAction::Copy);
            let extract_span = if truehd_combo {
                audio_span * 0.35
            } else {
                audio_span
            };
            run_ffmpeg(
                &mut acmd,
                &format!("ffmpeg audio track {}", i + 1),
                job.duration,
                job.reporter,
                job.progress_label,
                cursor,
                extract_span,
            )?;
            cursor += extract_span;
            let mut final_codec = tsmuxer_codec.to_string();
            let mut final_path = path.clone();
            if truehd_combo {
                job.reporter.check_cancel()?;
                let core_path = streams_dir.join(format!("audio-{i}.core.ac3"));
                let combined_path = streams_dir.join(format!("audio-{i}.combined.thd"));
                let core_channels = track.channels.clamp(1, 6);
                let core_kbps = if core_channels > 2 { 640_000 } else { 192_000 };
                let mut ccmd = Command::new(ffmpeg());
                ccmd.args([
                    "-hide_banner",
                    "-nostdin",
                    "-v",
                    "error",
                    "-progress",
                    "pipe:1",
                    "-y",
                    "-f",
                    raw_format,
                    "-i",
                ]);
                ccmd.arg(&path).args([
                    "-vn",
                    "-sn",
                    "-dn",
                    "-c:a",
                    "ac3",
                    "-b:a",
                    &core_kbps.to_string(),
                    "-ar",
                    "48000",
                    "-ac",
                    &core_channels.to_string(),
                    "-f",
                    "ac3",
                ]);
                ccmd.arg(&core_path);
                let core_span = audio_span * 0.65;
                run_ffmpeg(
                    &mut ccmd,
                    &format!("ffmpeg TrueHD AC-3 core track {}", i + 1),
                    job.duration,
                    job.reporter,
                    job.progress_label,
                    cursor,
                    core_span,
                )?;
                cursor += core_span;
                job.reporter.check_cancel()?;
                crate::thd::interleave_truehd_ac3(&path, &core_path, &combined_path)?;
                final_codec = "A_AC3".to_string();
                final_path = combined_path;
            }
            let lang = std::str::from_utf8(&track.language).unwrap_or("und");
            audio_entries.push(AudioMetaEntry {
                codec: final_codec,
                path: final_path,
                lang: lang.to_string(),
            });
        }
        job.reporter.check_cancel()?;

        // 3. Copy PGS subtitles as .sup inputs for tsMuxeR.
        let mut subtitle_paths = Vec::new();
        for (i, source) in job.subtitle_tracks.iter().enumerate() {
            let dest = streams_dir.join(format!("sub-{i}.sup"));
            std::fs::copy(source, &dest).with_context(|| {
                format!(
                    "could not copy subtitle {} to {}",
                    source.display(),
                    dest.display()
                )
            })?;
            subtitle_paths.push(dest);
        }

        // 4. Build the temporary tsMuxeR meta file and mux the title clip.
        let mut meta =
            String::from("MUXOPT --no-pcr-on-video-pid --new-audio-pes --vbr --vbv-len=500\n");
        meta.push_str(&format!(
            "V_MPEG4/ISO/AVC, {}, fps={fps_value}\n",
            meta_quote(&video_path)
        ));
        for entry in &audio_entries {
            meta.push_str(&format!(
                "{}, {}, lang={}\n",
                entry.codec,
                meta_quote(&entry.path),
                entry.lang
            ));
        }
        for path in &subtitle_paths {
            meta.push_str(&format!("S_HDMV/PGS, {}\n", meta_quote(path)));
        }
        let meta_path = streams_dir.join("movie.meta");
        std::fs::write(&meta_path, meta)
            .with_context(|| format!("could not write {}", meta_path.display()))?;
        let muxed_path = streams_dir.join("muxed.m2ts");
        let mut tcmd = Command::new(tsmuxer());
        tcmd.arg(&meta_path).arg(&muxed_path);
        job.reporter
            .log("Muxing title transport stream with tsMuxeR...");
        run_cancellable(&mut tcmd, "tsMuxeR title mux", job.reporter)?;
        if !muxed_path.is_file() || std::fs::metadata(&muxed_path)?.len() == 0 {
            bail!(
                "tsMuxeR did not create a title stream at {}",
                muxed_path.display()
            );
        }
        job.reporter.check_cancel()?;
        install_muxed_title(&muxed_path, job.out, job.reporter)?;
        cursor += span_for(mux_weight);
        job.reporter.progress(cursor, "Finalizing title");
        Ok(outcome)
    })();

    let _ = std::fs::remove_dir_all(&streams_dir);
    result
}

pub struct MenuEncode<'a> {
    pub background: &'a Path,
    pub sup: &'a Path,
    pub music: Option<&'a Path>,
    pub out: &'a Path,
    pub fps: (u32, u32),
    pub resolution: OutputResolution,
    pub seconds: f64,
    pub fast: bool,
    /// Extra silent AC-3 tracks added after menu music (Setup menu stream table).
    pub dummy_audio: usize,
    /// Empty PGS subtitle tracks added as placeholders (Setup menu stream table).
    pub dummy_pg: usize,
    pub reporter: &'a Reporter,
    pub progress_base: f32,
    pub progress_span: f32,
}

pub fn encode_menu(job: &MenuEncode<'_>) -> Result<()> {
    job.reporter.check_cancel()?;
    if let Some(parent) = job.out.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let silent_audio_path = job.out.with_extension("silent.ac3");
    let empty_pg_path = job.out.with_extension("empty.sup");
    let result = (|| -> Result<()> {
        let (num, den) = job.fps;
        let gop = (num as f64 / den as f64).round().max(1.0) as u32;
        let fps = format!("{num}/{den}");
        let width = job.resolution.width();
        let height = job.resolution.height();
        let interlace = if !job.resolution.is_720p() && is_interlaced_fps(job.fps) {
            ":fake-interlaced=1:pic-struct=1"
        } else {
            ""
        };
        if job.dummy_audio > 0 {
            let mut scmd = Command::new(ffmpeg());
            scmd.args([
                "-hide_banner",
                "-nostdin",
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "anullsrc=r=48000:cl=stereo",
                "-t",
                &format!("{:.3}", job.seconds),
                "-c:a",
                "ac3",
                "-b:a",
                "192k",
                "-f",
                "ac3",
            ])
            .arg(&silent_audio_path);
            run_cancellable(&mut scmd, "ffmpeg silent menu audio", job.reporter)?;
        }
        if job.dummy_pg > 0 {
            let empty = crate::pgs::encode_empty_sup(
                width as u16,
                height as u16,
                crate::pgs::fps_to_pcs_frame_rate(job.fps),
            )?;
            std::fs::write(&empty_pg_path, empty)?;
        }
        let mut cmd = Command::new(ffmpeg());
        cmd.args([
            "-hide_banner",
            "-nostdin",
            "-v",
            "error",
            "-progress",
            "pipe:1",
            "-y",
        ]);
        cmd.args([
            "-loop",
            "1",
            "-framerate",
            &fps,
            "-t",
            &format!("{:.3}", job.seconds),
            "-i",
        ])
        .arg(job.background);
        cmd.args(["-f", "sup", "-i"]).arg(job.sup);
        if let Some(music) = job.music {
            cmd.args(["-stream_loop", "-1", "-i"]).arg(music);
        }
        let next_input = 2 + usize::from(job.music.is_some());
        let silent_input = if job.dummy_audio > 0 {
            cmd.args(["-f", "ac3", "-i"]).arg(&silent_audio_path);
            Some(next_input)
        } else {
            None
        };
        let empty_input = if job.dummy_audio > 0 {
            if job.dummy_pg > 0 {
                cmd.args(["-f", "sup", "-i"]).arg(&empty_pg_path);
                Some(next_input + 1)
            } else {
                None
            }
        } else if job.dummy_pg > 0 {
            cmd.args(["-f", "sup", "-i"]).arg(&empty_pg_path);
            Some(next_input)
        } else {
            None
        };
        let total_audio = usize::from(job.music.is_some()) + job.dummy_audio;
        let mut filter = format!(
            "[0:v:0]scale={width}:{height}:force_original_aspect_ratio=decrease,\
             pad={width}:{height}:(ow-iw)/2:(oh-ih)/2,setsar=1,fps={fps},format=yuv420p[v]"
        );
        let mut maps: Vec<String> = vec![
            "-map".to_string(),
            "[v]".to_string(),
            "-map".to_string(),
            "1:0".to_string(),
        ];
        if job.music.is_some() {
            filter.push_str(";[2:a:0]apad[a]");
            maps.extend(["-map".to_string(), "[a]".to_string()]);
        }
        if let Some(idx) = silent_input {
            let spec = format!("{idx}:a");
            for _ in 0..job.dummy_audio {
                maps.extend(["-map".to_string(), spec.clone()]);
            }
        }
        if let Some(idx) = empty_input {
            let spec = format!("{idx}:s");
            for _ in 0..job.dummy_pg {
                maps.extend(["-map".to_string(), spec.clone()]);
            }
        }
        cmd.args(["-filter_complex", &filter]);
        cmd.args(&maps);
        let preset = if job.fast { "veryfast" } else { "medium" };
        cmd.args([
            "-c:v",
            "libx264",
            "-preset",
            preset,
            "-profile:v",
            "high",
            "-level",
            "4.1",
            "-pix_fmt",
            "yuv420p",
            "-aspect",
            "16:9",
            "-color_primaries",
            "bt709",
            "-color_trc",
            "bt709",
            "-colorspace",
            "bt709",
            "-color_range",
            "tv",
            "-forced-idr",
            "1",
            "-crf",
            if job.fast { "24" } else { "19" },
            "-maxrate",
            &MAX_VIDEO_BPS.to_string(),
            "-bufsize",
            &VBV_BUFFER.to_string(),
            "-x264-params",
            &format!(
                "bluray-compat=1:slices=4:aud=1:nal-hrd=vbr:keyint={gop}:min-keyint=1:force-cfr=1{interlace}"
            ),
            "-r",
            &fps,
            "-c:s",
            "copy",
        ]);
        if job.music.is_some() {
            cmd.args(["-c:a", "ac3", "-b:a", "192000", "-ar", "48000", "-ac", "2"]);
        } else if total_audio > 0 {
            cmd.args(["-c:a", "copy"]);
        }
        cmd.args([
            "-streamid",
            &format!("0:{VIDEO_PID}"),
            "-streamid",
            &format!("1:{IG_PID}"),
        ]);
        let mut output_index = 2usize;
        for k in 0..total_audio {
            cmd.args([
                "-streamid",
                &format!("{output_index}:{}", AUDIO_PID + k as u16),
            ]);
            output_index += 1;
        }
        for k in 0..job.dummy_pg {
            cmd.args([
                "-streamid",
                &format!("{output_index}:{}", PG_PID + k as u16),
            ]);
            output_index += 1;
        }
        cmd.args([
            "-t",
            &format!("{:.3}", job.seconds),
            "-f",
            "mpegts",
            "-mpegts_m2ts_mode",
            "1",
            "-mpegts_pmt_start_pid",
            &PMT_PID.to_string(),
            "-mpegts_pcr_pid",
            &PCR_PID.to_string(),
        ]);
        cmd.arg(job.out);
        run_ffmpeg(
            &mut cmd,
            "ffmpeg menu encode",
            job.seconds,
            job.reporter,
            "Encoding menus",
            job.progress_base,
            job.progress_span,
        )?;
        job.reporter.check_cancel()?;
        crate::m2ts::fix_separate_pcr(job.out, VIDEO_PID, PCR_PID)?;
        let video = crate::hdmv::VideoAttr::from_fps_resolution(job.fps, job.resolution)?;
        crate::m2ts::set_video_descriptor(
            job.out,
            PMT_PID,
            VIDEO_PID,
            video.video_format,
            video.frame_rate,
        )?;
        job.reporter
            .progress(job.progress_base + job.progress_span, "Finalizing title");
        Ok(())
    })();
    let _ = std::fs::remove_file(&silent_audio_path);
    let _ = std::fs::remove_file(&empty_pg_path);
    result
}

pub fn thumbnail(source: &Path, time: f64) -> Result<RgbaImage> {
    let mut cmd = Command::new(ffmpeg());
    cmd.args(["-hide_banner", "-nostdin", "-v", "error", "-ss"])
        .arg(format!("{:.3}", time.max(0.0)))
        .arg("-i")
        .arg(source)
        .args([
            "-frames:v",
            "1",
            "-vf",
            "scale=320:180:force_original_aspect_ratio=decrease,pad=320:180:(ow-iw)/2:(oh-ih)/2,setsar=1",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-",
        ]);
    let out = run_capture(&mut cmd, "ffmpeg thumbnail")?;
    let expected = 320 * 180 * 4;
    if out.len() < expected {
        bail!(
            "thumbnail at {time:.3}s was {} bytes, expected {expected}",
            out.len()
        );
    }
    RgbaImage::from_raw(320, 180, out[..expected].to_vec())
        .with_context(|| "could not build thumbnail image")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(pix_fmt: &str, transfer: Option<&str>, bits: Option<u32>) -> MediaInfo {
        MediaInfo {
            duration: 10.0,
            width: 1920,
            height: 1080,
            fps: Some((24000, 1001)),
            avg_frame_rate: Some((24000, 1001)),
            sample_aspect_ratio: Some("1:1".to_string()),
            field_order: Some("progressive".to_string()),
            has_audio: true,
            audio_streams: vec![AudioStreamInfo {
                codec: "aac".to_string(),
                profile: Some("LC".to_string()),
                channels: 2,
                channel_layout: Some("stereo".to_string()),
                sample_rate: Some(48_000),
                bit_depth: None,
                bit_rate: Some(128_000),
                language: Some("eng".to_string()),
                title: None,
                eac3_core_kbps: None,
                has_ac3_core: false,
            }],
            chapters: Vec::new(),
            subtitle_streams: Vec::new(),
            pix_fmt: pix_fmt.to_string(),
            color_range: Some("tv".to_string()),
            color_primaries: Some("bt709".to_string()),
            color_transfer: transfer.map(str::to_string),
            color_space: Some("bt709".to_string()),
            bits_per_raw_sample: bits,
        }
    }

    fn synthetic_eac3_frame() -> Vec<u8> {
        let mut frame = vec![0u8; 2560];
        frame[..6].copy_from_slice(&[0x0B, 0x77, 0x04, 0xFF, 0x3F, 0x87]);
        frame
    }

    fn synthetic_ac3_frame() -> Vec<u8> {
        let mut frame = vec![0u8; 128];
        frame[..6].copy_from_slice(&[0x0B, 0x77, 0x00, 0x00, 0x00, 0x40]);
        frame
    }

    #[test]
    fn eac3_core_detection_distinguishes_pure_from_interleaved_ac3() {
        let eac3 = synthetic_eac3_frame();
        assert!(!eac3_stream_has_ac3_core(&eac3));
        let mut mixed = eac3.clone();
        mixed.extend_from_slice(&synthetic_ac3_frame());
        mixed.extend_from_slice(&eac3);
        assert!(eac3_stream_has_ac3_core(&mixed));
        let ac3_only = synthetic_ac3_frame();
        assert!(!eac3_stream_has_ac3_core(&ac3_only));
    }

    #[test]
    fn parses_tsmuxer_eac3_core_kbps_blocks() {
        let output = "\
tsMuxeR version 2.7.0
Track ID:    1
Stream type: H.264
Stream info: Profile: High@4.1  Resolution: 1920:1080p

Track ID:    2
Stream type: AC3
Stream info: Bitrate: 448Kbps Sample Rate: 48KHz Channels: 5.1

Track ID:    3
Stream type: E-AC3 (DD+)
Stream info: EAC3 + ATMOS, Bitrate: 640Kbps (core 0Kbps) Sample Rate: 48KHz Channels: 5.1

Track ID:    4
Stream type: E-AC3 (DD+)
Stream info: EAC3 Bitrate: 1536Kbps (core 640Kbps) Sample Rate: 48KHz Channels: 7.1

Track ID:    5
Stream type: E-AC3 (DD+)
Stream info: EAC3 Bitrate: 640Kbps Sample Rate: 48KHz Channels: 5.1
";
        assert_eq!(parse_tsmuxer_eac3_core_kbps(output), vec![0, 640, 0]);
    }

    #[test]
    fn coreless_eac3_probe_metadata_marks_coreless_and_compliant() {
        let mut probe = info("yuv420p", Some("bt709"), Some(8));
        probe.audio_streams[0].codec = "eac3".to_string();
        probe.audio_streams[0].eac3_core_kbps = Some(0);
        assert!(!probe.audio_streams[0].has_ac3_core);
        probe.audio_streams[0].eac3_core_kbps = Some(640);
        probe.audio_streams[0].has_ac3_core = true;
        assert_eq!(probe.audio_streams[0].eac3_core_kbps, Some(640));
        assert!(probe.audio_streams[0].has_ac3_core);
    }

    #[test]
    fn eight_bit_sdr_is_supported() {
        assert!(
            info("yuv420p", Some("bt709"), Some(8))
                .check_supported_range()
                .is_ok()
        );
    }

    #[test]
    fn ten_bit_sdr_420_is_accepted_but_other_high_bit_and_hdr_are_rejected() {
        assert!(
            info("yuv420p10le", Some("bt709"), Some(10))
                .check_supported_range()
                .is_ok()
        );
        assert!(
            info("yuv422p10le", Some("bt709"), Some(10))
                .check_supported_range()
                .is_err()
        );
        assert!(
            info("yuv420p12le", Some("bt709"), Some(12))
                .check_supported_range()
                .is_err()
        );
        assert!(
            info("yuv420p", Some("smpte2084"), Some(8))
                .check_supported_range()
                .is_err()
        );
    }

    #[test]
    fn cancelled_mux_install_preserves_existing_output() {
        let dir = tempfile::tempdir().unwrap();
        let muxed = dir.path().join("muxed.m2ts");
        let out = dir.path().join("title.m2ts");
        std::fs::write(&muxed, b"new muxed bytes").unwrap();
        std::fs::write(&out, b"old title bytes").unwrap();
        let reporter = Reporter::channel(
            std::sync::mpsc::channel().0,
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)),
        );
        let err = install_muxed_title(&muxed, &out, &reporter).unwrap_err();
        assert!(format!("{err:#}").contains("cancelled"));
        assert_eq!(std::fs::read(&out).unwrap(), b"old title bytes");
        assert_eq!(std::fs::read(&muxed).unwrap(), b"new muxed bytes");

        let ok = Reporter::quiet();
        install_muxed_title(&muxed, &out, &ok).unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), b"new muxed bytes");
        assert!(!muxed.exists());
    }

    #[test]
    fn parses_embedded_ffprobe_chapters() {
        let json = br#"{
          "chapters": [
            {"start_time": "12.500000", "tags": {"title": "  Act Two\nPart 1  "}},
            {"start_time": "0.000000", "tags": {"title": "Opening"}},
            {"start_time": "30.25"},
            {"start_time": "not-a-time", "tags": {"title": "Broken"}}
          ]
        }"#;
        let chapters = parse_chapters_json(json).unwrap();
        assert_eq!(chapters.len(), 3);
        assert_eq!(chapters[0].start_time, 0.0);
        assert_eq!(chapters[0].title.as_deref(), Some("Opening"));
        assert_eq!(chapters[1].start_time, 12.5);
        assert_eq!(chapters[1].title.as_deref(), Some("Act Two Part 1"));
        assert_eq!(chapters[2].start_time, 30.25);
        assert_eq!(chapters[2].title, None);

        assert!(
            parse_chapters_json(br#"{"chapters": []}"#)
                .unwrap()
                .is_empty()
        );
        assert!(
            parse_chapters_json(br#"{"format": {}}"#)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn parses_embedded_subtitle_stream_metadata() {
        let json = br#"{
          "streams": [
            {"index": 4, "codec_name": "hdmv_pgs_subtitle", "tags": {"language": "fre"}},
            {"index": 2, "codec_name": "subrip", "tags": {"language": "en", "title": "Full SDH"}},
            {"index": 5, "codec_name": "dvd_subtitle", "tags": {"language": "spa"}}
          ]
        }"#;
        let streams = parse_subtitle_streams_json(json).unwrap();
        assert_eq!(streams.len(), 3);
        assert_eq!(streams[0].stream_index, 2);
        assert_eq!(streams[0].kind(), Some(EmbeddedSubtitleKind::Text));
        assert_eq!(streams[0].language_code(), "eng");
        assert_eq!(streams[0].clean_label().as_deref(), Some("Full SDH"));
        assert_eq!(streams[1].kind(), Some(EmbeddedSubtitleKind::Pgs));
        assert_eq!(streams[1].language_code(), "fre");
        assert!(streams[1].is_extractable());
        assert_eq!(streams[2].kind(), None);
        assert!(!streams[2].is_extractable());
        assert_eq!(normalize_embedded_language(Some("und")), "und");
        assert_eq!(normalize_embedded_language(None), "eng");
        assert_eq!(normalize_embedded_language(Some("ja")), "jpn");
        assert!(
            parse_subtitle_streams_json(br#"{"streams": []}"#)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn embedded_subtitle_paths_are_sanitized_and_unique() {
        let dir = tempfile::tempdir().unwrap();
        let video = Path::new("/videos/My:Movie?Name.mkv");
        let text = EmbeddedSubtitleInfo {
            stream_index: 3,
            codec: "subrip".to_string(),
            language: Some("en".to_string()),
            title: Some("Full SDH".to_string()),
        };
        let first = unique_embedded_subtitle_path(dir.path(), video, &text).unwrap();
        assert_eq!(
            first.file_name().unwrap().to_string_lossy(),
            "My_Movie_Name.eng.s3.srt"
        );
        std::fs::write(&first, b"x").unwrap();
        let second = unique_embedded_subtitle_path(dir.path(), video, &text).unwrap();
        assert_eq!(
            second.file_name().unwrap().to_string_lossy(),
            "My_Movie_Name.eng.s3-2.srt"
        );
        let pgs = EmbeddedSubtitleInfo {
            stream_index: 4,
            codec: "hdmv_pgs_subtitle".to_string(),
            language: Some("fre".to_string()),
            title: None,
        };
        assert!(
            unique_embedded_subtitle_path(dir.path(), video, &pgs)
                .unwrap()
                .ends_with("My_Movie_Name.fre.s4.sup")
        );
        let unsupported = EmbeddedSubtitleInfo {
            stream_index: 5,
            codec: "dvd_subtitle".to_string(),
            language: None,
            title: None,
        };
        assert!(unique_embedded_subtitle_path(dir.path(), video, &unsupported).is_err());
    }

    #[test]
    fn exports_embedded_text_subtitle_with_ffmpeg() {
        if !crate::util::check_tools().ok() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let srt = dir.path().join("input.srt");
        std::fs::write(
            &srt,
            "1\n00:00:00,100 --> 00:00:01,500\nHello embedded caption\n",
        )
        .unwrap();
        let video = dir.path().join("embedded.mkv");
        let mut cmd = Command::new(ffmpeg());
        cmd.args([
            "-hide_banner",
            "-nostdin",
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "color=c=black:s=160x90:r=10:d=2",
            "-i",
        ])
        .arg(&srt)
        .args([
            "-map",
            "0:v:0",
            "-map",
            "1:s:0",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-c:s",
            "srt",
            "-metadata:s:s:0",
            "language=eng",
            "-metadata:s:s:0",
            "title=Full SDH",
            "-t",
            "2",
        ])
        .arg(&video);
        crate::util::run(&mut cmd, "ffmpeg test fixture").unwrap();

        let streams = probe_subtitle_streams(&video).unwrap();
        assert_eq!(streams.len(), 1);
        assert_eq!(streams[0].kind(), Some(EmbeddedSubtitleKind::Text));
        assert_eq!(streams[0].language_code(), "eng");
        assert_eq!(streams[0].clean_label().as_deref(), Some("Full SDH"));

        let export_dir = dir.path().join("subtitles");
        let first = export_embedded_subtitle(&video, &streams[0], &export_dir).unwrap();
        assert_eq!(first.parent().unwrap(), export_dir);
        let content = std::fs::read_to_string(&first).unwrap();
        assert!(content.contains("Hello embedded caption"), "{content}");
        let second = export_embedded_subtitle(&video, &streams[0], &export_dir).unwrap();
        assert_ne!(first, second);
        assert!(
            second
                .file_name()
                .unwrap()
                .to_string_lossy()
                .contains("-2.srt")
        );
    }
}
