use anyhow::{Context, Result, bail};
use fontdue::Font;
use fontdue::layout::{
    CoordinateSystem, HorizontalAlign, Layout, LayoutSettings, TextStyle, VerticalAlign,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

const BODY_FONT: &[u8] = include_bytes!("../assets/DejaVuSans.ttf");

pub const DEFAULT_SUBTITLE_FONT_SIZE: u32 = 52;
pub const DEFAULT_SUBTITLE_OUTLINE: u32 = 3;
pub const DEFAULT_SUBTITLE_MARGIN: u32 = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SubtitlePosition {
    #[default]
    Bottom,
    Top,
    #[serde(alias = "center")]
    Middle,
}

impl SubtitlePosition {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bottom => "bottom",
            Self::Top => "top",
            Self::Middle => "middle",
        }
    }
}

/// Styling used when converting SRT text subtitles into PGS bitmaps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PgsStyle {
    /// Font size in 1080p logical pixels.
    pub font_size: u32,
    pub position: SubtitlePosition,
    /// Outline thickness in 1080p logical pixels.
    pub outline: u32,
    /// Safe-area margin from the bottom/top in 1080p logical pixels.
    pub margin: u32,
    pub text_color: [u8; 3],
    pub outline_color: [u8; 3],
}

impl Default for PgsStyle {
    fn default() -> Self {
        Self {
            font_size: DEFAULT_SUBTITLE_FONT_SIZE,
            position: SubtitlePosition::Bottom,
            outline: DEFAULT_SUBTITLE_OUTLINE,
            margin: DEFAULT_SUBTITLE_MARGIN,
            text_color: [255, 255, 255],
            outline_color: [0, 0, 0],
        }
    }
}

impl PgsStyle {
    pub fn validate(&self) -> Result<()> {
        if !(20..=120).contains(&self.font_size) {
            bail!("subtitle font_size must be between 20 and 120");
        }
        if self.outline > 10 {
            bail!("subtitle outline must be between 0 and 10");
        }
        if self.margin > 400 {
            bail!("subtitle margin must be between 0 and 400");
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SrtCue {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

pub fn format_timestamp(seconds: f64) -> String {
    let total_ms = (seconds.max(0.0) * 1000.0).round() as u64;
    let ms = total_ms % 1000;
    let total_s = total_ms / 1000;
    let h = total_s / 3600;
    let m = (total_s % 3600) / 60;
    let s = total_s % 60;
    format!("{h}:{m:02}:{s:02}.{ms:03}")
}

fn parse_srt_time(token: &str) -> Result<f64> {
    let token = token.trim();
    if token.is_empty() {
        bail!("missing timestamp");
    }
    let (hms, ms_part) = match token.rsplit_once(|c| c == ',' || c == '.') {
        Some((hms, ms)) => (hms, Some(ms)),
        None => (token, None),
    };
    let parts: Vec<&str> = hms.split(':').collect();
    let (hours, minutes, seconds) = match parts.as_slice() {
        [h, m, s] => (h.parse::<u64>()?, m.parse::<u64>()?, s.parse::<u64>()?),
        [m, s] => (0, m.parse::<u64>()?, s.parse::<u64>()?),
        _ => bail!("invalid timestamp {token:?}"),
    };
    if minutes >= 60 || seconds >= 60 {
        bail!("invalid timestamp {token:?}");
    }
    let millis = match ms_part {
        None => 0,
        Some(ms) => {
            if ms.is_empty() || !ms.bytes().all(|b| b.is_ascii_digit()) || ms.len() > 3 {
                bail!("invalid milliseconds in timestamp {token:?}");
            }
            let value = ms.parse::<u64>()?;
            match ms.len() {
                1 => value * 100,
                2 => value * 10,
                _ => value,
            }
        }
    };
    if millis >= 1000 {
        bail!("invalid milliseconds in timestamp {token:?}");
    }
    Ok((hours * 3600 + minutes * 60 + seconds) as f64 + millis as f64 / 1000.0)
}

fn decode_entities(text: &str) -> String {
    let mut out = text
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ");
    if out.contains("&#") {
        let mut decoded = String::with_capacity(out.len());
        let mut rest = out.as_str();
        while let Some(pos) = rest.find("&#") {
            decoded.push_str(&rest[..pos]);
            let after = &rest[pos + 2..];
            let digits_end = after
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(after.len());
            if digits_end > 0 && after[digits_end..].starts_with(';') {
                if let Ok(code) = after[..digits_end].parse::<u32>() {
                    if let Some(ch) = char::from_u32(code) {
                        decoded.push(ch);
                        rest = &after[digits_end + 1..];
                        continue;
                    }
                }
            }
            decoded.push_str("&#");
            rest = after;
        }
        decoded.push_str(rest);
        out = decoded;
    }
    out
}

fn clean_srt_line(line: &str) -> String {
    let mut out = String::new();
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '{' {
            while let Some(c) = chars.next() {
                if c == '}' {
                    break;
                }
            }
            continue;
        }
        if ch == '<' {
            let mut tag = String::new();
            let mut closed = false;
            while let Some(c) = chars.next() {
                if c == '>' {
                    closed = true;
                    break;
                }
                tag.push(c);
            }
            if closed {
                let name = tag
                    .trim()
                    .trim_start_matches('/')
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if name == "br" {
                    out.push('\n');
                }
            }
            continue;
        }
        out.push(ch);
    }
    decode_entities(&out)
        .lines()
        .map(str::trim)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

/// Parse a SubRip (`.srt`) file into timed cues.
pub fn parse_srt_file(path: &Path) -> Result<Vec<SrtCue>> {
    let bytes = std::fs::read(path)
        .with_context(|| format!("could not read SRT subtitle {}", path.display()))?;
    let text = String::from_utf8(bytes)
        .with_context(|| format!("SRT subtitle {} is not valid UTF-8 text", path.display()))?;
    parse_srt(&text).with_context(|| format!("could not parse SRT subtitle {}", path.display()))
}

pub fn parse_srt(input: &str) -> Result<Vec<SrtCue>> {
    let normalized = input.replace("\r\n", "\n").replace('\r', "\n");
    let normalized = normalized.strip_prefix('\u{feff}').unwrap_or(&normalized);
    let mut blocks: Vec<Vec<&str>> = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    for line in normalized.lines() {
        if line.trim().is_empty() {
            if !current.is_empty() {
                blocks.push(std::mem::take(&mut current));
            }
        } else {
            current.push(line.trim_end());
        }
    }
    if !current.is_empty() {
        blocks.push(current);
    }

    let mut cues = Vec::new();
    for (block_index, lines) in blocks.iter().enumerate() {
        let (timing, text_start) = if lines.first().is_some_and(|l| l.contains("-->")) {
            (lines[0], 1)
        } else if lines.len() >= 2 && lines[1].contains("-->") {
            (lines[1], 2)
        } else {
            bail!(
                "SRT block {} has no timing line (expected 'HH:MM:SS,mmm --> HH:MM:SS,mmm')",
                block_index + 1
            );
        };
        let (start_text, rest) = timing
            .split_once("-->")
            .ok_or_else(|| anyhow::anyhow!("invalid SRT timing line {timing:?}"))?;
        let start = parse_srt_time(start_text)
            .with_context(|| format!("invalid SRT start time in block {}", block_index + 1))?;
        let end_token = rest.split_whitespace().next().unwrap_or("");
        let end = parse_srt_time(end_token)
            .with_context(|| format!("invalid SRT end time in block {}", block_index + 1))?;
        if !start.is_finite() || !end.is_finite() {
            bail!("SRT block {} has a non-finite timestamp", block_index + 1);
        }
        if end <= start + 1e-6 {
            bail!(
                "SRT cue ending at {} does not end after its start at {}",
                format_timestamp(end),
                format_timestamp(start)
            );
        }
        let text = lines[text_start..]
            .iter()
            .map(|line| clean_srt_line(line))
            .filter(|line| !line.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        if text.trim().is_empty() {
            continue;
        }
        cues.push(SrtCue { start, end, text });
    }
    if cues.is_empty() {
        bail!("SRT file has no subtitle cues");
    }
    cues.sort_by(|a, b| {
        a.start
            .partial_cmp(&b.start)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    for pair in cues.windows(2) {
        if pair[1].start + 1e-6 < pair[0].end {
            bail!(
                "SRT cues at {} and {} overlap; trim or split them so only one cue is shown at a time",
                format_timestamp(pair[0].start),
                format_timestamp(pair[1].start)
            );
        }
    }
    Ok(cues)
}

/// Check parsed cues against the title duration, if known.
pub fn validate_cues(cues: &[SrtCue], duration: Option<f64>) -> Result<()> {
    if cues.is_empty() {
        bail!("SRT file has no subtitle cues");
    }
    let Some(duration) = duration.filter(|d| d.is_finite() && *d > 0.0) else {
        return Ok(());
    };
    for (index, cue) in cues.iter().enumerate() {
        let number = index + 1;
        if !cue.start.is_finite() || !cue.end.is_finite() {
            bail!("SRT cue {number} has a non-finite timestamp");
        }
        if cue.end <= cue.start {
            bail!("SRT cue {number} ends before it starts");
        }
        if cue.start >= duration {
            bail!(
                "SRT cue {number} starts at {} after the title ends ({})",
                format_timestamp(cue.start),
                format_timestamp(duration)
            );
        }
        if cue.end > duration + 1e-6 {
            bail!(
                "SRT cue {number} ends at {} after the title ends ({})",
                format_timestamp(cue.end),
                format_timestamp(duration)
            );
        }
    }
    Ok(())
}

pub fn fps_to_pcs_frame_rate(fps: (u32, u32)) -> u8 {
    match fps {
        (24000, 1001) => 0x10,
        (24, 1) => 0x20,
        (25, 1) => 0x30,
        (30000, 1001) => 0x40,
        _ => 0x10,
    }
}

fn seconds_to_ticks(seconds: f64) -> Result<u32> {
    if !seconds.is_finite() || seconds < 0.0 {
        bail!("invalid subtitle timestamp {seconds}");
    }
    let ticks = (seconds * 90_000.0).round();
    if ticks > u32::MAX as f64 {
        bail!("subtitle timestamp {seconds:.3}s exceeds the PGS 32-bit PTS range");
    }
    Ok(ticks as u32)
}

fn text_width(font: &Font, text: &str, size: f32) -> f32 {
    text.chars()
        .map(|ch| font.metrics(ch, size).advance_width.ceil())
        .sum()
}

fn split_long_word(font: &Font, word: &str, max_width: f32, size: f32) -> (Vec<String>, String) {
    let mut lines = Vec::new();
    let mut current = String::new();
    for ch in word.chars() {
        let mut candidate = current.clone();
        candidate.push(ch);
        if !current.is_empty() && text_width(font, &candidate, size) > max_width {
            lines.push(std::mem::take(&mut current));
        }
        current.push(ch);
    }
    (lines, current)
}

fn wrap_text(font: &Font, text: &str, max_width: f32, size: f32) -> Vec<String> {
    let max_width = max_width.max(1.0);
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let words: Vec<&str> = paragraph.split_whitespace().collect();
        if words.is_empty() {
            continue;
        }
        let mut current = String::new();
        for word in words {
            if current.is_empty() {
                if text_width(font, word, size) <= max_width {
                    current = word.to_string();
                } else {
                    let (chunks, tail) = split_long_word(font, word, max_width, size);
                    lines.extend(chunks);
                    current = tail;
                }
            } else {
                let candidate = format!("{current} {word}");
                if text_width(font, &candidate, size) <= max_width {
                    current = candidate;
                } else {
                    lines.push(std::mem::take(&mut current));
                    if text_width(font, word, size) <= max_width {
                        current = word.to_string();
                    } else {
                        let (chunks, tail) = split_long_word(font, word, max_width, size);
                        lines.extend(chunks);
                        current = tail;
                    }
                }
            }
        }
        if !current.is_empty() {
            lines.push(current);
        }
    }
    lines
}

#[derive(Debug, Clone)]
struct RenderedCue {
    x: u16,
    y: u16,
    width: u16,
    height: u16,
    rle: Vec<u8>,
    /// `(Y, Cr, Cb, alpha)` for palette IDs 1..; ID 0 is transparent.
    palette: Vec<(u8, u8, u8, u8)>,
    window: Window,
}

#[derive(Debug, Clone, Copy)]
struct Window {
    x: u16,
    y: u16,
    width: u16,
    height: u16,
}

fn rgb_to_ycbcr_bt709(rgb: [u8; 3]) -> (u8, u8, u8) {
    let r = rgb[0] as f32 / 255.0;
    let g = rgb[1] as f32 / 255.0;
    let b = rgb[2] as f32 / 255.0;
    let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let y = 16.0 + 219.0 * luma;
    let cb = 128.0 + 224.0 * ((b - luma) / 1.8556);
    let cr = 128.0 + 224.0 * ((r - luma) / 1.5748);
    (
        y.round().clamp(16.0, 235.0) as u8,
        cr.round().clamp(16.0, 240.0) as u8,
        cb.round().clamp(16.0, 240.0) as u8,
    )
}

fn render_cue(
    cue: &SrtCue,
    width: u16,
    height: u16,
    style: &PgsStyle,
    font: &Font,
) -> Result<RenderedCue> {
    let scale = height as f32 / 1080.0;
    let font_px = (style.font_size as f32 * scale).max(8.0);
    let outline_px = if style.outline == 0 {
        0
    } else {
        ((style.outline as f32 * scale).round() as i32).max(1)
    };
    let margin_px = (style.margin as f32 * scale).round() as i32;
    let pad = outline_px + 4;
    let horizontal_margin = (width as f32 * 0.05).round() as i32;
    let max_line_width =
        (width as i32 - 2 * horizontal_margin - 2 * pad).max((font_px as i32).max(16));

    let lines = wrap_text(font, &cue.text, max_line_width as f32, font_px);
    if lines.is_empty() {
        bail!("cue text is empty");
    }
    let line_height = font
        .horizontal_line_metrics(font_px)
        .map(|metrics| metrics.new_line_size)
        .unwrap_or(font_px * 1.18);
    let widest = lines
        .iter()
        .map(|line| text_width(font, line, font_px))
        .fold(0.0f32, f32::max);
    let block_width = (widest.ceil() as u32 + 2 * pad as u32).max(1);
    let block_height = (lines.len() as f32 * line_height).ceil() as u32 + 2 * pad as u32;
    if block_width > width as u32 || block_height > height as u32 {
        bail!("subtitle text is too large for the video frame");
    }
    let block_w = block_width as usize;
    let block_h = block_height as usize;
    let mut fill = vec![0u8; block_w * block_h];

    for (line_index, line) in lines.iter().enumerate() {
        if line.is_empty() {
            continue;
        }
        let mut layout = Layout::new(CoordinateSystem::PositiveYDown);
        layout.reset(&LayoutSettings {
            x: 0.0,
            y: pad as f32 + line_index as f32 * line_height,
            max_width: Some(block_width as f32),
            horizontal_align: HorizontalAlign::Center,
            vertical_align: VerticalAlign::Top,
            ..LayoutSettings::default()
        });
        layout.append(&[font], &TextStyle::new(line, font_px, 0));
        for glyph in layout.glyphs() {
            let (metrics, bitmap) = font.rasterize_indexed(glyph.key.glyph_index, glyph.key.px);
            let gx = glyph.x as i32;
            let gy = glyph.y as i32;
            for row in 0..metrics.height {
                let py = gy + row as i32;
                if py < 0 || py >= block_height as i32 {
                    continue;
                }
                for col in 0..metrics.width {
                    let alpha = bitmap[row * metrics.width + col];
                    if alpha == 0 {
                        continue;
                    }
                    let px = gx + col as i32;
                    if px < 0 || px >= block_width as i32 {
                        continue;
                    }
                    let index = py as usize * block_w + px as usize;
                    fill[index] = fill[index].max(alpha);
                }
            }
        }
    }

    let mut outline = vec![0u8; fill.len()];
    if outline_px > 0 {
        let radius = outline_px;
        let limit = radius as f32 + 0.5;
        for y in 0..block_height as i32 {
            for x in 0..block_width as i32 {
                let alpha = fill[y as usize * block_w + x as usize];
                if alpha == 0 {
                    continue;
                }
                let coverage = alpha as f32;
                for dy in -radius..=radius {
                    let py = y + dy;
                    if py < 0 || py >= block_height as i32 {
                        continue;
                    }
                    for dx in -radius..=radius {
                        let dist = ((dx * dx + dy * dy) as f32).sqrt();
                        if dist > limit {
                            continue;
                        }
                        let px = x + dx;
                        if px < 0 || px >= block_width as i32 {
                            continue;
                        }
                        let falloff = (limit - dist).clamp(0.0, 1.0);
                        let value = (coverage * falloff).round() as u8;
                        let index = py as usize * block_w + px as usize;
                        outline[index] = outline[index].max(value);
                    }
                }
            }
        }
    }

    let mut palette_map: BTreeMap<(u8, u8), u8> = BTreeMap::new();
    let mut palette: Vec<(u8, u8, u8, u8)> = Vec::new();
    let mut pixels = vec![0u8; fill.len()];
    for (index, (&fill_alpha, &outline_alpha)) in fill.iter().zip(outline.iter()).enumerate() {
        let a_fill = fill_alpha as f32 / 255.0;
        let a_outline = outline_alpha as f32 / 255.0;
        let total = a_fill + (1.0 - a_fill) * a_outline;
        if total < 0.035 {
            continue;
        }
        let blend = if total > 0.0 { a_fill / total } else { 0.0 };
        let alpha_level = ((total * 24.0).round() as u8).clamp(1, 24);
        let blend_level = (blend * 7.0).round() as u8;
        let key = (alpha_level, blend_level);
        let palette_id = if let Some(id) = palette_map.get(&key) {
            *id
        } else {
            let t = blend_level as f32 / 7.0;
            let color = [
                (style.outline_color[0] as f32
                    + (style.text_color[0] as f32 - style.outline_color[0] as f32) * t)
                    .round() as u8,
                (style.outline_color[1] as f32
                    + (style.text_color[1] as f32 - style.outline_color[1] as f32) * t)
                    .round() as u8,
                (style.outline_color[2] as f32
                    + (style.text_color[2] as f32 - style.outline_color[2] as f32) * t)
                    .round() as u8,
            ];
            let alpha = (alpha_level as f32 / 24.0 * 255.0).round() as u8;
            let (y, cr, cb) = rgb_to_ycbcr_bt709(color);
            let id = (palette.len() + 1) as u8;
            palette.push((y, cr, cb, alpha));
            palette_map.insert(key, id);
            id
        };
        pixels[index] = palette_id;
    }

    let rle = encode_rle(&pixels, block_w, block_h);

    let x = ((width as i32 - block_width as i32) / 2).max(0);
    if x + block_width as i32 > width as i32 {
        bail!("subtitle object exceeds the video width");
    }
    let y = match style.position {
        SubtitlePosition::Bottom => height as i32 - margin_px - block_height as i32,
        SubtitlePosition::Top => margin_px,
        SubtitlePosition::Middle => (height as i32 - block_height as i32) / 2,
    };
    if y < 0 || y + block_height as i32 > height as i32 {
        bail!(
            "subtitle text needs {}px of height but does not fit at font size {} (try a smaller font or margin)",
            block_height,
            style.font_size
        );
    }
    let window = Window {
        x: x as u16,
        y: y as u16,
        width: block_width as u16,
        height: block_height as u16,
    };
    Ok(RenderedCue {
        x: window.x,
        y: window.y,
        width: window.width,
        height: window.height,
        rle,
        palette,
        window,
    })
}

/// Encode an indexed bitmap using the run-length format understood by PGS decoders.
fn encode_rle(pixels: &[u8], width: usize, height: usize) -> Vec<u8> {
    debug_assert_eq!(pixels.len(), width * height);
    let mut out = Vec::with_capacity(pixels.len() / 4 + height * 2);
    for row in 0..height {
        let line = &pixels[row * width..(row + 1) * width];
        let mut col = 0usize;
        while col < width {
            let color = line[col];
            let mut run = 1usize;
            while col + run < width && line[col + run] == color {
                run += 1;
            }
            col += run;
            let mut remaining = run;
            while remaining > 0 {
                let chunk = remaining.min(16_383);
                if color == 0 {
                    if chunk <= 63 {
                        out.push(0);
                        out.push(chunk as u8);
                    } else {
                        out.push(0);
                        out.push(0x40 | ((chunk >> 8) as u8 & 0x3f));
                        out.push((chunk & 0xff) as u8);
                    }
                } else if chunk <= 2 {
                    for _ in 0..chunk {
                        out.push(color);
                    }
                } else if chunk <= 63 {
                    out.push(0);
                    out.push(0x80 | chunk as u8);
                    out.push(color);
                } else {
                    out.push(0);
                    out.push(0xC0 | ((chunk >> 8) as u8 & 0x3f));
                    out.push((chunk & 0xff) as u8);
                    out.push(color);
                }
                remaining -= chunk;
            }
        }
        // PGS lines (including the last scanline) must end with 00 00.
        out.push(0);
        out.push(0);
    }
    out
}

/// PGS decoder timing rates from the HDMV graphics buffer model (ticks are
/// on the 90 kHz clock).
const PGS_FREQ: u64 = 90_000;
/// Object buffer -> graphics plane transfer rate (Rc), bits per second.
const PGS_RC_BPS: u64 = 32_000_000;
/// Coded data -> object buffer decode rate (Rd), bits per second.
const PGS_RD_BPS: u64 = 16_000_000;

fn pgs_ticks(pixels: u64, rate_bps: u64) -> u32 {
    let numerator = pixels.saturating_mul(PGS_FREQ);
    numerator.div_ceil(rate_bps).min(u32::MAX as u64) as u32
}

/// Decode duration needed to clear/transfer a window or full plane at Rc.
fn plane_clear_ticks(width: u16, height: u16) -> u32 {
    pgs_ticks(width as u64 * height as u64, PGS_RC_BPS)
}

/// Decode duration needed to reconstruct an object at Rd.
fn object_decode_ticks(width: u16, height: u16) -> u32 {
    pgs_ticks(width as u64 * height as u64, PGS_RD_BPS)
}

fn write_segment(out: &mut Vec<u8>, pts: u32, dts: u32, kind: u8, payload: &[u8]) -> Result<()> {
    if payload.len() > u16::MAX as usize {
        bail!("PGS segment payload is too large ({} bytes)", payload.len());
    }
    out.extend_from_slice(b"PG");
    out.extend_from_slice(&pts.to_be_bytes());
    out.extend_from_slice(&dts.to_be_bytes());
    out.push(kind);
    out.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    out.extend_from_slice(payload);
    Ok(())
}

fn write_clear_display(
    out: &mut Vec<u8>,
    pts: u32,
    width: u16,
    height: u16,
    fps_byte: u8,
    composition_number: &mut u16,
    epoch_start: bool,
    window: Option<Window>,
) -> Result<()> {
    let mut pcs = Vec::with_capacity(11);
    pcs.extend_from_slice(&width.to_be_bytes());
    pcs.extend_from_slice(&height.to_be_bytes());
    pcs.push(fps_byte);
    pcs.extend_from_slice(&composition_number.to_be_bytes());
    *composition_number = composition_number.wrapping_add(1);
    pcs.push(if epoch_start { 0x80 } else { 0x00 });
    pcs.push(0); // palette update flag
    pcs.push(0); // palette id
    pcs.push(0); // composition objects
    let decode = match window {
        Some(w) => plane_clear_ticks(w.width, w.height),
        None => plane_clear_ticks(width, height),
    };
    let dts_start = pts.saturating_sub(decode);
    write_segment(out, pts, dts_start, 0x16, &pcs)?;

    let mut wds = Vec::new();
    match window {
        Some(w) => {
            wds.push(1);
            wds.push(0);
            wds.extend_from_slice(&w.x.to_be_bytes());
            wds.extend_from_slice(&w.y.to_be_bytes());
            wds.extend_from_slice(&w.width.to_be_bytes());
            wds.extend_from_slice(&w.height.to_be_bytes());
        }
        None => wds.push(0),
    }
    write_segment(out, dts_start, dts_start, 0x17, &wds)?;
    write_segment(out, dts_start, dts_start, 0x80, &[])
}

fn write_visible_display(
    out: &mut Vec<u8>,
    pts: u32,
    width: u16,
    height: u16,
    fps_byte: u8,
    composition_number: &mut u16,
    rendered: &RenderedCue,
) -> Result<()> {
    let mut pcs = Vec::with_capacity(19);
    pcs.extend_from_slice(&width.to_be_bytes());
    pcs.extend_from_slice(&height.to_be_bytes());
    pcs.push(fps_byte);
    pcs.extend_from_slice(&composition_number.to_be_bytes());
    *composition_number = composition_number.wrapping_add(1);
    pcs.push(0x80); // epoch start
    pcs.push(0); // palette update flag
    pcs.push(0); // palette id
    pcs.push(1); // one composition object
    pcs.extend_from_slice(&0u16.to_be_bytes()); // object id
    pcs.push(0); // window id
    pcs.push(0); // object flags (not cropped, not forced)
    pcs.extend_from_slice(&rendered.x.to_be_bytes());
    pcs.extend_from_slice(&rendered.y.to_be_bytes());
    let epoch_clear = plane_clear_ticks(width, height);
    let window_write = plane_clear_ticks(rendered.window.width, rendered.window.height);
    let decode = epoch_clear.saturating_add(window_write);
    let dts_start = pts.saturating_sub(decode);
    let object_decode = object_decode_ticks(rendered.width, rendered.height);
    let decode_end = dts_start.saturating_add(object_decode);
    write_segment(out, pts, dts_start, 0x16, &pcs)?;

    let mut wds = Vec::with_capacity(10);
    wds.push(1);
    wds.push(0);
    wds.extend_from_slice(&rendered.window.x.to_be_bytes());
    wds.extend_from_slice(&rendered.window.y.to_be_bytes());
    wds.extend_from_slice(&rendered.window.width.to_be_bytes());
    wds.extend_from_slice(&rendered.window.height.to_be_bytes());
    write_segment(out, pts.saturating_sub(window_write), dts_start, 0x17, &wds)?;

    let mut pds = Vec::with_capacity(7 + rendered.palette.len() * 5);
    pds.push(0); // palette id
    pds.push(0); // palette version
    pds.extend_from_slice(&[0, 16, 128, 128, 0]); // entry 0: transparent black
    for (index, (y, cr, cb, alpha)) in rendered.palette.iter().enumerate() {
        pds.push((index + 1) as u8);
        pds.push(*y);
        pds.push(*cr);
        pds.push(*cb);
        pds.push(*alpha);
    }
    write_segment(out, dts_start, dts_start, 0x14, &pds)?;

    let object_data_len = 4 + rendered.rle.len();
    if object_data_len > 0xFF_FFFF {
        bail!("PGS subtitle object is too large");
    }
    let chunks: Vec<&[u8]> = if rendered.rle.is_empty() {
        vec![&[]]
    } else {
        rendered.rle.chunks(60_000).collect()
    };
    for (chunk_index, chunk) in chunks.iter().enumerate() {
        let first = chunk_index == 0;
        let last = chunk_index + 1 == chunks.len();
        let mut payload = Vec::with_capacity(11 + chunk.len());
        payload.extend_from_slice(&0u16.to_be_bytes()); // object id
        payload.push(0); // object version
        let flags = (if first { 0x80 } else { 0 }) | (if last { 0x40 } else { 0 });
        payload.push(flags);
        if first {
            let len = object_data_len as u32;
            payload.push((len >> 16) as u8);
            payload.push((len >> 8) as u8);
            payload.push(len as u8);
            payload.extend_from_slice(&rendered.width.to_be_bytes());
            payload.extend_from_slice(&rendered.height.to_be_bytes());
        }
        payload.extend_from_slice(chunk);
        write_segment(out, decode_end, dts_start, 0x15, &payload)?;
    }
    write_segment(out, decode_end, decode_end, 0x80, &[])
}

/// Convert timed cues into a PGS `.sup` byte stream for the given video dimensions.
pub fn encode_pgs(
    cues: &[SrtCue],
    width: u16,
    height: u16,
    fps_byte: u8,
    style: &PgsStyle,
) -> Result<Vec<u8>> {
    style.validate()?;
    if width == 0 || height == 0 {
        bail!("invalid video dimensions for PGS authoring");
    }
    validate_cues(cues, None)?;
    for pair in cues.windows(2) {
        if pair[1].start + 1e-6 < pair[0].end {
            bail!("overlapping SRT cues cannot be authored as PGS");
        }
    }
    let font = Font::from_bytes(BODY_FONT, fontdue::FontSettings::default())
        .map_err(|err| anyhow::anyhow!("could not load bundled subtitle font: {err}"))?;
    let mut out = Vec::new();
    let mut composition_number = 0u16;
    for (index, cue) in cues.iter().enumerate() {
        let start_ticks = seconds_to_ticks(cue.start)?;
        let end_ticks = seconds_to_ticks(cue.end)?;
        let rendered = render_cue(cue, width, height, style, &font)
            .with_context(|| format!("SRT cue {} at {}", index + 1, format_timestamp(cue.start)))?;
        write_visible_display(
            &mut out,
            start_ticks,
            width,
            height,
            fps_byte,
            &mut composition_number,
            &rendered,
        )?;
        let next = cues.get(index + 1);
        let needs_clear = next.is_none_or(|next| next.start > cue.end + 1e-6);
        if needs_clear {
            let clear_ticks = end_ticks;
            write_clear_display(
                &mut out,
                clear_ticks,
                width,
                height,
                fps_byte,
                &mut composition_number,
                false,
                Some(rendered.window),
            )?;
        }
    }
    Ok(out)
}

/// Build a minimal empty PGS stream (an epoch-start clear display set with no
/// objects). Used as a silent placeholder subtitle track for the Setup menu so
/// strict players keep PSR2 subtitle stream selections valid.
pub fn encode_empty_sup(width: u16, height: u16, fps_byte: u8) -> Result<Vec<u8>> {
    if width == 0 || height == 0 {
        bail!("invalid video dimensions for empty PGS stream");
    }
    let mut out = Vec::new();
    let mut composition_number = 0u16;
    write_clear_display(
        &mut out,
        0,
        width,
        height,
        fps_byte,
        &mut composition_number,
        true,
        None,
    )?;
    Ok(out)
}

/// Parse an SRT file, validate it, and write a PGS `.sup` stream.
pub fn write_srt_as_sup(
    srt_path: &Path,
    out_path: &Path,
    width: u16,
    height: u16,
    fps_byte: u8,
    style: &PgsStyle,
    duration: Option<f64>,
) -> Result<usize> {
    style.validate()?;
    let cues = parse_srt_file(srt_path)?;
    validate_cues(&cues, duration)?;
    let bytes = encode_pgs(&cues, width, height, fps_byte, style)
        .with_context(|| format!("could not author PGS subtitles from {}", srt_path.display()))?;
    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("could not create {}", parent.display()))?;
    }
    let file_name = out_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("subtitle.sup");
    let tmp_path = out_path.with_file_name(format!(".{file_name}.tmp"));
    std::fs::write(&tmp_path, &bytes)
        .with_context(|| format!("could not write {}", tmp_path.display()))?;
    if out_path.exists() {
        std::fs::remove_file(out_path)
            .with_context(|| format!("could not replace {}", out_path.display()))?;
    }
    std::fs::rename(&tmp_path, out_path)
        .with_context(|| format!("could not commit {}", out_path.display()))?;
    Ok(cues.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_srt_times_and_formatting() {
        let cues = parse_srt(
            "\u{feff}1\r\n00:00:01,000 --> 00:00:03,500\r\nHello <i>world</i> &amp; friends\r\n\r\n2\r\n00:00:05.250 --> 00:00:07.000\r\nSecond line\r\n{\\an8}Top line\r\n",
        )
        .unwrap();
        assert_eq!(cues.len(), 2);
        assert!((cues[0].start - 1.0).abs() < 1e-9);
        assert!((cues[0].end - 3.5).abs() < 1e-9);
        assert_eq!(cues[0].text, "Hello world & friends");
        assert!((cues[1].start - 5.25).abs() < 1e-9);
        assert_eq!(cues[1].text, "Second line\nTop line");
    }

    #[test]
    fn rejects_overlap_and_bad_ranges() {
        assert!(
            parse_srt(
                "1\n00:00:01,000 --> 00:00:04,000\nA\n\n2\n00:00:03,000 --> 00:00:05,000\nB\n"
            )
            .is_err()
        );
        assert!(parse_srt("1\n00:00:02,000 --> 00:00:01,000\nA\n").is_err());
        assert!(parse_srt("not an srt file\n").is_err());
        assert!(parse_srt("").is_err());
    }

    #[test]
    fn validates_cues_against_duration() {
        let cues = parse_srt(
            "1\n00:00:01,000 --> 00:00:02,000\nA\n\n2\n00:00:04,000 --> 00:00:06,000\nB\n",
        )
        .unwrap();
        assert!(validate_cues(&cues, Some(10.0)).is_ok());
        assert!(validate_cues(&cues, Some(5.0)).is_err());
        assert!(validate_cues(&cues, Some(0.5)).is_err());
    }

    #[test]
    fn writes_structured_pgs_stream() {
        let cues = parse_srt(
            "1\n00:00:01,000 --> 00:00:02,500\nHello subtitles\n\n2\n00:00:03,000 --> 00:00:04,000\nSecond cue with a longer line for wrapping\n",
        )
        .unwrap();
        let style = PgsStyle::default();
        let bytes = encode_pgs(&cues, 1920, 1080, 0x10, &style).unwrap();
        assert!(bytes.len() > 200);
        let mut offset = 0usize;
        let mut types = Vec::new();
        while offset + 13 <= bytes.len() {
            assert_eq!(&bytes[offset..offset + 2], b"PG");
            let len = u16::from_be_bytes([bytes[offset + 11], bytes[offset + 12]]) as usize;
            types.push(bytes[offset + 10]);
            offset += 13 + len;
        }
        assert_eq!(offset, bytes.len());
        assert!(types.contains(&0x16));
        assert!(types.contains(&0x17));
        assert!(types.contains(&0x14));
        assert!(types.contains(&0x15));
        assert!(types.contains(&0x80));
    }

    #[test]
    fn pgs_display_sets_include_decode_lead_times() {
        let cues = parse_srt(
            "1\n00:00:01,000 --> 00:00:02,500\nHello subtitles\n\n2\n00:00:03,000 --> 00:00:04,000\nSecond cue\n",
        )
        .unwrap();
        let bytes = encode_pgs(&cues, 1920, 1080, 0x10, &PgsStyle::default()).unwrap();
        let mut offset = 0usize;
        let mut sets: Vec<Vec<(u8, u32, u32, Vec<u8>)>> = Vec::new();
        let mut current = Vec::new();
        while offset + 13 <= bytes.len() {
            assert_eq!(&bytes[offset..offset + 2], b"PG");
            let pts = u32::from_be_bytes(bytes[offset + 2..offset + 6].try_into().unwrap());
            let dts = u32::from_be_bytes(bytes[offset + 6..offset + 10].try_into().unwrap());
            let kind = bytes[offset + 10];
            let len =
                u16::from_be_bytes(bytes[offset + 11..offset + 13].try_into().unwrap()) as usize;
            let payload = bytes[offset + 13..offset + 13 + len].to_vec();
            current.push((kind, pts, dts, payload));
            offset += 13 + len;
            if kind == 0x80 {
                sets.push(std::mem::take(&mut current));
            }
        }
        assert_eq!(offset, bytes.len());
        assert_eq!(sets.len(), 4); // 2 visible + 2 clears; no leading empty clear
        for (index, set) in sets.iter().enumerate() {
            let (_, pcs_pts, pcs_dts, pcs) = &set[0];
            assert_eq!(set[0].0, 0x16);
            assert!(pcs_pts >= pcs_dts);
            let objects = pcs[10] as usize;
            if index.is_multiple_of(2) {
                assert_eq!(objects, 1);
                assert_eq!(pcs[7], 0x80); // visible epoch start
            } else {
                assert_eq!(objects, 0);
                assert_eq!(pcs[7], 0x00); // clear
            }
            let mut last_dts = *pcs_dts;
            for (kind, pts, dts, payload) in set {
                assert!(pts >= dts, "segment {kind:02x} pts {pts} < dts {dts}");
                assert!(*dts >= last_dts);
                last_dts = *dts;
                match kind {
                    0x16 => {}
                    0x17 => assert_eq!(*dts, *pcs_dts),
                    0x14 => assert_eq!(pts, dts),
                    0x15 => {
                        assert_eq!(*dts, *pcs_dts);
                        assert_eq!(objects, 1);
                        assert!(*pts > *dts);
                        assert!(payload.ends_with(&[0, 0]), "ODS RLE must end with EOL");
                    }
                    0x80 => {
                        if objects > 0 {
                            assert!(*pts > *pcs_dts);
                            assert_eq!(pts, dts);
                        }
                    }
                    other => panic!("unexpected segment {other:02x}"),
                }
            }
            if objects > 0 {
                assert!(*pcs_pts > *pcs_dts, "visible display set needs decode lead");
            }
        }
    }

    #[test]
    fn rle_round_trips_simple_bitmap() {
        // 5x3 image: zero background, one colored rectangle and a single pixel.
        let width = 5;
        let height = 3;
        let mut pixels = vec![0u8; width * height];
        pixels[1] = 1;
        pixels[2] = 1;
        pixels[3] = 1;
        pixels[8] = 2;
        let rle = encode_rle(&pixels, width, height);
        assert!(rle.ends_with(&[0, 0]), "last RLE row needs 00 00");
        // Decode with the same rules as the FFmpeg PGS decoder.
        let mut decoded = Vec::new();
        let mut i = 0;
        let mut lines = 0;
        while i < rle.len() && lines < height {
            let mut color = rle[i] as usize;
            i += 1;
            let mut run = 1usize;
            if color == 0 {
                let flags = rle[i];
                i += 1;
                run = (flags & 0x3f) as usize;
                if flags & 0x40 != 0 {
                    run = (run << 8) + rle[i] as usize;
                    i += 1;
                }
                color = if flags & 0x80 != 0 {
                    let value = rle[i] as usize;
                    i += 1;
                    value
                } else {
                    0
                };
            }
            if run > 0 {
                decoded.extend(std::iter::repeat_n(color as u8, run));
            } else {
                lines += 1;
            }
        }
        assert_eq!(decoded, pixels);
    }

    fn decode_rle_like_ffmpeg(rle: &[u8], width: usize, height: usize) -> Vec<u8> {
        let mut decoded = Vec::new();
        let mut i = 0usize;
        let mut lines = 0usize;
        while i < rle.len() && lines < height {
            let mut color = rle[i] as usize;
            i += 1;
            let mut run = 1usize;
            if color == 0 {
                let flags = rle[i];
                i += 1;
                run = (flags & 0x3f) as usize;
                if flags & 0x40 != 0 {
                    run = (run << 8) + rle[i] as usize;
                    i += 1;
                }
                color = if flags & 0x80 != 0 {
                    let value = rle[i] as usize;
                    i += 1;
                    value
                } else {
                    0
                };
            }
            if run > 0 {
                decoded.extend(std::iter::repeat_n(color as u8, run));
            } else {
                lines += 1;
            }
        }
        let _ = width;
        decoded
    }

    #[test]
    fn rle_round_trips_long_runs() {
        let width = 500;
        let height = 3;
        let mut pixels = vec![0u8; width * height];
        for x in 120..260 {
            pixels[width + x] = 3;
        }
        for x in 300..500 {
            pixels[2 * width + x] = 7;
        }
        let rle = encode_rle(&pixels, width, height);
        assert!(rle.ends_with(&[0, 0]), "last RLE row needs 00 00");
        assert_eq!(decode_rle_like_ffmpeg(&rle, width, height), pixels);

        // Exercise the extended >64 runs and >16383 chunk splitting.
        let wide = 17_000;
        let mut row = vec![0u8; wide];
        for value in &mut row[100..16_900] {
            *value = 5;
        }
        let rle = encode_rle(&row, wide, 1);
        assert_eq!(decode_rle_like_ffmpeg(&rle, wide, 1), row);
    }

    #[test]
    fn writes_srt_file_to_sup_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let srt = dir.path().join("sample.srt");
        std::fs::write(
            &srt,
            "1\n00:00:00,500 --> 00:00:01,000\nHello\n\n2\n00:00:01,000 --> 00:00:02,000\nWorld\n",
        )
        .unwrap();
        let out_path = dir.path().join("nested").join("sample.sup");
        let count = write_srt_as_sup(
            &srt,
            &out_path,
            1280,
            720,
            0x10,
            &PgsStyle::default(),
            Some(3.0),
        )
        .unwrap();
        assert_eq!(count, 2);
        let bytes = std::fs::read(&out_path).unwrap();
        assert!(bytes.starts_with(b"PG"));
        assert!(!out_path.with_file_name(".sample.sup.tmp").exists());
        assert!(
            write_srt_as_sup(
                &srt,
                &out_path,
                1280,
                720,
                0x10,
                &PgsStyle::default(),
                Some(1.0)
            )
            .is_err()
        );
    }

    #[test]
    fn empty_sup_is_clear_display_set() {
        let bytes = encode_empty_sup(1920, 1080, 0x10).unwrap();
        assert!(bytes.starts_with(b"PG"));
        assert_eq!(bytes[10], 0x16);
        assert_eq!(bytes.len(), 51);
        assert!(encode_empty_sup(0, 1080, 0x10).is_err());
    }

    #[test]
    fn style_validation_bounds() {
        let mut style = PgsStyle::default();
        assert!(style.validate().is_ok());
        style.font_size = 10;
        assert!(style.validate().is_err());
        style.font_size = 52;
        style.outline = 11;
        assert!(style.validate().is_err());
        style.outline = 3;
        style.margin = 401;
        assert!(style.validate().is_err());
    }
}
