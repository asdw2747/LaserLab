//! Video encoder planning, hardware probing, 1080p filter bypass, and
//! graceful x264 fallback.
//!
//! `media.rs` owns the FFmpeg process plumbing; this module owns the encoder
//! policy so command-line generation, probing, UI detection, and tests all use
//! one source of truth.

use anyhow::{Result, bail};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::media::{MAX_VIDEO_BPS, MediaInfo, VBV_BUFFER, is_interlaced_fps};
use crate::progress::Reporter;
use crate::project::{OutputResolution, VideoEncoderMode};
use crate::util::{ffmpeg, ffprobe, hide_console, run_capture};

/// x264's maximum video bitrate; Smart Bitrate clamps to the same ceiling.
pub const HARDWARE_MAX_VIDEO_BPS: u64 = 35_000_000;
/// Hardware encoders need a concrete target bitrate when no manual/smart one is set.
pub const DEFAULT_HARDWARE_VIDEO_BITRATE_BPS: u64 = 20_000_000;
/// Blu-ray permits up to 40 Mbps; keep hardware VBV strictly below that.
pub const HARDWARE_VBV_KBPS: u64 = 30_000;
const PROBE_TIMEOUT: Duration = Duration::from_secs(6);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HardwareEncoder {
    Nvenc,
    Qsv,
    Vaapi,
}

impl HardwareEncoder {
    pub const ALL: [Self; 3] = [Self::Nvenc, Self::Qsv, Self::Vaapi];

    pub fn ffmpeg_name(self) -> &'static str {
        match self {
            Self::Nvenc => "h264_nvenc",
            Self::Qsv => "h264_qsv",
            Self::Vaapi => "h264_vaapi",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Nvenc => "NVIDIA NVENC",
            Self::Qsv => "Intel QSV",
            Self::Vaapi => "VA-API",
        }
    }

    pub fn short_name(self) -> &'static str {
        match self {
            Self::Nvenc => "NVENC",
            Self::Qsv => "QSV",
            Self::Vaapi => "VA-API",
        }
    }

    pub fn mode(self) -> VideoEncoderMode {
        match self {
            Self::Nvenc => VideoEncoderMode::Nvenc,
            Self::Qsv => VideoEncoderMode::Qsv,
            Self::Vaapi => VideoEncoderMode::Vaapi,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EncoderBackend {
    X264,
    Hardware(HardwareEncoder),
}

impl EncoderBackend {
    pub fn x264() -> Self {
        Self::X264
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::X264 => "x264",
            Self::Hardware(hw) => hw.ffmpeg_name(),
        }
    }

    pub fn ffmpeg_name(self) -> &'static str {
        match self {
            Self::X264 => "libx264",
            Self::Hardware(hw) => hw.ffmpeg_name(),
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::X264 => "x264 (software)",
            Self::Hardware(hw) => hw.display_name(),
        }
    }

    pub fn is_hardware(self) -> bool {
        matches!(self, Self::Hardware(_))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HardwareSupport {
    pub nvenc: bool,
    pub qsv: bool,
    pub vaapi: bool,
    pub vaapi_device: Option<PathBuf>,
}

impl HardwareSupport {
    pub fn none() -> Self {
        Self::default()
    }

    pub fn supports(&self, encoder: HardwareEncoder) -> bool {
        match encoder {
            HardwareEncoder::Nvenc => self.nvenc,
            HardwareEncoder::Qsv => self.qsv,
            HardwareEncoder::Vaapi => self.vaapi && self.vaapi_device.is_some(),
        }
    }

    /// Auto order: NVENC, then QSV, then VA-API.
    pub fn best(&self) -> Option<HardwareEncoder> {
        HardwareEncoder::ALL
            .into_iter()
            .find(|&encoder| self.supports(encoder))
    }

    pub fn detected(&self) -> Vec<HardwareEncoder> {
        HardwareEncoder::ALL
            .into_iter()
            .filter(|&encoder| self.supports(encoder))
            .collect()
    }

    pub fn detected_names(&self) -> Vec<&'static str> {
        self.detected()
            .into_iter()
            .map(HardwareEncoder::short_name)
            .collect()
    }

    pub fn summary(&self) -> String {
        HardwareEncoder::ALL
            .into_iter()
            .map(|encoder| {
                format!(
                    "{}={}",
                    encoder.short_name(),
                    if self.supports(encoder) { "yes" } else { "no" }
                )
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    pub fn vaapi_device(&self) -> Option<&Path> {
        self.vaapi_device.as_deref()
    }

    fn device_for(&self, encoder: HardwareEncoder) -> Option<PathBuf> {
        match encoder {
            HardwareEncoder::Vaapi => self.vaapi_device.clone(),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedEncoder {
    pub requested: VideoEncoderMode,
    pub backend: EncoderBackend,
    pub vaapi_device: Option<PathBuf>,
    pub fallback_reason: Option<String>,
}

impl ResolvedEncoder {
    pub fn x264(requested: VideoEncoderMode, fallback_reason: Option<String>) -> Self {
        Self {
            requested,
            backend: EncoderBackend::X264,
            vaapi_device: None,
            fallback_reason,
        }
    }

    pub fn is_hardware(&self) -> bool {
        self.backend.is_hardware()
    }

    pub fn with_x264_fallback(&self, reason: impl Into<String>) -> Self {
        Self::x264(self.requested, Some(reason.into()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncoderOutcome {
    pub backend: EncoderBackend,
    pub fallback_reason: Option<String>,
}

/// Resolve an encoder mode against detected hardware support. Explicitly
/// requested unavailable hardware falls back to x264 with a concrete reason.
pub fn resolve_encoder(mode: VideoEncoderMode, support: &HardwareSupport) -> ResolvedEncoder {
    let hardware = match mode {
        VideoEncoderMode::X264 => {
            return ResolvedEncoder::x264(mode, None);
        }
        VideoEncoderMode::Auto => match support.best() {
            Some(hardware) => Some(hardware),
            None => {
                return ResolvedEncoder::x264(
                    mode,
                    Some("no hardware H.264 encoder detected; using x264".to_string()),
                );
            }
        },
        VideoEncoderMode::Nvenc => Some(HardwareEncoder::Nvenc),
        VideoEncoderMode::Qsv => Some(HardwareEncoder::Qsv),
        VideoEncoderMode::Vaapi => Some(HardwareEncoder::Vaapi),
    };
    let Some(hardware) = hardware else {
        return ResolvedEncoder::x264(mode, None);
    };
    if support.supports(hardware) {
        ResolvedEncoder {
            requested: mode,
            backend: EncoderBackend::Hardware(hardware),
            vaapi_device: support.device_for(hardware),
            fallback_reason: None,
        }
    } else {
        ResolvedEncoder::x264(
            mode,
            Some(format!(
                "requested {} encoder is not available; using x264",
                hardware.display_name()
            )),
        )
    }
}

/// Run the preflight encoder probe and log the selected backend. x264 needs no
/// hardware probe and is returned immediately. When `cached_support` is
/// supplied (GUI startup probe), no hardware probe is run.
pub fn preflight_encoder_with_support(
    mode: VideoEncoderMode,
    reporter: &Reporter,
    cached_support: Option<&HardwareSupport>,
) -> ResolvedEncoder {
    if mode == VideoEncoderMode::X264 {
        reporter.log("Video encoder: x264 (software)");
        return ResolvedEncoder::x264(mode, None);
    }
    let detected;
    let support = match cached_support {
        Some(support) => {
            reporter.log("Using cached hardware encoder detection...");
            support
        }
        None => {
            reporter.log("Checking hardware H.264 encoders...");
            detected = detect_hardware_support();
            &detected
        }
    };
    reporter.log(format!("  hardware encoders: {}", support.summary()));
    let resolved = resolve_encoder(mode, support);
    if resolved.backend.is_hardware() {
        reporter.log(format!(
            "Video encoder: {} ({})",
            resolved.backend.display_name(),
            resolved.backend.id()
        ));
    } else if let Some(reason) = &resolved.fallback_reason {
        reporter.warn(reason.clone());
        reporter.log("Video encoder: x264 (software)");
    }
    resolved
}

pub fn preflight_encoder(mode: VideoEncoderMode, reporter: &Reporter) -> ResolvedEncoder {
    preflight_encoder_with_support(mode, reporter, None)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FilterPlan {
    /// Exact limited-range 1080p yuv420p square-pixel progressive source at the
    /// target fps: omit the CPU scale/pad/fps/format filter graph entirely.
    Bypass,
    /// Exact 1080p source needing only range/color or 10-bit SDR -> 8-bit
    /// yuv420p normalization (no scale/pad/fps).
    FormatOnly,
    /// Normal scaling/padding/fps/format filter graph.
    Full,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ColorConversion {
    pub convert: bool,
    pub input_full_range: bool,
}

/// Decide whether source samples need range/matrix/bit-depth conversion
/// instead of simply being relabeled as limited-range BT.709.
pub fn color_conversion(info: &MediaInfo) -> ColorConversion {
    let range = info.color_range.as_deref().map(str::to_ascii_lowercase);
    let full = matches!(range.as_deref(), Some("pc" | "jpeg" | "full"));
    let pix = info.pix_fmt.to_ascii_lowercase();
    let ten_bit = matches!(pix.as_str(), "yuv420p10le" | "yuv420p10be");
    ColorConversion {
        convert: full || ten_bit,
        input_full_range: full,
    }
}

/// True when the target resolution/frame-rate pair is a conservative hardware
/// encoder candidate. Non-standard 720p rates (anything except Blu-ray 50p /
/// 59.94p) and 1080p fake-interlaced 25/29.97 stay on x264.
pub fn hardware_cadence_supported(target: OutputResolution, fps: (u32, u32)) -> bool {
    match target {
        OutputResolution::P1080 => matches!(fps, (24000, 1001) | (24, 1)),
        OutputResolution::P720 => matches!(fps, (50, 1) | (60000, 1001)),
    }
}

pub fn gop_for_fps(fps: (u32, u32)) -> u32 {
    ((fps.0 as f64 / fps.1.max(1) as f64).round() as u32).max(1)
}

fn fps_equal(a: (u32, u32), b: (u32, u32)) -> bool {
    a.1 != 0 && b.1 != 0 && a.0 as u64 * b.1 as u64 == b.0 as u64 * a.1 as u64
}

fn square_pixel_aspect(sar: Option<&str>) -> bool {
    let Some(sar) = sar.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    let Some((num, den)) = sar.split_once(':').or_else(|| sar.split_once('/')) else {
        return sar.parse::<f64>().is_ok_and(|v| (v - 1.0).abs() < 1e-6);
    };
    let (Ok(num), Ok(den)) = (num.trim().parse::<f64>(), den.trim().parse::<f64>()) else {
        return false;
    };
    num.is_finite() && den.is_finite() && num > 0.0 && den > 0.0 && (num / den - 1.0).abs() < 1e-6
}

/// Decide whether the CPU 1080p scale/pad filter graph is redundant for this
/// source. Missing SAR/field-order/frame-rate metadata deliberately uses the
/// full filter path so we never guess about framing or cadence.
pub fn plan_filter(
    info: &MediaInfo,
    target: OutputResolution,
    target_fps: (u32, u32),
    source_override: bool,
) -> FilterPlan {
    if source_override || target != OutputResolution::P1080 {
        return FilterPlan::Full;
    }
    if info.width != 1920 || info.height != 1080 {
        return FilterPlan::Full;
    }
    if crate::hdmv::VideoAttr::from_fps_resolution(target_fps, target).is_err() {
        return FilterPlan::Full;
    }
    let Some(source_fps) = info.fps else {
        return FilterPlan::Full;
    };
    let Some(avg_fps) = info.avg_frame_rate else {
        return FilterPlan::Full;
    };
    if !fps_equal(source_fps, target_fps) || !fps_equal(avg_fps, target_fps) {
        return FilterPlan::Full;
    }
    if !square_pixel_aspect(info.sample_aspect_ratio.as_deref()) {
        return FilterPlan::Full;
    }
    let progressive = info
        .field_order
        .as_deref()
        .is_some_and(|order| order.eq_ignore_ascii_case("progressive"));
    if !progressive {
        return FilterPlan::Full;
    }
    let color = color_conversion(info);
    match info.pix_fmt.to_ascii_lowercase().as_str() {
        "yuv420p" if !color.convert => FilterPlan::Bypass,
        "yuv420p" | "yuv420p10le" => FilterPlan::FormatOnly,
        _ => FilterPlan::Full,
    }
}

pub struct MovieVideoPlan<'a> {
    pub source_info: &'a MediaInfo,
    pub target: OutputResolution,
    pub fps: (u32, u32),
    pub duration: f64,
    pub chapters: &'a [f64],
    pub video_bitrate: Option<u64>,
    pub fast: bool,
    pub backend: EncoderBackend,
    pub vaapi_device: Option<&'a Path>,
    pub source_override: bool,
    pub out: &'a Path,
}

fn scale_pad_chain(target: OutputResolution, fps: (u32, u32)) -> String {
    let width = target.width();
    let height = target.height();
    let fps = format!("{}/{}", fps.0, fps.1);
    format!(
        "scale={width}:{height}:force_original_aspect_ratio=decrease,\
         pad={width}:{height}:(ow-iw)/2:(oh-ih)/2,setsar=1,fps={fps}"
    )
}

fn target_pixel_format(backend: EncoderBackend) -> &'static str {
    match backend {
        EncoderBackend::Hardware(HardwareEncoder::Vaapi | HardwareEncoder::Qsv) => "nv12",
        EncoderBackend::X264 | EncoderBackend::Hardware(HardwareEncoder::Nvenc) => "yuv420p",
    }
}

fn gpu_upload_tail(backend: EncoderBackend) -> Option<&'static str> {
    match backend {
        EncoderBackend::Hardware(HardwareEncoder::Vaapi) => Some("hwupload"),
        EncoderBackend::Hardware(HardwareEncoder::Qsv) => Some("hwupload=extra_hw_frames=64"),
        EncoderBackend::Hardware(HardwareEncoder::Nvenc) | EncoderBackend::X264 => None,
    }
}

fn gpu_upload_filter(backend: EncoderBackend) -> Option<&'static str> {
    match backend {
        EncoderBackend::Hardware(HardwareEncoder::Vaapi) => Some("format=nv12,hwupload"),
        EncoderBackend::Hardware(HardwareEncoder::Qsv) => {
            Some("format=nv12,hwupload=extra_hw_frames=64")
        }
        EncoderBackend::Hardware(HardwareEncoder::Nvenc) | EncoderBackend::X264 => None,
    }
}

fn color_normalize_chain(color: ColorConversion, backend: EncoderBackend) -> String {
    let input_range = if color.input_full_range { "full" } else { "tv" };
    format!(
        "scale=iw:ih:in_range={input_range}:out_range=tv:out_color_matrix=bt709,\
         format={},setparams=range=tv:color_primaries=bt709:color_trc=bt709:colorspace=bt709",
        target_pixel_format(backend)
    )
}

fn append_upload_if_gpu(filter: String, backend: EncoderBackend) -> String {
    match gpu_upload_tail(backend) {
        Some(tail) => format!("{filter},{tail}"),
        None => filter,
    }
}

struct FilterCommand {
    args: Vec<String>,
    map: &'static str,
}

fn filter_command(
    plan: FilterPlan,
    color: ColorConversion,
    target: OutputResolution,
    fps: (u32, u32),
    backend: EncoderBackend,
) -> FilterCommand {
    let upload = gpu_upload_filter(backend);
    let software_video = matches!(
        backend,
        EncoderBackend::X264 | EncoderBackend::Hardware(HardwareEncoder::Nvenc)
    );
    match (plan, software_video) {
        (FilterPlan::Bypass, true) => FilterCommand {
            args: Vec::new(),
            map: "0:v:0",
        },
        (FilterPlan::Bypass, false) => FilterCommand {
            args: vec![
                "-vf".to_string(),
                upload.unwrap_or("format=nv12,hwupload").to_string(),
            ],
            map: "0:v:0",
        },
        (FilterPlan::FormatOnly, _) => {
            let chain = if color.convert {
                color_normalize_chain(color, backend)
            } else {
                format!("format={}", target_pixel_format(backend))
            };
            let chain = append_upload_if_gpu(chain, backend);
            FilterCommand {
                args: vec!["-vf".to_string(), chain],
                map: "0:v:0",
            }
        }
        (FilterPlan::Full, true) => {
            let mut chain = scale_pad_chain(target, fps);
            if color.convert {
                chain.push(',');
                chain.push_str(&color_normalize_chain(color, backend));
            } else {
                chain.push_str(&format!(",format={}", target_pixel_format(backend)));
            }
            let filter = format!("[0:v:0]{chain}[v]");
            FilterCommand {
                args: vec!["-filter_complex".to_string(), filter],
                map: "[v]",
            }
        }
        (FilterPlan::Full, false) => {
            let mut chain = scale_pad_chain(target, fps);
            if color.convert {
                chain.push(',');
                chain.push_str(&color_normalize_chain(color, backend));
            } else {
                chain.push_str(&format!(",format={}", target_pixel_format(backend)));
            }
            let chain = append_upload_if_gpu(chain, backend);
            FilterCommand {
                args: vec!["-vf".to_string(), chain],
                map: "0:v:0",
            }
        }
    }
}

/// Arguments that must appear before `-i` for hardware device setup.
pub fn pre_input_args(backend: EncoderBackend, vaapi_device: Option<&Path>) -> Result<Vec<String>> {
    match backend {
        EncoderBackend::X264 | EncoderBackend::Hardware(HardwareEncoder::Nvenc) => Ok(Vec::new()),
        EncoderBackend::Hardware(HardwareEncoder::Vaapi) => {
            let device = vaapi_device
                .ok_or_else(|| anyhow::anyhow!("VA-API encoding requires a DRM render device"))?;
            Ok(vec![
                "-vaapi_device".to_string(),
                device.to_string_lossy().to_string(),
            ])
        }
        EncoderBackend::Hardware(HardwareEncoder::Qsv) => Ok(vec![
            "-init_hw_device".to_string(),
            "qsv=hw".to_string(),
            "-filter_hw_device".to_string(),
            "hw".to_string(),
        ]),
    }
}

/// Encoder-specific output arguments shared by movie encodes, probes, and
/// unit tests. `chapters` adds `-force_key_frames` entries (and every GPU
/// backend is configured to turn those into closed-GOP IDR frames).
pub fn encoder_args(
    backend: EncoderBackend,
    target: OutputResolution,
    fps: (u32, u32),
    video_bitrate: Option<u64>,
    fast: bool,
    chapters: &[f64],
) -> Vec<String> {
    let gop = gop_for_fps(fps);
    let gop_s = gop.to_string();
    let fps_s = format!("{}/{}", fps.0, fps.1);
    let mut args = Vec::new();
    match backend {
        EncoderBackend::X264 => {
            // `ultrafast` disables CABAC/8x8dct and downgrades the bitstream
            // to Constrained Baseline even with `-profile:v high`; `veryfast`
            // stays fast while preserving Blu-ray High profile / Level 4.1.
            let preset = if fast { "veryfast" } else { "medium" };
            let interlace = if !target.is_720p() && is_interlaced_fps(fps) {
                ":fake-interlaced=1:pic-struct=1"
            } else {
                ""
            };
            let max_rate = video_bitrate.unwrap_or(MAX_VIDEO_BPS).min(MAX_VIDEO_BPS);
            args.extend([
                "-c:v".to_string(),
                "libx264".to_string(),
                "-preset".to_string(),
                preset.to_string(),
                "-profile:v".to_string(),
                "high".to_string(),
                "-level:v".to_string(),
                "4.1".to_string(),
                "-pix_fmt".to_string(),
                "yuv420p".to_string(),
                "-aspect".to_string(),
                "16:9".to_string(),
                "-color_range".to_string(),
                "tv".to_string(),
                "-color_primaries".to_string(),
                "bt709".to_string(),
                "-color_trc".to_string(),
                "bt709".to_string(),
                "-colorspace".to_string(),
                "bt709".to_string(),
                "-forced-idr".to_string(),
                "1".to_string(),
                "-maxrate".to_string(),
                max_rate.to_string(),
                "-bufsize".to_string(),
                VBV_BUFFER.to_string(),
                "-x264-params".to_string(),
                format!(
                    "bluray-compat=1:slices=4:aud=1:nal-hrd=vbr:keyint={gop}:min-keyint=1:force-cfr=1{interlace}"
                ),
                "-r".to_string(),
                fps_s,
            ]);
            if let Some(bitrate) = video_bitrate {
                args.extend(["-b:v".to_string(), bitrate.to_string()]);
            } else {
                args.extend([
                    "-crf".to_string(),
                    if fast { "24" } else { "19" }.to_string(),
                ]);
            }
        }
        EncoderBackend::Hardware(hardware) => {
            let target_bps = video_bitrate
                .unwrap_or(DEFAULT_HARDWARE_VIDEO_BITRATE_BPS)
                .clamp(1, HARDWARE_MAX_VIDEO_BPS);
            let target_kbps = (target_bps / 1000).max(1);
            let max_kbps = target_kbps.min(HARDWARE_MAX_VIDEO_BPS / 1000);
            let bitrate_val = format!("{target_kbps}k");
            let maxrate_val = format!("{max_kbps}k");
            let bufsize_val = format!("{HARDWARE_VBV_KBPS}k");
            args.extend([
                "-c:v".to_string(),
                hardware.ffmpeg_name().to_string(),
                "-profile:v".to_string(),
                "high".to_string(),
                "-level:v".to_string(),
                "4.1".to_string(),
            ]);
            match hardware {
                HardwareEncoder::Nvenc => {
                    let preset = if fast { "p3" } else { "p4" };
                    // NVENC `-strict_gop` only stabilizes GOP-to-GOP rate
                    // control; closed GOP is enforced by `-forced-idr 1`,
                    // no scene-cut insertion, and `-bluray-compat 1`.
                    args.extend([
                        "-preset".to_string(),
                        preset.to_string(),
                        "-pix_fmt".to_string(),
                        "yuv420p".to_string(),
                        "-g".to_string(),
                        gop_s.clone(),
                        "-bf".to_string(),
                        "2".to_string(),
                        "-b_ref_mode".to_string(),
                        "disabled".to_string(),
                        "-dpb_size".to_string(),
                        "4".to_string(),
                        "-forced-idr".to_string(),
                        "1".to_string(),
                        "-no-scenecut".to_string(),
                        "1".to_string(),
                        "-strict_gop".to_string(),
                        "1".to_string(),
                        "-bluray-compat".to_string(),
                        "1".to_string(),
                        "-aud".to_string(),
                        "1".to_string(),
                        "-rc".to_string(),
                        "vbr".to_string(),
                    ]);
                }
                HardwareEncoder::Qsv => {
                    let preset = if fast { "veryfast" } else { "medium" };
                    // Level 4.1 1080p DPB: force 4-frame buffering and 2 refs.
                    args.extend([
                        "-preset".to_string(),
                        preset.to_string(),
                        "-g".to_string(),
                        gop_s.clone(),
                        "-bf".to_string(),
                        "2".to_string(),
                        "-refs".to_string(),
                        "2".to_string(),
                        "-max_dec_frame_buffering".to_string(),
                        "4".to_string(),
                        "-forced-idr".to_string(),
                        "1".to_string(),
                        "-forced_idr".to_string(),
                        "1".to_string(),
                        "-idr_interval".to_string(),
                        "0".to_string(),
                        "-aud".to_string(),
                        "1".to_string(),
                    ]);
                }
                HardwareEncoder::Vaapi => {
                    // Conservative Level 4.1 DPB bounds: 2 B-frames and
                    // B-frame reference depth 1; post-encode refs validation
                    // catches drivers that ignore these hints.
                    args.extend([
                        "-g".to_string(),
                        gop_s.clone(),
                        "-bf".to_string(),
                        "2".to_string(),
                        "-b_depth".to_string(),
                        "1".to_string(),
                        "-forced-idr".to_string(),
                        "1".to_string(),
                        "-idr_interval".to_string(),
                        "0".to_string(),
                        "-flags".to_string(),
                        "+cgop".to_string(),
                        "-aud".to_string(),
                        "1".to_string(),
                        "-rc_mode".to_string(),
                        "VBR".to_string(),
                    ]);
                }
            }
            args.extend([
                "-b:v".to_string(),
                bitrate_val,
                "-maxrate".to_string(),
                maxrate_val,
                "-bufsize".to_string(),
                bufsize_val,
                "-aspect".to_string(),
                "16:9".to_string(),
                "-color_range".to_string(),
                "tv".to_string(),
                "-color_primaries".to_string(),
                "bt709".to_string(),
                "-color_trc".to_string(),
                "bt709".to_string(),
                "-colorspace".to_string(),
                "bt709".to_string(),
                "-r".to_string(),
                fps_s,
            ]);
        }
    }
    let keyframes: Vec<f64> = chapters.iter().copied().filter(|t| *t > 0.0).collect();
    if !keyframes.is_empty() {
        args.push("-force_key_frames".to_string());
        args.push(
            keyframes
                .iter()
                .map(|t| format!("{t:.6}"))
                .collect::<Vec<_>>()
                .join(","),
        );
    }
    args
}

/// Complete FFmpeg arguments after `-i <source>` for a title encode.
pub fn movie_video_args(plan: &MovieVideoPlan<'_>) -> Result<Vec<String>> {
    if let EncoderBackend::Hardware(HardwareEncoder::Vaapi) = plan.backend {
        if plan.vaapi_device.is_none() {
            bail!("VA-API encoding requires a DRM render device");
        }
    }
    let filter_plan = plan_filter(
        plan.source_info,
        plan.target,
        plan.fps,
        plan.source_override,
    );
    let color = color_conversion(plan.source_info);
    let filter = filter_command(filter_plan, color, plan.target, plan.fps, plan.backend);
    let mut args = filter.args;
    args.extend([
        "-map".to_string(),
        filter.map.to_string(),
        "-an".to_string(),
        "-sn".to_string(),
        "-dn".to_string(),
    ]);
    args.extend(encoder_args(
        plan.backend,
        plan.target,
        plan.fps,
        plan.video_bitrate,
        plan.fast,
        plan.chapters,
    ));
    args.extend([
        "-t".to_string(),
        format!("{:.3}", plan.duration),
        "-f".to_string(),
        "h264".to_string(),
        plan.out.to_string_lossy().to_string(),
    ]);
    Ok(args)
}

/// Run a hardware encode, retrying once with x264 if it fails for a reason
/// other than cancellation.
pub fn encode_with_fallback<F>(
    resolved: &ResolvedEncoder,
    reporter: &Reporter,
    mut run: F,
) -> Result<EncoderOutcome>
where
    F: FnMut(EncoderBackend, Option<&Path>) -> Result<()>,
{
    if !resolved.backend.is_hardware() {
        run(EncoderBackend::X264, None)?;
        return Ok(EncoderOutcome {
            backend: EncoderBackend::X264,
            fallback_reason: resolved.fallback_reason.clone(),
        });
    }
    match run(resolved.backend, resolved.vaapi_device.as_deref()) {
        Ok(()) => Ok(EncoderOutcome {
            backend: resolved.backend,
            fallback_reason: None,
        }),
        Err(err) => {
            if reporter.cancelled() {
                return Err(err);
            }
            let reason = format!(
                "{} encoding failed ({}); falling back to x264",
                resolved.backend.display_name(),
                first_error_line(&err)
            );
            reporter.warn(reason.clone());
            reporter.check_cancel()?;
            run(EncoderBackend::X264, None)?;
            Ok(EncoderOutcome {
                backend: EncoderBackend::X264,
                fallback_reason: Some(reason),
            })
        }
    }
}

fn first_error_line(err: &anyhow::Error) -> String {
    let text = format!("{err:#}");
    let line = text.lines().next().unwrap_or("unknown error").trim();
    if line.chars().count() > 180 {
        format!("{}…", line.chars().take(179).collect::<String>())
    } else {
        line.to_string()
    }
}

fn json_optional_u64(value: Option<&serde_json::Value>) -> Option<u64> {
    match value? {
        serde_json::Value::Number(n) => n.as_u64(),
        serde_json::Value::String(s) => s.trim().parse::<u64>().ok(),
        _ => None,
    }
}

/// Validate the ffprobe-JSON metadata for an encoded title stream.
fn validate_encoded_metadata(value: &serde_json::Value, width: u32, height: u32) -> Result<()> {
    let stream = value
        .get("streams")
        .and_then(|v| v.as_array())
        .and_then(|v| v.first())
        .ok_or_else(|| anyhow::anyhow!("encoded video has no video stream"))?;
    let codec = stream
        .get("codec_name")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let profile = stream.get("profile").and_then(|v| v.as_str()).unwrap_or("");
    let pix_fmt = stream.get("pix_fmt").and_then(|v| v.as_str()).unwrap_or("");
    let level = json_optional_u64(stream.get("level")).unwrap_or(0);
    let refs = json_optional_u64(stream.get("refs"));
    let has_b_frames = json_optional_u64(stream.get("has_b_frames"));
    let actual_width = json_optional_u64(stream.get("width")).unwrap_or(0);
    let actual_height = json_optional_u64(stream.get("height")).unwrap_or(0);
    if !codec.eq_ignore_ascii_case("h264")
        || !profile.eq_ignore_ascii_case("high")
        || level != 41
        || !pix_fmt.eq_ignore_ascii_case("yuv420p")
        || actual_width != width as u64
        || actual_height != height as u64
    {
        bail!(
            "encoded video is not Blu-ray compliant (codec={codec:?}, profile={profile:?}, level={level}, pix_fmt={pix_fmt:?}, size={actual_width}x{actual_height}; expected h264/High/4.1/yuv420p/{width}x{height})"
        );
    }
    // Level 4.1 permits a maximum of 4 reference frames in the 1080p DPB.
    // Reject streams from drivers that ignored -dpb_size/-max_dec_frame_buffering
    // so the encoder fallback re-encodes them with x264.
    if width == 1920 && height == 1080 && refs.is_some_and(|refs| refs > 4) {
        bail!(
            "encoded 1080p stream exceeds the Level 4.1 DPB limit (refs={refs:?}, has_b_frames={has_b_frames:?}; maximum refs is 4)"
        );
    }
    Ok(())
}

/// Verify the raw H.264 output has the Blu-ray-compliant High profile,
/// Level 4.1, 8-bit 4:2:0 pixel format, expected dimensions, and a 1080p DPB
/// reference count within Level 4.1 limits.
pub fn validate_encoded_video(path: &Path, width: u32, height: u32) -> Result<()> {
    let mut cmd = Command::new(ffprobe());
    cmd.args([
        "-v",
        "error",
        "-f",
        "h264",
        "-select_streams",
        "v:0",
        "-show_entries",
        "stream=codec_name,profile,level,pix_fmt,width,height,refs,has_b_frames",
        "-of",
        "json",
    ])
    .arg(path);
    let out = run_capture(&mut cmd, "ffprobe encoded video")?;
    let value: serde_json::Value = serde_json::from_slice(&out)?;
    validate_encoded_metadata(&value, width, height)
}

/// Parse `ffmpeg -encoders` output into a set of encoder names.
pub fn parse_encoder_listing(text: &str) -> HashSet<String> {
    let mut names = HashSet::new();
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let Some(flags) = parts.next() else {
            continue;
        };
        let Some(name) = parts.next() else {
            continue;
        };
        if flags.len() == 6 && flags.starts_with('V') {
            names.insert(name.to_string());
        }
    }
    names
}

fn available_ffmpeg_encoders() -> HashSet<String> {
    let mut cmd = Command::new(ffmpeg());
    cmd.args(["-hide_banner", "-encoders"]);
    hide_console(&mut cmd);
    match cmd.output() {
        Ok(output) if output.status.success() => {
            parse_encoder_listing(&String::from_utf8_lossy(&output.stdout))
        }
        _ => HashSet::new(),
    }
}

fn find_vaapi_devices() -> Vec<PathBuf> {
    if let Some(path) = std::env::var_os("LASERLAB_VAAPI_DEVICE") {
        if !path.is_empty() {
            return vec![PathBuf::from(path)];
        }
    }
    #[cfg(target_os = "linux")]
    {
        let dir = Path::new("/dev/dri");
        let Ok(read_dir) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut nodes: Vec<PathBuf> = read_dir
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("renderD"))
            .map(|entry| entry.path())
            .collect();
        nodes.sort();
        return nodes;
    }
    #[cfg(not(target_os = "linux"))]
    {
        Vec::new()
    }
}

fn stop_requested(stop: Option<&AtomicBool>) -> bool {
    stop.is_some_and(|flag| flag.load(Ordering::Relaxed))
}

fn probe_success(mut cmd: Command, output: &Path, stop: Option<&AtomicBool>) -> bool {
    hide_console(&mut cmd);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let Ok(mut child) = cmd.spawn() else {
        return false;
    };
    let start = Instant::now();
    let status = loop {
        if stop_requested(stop) {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if start.elapsed() >= PROBE_TIMEOUT {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    status.is_some_and(|status| status.success())
        && std::fs::metadata(output)
            .map(|meta| meta.len() > 0)
            .unwrap_or(false)
}

fn probe_hardware_encoder(
    ffmpeg_path: &Path,
    hardware: HardwareEncoder,
    vaapi_device: Option<&Path>,
    stop: Option<&AtomicBool>,
) -> bool {
    let temp = match tempfile::tempdir() {
        Ok(dir) => dir,
        Err(_) => return false,
    };
    let output = temp.path().join("probe.h264");
    let mut cmd = Command::new(ffmpeg_path);
    cmd.args(["-hide_banner", "-nostdin", "-v", "error", "-y"]);
    if hardware == HardwareEncoder::Vaapi {
        let Some(device) = vaapi_device else {
            return false;
        };
        if let Ok(pre) = pre_input_args(EncoderBackend::Hardware(hardware), Some(device)) {
            cmd.args(pre);
        } else {
            return false;
        }
    } else if let Ok(pre) = pre_input_args(EncoderBackend::Hardware(hardware), None) {
        cmd.args(pre);
    }
    cmd.args(["-f", "lavfi", "-i", "color=c=black:s=256x144:r=24:d=0.5"]);
    match gpu_upload_filter(EncoderBackend::Hardware(hardware)) {
        Some(upload) => {
            cmd.args(["-vf", upload]);
        }
        None => {}
    }
    cmd.args(["-frames:v", "12", "-an"]);
    cmd.args(encoder_args(
        EncoderBackend::Hardware(hardware),
        OutputResolution::P1080,
        (24, 1),
        Some(2_000_000),
        true,
        &[],
    ));
    cmd.args(["-f", "h264"]).arg(&output);
    probe_success(cmd, &output, stop)
}

/// Probe all hardware H.264 encoders. Each probe runs a tiny real encode with
/// the same compliance flags as production and verifies non-empty output.
pub fn detect_hardware_support() -> HardwareSupport {
    detect_hardware_support_with_stop(None)
}

pub fn detect_hardware_support_with_stop(stop: Option<&AtomicBool>) -> HardwareSupport {
    if stop_requested(stop) {
        return HardwareSupport::none();
    }
    let listed = available_ffmpeg_encoders();
    if listed.is_empty() {
        return HardwareSupport::none();
    }
    let ffmpeg_path = ffmpeg();
    let nvenc = !stop_requested(stop)
        && listed.contains("h264_nvenc")
        && probe_hardware_encoder(&ffmpeg_path, HardwareEncoder::Nvenc, None, stop);
    let qsv = !stop_requested(stop)
        && listed.contains("h264_qsv")
        && probe_hardware_encoder(&ffmpeg_path, HardwareEncoder::Qsv, None, stop);
    let vaapi_device = if !stop_requested(stop) && listed.contains("h264_vaapi") {
        find_vaapi_devices().into_iter().find(|device| {
            probe_hardware_encoder(&ffmpeg_path, HardwareEncoder::Vaapi, Some(device), stop)
        })
    } else {
        None
    };
    HardwareSupport {
        nvenc,
        qsv,
        vaapi: vaapi_device.is_some(),
        vaapi_device,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::AudioStreamInfo;

    fn source_info(width: u32, height: u32, pix_fmt: &str) -> MediaInfo {
        MediaInfo {
            duration: 12.0,
            width,
            height,
            fps: Some((24000, 1001)),
            avg_frame_rate: Some((24000, 1001)),
            sample_aspect_ratio: Some("1:1".to_string()),
            field_order: Some("progressive".to_string()),
            has_audio: false,
            audio_streams: Vec::<AudioStreamInfo>::new(),
            chapters: Vec::new(),
            subtitle_streams: Vec::new(),
            pix_fmt: pix_fmt.to_string(),
            color_range: Some("tv".to_string()),
            color_primaries: Some("bt709".to_string()),
            color_transfer: Some("bt709".to_string()),
            color_space: Some("bt709".to_string()),
            bits_per_raw_sample: None,
        }
    }

    fn support_with(encoders: &[HardwareEncoder]) -> HardwareSupport {
        let mut support = HardwareSupport::none();
        for &encoder in encoders {
            match encoder {
                HardwareEncoder::Nvenc => support.nvenc = true,
                HardwareEncoder::Qsv => support.qsv = true,
                HardwareEncoder::Vaapi => {
                    support.vaapi = true;
                    support.vaapi_device = Some(PathBuf::from("/dev/dri/renderD128"));
                }
            }
        }
        support
    }

    fn arg_value<'a>(args: &'a [String], key: &str) -> Vec<&'a str> {
        args.windows(2)
            .filter(|pair| pair[0] == key)
            .map(|pair| pair[1].as_str())
            .collect()
    }

    #[test]
    fn exact_1080p_yuv420p_source_bypasses_cpu_filters() {
        let info = source_info(1920, 1080, "yuv420p");
        assert_eq!(
            plan_filter(&info, OutputResolution::P1080, (24000, 1001), false),
            FilterPlan::Bypass
        );
        let filter = filter_command(
            FilterPlan::Bypass,
            color_conversion(&info),
            OutputResolution::P1080,
            (24000, 1001),
            EncoderBackend::X264,
        );
        assert!(filter.args.is_empty());
        assert_eq!(filter.map, "0:v:0");
        let plan = MovieVideoPlan {
            source_info: &info,
            target: OutputResolution::P1080,
            fps: (24000, 1001),
            duration: 12.0,
            chapters: &[0.0, 5.0],
            video_bitrate: Some(20_000_000),
            fast: false,
            backend: EncoderBackend::X264,
            vaapi_device: None,
            source_override: false,
            out: Path::new("/tmp/out.264"),
        };
        let args = movie_video_args(&plan).unwrap();
        assert!(!args.iter().any(|arg| arg.contains("scale=")));
        assert!(!args.iter().any(|arg| arg.contains("pad=")));
        assert!(!args.iter().any(|arg| arg == "-filter_complex"));
        assert!(!args.iter().any(|arg| arg == "-vf"));
        assert!(
            args.windows(2)
                .any(|pair| pair[0] == "-map" && pair[1] == "0:v:0")
        );
    }

    #[test]
    fn filter_bypass_requires_exact_size_sar_cadence_and_progressive_order() {
        let target = OutputResolution::P1080;
        let fps = (24000, 1001);
        let exact_ok = source_info(1920, 1080, "yuv420p");
        assert_eq!(
            plan_filter(&exact_ok, target, fps, false),
            FilterPlan::Bypass
        );

        let mut wrong_size = source_info(1920, 1078, "yuv420p");
        assert_eq!(
            plan_filter(&wrong_size, target, fps, false),
            FilterPlan::Full
        );
        wrong_size.width = 1920;
        wrong_size.height = 1080;
        assert_eq!(
            plan_filter(&wrong_size, target, fps, true),
            FilterPlan::Full
        );

        let mut wrong_fps = source_info(1920, 1080, "yuv420p");
        wrong_fps.fps = Some((25, 1));
        wrong_fps.avg_frame_rate = Some((25, 1));
        assert_eq!(
            plan_filter(&wrong_fps, target, fps, false),
            FilterPlan::Full
        );

        let mut wrong_avg = source_info(1920, 1080, "yuv420p");
        wrong_avg.avg_frame_rate = Some((30000, 1001));
        assert_eq!(
            plan_filter(&wrong_avg, target, fps, false),
            FilterPlan::Full
        );

        let mut missing_avg = source_info(1920, 1080, "yuv420p");
        missing_avg.avg_frame_rate = None;
        assert_eq!(
            plan_filter(&missing_avg, target, fps, false),
            FilterPlan::Full,
            "missing avg_frame_rate must not bypass the fps filter"
        );

        let mut missing_r = source_info(1920, 1080, "yuv420p");
        missing_r.fps = None;
        assert_eq!(
            plan_filter(&missing_r, target, fps, false),
            FilterPlan::Full,
            "missing r_frame_rate must not guess 23.976 or bypass filters"
        );

        let mut non_square = source_info(1920, 1080, "yuv420p");
        non_square.sample_aspect_ratio = Some("4:3".to_string());
        assert_eq!(
            plan_filter(&non_square, target, fps, false),
            FilterPlan::Full
        );
        non_square.sample_aspect_ratio = None;
        assert_eq!(
            plan_filter(&non_square, target, fps, false),
            FilterPlan::Full
        );

        let mut interlaced = source_info(1920, 1080, "yuv420p");
        interlaced.field_order = Some("tt".to_string());
        assert_eq!(
            plan_filter(&interlaced, target, fps, false),
            FilterPlan::Full
        );
        interlaced.field_order = None;
        assert_eq!(
            plan_filter(&interlaced, target, fps, false),
            FilterPlan::Full
        );

        let mut ten_bit_sdr = source_info(1920, 1080, "yuv420p10le");
        assert_eq!(
            plan_filter(&ten_bit_sdr, target, fps, false),
            FilterPlan::FormatOnly
        );
        let filter = filter_command(
            FilterPlan::FormatOnly,
            color_conversion(&ten_bit_sdr),
            target,
            fps,
            EncoderBackend::X264,
        );
        let filter_text = filter.args.join(" ");
        assert!(filter_text.contains("scale=iw:ih:in_range=tv:out_range=tv"));
        assert!(filter_text.contains("format=yuv420p"));
        assert!(!filter_text.contains("pad="));
        assert_eq!(filter.map, "0:v:0");

        ten_bit_sdr.pix_fmt = "yuv422p10le".to_string();
        assert_eq!(
            plan_filter(&ten_bit_sdr, target, fps, false),
            FilterPlan::Full
        );

        let exact_720 = source_info(1280, 720, "yuv420p");
        assert_eq!(
            plan_filter(&exact_720, OutputResolution::P720, fps, false),
            FilterPlan::Full
        );
        assert_eq!(
            plan_filter(&exact_ok, OutputResolution::P720, fps, false),
            FilterPlan::Full
        );
    }

    #[test]
    fn hardware_encoder_args_enforce_bluray_rate_gop_and_idr_flags() {
        let bitrate = Some(20_000_000);
        let chapters = [0.0, 4.0, 9.0];

        for (fps, expected_gop) in [
            ((24000, 1001), "24"),
            ((24, 1), "24"),
            ((30000, 1001), "30"),
            ((60000, 1001), "60"),
        ] {
            for hardware in HardwareEncoder::ALL {
                let backend = EncoderBackend::Hardware(hardware);
                let args = encoder_args(
                    backend,
                    OutputResolution::P1080,
                    fps,
                    bitrate,
                    false,
                    &chapters,
                );
                assert_eq!(arg_value(&args, "-c:v"), vec![hardware.ffmpeg_name()]);
                assert_eq!(arg_value(&args, "-g"), vec![expected_gop]);
                assert_eq!(arg_value(&args, "-profile:v"), vec!["high"]);
                assert_eq!(arg_value(&args, "-level:v"), vec!["4.1"]);
                assert_eq!(arg_value(&args, "-b:v"), vec!["20000k"]);
                assert_eq!(arg_value(&args, "-maxrate"), vec!["20000k"]);
                assert_eq!(arg_value(&args, "-bufsize"), vec!["30000k"]);
                assert_eq!(arg_value(&args, "-forced-idr"), vec!["1"]);
                assert_eq!(arg_value(&args, "-bf"), vec!["2"]);
                assert_eq!(arg_value(&args, "-color_range"), vec!["tv"]);
                assert_eq!(arg_value(&args, "-color_primaries"), vec!["bt709"]);
                assert_eq!(arg_value(&args, "-color_trc"), vec!["bt709"]);
                assert_eq!(arg_value(&args, "-colorspace"), vec!["bt709"]);
                assert!(
                    arg_value(&args, "-force_key_frames")
                        .first()
                        .is_some_and(|v| v == &"4.000000,9.000000")
                );
                match hardware {
                    HardwareEncoder::Nvenc => {
                        assert_eq!(arg_value(&args, "-no-scenecut"), vec!["1"]);
                        assert_eq!(arg_value(&args, "-strict_gop"), vec!["1"]);
                        assert_eq!(arg_value(&args, "-bluray-compat"), vec!["1"]);
                        assert_eq!(arg_value(&args, "-aud"), vec!["1"]);
                        assert_eq!(arg_value(&args, "-pix_fmt"), vec!["yuv420p"]);
                        assert_eq!(arg_value(&args, "-dpb_size"), vec!["4"]);
                        assert_eq!(arg_value(&args, "-b_ref_mode"), vec!["disabled"]);
                    }
                    HardwareEncoder::Qsv => {
                        assert_eq!(arg_value(&args, "-forced_idr"), vec!["1"]);
                        assert_eq!(arg_value(&args, "-idr_interval"), vec!["0"]);
                        assert_eq!(arg_value(&args, "-aud"), vec!["1"]);
                        assert_eq!(arg_value(&args, "-max_dec_frame_buffering"), vec!["4"]);
                        assert_eq!(arg_value(&args, "-refs"), vec!["2"]);
                    }
                    HardwareEncoder::Vaapi => {
                        assert_eq!(arg_value(&args, "-idr_interval"), vec!["0"]);
                        assert_eq!(arg_value(&args, "-flags"), vec!["+cgop"]);
                        assert_eq!(arg_value(&args, "-aud"), vec!["1"]);
                        assert_eq!(arg_value(&args, "-rc_mode"), vec!["VBR"]);
                        assert_eq!(arg_value(&args, "-b_depth"), vec!["1"]);
                    }
                }
            }
        }
    }

    #[test]
    fn hardware_bitrate_and_maxrate_are_capped_below_40mbps() {
        for hardware in HardwareEncoder::ALL {
            let args = encoder_args(
                EncoderBackend::Hardware(hardware),
                OutputResolution::P1080,
                (24000, 1001),
                Some(60_000_000),
                false,
                &[],
            );
            let maxrate = arg_value(&args, "-maxrate")[0]
                .trim_end_matches('k')
                .parse::<u64>()
                .unwrap();
            let bitrate = arg_value(&args, "-b:v")[0]
                .trim_end_matches('k')
                .parse::<u64>()
                .unwrap();
            assert!(maxrate < 40_000);
            assert!(bitrate < 40_000);
            assert_eq!(maxrate, 35_000);
            assert_eq!(bitrate, 35_000);
            assert_eq!(arg_value(&args, "-bufsize"), vec!["30000k"]);
        }
    }

    #[test]
    fn gpu_filter_plans_keep_only_required_upload_when_bypassing_scale_pad() {
        for hardware in [HardwareEncoder::Vaapi, HardwareEncoder::Qsv] {
            let filter = filter_command(
                FilterPlan::Bypass,
                ColorConversion::default(),
                OutputResolution::P1080,
                (24000, 1001),
                EncoderBackend::Hardware(hardware),
            );
            let filter_text = filter.args.join(" ");
            assert!(!filter_text.contains("scale="));
            assert!(!filter_text.contains("pad="));
            assert!(filter_text.contains("format=nv12,hwupload"));
            assert_eq!(filter.map, "0:v:0");
            let full = filter_command(
                FilterPlan::Full,
                ColorConversion::default(),
                OutputResolution::P1080,
                (24000, 1001),
                EncoderBackend::Hardware(hardware),
            );
            let full_text = full.args.join(" ");
            assert!(full_text.contains("scale=1920:1080"));
            assert!(full_text.contains("pad=1920:1080"));
            assert!(full_text.contains("format=nv12,hwupload"));
        }
        let vaapi = pre_input_args(
            EncoderBackend::Hardware(HardwareEncoder::Vaapi),
            Some(Path::new("/dev/dri/renderD128")),
        )
        .unwrap();
        assert_eq!(vaapi, vec!["-vaapi_device", "/dev/dri/renderD128"]);
        let qsv = pre_input_args(EncoderBackend::Hardware(HardwareEncoder::Qsv), None).unwrap();
        assert!(qsv.contains(&"-init_hw_device".to_string()));
        assert!(pre_input_args(EncoderBackend::Hardware(HardwareEncoder::Vaapi), None).is_err());
    }

    #[test]
    fn auto_and_explicit_resolution_fall_back_to_x264_when_unavailable() {
        let none = HardwareSupport::none();
        let auto_none = resolve_encoder(VideoEncoderMode::Auto, &none);
        assert_eq!(auto_none.backend, EncoderBackend::X264);
        assert!(
            auto_none
                .fallback_reason
                .as_deref()
                .is_some_and(|r| r.contains("x264"))
        );

        let nvenc = support_with(&[HardwareEncoder::Nvenc]);
        let auto_nvenc = resolve_encoder(VideoEncoderMode::Auto, &nvenc);
        assert_eq!(
            auto_nvenc.backend,
            EncoderBackend::Hardware(HardwareEncoder::Nvenc)
        );
        assert!(auto_nvenc.is_hardware());

        let vaapi = support_with(&[HardwareEncoder::Vaapi]);
        let chosen = resolve_encoder(VideoEncoderMode::Vaapi, &vaapi);
        assert_eq!(
            chosen.backend,
            EncoderBackend::Hardware(HardwareEncoder::Vaapi)
        );
        assert_eq!(
            chosen.vaapi_device.as_deref(),
            Some(Path::new("/dev/dri/renderD128"))
        );

        let missing_qsv = resolve_encoder(VideoEncoderMode::Qsv, &nvenc);
        assert_eq!(missing_qsv.backend, EncoderBackend::X264);
        assert!(
            missing_qsv
                .fallback_reason
                .as_deref()
                .is_some_and(|r| r.contains("Intel QSV"))
        );

        let x264 = resolve_encoder(VideoEncoderMode::X264, &vaapi);
        assert_eq!(x264.backend, EncoderBackend::X264);
        assert!(x264.fallback_reason.is_none());
    }

    #[test]
    fn hardware_runtime_failure_falls_back_to_x264_but_cancellation_does_not() {
        let reporter = Reporter::quiet();
        let resolved = ResolvedEncoder {
            requested: VideoEncoderMode::Nvenc,
            backend: EncoderBackend::Hardware(HardwareEncoder::Nvenc),
            vaapi_device: None,
            fallback_reason: None,
        };
        let mut calls = Vec::new();
        let outcome = encode_with_fallback(&resolved, &reporter, |backend, _device| {
            calls.push(backend);
            if backend.is_hardware() {
                bail!("simulated NVENC init failure");
            }
            Ok(())
        })
        .unwrap();
        assert_eq!(
            calls,
            vec![
                EncoderBackend::Hardware(HardwareEncoder::Nvenc),
                EncoderBackend::X264
            ]
        );
        assert_eq!(outcome.backend, EncoderBackend::X264);
        assert!(
            outcome
                .fallback_reason
                .as_deref()
                .is_some_and(|r| r.contains("falling back to x264"))
        );

        let cancelled = Reporter::channel(
            std::sync::mpsc::channel().0,
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)),
        );
        let mut calls = Vec::new();
        let err = encode_with_fallback(&resolved, &cancelled, |backend, _device| {
            calls.push(backend);
            bail!("build cancelled");
        })
        .unwrap_err();
        assert!(format!("{err:#}").contains("cancelled"));
        assert_eq!(
            calls,
            vec![EncoderBackend::Hardware(HardwareEncoder::Nvenc)]
        );
    }

    #[test]
    fn ffmpeg_encoder_listing_parser_finds_hardware_encoders() {
        let listing = r#"
Encoders:
 V....D libx264              libx264 H.264 / AVC / MPEG-4 AVC / MPEG-4 part 10
 V....D h264_nvenc           NVIDIA NVENC H.264 encoder
 V..... h264_qsv             H.264 / AVC / MPEG-4 AVC / MPEG-4 part 10 (Intel Quick Sync Video)
 V....D h264_vaapi           H.264/AVC (VAAPI)
 A....D aac                  AAC (Advanced Audio Coding)
"#;
        let parsed = parse_encoder_listing(listing);
        assert!(parsed.contains("libx264"));
        assert!(parsed.contains("h264_nvenc"));
        assert!(parsed.contains("h264_qsv"));
        assert!(parsed.contains("h264_vaapi"));
        assert!(!parsed.contains("aac"));
    }

    #[test]
    fn full_range_yuv420p10le_normalizes_to_tv_bt709() {
        let mut info = source_info(1920, 1080, "yuv420p10le");
        info.color_range = Some("pc".to_string());
        assert_eq!(
            color_conversion(&info),
            ColorConversion {
                convert: true,
                input_full_range: true
            }
        );
        assert_eq!(
            plan_filter(&info, OutputResolution::P1080, (24000, 1001), false),
            FilterPlan::FormatOnly
        );
        let filter = filter_command(
            FilterPlan::FormatOnly,
            color_conversion(&info),
            OutputResolution::P1080,
            (24000, 1001),
            EncoderBackend::X264,
        );
        let filter_text = filter.args.join(" ");
        assert!(filter_text.contains("in_range=full:out_range=tv"));
        assert!(filter_text.contains("out_color_matrix=bt709"));
        assert!(filter_text.contains("format=yuv420p"));
        assert!(filter_text.contains("setparams=range=tv:color_primaries=bt709"));
        assert!(!filter_text.contains("pad="));

        let vaapi = filter_command(
            FilterPlan::FormatOnly,
            color_conversion(&info),
            OutputResolution::P1080,
            (24000, 1001),
            EncoderBackend::Hardware(HardwareEncoder::Vaapi),
        );
        let vaapi_text = vaapi.args.join(" ");
        assert!(vaapi_text.contains("in_range=full:out_range=tv"));
        assert!(vaapi_text.contains("format=nv12"));
        assert!(vaapi_text.contains("hwupload"));

        let plan = MovieVideoPlan {
            source_info: &info,
            target: OutputResolution::P1080,
            fps: (24000, 1001),
            duration: 12.0,
            chapters: &[],
            video_bitrate: Some(20_000_000),
            fast: false,
            backend: EncoderBackend::X264,
            vaapi_device: None,
            source_override: false,
            out: Path::new("/tmp/out.264"),
        };
        let args = movie_video_args(&plan).unwrap();
        assert_eq!(arg_value(&args, "-color_range"), vec!["tv"]);
        assert!(
            args.iter()
                .any(|arg| arg.contains("in_range=full:out_range=tv"))
        );

        // Full-range 8-bit sources also need conversion rather than relabeling.
        let mut full_8bit = source_info(1920, 1080, "yuv420p");
        full_8bit.color_range = Some("jpeg".to_string());
        assert_eq!(
            plan_filter(&full_8bit, OutputResolution::P1080, (24000, 1001), false),
            FilterPlan::FormatOnly
        );
    }

    #[test]
    fn encoded_metadata_rejects_1080p_refs_above_four() {
        let stream = |refs: u64| {
            serde_json::json!({
                "streams": [{
                    "codec_name": "h264",
                    "profile": "High",
                    "level": 41,
                    "pix_fmt": "yuv420p",
                    "width": 1920,
                    "height": 1080,
                    "refs": refs,
                    "has_b_frames": 2
                }]
            })
        };
        assert!(validate_encoded_metadata(&stream(4), 1920, 1080).is_ok());
        let err = validate_encoded_metadata(&stream(5), 1920, 1080).unwrap_err();
        assert!(
            format!("{err:#}").contains("DPB limit"),
            "unexpected error: {err:#}"
        );

        // The 4-reference limit is the 1080p Level 4.1 DPB guard; 720p uses
        // the same metadata shape without this 1080p-specific rejection.
        let mut ok_720 = stream(5);
        ok_720["streams"][0]["width"] = serde_json::json!(1280);
        ok_720["streams"][0]["height"] = serde_json::json!(720);
        assert!(validate_encoded_metadata(&ok_720, 1280, 720).is_ok());
    }

    #[test]
    fn hardware_cadence_gate_allows_only_valid_gpu_cadences() {
        assert!(hardware_cadence_supported(
            OutputResolution::P1080,
            (24000, 1001)
        ));
        assert!(hardware_cadence_supported(OutputResolution::P1080, (24, 1)));
        assert!(!hardware_cadence_supported(
            OutputResolution::P1080,
            (25, 1)
        ));
        assert!(!hardware_cadence_supported(
            OutputResolution::P1080,
            (30000, 1001)
        ));
        assert!(hardware_cadence_supported(OutputResolution::P720, (50, 1)));
        assert!(hardware_cadence_supported(
            OutputResolution::P720,
            (60000, 1001)
        ));
        for fps in [(24000, 1001), (24, 1), (25, 1), (30000, 1001)] {
            assert!(
                !hardware_cadence_supported(OutputResolution::P720, fps),
                "unexpected GPU eligibility for 720p {fps:?}"
            );
        }
    }

    #[test]
    fn preflight_uses_cached_hardware_support_without_probing() {
        let support = support_with(&[HardwareEncoder::Nvenc]);
        let reporter = Reporter::quiet();
        let resolved =
            preflight_encoder_with_support(VideoEncoderMode::Auto, &reporter, Some(&support));
        assert_eq!(
            resolved.backend,
            EncoderBackend::Hardware(HardwareEncoder::Nvenc)
        );
        let resolved_qsv =
            preflight_encoder_with_support(VideoEncoderMode::Qsv, &reporter, Some(&support));
        assert_eq!(resolved_qsv.backend, EncoderBackend::X264);
        assert!(resolved_qsv.fallback_reason.is_some());
    }

    #[test]
    fn fast_x264_preset_preserves_high_profile_and_level() {
        let fast = encoder_args(
            EncoderBackend::X264,
            OutputResolution::P1080,
            (24000, 1001),
            Some(8_000_000),
            true,
            &[],
        );
        assert_eq!(arg_value(&fast, "-preset"), vec!["veryfast"]);
        assert_eq!(arg_value(&fast, "-profile:v"), vec!["high"]);
        assert_eq!(arg_value(&fast, "-level:v"), vec!["4.1"]);
        assert!(!fast.iter().any(|arg| arg == "ultrafast"));
        let normal = encoder_args(
            EncoderBackend::X264,
            OutputResolution::P1080,
            (24000, 1001),
            Some(8_000_000),
            false,
            &[],
        );
        assert_eq!(arg_value(&normal, "-preset"), vec!["medium"]);
    }
}
