use anyhow::{Context, Result};
use fontdue::Font;
use fontdue::layout::{
    CoordinateSystem, HorizontalAlign, Layout, LayoutSettings, TextStyle, VerticalAlign,
};
use image::{Rgba, RgbaImage};
use std::path::Path;

use crate::media::{HEIGHT, WIDTH};

const BOLD_FONT: &[u8] = include_bytes!("../assets/DejaVuSans-Bold.ttf");
const REGULAR_FONT: &[u8] = include_bytes!("../assets/DejaVuSans.ttf");

pub struct Canvas {
    pub image: RgbaImage,
    bold: Font,
    regular: Font,
}

impl Canvas {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            image: RgbaImage::new(width, height),
            bold: Font::from_bytes(BOLD_FONT, fontdue::FontSettings::default())
                .expect("bundled bold font"),
            regular: Font::from_bytes(REGULAR_FONT, fontdue::FontSettings::default())
                .expect("bundled regular font"),
        }
    }

    pub fn background(path: Option<&Path>) -> Result<Self> {
        let image = match path {
            Some(path) => load_cover(path)?,
            None => gradient_background(),
        };
        let mut canvas = Self::new(WIDTH, HEIGHT);
        canvas.image = image;
        canvas.darken(0.42);
        canvas.vignette();
        Ok(canvas)
    }

    pub fn darken(&mut self, amount: f32) {
        let amount = amount.clamp(0.0, 1.0);
        for pixel in self.image.pixels_mut() {
            pixel.0[0] = (pixel.0[0] as f32 * (1.0 - amount)) as u8;
            pixel.0[1] = (pixel.0[1] as f32 * (1.0 - amount)) as u8;
            pixel.0[2] = (pixel.0[2] as f32 * (1.0 - amount)) as u8;
        }
    }

    pub fn vignette(&mut self) {
        let (w, h) = self.image.dimensions();
        let cx = w as f32 / 2.0;
        let cy = h as f32 / 2.0;
        let max_dist = (cx * cx + cy * cy).sqrt();
        for (x, y, pixel) in self.image.enumerate_pixels_mut() {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let d = (dx * dx + dy * dy).sqrt() / max_dist;
            let factor = 0.72 + 0.28 * (1.0 - d).clamp(0.0, 1.0);
            pixel.0[0] = (pixel.0[0] as f32 * factor) as u8;
            pixel.0[1] = (pixel.0[1] as f32 * factor) as u8;
            pixel.0[2] = (pixel.0[2] as f32 * factor) as u8;
        }
    }

    pub fn draw_text(
        &mut self,
        text: &str,
        left: i32,
        top: i32,
        max_width: i32,
        size: f32,
        color: [u8; 4],
        bold: bool,
        center: bool,
    ) {
        if text.is_empty() {
            return;
        }
        let font = if bold { &self.bold } else { &self.regular };
        let mut layout = Layout::new(CoordinateSystem::PositiveYDown);
        let mut settings = LayoutSettings {
            x: left as f32,
            y: top as f32,
            max_width: Some(max_width.max(1) as f32),
            horizontal_align: if center {
                HorizontalAlign::Center
            } else {
                HorizontalAlign::Left
            },
            vertical_align: VerticalAlign::Top,
            ..LayoutSettings::default()
        };
        layout.reset(&settings);
        layout.append(&[font], &TextStyle::new(text, size, 0));
        for glyph in layout.glyphs() {
            let (metrics, bitmap) = font.rasterize_indexed(glyph.key.glyph_index, glyph.key.px);
            let gx = glyph.x as i32;
            let gy = glyph.y as i32;
            for row in 0..metrics.height {
                for col in 0..metrics.width {
                    let alpha = bitmap[row * metrics.width + col];
                    if alpha == 0 {
                        continue;
                    }
                    let px = gx + col as i32;
                    let py = gy + row as i32;
                    if px < 0
                        || py < 0
                        || px >= self.image.width() as i32
                        || py >= self.image.height() as i32
                    {
                        continue;
                    }
                    blend(
                        self.image.get_pixel_mut(px as u32, py as u32),
                        [color[0], color[1], color[2], alpha],
                    );
                }
            }
            let _ = &mut settings;
        }
    }

    pub fn text_width(&self, text: &str, size: f32, bold: bool) -> f32 {
        let font = if bold { &self.bold } else { &self.regular };
        text.chars()
            .map(|ch| font.metrics(ch, size).advance_width.ceil())
            .sum()
    }

    pub fn line_height(&self, size: f32, bold: bool) -> f32 {
        let font = if bold { &self.bold } else { &self.regular };
        font.horizontal_line_metrics(size)
            .map(|metrics| metrics.new_line_size)
            .unwrap_or(size * 1.18)
    }

    fn split_long_word(
        &self,
        word: &str,
        max_width: f32,
        size: f32,
        bold: bool,
    ) -> (Vec<String>, String) {
        let mut lines = Vec::new();
        let mut current = String::new();
        for ch in word.chars() {
            let mut candidate = current.clone();
            candidate.push(ch);
            if !current.is_empty() && self.text_width(&candidate, size, bold) > max_width {
                lines.push(std::mem::take(&mut current));
            }
            current.push(ch);
        }
        (lines, current)
    }

    pub fn wrap_text(&self, text: &str, max_width: f32, size: f32, bold: bool) -> Vec<String> {
        let max_width = max_width.max(1.0);
        let mut lines = Vec::new();
        for paragraph in text.split('\n') {
            let words: Vec<&str> = paragraph.split_whitespace().collect();
            if words.is_empty() {
                if paragraph.is_empty() {
                    lines.push(String::new());
                }
                continue;
            }
            let mut current = String::new();
            for word in words {
                if current.is_empty() {
                    if self.text_width(word, size, bold) <= max_width {
                        current = word.to_string();
                    } else {
                        let (chunks, tail) = self.split_long_word(word, max_width, size, bold);
                        lines.extend(chunks);
                        current = tail;
                    }
                } else {
                    let candidate = format!("{current} {word}");
                    if self.text_width(&candidate, size, bold) <= max_width {
                        current = candidate;
                    } else {
                        lines.push(std::mem::take(&mut current));
                        if self.text_width(word, size, bold) <= max_width {
                            current = word.to_string();
                        } else {
                            let (chunks, tail) = self.split_long_word(word, max_width, size, bold);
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
        if lines.is_empty() {
            lines.push(String::new());
        }
        lines
    }

    pub fn ellipsize(&self, text: &str, max_width: f32, size: f32, bold: bool) -> String {
        if self.text_width(text, size, bold) <= max_width {
            return text.to_string();
        }
        let ellipsis = "...";
        let ellipsis_width = self.text_width(ellipsis, size, bold);
        let mut out = String::new();
        for ch in text.chars() {
            let mut candidate = out.clone();
            candidate.push(ch);
            if self.text_width(&candidate, size, bold) + ellipsis_width > max_width {
                break;
            }
            out = candidate;
        }
        out.push_str(ellipsis);
        out
    }

    pub fn fit_text_size(
        &self,
        text: &str,
        desired: f32,
        min_size: f32,
        max_width: f32,
        bold: bool,
    ) -> f32 {
        let min_size = min_size.min(desired);
        let mut size = desired;
        while size > min_size && self.text_width(text, size, bold) > max_width {
            size = (size - 1.0).max(min_size);
        }
        size
    }

    pub fn fit_wrapped(
        &self,
        text: &str,
        desired: f32,
        min_size: f32,
        max_width: f32,
        max_lines: usize,
        bold: bool,
    ) -> (f32, Vec<String>) {
        let min_size = min_size.min(desired);
        let mut size = desired;
        loop {
            let mut lines = self.wrap_text(text, max_width, size, bold);
            if lines.len() <= max_lines || size <= min_size {
                if lines.len() > max_lines {
                    lines.truncate(max_lines);
                    if let Some(last) = lines.last_mut() {
                        *last = self.ellipsize(last, max_width, size, bold);
                    }
                }
                return (size, lines);
            }
            size = (size - 1.0).max(min_size);
        }
    }

    pub fn draw_text_shadow(
        &mut self,
        text: &str,
        left: i32,
        top: i32,
        max_width: i32,
        size: f32,
        color: [u8; 4],
        bold: bool,
        center: bool,
    ) {
        self.draw_text(
            text,
            left + 3,
            top + 3,
            max_width,
            size,
            [0, 0, 0, 190],
            bold,
            center,
        );
        self.draw_text(text, left, top, max_width, size, color, bold, center);
    }

    pub fn save_png(&self, path: &Path) -> Result<()> {
        self.image
            .save(path)
            .with_context(|| format!("could not save {}", path.display()))
    }
}

fn load_cover(path: &Path) -> Result<RgbaImage> {
    let source = image::open(path)
        .with_context(|| format!("could not open background image {}", path.display()))?
        .to_rgba8();
    let (sw, sh) = source.dimensions();
    if sw == 0 || sh == 0 {
        return Ok(gradient_background());
    }
    let scale = (WIDTH as f32 / sw as f32).max(HEIGHT as f32 / sh as f32);
    let nw = ((sw as f32 * scale).ceil() as u32).max(WIDTH);
    let nh = ((sh as f32 * scale).ceil() as u32).max(HEIGHT);
    let resized = image::imageops::resize(&source, nw, nh, image::imageops::FilterType::Lanczos3);
    let x = (nw - WIDTH) / 2;
    let y = (nh - HEIGHT) / 2;
    Ok(image::imageops::crop_imm(&resized, x, y, WIDTH, HEIGHT).to_image())
}

fn gradient_background() -> RgbaImage {
    let mut image = RgbaImage::new(WIDTH, HEIGHT);
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        let fx = x as f32 / WIDTH as f32;
        let fy = y as f32 / HEIGHT as f32;
        let r = (8.0 + 10.0 * fx) as u8;
        let g = (16.0 + 18.0 * fy) as u8;
        let b = (34.0 + 44.0 * (1.0 - fy)) as u8;
        *pixel = Rgba([r, g, b, 255]);
    }
    image
}

pub fn rounded_rect(
    image: &mut RgbaImage,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    radius: i32,
    fill: [u8; 4],
    border: Option<[u8; 4]>,
    border_width: i32,
) {
    let radius = radius.max(0).min(w.min(h) / 2);
    for py in y..y + h {
        for px in x..x + w {
            if px < 0 || py < 0 || px >= image.width() as i32 || py >= image.height() as i32 {
                continue;
            }
            let dx = if px < x + radius {
                x + radius - px
            } else if px >= x + w - radius {
                px - (x + w - radius - 1)
            } else {
                0
            };
            let dy = if py < y + radius {
                y + radius - py
            } else if py >= y + h - radius {
                py - (y + h - radius - 1)
            } else {
                0
            };
            if dx * dx + dy * dy > radius * radius {
                continue;
            }
            let is_border = border_width > 0
                && (dx * dx + dy * dy > (radius - border_width).max(0).pow(2)
                    || px < x + border_width
                    || px >= x + w - border_width
                    || py < y + border_width
                    || py >= y + h - border_width);
            if is_border {
                if let Some(border) = border {
                    blend(image.get_pixel_mut(px as u32, py as u32), border);
                }
            } else {
                blend(image.get_pixel_mut(px as u32, py as u32), fill);
            }
        }
    }
}

pub fn button_image(label: &str, focused: bool, width: u32, height: u32) -> RgbaImage {
    let mut canvas = Canvas::new(width, height);
    let fill = if focused {
        [32, 104, 214, 235]
    } else {
        [18, 26, 44, 218]
    };
    let border = if focused {
        [245, 250, 255, 255]
    } else {
        [150, 174, 205, 220]
    };
    rounded_rect(
        &mut canvas.image,
        2,
        2,
        width as i32 - 4,
        height as i32 - 4,
        14,
        fill,
        Some(border),
        if focused { 4 } else { 2 },
    );
    let text_size = if focused { 34.0 } else { 32.0 };
    canvas.draw_text_shadow(
        label,
        0,
        ((height as f32 - text_size) / 2.0 - 1.0) as i32,
        width as i32,
        text_size,
        [255, 255, 255, 255],
        true,
        true,
    );
    canvas.image
}

pub fn scene_button(
    thumbnail: &RgbaImage,
    label: &str,
    focused: bool,
    width: u32,
    height: u32,
) -> RgbaImage {
    let mut canvas = Canvas::new(width, height);
    let fill = if focused {
        [32, 104, 214, 210]
    } else {
        [12, 18, 30, 220]
    };
    let border = if focused {
        [255, 255, 255, 255]
    } else {
        [125, 150, 180, 210]
    };
    rounded_rect(
        &mut canvas.image,
        2,
        2,
        width as i32 - 4,
        height as i32 - 4,
        12,
        fill,
        Some(border),
        if focused { 4 } else { 2 },
    );
    let thumb_h = height - 44;
    let thumb = image::imageops::resize(
        thumbnail,
        width - 12,
        thumb_h,
        image::imageops::FilterType::Lanczos3,
    );
    image::imageops::overlay(&mut canvas.image, &thumb, 6, 6);
    canvas.draw_text(
        label,
        0,
        thumb_h as i32 + 4,
        width as i32,
        24.0,
        [245, 248, 255, 255],
        false,
        true,
    );
    canvas.image
}

pub fn scene_background(base: &Canvas, title: &str, subtitle: &str) -> Canvas {
    let mut canvas = Canvas::new(WIDTH, HEIGHT);
    canvas.image = base.image.clone();
    canvas.darken(0.18);
    canvas.draw_text_shadow(
        title,
        100,
        70,
        1720,
        54.0,
        [255, 255, 255, 255],
        true,
        false,
    );
    if !subtitle.is_empty() {
        canvas.draw_text(
            subtitle,
            100,
            132,
            1720,
            26.0,
            [190, 205, 225, 255],
            false,
            false,
        );
    }
    canvas
}

pub fn main_background(base: &Canvas, title: &str, subtitle: &str) -> Canvas {
    let mut canvas = Canvas::new(WIDTH, HEIGHT);
    canvas.image = base.image.clone();
    canvas.darken(0.08);
    canvas.draw_text_shadow(
        title,
        0,
        190,
        WIDTH as i32,
        72.0,
        [255, 255, 255, 255],
        true,
        true,
    );
    if !subtitle.is_empty() {
        canvas.draw_text(
            subtitle,
            0,
            282,
            WIDTH as i32,
            30.0,
            [195, 210, 230, 255],
            false,
            true,
        );
    }
    canvas
}

fn blend(dst: &mut Rgba<u8>, src: [u8; 4]) {
    let sa = src[3] as u32;
    if sa == 0 {
        return;
    }
    let inv = 255 - sa;
    dst.0[0] = ((src[0] as u32 * sa + dst.0[0] as u32 * inv) / 255) as u8;
    dst.0[1] = ((src[1] as u32 * sa + dst.0[1] as u32 * inv) / 255) as u8;
    dst.0[2] = ((src[2] as u32 * sa + dst.0[2] as u32 * inv) / 255) as u8;
    dst.0[3] = ((sa + dst.0[3] as u32 * inv / 255).min(255)) as u8;
}
