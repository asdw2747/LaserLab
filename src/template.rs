use crate::imagegen::{Canvas, rounded_rect};
use crate::project::{MenuConfig, MenuLayoutOverrides, MenuTemplate, OutputResolution};
use image::{RgbaImage, imageops};

pub const LOGICAL_WIDTH: u32 = 1920;
pub const LOGICAL_HEIGHT: u32 = 1080;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
}

impl Rect {
    pub fn new(x: i32, y: i32, w: u32, h: u32) -> Self {
        Self {
            x: x as u16,
            y: y as u16,
            w: w as u16,
            h: h as u16,
        }
    }

    pub fn scaled(self, resolution: OutputResolution) -> Self {
        let fx = resolution.width() as f64 / LOGICAL_WIDTH as f64;
        let fy = resolution.height() as f64 / LOGICAL_HEIGHT as f64;
        let x = (self.x as f64 * fx).round() as u16;
        let y = (self.y as f64 * fy).round() as u16;
        let w = ((self.w as f64 * fx).round() as u16).max(1);
        let h = ((self.h as f64 * fy).round() as u16).max(1);
        Self { x, y, w, h }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MenuTheme {
    pub template: MenuTemplate,
    pub accent: Option<[u8; 3]>,
    pub heading_color: Option<[u8; 3]>,
    pub background_dim: f32,
    pub heading_scale: f32,
    pub button_radius: Option<u8>,
}

impl MenuTheme {
    pub fn plain(template: MenuTemplate) -> Self {
        Self {
            template,
            accent: None,
            heading_color: None,
            background_dim: 0.0,
            heading_scale: 1.0,
            button_radius: None,
        }
    }

    pub fn from_menu(menu: &MenuConfig) -> Self {
        Self {
            template: menu.template,
            accent: menu.accent_color,
            heading_color: menu.heading_color,
            background_dim: menu.background_dim.unwrap_or(0.0).clamp(0.0, 0.75),
            heading_scale: menu.heading_scale.unwrap_or(1.0).clamp(0.75, 1.35),
            button_radius: menu.button_radius.map(|r| r.min(40)),
        }
    }

    fn heading_size(self, base: f32) -> f32 {
        base * self.heading_scale
    }

    fn radius(self, default: i32) -> i32 {
        self.button_radius.map(i32::from).unwrap_or(default)
    }
}

fn mix_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        (a[0] as f32 + (b[0] as f32 - a[0] as f32) * t).round() as u8,
        (a[1] as f32 + (b[1] as f32 - a[1] as f32) * t).round() as u8,
        (a[2] as f32 + (b[2] as f32 - a[2] as f32) * t).round() as u8,
    ]
}

fn with_alpha(c: [u8; 3], a: u8) -> [u8; 4] {
    [c[0], c[1], c[2], a]
}

fn lighten(c: [u8; 3], t: f32) -> [u8; 3] {
    mix_rgb(c, [255, 255, 255], t)
}

fn luminance(c: [u8; 3]) -> f32 {
    0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32
}

fn contrast_text(c: [u8; 3]) -> [u8; 4] {
    if luminance(c) > 168.0 {
        [12, 14, 18, 255]
    } else {
        [255, 255, 255, 255]
    }
}

fn template_accent(template: MenuTemplate) -> [u8; 3] {
    match template {
        MenuTemplate::Classic => [32, 104, 214],
        MenuTemplate::Minimal => [214, 188, 120],
        MenuTemplate::Cinema => [206, 150, 82],
        MenuTemplate::Noir => [188, 46, 56],
        MenuTemplate::Ocean => [34, 164, 182],
        MenuTemplate::Forest => [54, 148, 98],
    }
}

fn template_heading(template: MenuTemplate) -> [u8; 3] {
    match template {
        MenuTemplate::Classic => [255, 255, 255],
        MenuTemplate::Minimal => [255, 250, 236],
        MenuTemplate::Cinema => [255, 242, 214],
        MenuTemplate::Noir => [246, 242, 235],
        MenuTemplate::Ocean => [236, 250, 252],
        MenuTemplate::Forest => [244, 240, 220],
    }
}

fn template_button_radius(template: MenuTemplate) -> u8 {
    match template {
        MenuTemplate::Classic => 14,
        MenuTemplate::Minimal => 4,
        MenuTemplate::Cinema => 8,
        MenuTemplate::Noir => 2,
        MenuTemplate::Ocean => 18,
        MenuTemplate::Forest => 14,
    }
}

pub fn default_accent(template: MenuTemplate) -> [u8; 3] {
    template_accent(template)
}

pub fn default_heading_color(template: MenuTemplate) -> [u8; 3] {
    template_heading(template)
}

pub fn default_button_radius(template: MenuTemplate) -> u8 {
    template_button_radius(template)
}

fn accent(theme: MenuTheme) -> [u8; 3] {
    theme
        .accent
        .unwrap_or_else(|| template_accent(theme.template))
}

fn heading_color(theme: MenuTheme, default: [u8; 4]) -> [u8; 4] {
    theme
        .heading_color
        .map(|c| [c[0], c[1], c[2], default[3]])
        .unwrap_or(default)
}

fn round_corners(image: &mut RgbaImage, radius: u32) {
    let (w, h) = image.dimensions();
    let r = radius.min(w / 2).min(h / 2) as i32;
    if r <= 1 {
        return;
    }
    let (wi, hi) = (w as i32, h as i32);
    for y in 0..hi {
        for x in 0..wi {
            let dx = if x < r {
                r - x
            } else if x >= wi - r {
                x - (wi - r - 1)
            } else {
                0
            };
            let dy = if y < r {
                r - y
            } else if y >= hi - r {
                y - (hi - r - 1)
            } else {
                0
            };
            if dx * dx + dy * dy > r * r {
                image.get_pixel_mut(x as u32, y as u32).0[3] = 0;
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct MainLayout {
    pub play: Rect,
    pub scenes: Rect,
    pub titles: Option<Rect>,
}

#[derive(Debug, Clone, Copy)]
pub struct ScenesLayout {
    pub cols: usize,
    pub rows: usize,
    pub thumb_w: u32,
    pub thumb_h: u32,
    pub gap_x: i32,
    pub gap_y: i32,
    pub start_x: i32,
    pub start_y: i32,
    pub back: Rect,
}

impl ScenesLayout {
    pub fn cell(&self, index: usize) -> Rect {
        let row = index / self.cols;
        let col = index % self.cols;
        let x = self.start_x + col as i32 * (self.thumb_w as i32 + self.gap_x);
        let y = self.start_y + row as i32 * (self.thumb_h as i32 + self.gap_y);
        Rect::new(x, y, self.thumb_w, self.thumb_h)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TitleListLayout {
    pub cols: usize,
    pub rows: usize,
    pub button_w: u32,
    pub button_h: u32,
    pub gap_x: i32,
    pub gap_y: i32,
    pub start_x: i32,
    pub start_y: i32,
}

impl TitleListLayout {
    pub fn cell(&self, index: usize) -> Rect {
        let row = index / self.cols;
        let col = index % self.cols;
        let x = self.start_x + col as i32 * (self.button_w as i32 + self.gap_x);
        let y = self.start_y + row as i32 * (self.button_h as i32 + self.gap_y);
        Rect::new(x, y, self.button_w, self.button_h)
    }
}

pub fn main_layout(template: MenuTemplate, has_titles: bool) -> MainLayout {
    match template {
        MenuTemplate::Classic => {
            if has_titles {
                MainLayout {
                    play: Rect::new(750, 535, 420, 84),
                    scenes: Rect::new(750, 645, 420, 84),
                    titles: Some(Rect::new(750, 755, 420, 84)),
                }
            } else {
                MainLayout {
                    play: Rect::new(750, 610, 420, 84),
                    scenes: Rect::new(750, 735, 420, 84),
                    titles: None,
                }
            }
        }
        MenuTemplate::Minimal => {
            if has_titles {
                MainLayout {
                    play: Rect::new(140, 560, 420, 72),
                    scenes: Rect::new(140, 648, 420, 72),
                    titles: Some(Rect::new(140, 736, 420, 72)),
                }
            } else {
                MainLayout {
                    play: Rect::new(140, 600, 420, 72),
                    scenes: Rect::new(140, 690, 420, 72),
                    titles: None,
                }
            }
        }
        MenuTemplate::Cinema => {
            let h = 86u32;
            let y = 770i32;
            if has_titles {
                MainLayout {
                    play: Rect::new(360, y, 380, h),
                    scenes: Rect::new(770, y, 380, h),
                    titles: Some(Rect::new(1180, y, 380, h)),
                }
            } else {
                MainLayout {
                    play: Rect::new(524, y, 420, h),
                    scenes: Rect::new(976, y, 420, h),
                    titles: None,
                }
            }
        }
        MenuTemplate::Noir => {
            let (y0, step, h) = if has_titles {
                (535, 110, 82)
            } else {
                (600, 110, 82)
            };
            MainLayout {
                play: Rect::new(700, y0, 520, h),
                scenes: Rect::new(700, y0 + step, 520, h),
                titles: has_titles.then(|| Rect::new(700, y0 + 2 * step, 520, h)),
            }
        }
        MenuTemplate::Ocean => {
            let (y0, step, h) = if has_titles {
                (540, 96, 78)
            } else {
                (600, 96, 78)
            };
            MainLayout {
                play: Rect::new(140, y0, 460, h),
                scenes: Rect::new(140, y0 + step, 460, h),
                titles: has_titles.then(|| Rect::new(140, y0 + 2 * step, 460, h)),
            }
        }
        MenuTemplate::Forest => {
            let (y0, step, h) = if has_titles {
                (510, 118, 84)
            } else {
                (610, 118, 84)
            };
            MainLayout {
                play: Rect::new(1260, y0, 480, h),
                scenes: Rect::new(1260, y0 + step, 480, h),
                titles: has_titles.then(|| Rect::new(1260, y0 + 2 * step, 480, h)),
            }
        }
    }
}

/// Main-menu layout with the optional Special Features and Audio & Subtitles
/// buttons used by v0.4.0 discs. When both are absent this delegates to
/// [`main_layout_with_overrides`] so existing menus keep their exact rects.
#[derive(Debug, Clone, Copy)]
pub struct FullMainLayout {
    pub play: Rect,
    pub scenes: Rect,
    pub titles: Option<Rect>,
    pub special: Option<Rect>,
    pub setup: Option<Rect>,
}

fn main_layout_reflow(template: MenuTemplate, m: usize) -> Vec<Rect> {
    let m = m.max(1) as i32;
    match template {
        MenuTemplate::Cinema => {
            let gap = 22i32;
            let region_x = 100i32;
            let region_w = 1720i32;
            let width = ((region_w - (m - 1) * gap) / m).clamp(240, 420) as u32;
            let total = m * width as i32 + (m - 1) * gap;
            let x0 = region_x + (region_w - total) / 2;
            (0..m)
                .map(|i| Rect::new(x0 + i * (width as i32 + gap), 770, width, 86))
                .collect()
        }
        _ => {
            let (x, w, h, gap, top, bottom) = match template {
                MenuTemplate::Classic => (750, 420, 84, 18, 470, 990),
                MenuTemplate::Minimal => (140, 420, 72, 14, 500, 990),
                MenuTemplate::Noir => (700, 520, 82, 16, 480, 990),
                MenuTemplate::Ocean => (140, 460, 78, 14, 490, 990),
                MenuTemplate::Forest => (1260, 480, 84, 14, 480, 990),
                MenuTemplate::Cinema => unreachable!(),
            };
            let total = m * h + (m - 1) * gap;
            let y0 = top + (bottom - top - total).max(0) / 2;
            (0..m)
                .map(|i| Rect::new(x, y0 + i * (h + gap), w as u32, h as u32))
                .collect()
        }
    }
}

pub fn main_layout_full(
    template: MenuTemplate,
    has_titles: bool,
    has_special: bool,
    has_setup: bool,
    overrides: &MenuLayoutOverrides,
) -> FullMainLayout {
    if !has_special && !has_setup {
        let base = main_layout_with_overrides(template, has_titles, overrides);
        return FullMainLayout {
            play: base.play,
            scenes: base.scenes,
            titles: base.titles,
            special: None,
            setup: None,
        };
    }
    let m = 2 + usize::from(has_titles) + usize::from(has_special) + usize::from(has_setup);
    let rects = main_layout_reflow(template, m);
    let mut full = FullMainLayout {
        play: rects[0],
        scenes: rects[1],
        titles: None,
        special: None,
        setup: None,
    };
    let mut index = 2usize;
    if has_titles {
        full.titles = Some(rects[index]);
        index += 1;
    }
    if has_special {
        full.special = Some(rects[index]);
        index += 1;
    }
    if has_setup {
        full.setup = Some(rects[index]);
    }
    if let Some(rect) = overrides.play {
        full.play = rect_from_override(rect);
    }
    if let Some(rect) = overrides.scenes {
        full.scenes = rect_from_override(rect);
    }
    if full.titles.is_some() {
        if let Some(rect) = overrides.titles {
            full.titles = Some(rect_from_override(rect));
        }
    }
    full
}

/// Extra buttons shown on the multi-title root list (bottom row).
pub fn title_list_extras_layout(
    has_special: bool,
    has_setup: bool,
) -> (Option<Rect>, Option<Rect>) {
    match (has_special, has_setup) {
        (true, true) => (
            Some(Rect::new(588, 900, 360, 68)),
            Some(Rect::new(972, 900, 360, 68)),
        ),
        (true, false) => (Some(Rect::new(770, 900, 380, 68)), None),
        (false, true) => (None, Some(Rect::new(770, 900, 380, 68))),
        (false, false) => (None, None),
    }
}

/// Geometry-based D-pad neighbors for arbitrary rectangles (setup grids,
/// main menus with extra buttons, special-feature page buttons).
pub fn rect_navs(rects: &[Rect]) -> Vec<[Option<usize>; 4]> {
    let centers: Vec<(i32, i32)> = rects
        .iter()
        .map(|r| (r.x as i32 * 2 + r.w as i32, r.y as i32 * 2 + r.h as i32))
        .collect();
    let mut out = vec![[None; 4]; rects.len()];
    for i in 0..rects.len() {
        for d in 0..4 {
            let mut best = i;
            let mut best_score = f32::INFINITY;
            for j in 0..rects.len() {
                if i == j {
                    continue;
                }
                let dx = centers[j].0 - centers[i].0;
                let dy = centers[j].1 - centers[i].1;
                let (primary, secondary) = match d {
                    0 => (-dy, dx.abs()), // up
                    1 => (dy, dx.abs()),  // down
                    2 => (-dx, dy.abs()), // left
                    _ => (dx, dy.abs()),  // right
                };
                if primary <= 0 {
                    continue;
                }
                let score = primary as f32 + 2.0 * secondary as f32;
                if score < best_score {
                    best_score = score;
                    best = j;
                }
            }
            out[i][d] = Some(best);
        }
    }
    out
}

pub fn scenes_layout(template: MenuTemplate, count: usize) -> ScenesLayout {
    let n = count.max(1);
    match template {
        MenuTemplate::Classic => {
            let cols = if n <= 3 { n } else { 3 };
            let rows = n.div_ceil(cols).max(1);
            let thumb_w = 360u32;
            let (thumb_h, gap_y, start_y) = if rows >= 3 {
                (210u32, 24i32, 185i32)
            } else {
                (240u32, 36i32, 205i32)
            };
            let gap_x = 60i32;
            let total_w = cols as i32 * thumb_w as i32 + (cols as i32 - 1) * gap_x;
            ScenesLayout {
                cols,
                rows,
                thumb_w,
                thumb_h,
                gap_x,
                gap_y,
                start_x: (1920 - total_w) / 2,
                start_y,
                back: Rect::new(810, 985, 300, 70),
            }
        }
        MenuTemplate::Minimal => {
            let cols = if n <= 2 {
                n
            } else if n <= 4 {
                2
            } else {
                3
            };
            let rows = n.div_ceil(cols).max(1);
            let thumb_w = 360u32;
            let thumb_h = if cols <= 2 { 230 } else { 200 };
            let gap_x = 48i32;
            let gap_y = 26i32;
            ScenesLayout {
                cols,
                rows,
                thumb_w,
                thumb_h,
                gap_x,
                gap_y,
                start_x: 120,
                start_y: 205,
                back: Rect::new(120, 950, 280, 64),
            }
        }
        MenuTemplate::Cinema => {
            let cols = if n <= 3 { n } else { 3 };
            let rows = n.div_ceil(cols).max(1);
            let thumb_w = 360u32;
            let thumb_h = if rows >= 3 { 190 } else { 220 };
            let gap_x = 60i32;
            let gap_y = 26i32;
            let total_w = cols as i32 * thumb_w as i32 + (cols as i32 - 1) * gap_x;
            ScenesLayout {
                cols,
                rows,
                thumb_w,
                thumb_h,
                gap_x,
                gap_y,
                start_x: (1920 - total_w) / 2,
                start_y: 220,
                back: Rect::new(820, 905, 280, 64),
            }
        }
        MenuTemplate::Noir => {
            let cols = if n <= 3 { n } else { 3 };
            let rows = n.div_ceil(cols).max(1);
            let thumb_w = 360u32;
            let thumb_h = if rows >= 3 { 204 } else { 232 };
            let gap_x = 56i32;
            let gap_y = if rows >= 3 { 22 } else { 32 };
            let total_w = cols as i32 * thumb_w as i32 + (cols as i32 - 1) * gap_x;
            ScenesLayout {
                cols,
                rows,
                thumb_w,
                thumb_h,
                gap_x,
                gap_y,
                start_x: (1920 - total_w) / 2,
                start_y: if rows >= 3 { 180 } else { 202 },
                back: Rect::new(810, 952, 300, 64),
            }
        }
        MenuTemplate::Ocean => {
            let cols = if n <= 3 { n } else { 3 };
            let rows = n.div_ceil(cols).max(1);
            let thumb_w = 350u32;
            let thumb_h = if rows >= 3 { 188 } else { 214 };
            let gap_x = 48i32;
            let gap_y = 22i32;
            let total_w = cols as i32 * thumb_w as i32 + (cols as i32 - 1) * gap_x;
            ScenesLayout {
                cols,
                rows,
                thumb_w,
                thumb_h,
                gap_x,
                gap_y,
                start_x: (1920 - total_w) / 2,
                start_y: if rows >= 3 { 190 } else { 212 },
                back: Rect::new(120, 952, 280, 62),
            }
        }
        MenuTemplate::Forest => {
            let cols = if n <= 3 { n } else { 3 };
            let rows = n.div_ceil(cols).max(1);
            let thumb_w = 356u32;
            let thumb_h = if rows >= 3 { 186 } else { 212 };
            let gap_x = 52i32;
            let gap_y = 22i32;
            let total_w = cols as i32 * thumb_w as i32 + (cols as i32 - 1) * gap_x;
            ScenesLayout {
                cols,
                rows,
                thumb_w,
                thumb_h,
                gap_x,
                gap_y,
                start_x: (1920 - total_w) / 2,
                start_y: if rows >= 3 { 198 } else { 218 },
                back: Rect::new(1520, 958, 300, 64),
            }
        }
    }
}

pub fn title_list_layout(template: MenuTemplate, count: usize) -> TitleListLayout {
    let n = count.max(1);
    match template {
        MenuTemplate::Classic => {
            let cols = if n <= 3 { n } else { 3 };
            let rows = n.div_ceil(cols).max(1);
            let button_w = if cols == 1 { 520 } else { 440 };
            let button_h = 82u32;
            let gap_x = 36i32;
            let gap_y = 24i32;
            let total_w = cols as i32 * button_w as i32 + (cols as i32 - 1) * gap_x;
            TitleListLayout {
                cols,
                rows,
                button_w,
                button_h,
                gap_x,
                gap_y,
                start_x: (1920 - total_w) / 2,
                start_y: 390,
            }
        }
        MenuTemplate::Minimal => {
            let cols = if n <= 5 { 1 } else { 2 };
            let rows = n.div_ceil(cols).max(1);
            let button_w = if cols == 1 { 560 } else { 500 };
            let button_h = 74u32;
            let gap_x = 48i32;
            let gap_y = 18i32;
            TitleListLayout {
                cols,
                rows,
                button_w,
                button_h,
                gap_x,
                gap_y,
                start_x: 140,
                start_y: 330,
            }
        }
        MenuTemplate::Cinema => {
            let cols = if n <= 4 { 2 } else { 3 };
            let rows = n.div_ceil(cols).max(1);
            let button_w = if cols == 2 { 460 } else { 380 };
            let button_h = 82u32;
            let gap_x = 40i32;
            let gap_y = 26i32;
            let total_w = cols as i32 * button_w as i32 + (cols as i32 - 1) * gap_x;
            TitleListLayout {
                cols,
                rows,
                button_w,
                button_h,
                gap_x,
                gap_y,
                start_x: (1920 - total_w) / 2,
                start_y: 360,
            }
        }
        MenuTemplate::Noir => {
            let cols = if n <= 4 { 2 } else { 3 };
            let rows = n.div_ceil(cols).max(1);
            let button_w = if cols == 2 { 480 } else { 400 };
            let button_h = 80u32;
            let gap_x = 32i32;
            let gap_y = 24i32;
            let total_w = cols as i32 * button_w as i32 + (cols as i32 - 1) * gap_x;
            TitleListLayout {
                cols,
                rows,
                button_w,
                button_h,
                gap_x,
                gap_y,
                start_x: (1920 - total_w) / 2,
                start_y: 360,
            }
        }
        MenuTemplate::Ocean => {
            let cols = if n <= 5 { 1 } else { 2 };
            let rows = n.div_ceil(cols).max(1);
            let button_w = if cols == 1 { 520 } else { 460 };
            let button_h = 76u32;
            let gap_x = 36i32;
            let gap_y = 18i32;
            TitleListLayout {
                cols,
                rows,
                button_w,
                button_h,
                gap_x,
                gap_y,
                start_x: 140,
                start_y: 340,
            }
        }
        MenuTemplate::Forest => {
            let cols = if n <= 3 { 1 } else { 2 };
            let rows = n.div_ceil(cols).max(1);
            let button_w = if cols == 1 { 520 } else { 440 };
            let button_h = 80u32;
            let gap_x = 36i32;
            let gap_y = 22i32;
            let total_w = cols as i32 * button_w as i32 + (cols as i32 - 1) * gap_x;
            TitleListLayout {
                cols,
                rows,
                button_w,
                button_h,
                gap_x,
                gap_y,
                start_x: (1920 - total_w) / 2,
                start_y: 380,
            }
        }
    }
}

fn rect_from_override(value: [u16; 4]) -> Rect {
    let [x, y, w, h] = value;
    Rect { x, y, w, h }
}

/// Main-menu layout with optional user-positioned button rectangles.
pub fn main_layout_with_overrides(
    template: MenuTemplate,
    has_titles: bool,
    overrides: &MenuLayoutOverrides,
) -> MainLayout {
    let mut layout = main_layout(template, has_titles);
    if let Some(rect) = overrides.play {
        layout.play = rect_from_override(rect);
    }
    if let Some(rect) = overrides.scenes {
        layout.scenes = rect_from_override(rect);
    }
    if layout.titles.is_some() {
        if let Some(rect) = overrides.titles {
            layout.titles = Some(rect_from_override(rect));
        }
    }
    layout
}

/// Scenes-menu layout with an optional user-positioned Back button.
pub fn scenes_layout_with_overrides(
    template: MenuTemplate,
    count: usize,
    overrides: &MenuLayoutOverrides,
) -> ScenesLayout {
    let mut layout = scenes_layout(template, count);
    if let Some(rect) = overrides.back {
        layout.back = rect_from_override(rect);
    }
    layout
}

struct FittedBlock {
    heading_size: f32,
    heading_lines: Vec<String>,
    subtitle: String,
    subtitle_size: f32,
}

fn fit_single_line(
    canvas: &Canvas,
    text: &str,
    desired: f32,
    min_size: f32,
    max_width: f32,
    bold: bool,
) -> (String, f32) {
    let text = text.replace('\n', " ");
    if text.trim().is_empty() {
        return (String::new(), desired);
    }
    let size = canvas.fit_text_size(&text, desired, min_size, max_width, bold);
    let fitted = if canvas.text_width(&text, size, bold) > max_width {
        canvas.ellipsize(&text, max_width, size, bold)
    } else {
        text
    };
    (fitted, size)
}

fn fit_heading(
    canvas: &Canvas,
    heading: &str,
    base_size: f32,
    min_size: f32,
    max_width: f32,
    max_height: f32,
) -> (f32, Vec<String>, f32) {
    if heading.trim().is_empty() {
        return (base_size, Vec::new(), 0.0);
    }
    let min_size = min_size.min(base_size);
    let mut size = base_size;
    loop {
        let mut lines = canvas.wrap_text(heading, max_width, size, true);
        let line_height = canvas.line_height(size, true);
        if lines.len() <= 2 {
            let height = line_height * lines.len() as f32;
            if height <= max_height || size <= min_size {
                return (size, lines, height);
            }
        }
        if size <= min_size {
            lines.truncate(2);
            if let Some(last) = lines.last_mut() {
                *last = canvas.ellipsize(last, max_width, size, true);
            }
            let height = line_height * lines.len() as f32;
            return (size, lines, height);
        }
        size = (size - 1.0).max(min_size);
    }
}

#[allow(clippy::too_many_arguments)]
fn fit_block(
    canvas: &Canvas,
    heading: &str,
    base_heading: f32,
    heading_min: f32,
    heading_width: f32,
    available_height: f32,
    subtitle: &str,
    base_subtitle: f32,
    subtitle_min: f32,
    subtitle_width: f32,
    fixed_reserve: f32,
) -> FittedBlock {
    let (subtitle, subtitle_size) = fit_single_line(
        canvas,
        subtitle,
        base_subtitle,
        subtitle_min,
        subtitle_width,
        false,
    );
    let subtitle_height = if subtitle.is_empty() {
        0.0
    } else {
        canvas.line_height(subtitle_size, false)
    };
    let max_heading = (available_height - fixed_reserve - subtitle_height).max(1.0);
    let (heading_size, heading_lines, _) = fit_heading(
        canvas,
        heading,
        base_heading,
        heading_min,
        heading_width,
        max_heading,
    );
    FittedBlock {
        heading_size,
        heading_lines,
        subtitle,
        subtitle_size,
    }
}

fn draw_heading_lines(
    canvas: &mut Canvas,
    lines: &[String],
    size: f32,
    x: i32,
    top: i32,
    width: i32,
    color: [u8; 4],
    center: bool,
) -> i32 {
    if lines.is_empty() {
        return top;
    }
    let line_height = canvas.line_height(size, true).round() as i32;
    let mut y = top;
    for line in lines {
        canvas.draw_text_shadow(line, x, y, width, size, color, true, center);
        y += line_height;
    }
    y
}

fn fit_button_label(
    canvas: &Canvas,
    label: &str,
    width: u32,
    desired_size: f32,
) -> (f32, Vec<String>) {
    let max_width = (width as f32 - 28.0).max(16.0);
    let min_size = (desired_size * 0.45).max(11.0);
    let mut size = desired_size;
    while size > min_size && canvas.text_width(label, size, true) > max_width {
        size = (size - 1.0).max(min_size);
    }
    let mut lines = canvas.wrap_text(label, max_width, size, true);
    if lines.len() > 2 {
        lines.truncate(2);
        if let Some(last) = lines.last_mut() {
            *last = canvas.ellipsize(last, max_width, size, true);
        }
    }
    (size, lines)
}

fn draw_button_label(
    canvas: &mut Canvas,
    label: &str,
    width: u32,
    height: u32,
    desired_size: f32,
    color: [u8; 4],
) {
    let (size, lines) = fit_button_label(canvas, label, width, desired_size);
    let line_height = canvas.line_height(size, true).round() as i32;
    let total_height = line_height * lines.len() as i32;
    let mut y = ((height as i32 - total_height) / 2) - 1;
    for line in &lines {
        canvas.draw_text_shadow(line, 0, y, width as i32, size, color, true, true);
        y += line_height;
    }
}

pub fn paint_main_background(
    theme: MenuTheme,
    base: &Canvas,
    heading: &str,
    subtitle: &str,
) -> Canvas {
    let mut canvas = Canvas::new(LOGICAL_WIDTH, LOGICAL_HEIGHT);
    canvas.image = base.image.clone();
    let a = accent(theme);
    let extra = theme.background_dim;
    let default_heading = with_alpha(template_heading(theme.template), 255);
    match theme.template {
        MenuTemplate::Classic => {
            canvas.darken((0.08 + extra).clamp(0.0, 0.95));
            let block = fit_block(
                &canvas,
                heading,
                theme.heading_size(72.0),
                22.0,
                1840.0,
                176.0,
                subtitle,
                30.0,
                18.0,
                1800.0,
                16.0,
            );
            let bottom = draw_heading_lines(
                &mut canvas,
                &block.heading_lines,
                block.heading_size,
                0,
                190,
                LOGICAL_WIDTH as i32,
                heading_color(theme, default_heading),
                true,
            );
            let rule_y = bottom + 4;
            rounded_rect(
                &mut canvas.image,
                906,
                rule_y,
                108,
                4,
                2,
                with_alpha(a, 235),
                None,
                0,
            );
            if !block.subtitle.is_empty() {
                canvas.draw_text(
                    &block.subtitle,
                    0,
                    rule_y + 12,
                    LOGICAL_WIDTH as i32,
                    block.subtitle_size,
                    [195, 210, 230, 255],
                    false,
                    true,
                );
            }
        }
        MenuTemplate::Minimal => {
            canvas.darken((0.30 + extra).clamp(0.0, 0.95));
            rounded_rect(
                &mut canvas.image,
                92,
                150,
                6,
                170,
                3,
                with_alpha(a, 235),
                None,
                0,
            );
            let block = fit_block(
                &canvas,
                heading,
                theme.heading_size(62.0),
                20.0,
                1600.0,
                166.0,
                subtitle,
                27.0,
                16.0,
                1500.0,
                8.0,
            );
            let bottom = draw_heading_lines(
                &mut canvas,
                &block.heading_lines,
                block.heading_size,
                122,
                140,
                1600,
                heading_color(theme, default_heading),
                false,
            );
            if !block.subtitle.is_empty() {
                canvas.draw_text(
                    &block.subtitle,
                    124,
                    bottom + 8,
                    1500,
                    block.subtitle_size,
                    [200, 188, 160, 255],
                    false,
                    false,
                );
            }
        }
        MenuTemplate::Cinema => {
            canvas.darken((0.18 + extra).clamp(0.0, 0.95));
            rounded_rect(
                &mut canvas.image,
                0,
                0,
                LOGICAL_WIDTH as i32,
                96,
                0,
                [6, 4, 6, 235],
                None,
                0,
            );
            rounded_rect(
                &mut canvas.image,
                0,
                984,
                LOGICAL_WIDTH as i32,
                96,
                0,
                [6, 4, 6, 235],
                None,
                0,
            );
            let block = fit_block(
                &canvas,
                heading,
                theme.heading_size(76.0),
                24.0,
                1840.0,
                181.0,
                subtitle,
                29.0,
                18.0,
                1800.0,
                20.0,
            );
            let bottom = draw_heading_lines(
                &mut canvas,
                &block.heading_lines,
                block.heading_size,
                0,
                155,
                LOGICAL_WIDTH as i32,
                heading_color(theme, default_heading),
                true,
            );
            let rule_y = bottom + 8;
            rounded_rect(
                &mut canvas.image,
                900,
                rule_y,
                120,
                4,
                2,
                with_alpha(a, 255),
                None,
                0,
            );
            if !block.subtitle.is_empty() {
                canvas.draw_text(
                    &block.subtitle,
                    0,
                    rule_y + 12,
                    LOGICAL_WIDTH as i32,
                    block.subtitle_size,
                    [220, 190, 150, 255],
                    false,
                    true,
                );
            }
        }
        MenuTemplate::Noir => {
            canvas.darken((0.34 + extra).clamp(0.0, 0.95));
            rounded_rect(
                &mut canvas.image,
                0,
                0,
                LOGICAL_WIDTH as i32,
                56,
                0,
                [4, 4, 7, 225],
                None,
                0,
            );
            rounded_rect(
                &mut canvas.image,
                0,
                1024,
                LOGICAL_WIDTH as i32,
                56,
                0,
                [4, 4, 7, 225],
                None,
                0,
            );
            let block = fit_block(
                &canvas,
                heading,
                theme.heading_size(72.0),
                22.0,
                1840.0,
                178.0,
                subtitle,
                28.0,
                17.0,
                1800.0,
                20.0,
            );
            let bottom = draw_heading_lines(
                &mut canvas,
                &block.heading_lines,
                block.heading_size,
                0,
                158,
                LOGICAL_WIDTH as i32,
                heading_color(theme, default_heading),
                true,
            );
            let rule_y = bottom + 8;
            rounded_rect(
                &mut canvas.image,
                902,
                rule_y,
                116,
                4,
                2,
                with_alpha(a, 255),
                None,
                0,
            );
            if !block.subtitle.is_empty() {
                canvas.draw_text(
                    &block.subtitle,
                    0,
                    rule_y + 12,
                    LOGICAL_WIDTH as i32,
                    block.subtitle_size,
                    [188, 184, 178, 255],
                    false,
                    true,
                );
            }
        }
        MenuTemplate::Ocean => {
            canvas.darken((0.24 + extra).clamp(0.0, 0.95));
            rounded_rect(
                &mut canvas.image,
                1080,
                150,
                700,
                800,
                28,
                [4, 20, 30, 90],
                Some(with_alpha(a, 110)),
                2,
            );
            rounded_rect(
                &mut canvas.image,
                0,
                1008,
                LOGICAL_WIDTH as i32,
                72,
                0,
                [4, 18, 28, 190],
                None,
                0,
            );
            let block = fit_block(
                &canvas,
                heading,
                theme.heading_size(70.0),
                22.0,
                900.0,
                166.0,
                subtitle,
                28.0,
                17.0,
                900.0,
                17.0,
            );
            let bottom = draw_heading_lines(
                &mut canvas,
                &block.heading_lines,
                block.heading_size,
                140,
                150,
                900,
                heading_color(theme, default_heading),
                false,
            );
            let rule_y = bottom + 6;
            rounded_rect(
                &mut canvas.image,
                140,
                rule_y,
                140,
                5,
                2,
                with_alpha(a, 245),
                None,
                0,
            );
            if !block.subtitle.is_empty() {
                canvas.draw_text(
                    &block.subtitle,
                    140,
                    rule_y + 11,
                    900,
                    block.subtitle_size,
                    [170, 212, 220, 255],
                    false,
                    false,
                );
            }
        }
        MenuTemplate::Forest => {
            canvas.darken((0.22 + extra).clamp(0.0, 0.95));
            rounded_rect(
                &mut canvas.image,
                120,
                150,
                920,
                790,
                24,
                [8, 24, 16, 95],
                Some(with_alpha(a, 105)),
                2,
            );
            rounded_rect(
                &mut canvas.image,
                0,
                1010,
                LOGICAL_WIDTH as i32,
                70,
                0,
                [6, 20, 12, 190],
                None,
                0,
            );
            let block = fit_block(
                &canvas,
                heading,
                theme.heading_size(66.0),
                20.0,
                660.0,
                206.0,
                subtitle,
                26.0,
                16.0,
                660.0,
                16.0,
            );
            let bottom = draw_heading_lines(
                &mut canvas,
                &block.heading_lines,
                block.heading_size,
                1140,
                150,
                660,
                heading_color(theme, default_heading),
                true,
            );
            let rule_y = bottom + 6;
            rounded_rect(
                &mut canvas.image,
                1395,
                rule_y,
                150,
                4,
                2,
                with_alpha(a, 245),
                None,
                0,
            );
            if !block.subtitle.is_empty() {
                canvas.draw_text(
                    &block.subtitle,
                    1140,
                    rule_y + 10,
                    660,
                    block.subtitle_size,
                    [190, 212, 182, 255],
                    false,
                    true,
                );
            }
        }
    }
    canvas
}

pub fn paint_scenes_background(
    theme: MenuTheme,
    base: &Canvas,
    heading: &str,
    subtitle: &str,
) -> Canvas {
    let mut canvas = Canvas::new(LOGICAL_WIDTH, LOGICAL_HEIGHT);
    canvas.image = base.image.clone();
    let a = accent(theme);
    let extra = theme.background_dim;
    let default_heading = with_alpha(template_heading(theme.template), 255);
    match theme.template {
        MenuTemplate::Classic => {
            canvas.darken((0.18 + extra).clamp(0.0, 0.95));
            rounded_rect(
                &mut canvas.image,
                68,
                74,
                5,
                58,
                2,
                with_alpha(a, 235),
                None,
                0,
            );
            let block = fit_block(
                &canvas,
                heading,
                theme.heading_size(54.0),
                18.0,
                1720.0,
                103.0,
                subtitle,
                26.0,
                15.0,
                1720.0,
                8.0,
            );
            let bottom = draw_heading_lines(
                &mut canvas,
                &block.heading_lines,
                block.heading_size,
                100,
                70,
                1720,
                heading_color(theme, default_heading),
                false,
            );
            if !block.subtitle.is_empty() {
                canvas.draw_text(
                    &block.subtitle,
                    100,
                    bottom + 8,
                    1720,
                    block.subtitle_size,
                    [190, 205, 225, 255],
                    false,
                    false,
                );
            }
        }
        MenuTemplate::Minimal => {
            canvas.darken((0.30 + extra).clamp(0.0, 0.95));
            rounded_rect(
                &mut canvas.image,
                92,
                62,
                6,
                68,
                3,
                with_alpha(a, 235),
                None,
                0,
            );
            let block = fit_block(
                &canvas,
                heading,
                theme.heading_size(48.0),
                18.0,
                1600.0,
                141.0,
                subtitle,
                24.0,
                15.0,
                1500.0,
                8.0,
            );
            let bottom = draw_heading_lines(
                &mut canvas,
                &block.heading_lines,
                block.heading_size,
                122,
                48,
                1600,
                heading_color(theme, default_heading),
                false,
            );
            if !block.subtitle.is_empty() {
                canvas.draw_text(
                    &block.subtitle,
                    124,
                    bottom + 8,
                    1500,
                    block.subtitle_size,
                    [200, 188, 160, 255],
                    false,
                    false,
                );
            }
        }
        MenuTemplate::Cinema => {
            canvas.darken((0.18 + extra).clamp(0.0, 0.95));
            rounded_rect(
                &mut canvas.image,
                0,
                0,
                LOGICAL_WIDTH as i32,
                96,
                0,
                [6, 4, 6, 235],
                None,
                0,
            );
            rounded_rect(
                &mut canvas.image,
                0,
                984,
                LOGICAL_WIDTH as i32,
                96,
                0,
                [6, 4, 6, 235],
                None,
                0,
            );
            let block = fit_block(
                &canvas,
                heading,
                theme.heading_size(54.0),
                20.0,
                1840.0,
                156.0,
                subtitle,
                25.0,
                15.0,
                1800.0,
                20.0,
            );
            let bottom = draw_heading_lines(
                &mut canvas,
                &block.heading_lines,
                block.heading_size,
                0,
                48,
                LOGICAL_WIDTH as i32,
                heading_color(theme, default_heading),
                true,
            );
            let rule_y = bottom + 8;
            rounded_rect(
                &mut canvas.image,
                900,
                rule_y,
                120,
                4,
                2,
                with_alpha(a, 255),
                None,
                0,
            );
            if !block.subtitle.is_empty() {
                canvas.draw_text(
                    &block.subtitle,
                    0,
                    rule_y + 12,
                    LOGICAL_WIDTH as i32,
                    block.subtitle_size,
                    [220, 190, 150, 255],
                    false,
                    true,
                );
            }
        }
        MenuTemplate::Noir => {
            canvas.darken((0.34 + extra).clamp(0.0, 0.95));
            rounded_rect(
                &mut canvas.image,
                0,
                0,
                LOGICAL_WIDTH as i32,
                172,
                0,
                [5, 5, 8, 225],
                None,
                0,
            );
            rounded_rect(
                &mut canvas.image,
                0,
                1016,
                LOGICAL_WIDTH as i32,
                64,
                0,
                [5, 5, 8, 225],
                None,
                0,
            );
            let block = fit_block(
                &canvas,
                heading,
                theme.heading_size(46.0),
                18.0,
                1600.0,
                134.0,
                subtitle,
                24.0,
                15.0,
                1500.0,
                16.0,
            );
            let bottom = draw_heading_lines(
                &mut canvas,
                &block.heading_lines,
                block.heading_size,
                100,
                34,
                1600,
                heading_color(theme, default_heading),
                false,
            );
            let rule_y = bottom + 6;
            rounded_rect(
                &mut canvas.image,
                100,
                rule_y,
                96,
                4,
                2,
                with_alpha(a, 255),
                None,
                0,
            );
            if !block.subtitle.is_empty() {
                canvas.draw_text(
                    &block.subtitle,
                    100,
                    rule_y + 10,
                    1500,
                    block.subtitle_size,
                    [188, 184, 178, 255],
                    false,
                    false,
                );
            }
        }
        MenuTemplate::Ocean => {
            canvas.darken((0.24 + extra).clamp(0.0, 0.95));
            rounded_rect(
                &mut canvas.image,
                0,
                0,
                LOGICAL_WIDTH as i32,
                178,
                0,
                [5, 20, 30, 185],
                None,
                0,
            );
            rounded_rect(
                &mut canvas.image,
                0,
                1010,
                LOGICAL_WIDTH as i32,
                70,
                0,
                [4, 18, 28, 190],
                None,
                0,
            );
            let block = fit_block(
                &canvas,
                heading,
                theme.heading_size(48.0),
                18.0,
                1600.0,
                130.0,
                subtitle,
                24.0,
                15.0,
                1500.0,
                16.0,
            );
            let bottom = draw_heading_lines(
                &mut canvas,
                &block.heading_lines,
                block.heading_size,
                140,
                38,
                1600,
                heading_color(theme, default_heading),
                false,
            );
            let rule_y = bottom + 6;
            rounded_rect(
                &mut canvas.image,
                140,
                rule_y,
                140,
                4,
                2,
                with_alpha(a, 250),
                None,
                0,
            );
            if !block.subtitle.is_empty() {
                canvas.draw_text(
                    &block.subtitle,
                    140,
                    rule_y + 10,
                    1500,
                    block.subtitle_size,
                    [170, 212, 220, 255],
                    false,
                    false,
                );
            }
        }
        MenuTemplate::Forest => {
            canvas.darken((0.22 + extra).clamp(0.0, 0.95));
            rounded_rect(
                &mut canvas.image,
                0,
                0,
                LOGICAL_WIDTH as i32,
                178,
                0,
                [7, 23, 14, 195],
                None,
                0,
            );
            rounded_rect(
                &mut canvas.image,
                0,
                1012,
                LOGICAL_WIDTH as i32,
                68,
                0,
                [6, 20, 12, 190],
                None,
                0,
            );
            let block = fit_block(
                &canvas,
                heading,
                theme.heading_size(50.0),
                18.0,
                1840.0,
                134.0,
                subtitle,
                24.0,
                15.0,
                1800.0,
                16.0,
            );
            let bottom = draw_heading_lines(
                &mut canvas,
                &block.heading_lines,
                block.heading_size,
                0,
                34,
                LOGICAL_WIDTH as i32,
                heading_color(theme, default_heading),
                true,
            );
            let rule_y = bottom + 6;
            rounded_rect(
                &mut canvas.image,
                900,
                rule_y,
                120,
                4,
                2,
                with_alpha(a, 250),
                None,
                0,
            );
            if !block.subtitle.is_empty() {
                canvas.draw_text(
                    &block.subtitle,
                    0,
                    rule_y + 10,
                    LOGICAL_WIDTH as i32,
                    block.subtitle_size,
                    [190, 212, 182, 255],
                    false,
                    true,
                );
            }
        }
    }
    canvas
}

pub fn render_button(
    theme: MenuTheme,
    label: &str,
    focused: bool,
    width: u32,
    height: u32,
) -> RgbaImage {
    let mut canvas = Canvas::new(width, height);
    let a = accent(theme);
    let (fill, border, border_w, radius, text_color, text_size) = match theme.template {
        MenuTemplate::Classic => {
            if focused {
                (
                    with_alpha(a, 235),
                    with_alpha(lighten(a, 0.78), 255),
                    4,
                    theme.radius(14),
                    contrast_text(a),
                    34.0,
                )
            } else {
                (
                    [18, 26, 44, 218],
                    with_alpha(mix_rgb([150, 174, 205], a, 0.28), 220),
                    2,
                    theme.radius(14),
                    [255, 255, 255, 255],
                    32.0,
                )
            }
        }
        MenuTemplate::Minimal => {
            if focused {
                (
                    with_alpha(a, 245),
                    with_alpha(lighten(a, 0.65), 255),
                    3,
                    theme.radius(4),
                    contrast_text(a),
                    30.0,
                )
            } else {
                (
                    [12, 16, 22, 210],
                    with_alpha(mix_rgb([170, 150, 100], a, 0.35), 210),
                    2,
                    theme.radius(4),
                    [232, 228, 216, 255],
                    28.0,
                )
            }
        }
        MenuTemplate::Cinema => {
            if focused {
                (
                    with_alpha(a, 245),
                    with_alpha(lighten(a, 0.6), 255),
                    3,
                    theme.radius(8),
                    contrast_text(a),
                    33.0,
                )
            } else {
                (
                    [34, 15, 18, 230],
                    with_alpha(mix_rgb([190, 150, 90], a, 0.35), 230),
                    2,
                    theme.radius(8),
                    [255, 240, 215, 255],
                    31.0,
                )
            }
        }
        MenuTemplate::Noir => {
            if focused {
                (
                    with_alpha(a, 240),
                    with_alpha(lighten(a, 0.85), 255),
                    3,
                    theme.radius(2),
                    contrast_text(a),
                    32.0,
                )
            } else {
                (
                    [14, 14, 17, 232],
                    with_alpha(mix_rgb([92, 92, 100], a, 0.35), 230),
                    2,
                    theme.radius(2),
                    [236, 234, 228, 255],
                    30.0,
                )
            }
        }
        MenuTemplate::Ocean => {
            if focused {
                (
                    with_alpha(a, 240),
                    with_alpha(lighten(a, 0.7), 255),
                    3,
                    theme.radius(18),
                    contrast_text(a),
                    32.0,
                )
            } else {
                (
                    [8, 30, 44, 222],
                    with_alpha(mix_rgb([60, 140, 156], a, 0.4), 220),
                    2,
                    theme.radius(18),
                    [228, 248, 250, 255],
                    30.0,
                )
            }
        }
        MenuTemplate::Forest => {
            if focused {
                (
                    with_alpha(a, 240),
                    with_alpha(lighten(a, 0.7), 255),
                    3,
                    theme.radius(14),
                    contrast_text(a),
                    32.0,
                )
            } else {
                (
                    [14, 32, 22, 225],
                    with_alpha(mix_rgb([90, 130, 100], a, 0.4), 220),
                    2,
                    theme.radius(14),
                    [238, 244, 228, 255],
                    30.0,
                )
            }
        }
    };
    rounded_rect(
        &mut canvas.image,
        2,
        2,
        width as i32 - 4,
        height as i32 - 4,
        radius,
        fill,
        Some(border),
        border_w,
    );
    draw_button_label(&mut canvas, label, width, height, text_size, text_color);
    canvas.image
}

pub fn render_scene_button(
    theme: MenuTheme,
    thumbnail: &RgbaImage,
    label: &str,
    focused: bool,
    width: u32,
    height: u32,
) -> RgbaImage {
    let mut canvas = Canvas::new(width, height);
    let a = accent(theme);
    let (fill, border, border_w, radius, label_color, label_size, thumb_h) = match theme.template {
        MenuTemplate::Classic => {
            let radius = theme.radius(12);
            if focused {
                (
                    with_alpha(a, 210),
                    with_alpha(lighten(a, 0.8), 255),
                    4,
                    radius,
                    [245, 248, 255, 255],
                    24.0,
                    height.saturating_sub(44),
                )
            } else {
                (
                    [12, 18, 30, 220],
                    with_alpha(mix_rgb([125, 150, 180], a, 0.3), 210),
                    2,
                    radius,
                    [245, 248, 255, 255],
                    24.0,
                    height.saturating_sub(44),
                )
            }
        }
        MenuTemplate::Minimal => {
            let radius = theme.radius(4);
            if focused {
                (
                    with_alpha(mix_rgb([12, 14, 18], a, 0.6), 215),
                    with_alpha(lighten(a, 0.65), 255),
                    3,
                    radius,
                    [255, 252, 240, 255],
                    22.0,
                    height.saturating_sub(40),
                )
            } else {
                (
                    [12, 14, 18, 225],
                    with_alpha(mix_rgb([150, 130, 90], a, 0.35), 210),
                    2,
                    radius,
                    [225, 220, 208, 255],
                    22.0,
                    height.saturating_sub(40),
                )
            }
        }
        MenuTemplate::Cinema => {
            let radius = theme.radius(8);
            if focused {
                (
                    with_alpha(mix_rgb([26, 12, 14], a, 0.6), 225),
                    with_alpha(lighten(a, 0.55), 255),
                    3,
                    radius,
                    [255, 240, 215, 255],
                    22.0,
                    height.saturating_sub(44),
                )
            } else {
                (
                    [26, 12, 14, 230],
                    with_alpha(mix_rgb([185, 140, 80], a, 0.35), 215),
                    2,
                    radius,
                    [255, 240, 215, 255],
                    22.0,
                    height.saturating_sub(44),
                )
            }
        }
        MenuTemplate::Noir => {
            let radius = theme.radius(2);
            if focused {
                (
                    with_alpha(mix_rgb([10, 10, 13], a, 0.55), 232),
                    with_alpha(lighten(a, 0.82), 255),
                    3,
                    radius,
                    [244, 241, 235, 255],
                    22.0,
                    height.saturating_sub(42),
                )
            } else {
                (
                    [12, 12, 15, 232],
                    with_alpha(mix_rgb([78, 78, 88], a, 0.3), 225),
                    2,
                    radius,
                    [244, 241, 235, 255],
                    22.0,
                    height.saturating_sub(42),
                )
            }
        }
        MenuTemplate::Ocean => {
            let radius = theme.radius(18);
            if focused {
                (
                    with_alpha(mix_rgb([8, 26, 38], a, 0.5), 230),
                    with_alpha(lighten(a, 0.6), 255),
                    3,
                    radius,
                    [226, 246, 250, 255],
                    22.0,
                    height.saturating_sub(44),
                )
            } else {
                (
                    [8, 26, 38, 228],
                    with_alpha(mix_rgb([44, 108, 124], a, 0.4), 220),
                    2,
                    radius,
                    [226, 246, 250, 255],
                    22.0,
                    height.saturating_sub(44),
                )
            }
        }
        MenuTemplate::Forest => {
            let radius = theme.radius(14);
            if focused {
                (
                    with_alpha(mix_rgb([12, 26, 18], a, 0.5), 230),
                    with_alpha(lighten(a, 0.55), 255),
                    3,
                    radius,
                    [238, 244, 228, 255],
                    22.0,
                    height.saturating_sub(44),
                )
            } else {
                (
                    [12, 26, 18, 228],
                    with_alpha(mix_rgb([78, 116, 88], a, 0.4), 220),
                    2,
                    radius,
                    [238, 244, 228, 255],
                    22.0,
                    height.saturating_sub(44),
                )
            }
        }
    };
    rounded_rect(
        &mut canvas.image,
        2,
        2,
        width as i32 - 4,
        height as i32 - 4,
        radius,
        fill,
        Some(border),
        border_w,
    );
    let thumb_w = width.saturating_sub(12).max(1);
    let thumb_px_h = thumb_h.saturating_sub(6).max(1);
    let mut thumb = imageops::resize(
        thumbnail,
        thumb_w,
        thumb_px_h,
        imageops::FilterType::Lanczos3,
    );
    round_corners(&mut thumb, (radius - 4).max(0) as u32);
    imageops::overlay(&mut canvas.image, &thumb, 6, 6);
    let max_label_width = (width as f32 - 16.0).max(16.0);
    let fitted_label = if canvas.text_width(label, label_size, false) > max_label_width {
        canvas.ellipsize(label, max_label_width, label_size, false)
    } else {
        label.to_string()
    };
    canvas.draw_text(
        &fitted_label,
        0,
        thumb_h as i32 + 4,
        width as i32,
        label_size,
        label_color,
        false,
        true,
    );
    canvas.image
}

pub fn scale_button_to_rect(
    theme: MenuTheme,
    label: &str,
    focused: bool,
    logical: Rect,
    resolution: OutputResolution,
) -> RgbaImage {
    let img = render_button(theme, label, focused, logical.w as u32, logical.h as u32);
    let target = logical.scaled(resolution);
    if target.w as u32 == img.width() && target.h as u32 == img.height() {
        img
    } else {
        imageops::resize(
            &img,
            target.w as u32,
            target.h as u32,
            imageops::FilterType::Lanczos3,
        )
    }
}

pub fn scale_scene_button_to_rect(
    theme: MenuTheme,
    thumbnail: &RgbaImage,
    label: &str,
    focused: bool,
    logical: Rect,
    resolution: OutputResolution,
) -> RgbaImage {
    let img = render_scene_button(
        theme,
        thumbnail,
        label,
        focused,
        logical.w as u32,
        logical.h as u32,
    );
    let target = logical.scaled(resolution);
    if target.w as u32 == img.width() && target.h as u32 == img.height() {
        img
    } else {
        imageops::resize(
            &img,
            target.w as u32,
            target.h as u32,
            imageops::FilterType::Lanczos3,
        )
    }
}

pub fn resize_to_resolution(image: &RgbaImage, resolution: OutputResolution) -> RgbaImage {
    if image.width() == resolution.width() && image.height() == resolution.height() {
        return image.clone();
    }
    imageops::resize(
        image,
        resolution.width(),
        resolution.height(),
        imageops::FilterType::Lanczos3,
    )
}

pub fn scale_preview(image: &RgbaImage, width: u32, height: u32) -> RgbaImage {
    imageops::resize(image, width, height, imageops::FilterType::Triangle)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_layouts(template: MenuTemplate) -> Vec<Rect> {
        let mut rects = Vec::new();
        let main = main_layout(template, true);
        rects.extend([main.play, main.scenes, main.titles.unwrap()]);
        for count in 1..=9 {
            let scenes = scenes_layout(template, count);
            for i in 0..count {
                rects.push(scenes.cell(i));
            }
            rects.push(scenes.back);
            let titles = title_list_layout(template, count);
            for i in 0..count {
                rects.push(titles.cell(i));
            }
        }
        rects
    }

    #[test]
    fn layouts_stay_inside_the_frame() {
        for template in MenuTemplate::ALL {
            for rect in all_layouts(template) {
                assert!(
                    rect.x as u32 + rect.w as u32 <= LOGICAL_WIDTH,
                    "{template:?} rect out of width: {rect:?}"
                );
                assert!(
                    rect.y as u32 + rect.h as u32 <= LOGICAL_HEIGHT,
                    "{template:?} rect out of height: {rect:?}"
                );
            }
        }
    }

    #[test]
    fn scaled_rects_fit_720p() {
        for template in MenuTemplate::ALL {
            for rect in all_layouts(template) {
                let s = rect.scaled(OutputResolution::P720);
                assert!(
                    s.x as u32 + s.w as u32 <= 1280,
                    "{template:?} {rect:?} -> {s:?}"
                );
                assert!(
                    s.y as u32 + s.h as u32 <= 720,
                    "{template:?} {rect:?} -> {s:?}"
                );
                assert!(s.w > 0 && s.h > 0);
            }
        }
    }

    #[test]
    fn branding_overrides_change_rendered_artwork() {
        let base = Canvas::background(None).unwrap();
        for template in MenuTemplate::ALL {
            let plain = MenuTheme::plain(template);
            let custom_accent = MenuTheme {
                accent: Some([255, 220, 40]),
                ..plain
            };
            let a = paint_main_background(plain, &base, "Heading", "Subtitle");
            let b = paint_main_background(custom_accent, &base, "Heading", "Subtitle");
            assert_ne!(
                a.image.as_raw(),
                b.image.as_raw(),
                "{template:?} main background ignored accent override"
            );

            let a = paint_scenes_background(plain, &base, "Scenes", "Subtitle");
            let b = paint_scenes_background(custom_accent, &base, "Scenes", "Subtitle");
            assert_ne!(
                a.image.as_raw(),
                b.image.as_raw(),
                "{template:?} scenes background ignored accent override"
            );

            let btn_plain = render_button(plain, "Play", true, 420, 84);
            let btn_accent = render_button(custom_accent, "Play", true, 420, 84);
            assert_ne!(
                btn_plain.as_raw(),
                btn_accent.as_raw(),
                "{template:?} focused button ignored accent override"
            );
        }

        let plain = MenuTheme::plain(MenuTemplate::Classic);
        let heading = paint_main_background(
            MenuTheme {
                heading_color: Some([255, 120, 60]),
                ..plain
            },
            &base,
            "Heading",
            "Subtitle",
        );
        let original = paint_main_background(plain, &base, "Heading", "Subtitle");
        assert_ne!(original.image.as_raw(), heading.image.as_raw());

        let dimmed = paint_main_background(
            MenuTheme {
                background_dim: 0.5,
                ..plain
            },
            &base,
            "Heading",
            "Subtitle",
        );
        assert_ne!(original.image.as_raw(), dimmed.image.as_raw());

        let scaled = paint_main_background(
            MenuTheme {
                heading_scale: 1.35,
                ..plain
            },
            &base,
            "Heading",
            "Subtitle",
        );
        assert_ne!(original.image.as_raw(), scaled.image.as_raw());

        let square = render_button(
            MenuTheme {
                button_radius: Some(0),
                ..plain
            },
            "Play",
            false,
            420,
            84,
        );
        let round = render_button(
            MenuTheme {
                button_radius: Some(40),
                ..plain
            },
            "Play",
            false,
            420,
            84,
        );
        assert_ne!(square.as_raw(), round.as_raw());
    }

    #[test]
    fn theme_reads_menu_branding_with_bounds() {
        let menu = MenuConfig {
            accent_color: Some([10, 20, 30]),
            heading_color: Some([40, 50, 60]),
            background_dim: Some(0.4),
            heading_scale: Some(1.2),
            button_radius: Some(20),
            ..MenuConfig::default()
        };
        let theme = MenuTheme::from_menu(&menu);
        assert_eq!(theme.template, MenuTemplate::Classic);
        assert_eq!(theme.accent, Some([10, 20, 30]));
        assert_eq!(theme.heading_color, Some([40, 50, 60]));
        assert_eq!(theme.background_dim, 0.4);
        assert_eq!(theme.heading_scale, 1.2);
        assert_eq!(theme.button_radius, Some(20));
    }

    #[test]
    fn wrapped_text_fits_width() {
        let canvas = Canvas::new(64, 64);
        for text in [
            "Supercalifragilisticexpialidocious word wrap test",
            "A Very Long Validation Disc Title That Checks Layout Fitting",
            "ABCDEFGHIJKLMNOPQRSTUVWXYZABCDEFGHIJKLMNOPQRSTUVWXYZ",
        ] {
            for width in [90.0, 160.0, 320.0] {
                let lines = canvas.wrap_text(text, width, 24.0, true);
                assert!(!lines.is_empty());
                for line in &lines {
                    assert!(
                        canvas.text_width(line, 24.0, true) <= width + 0.01,
                        "line {line:?} exceeded {width}"
                    );
                }
            }
        }
    }

    #[test]
    fn long_heading_block_fits_reserved_height() {
        let canvas = Canvas::new(64, 64);
        let heading = "A Very Long Validation Disc Title That Checks Layout Fitting";
        let subtitle = "Ocean template with maximum heading scale and custom styling";
        let fixed = 17.0;
        let available = 166.0;
        let block = fit_block(
            &canvas,
            heading,
            70.0 * 1.35,
            22.0,
            900.0,
            available,
            subtitle,
            28.0,
            17.0,
            900.0,
            fixed,
        );
        assert!(!block.heading_lines.is_empty());
        assert!(block.heading_lines.len() <= 2);
        let heading_height =
            canvas.line_height(block.heading_size, true) * block.heading_lines.len() as f32;
        let subtitle_height = if block.subtitle.is_empty() {
            0.0
        } else {
            canvas.line_height(block.subtitle_size, false)
        };
        assert!(
            heading_height + fixed + subtitle_height <= available + 0.5,
            "heading={heading_height:.1} subtitle={subtitle_height:.1} fixed={fixed}"
        );
        for line in &block.heading_lines {
            assert!(canvas.text_width(line, block.heading_size, true) <= 900.01);
        }
        assert!(canvas.text_width(&block.subtitle, block.subtitle_size, false) <= 900.01);
    }

    #[test]
    fn long_button_labels_stay_inside_button() {
        let canvas = Canvas::new(64, 64);
        for label in [
            "Main Feature With A Long Name",
            "A Very Long Validation Disc Title That Checks Layout Fitting",
            "AReallyLongUnbrokenTitleWithoutAnySpacesAtAllThatKeepsGoingAndGoing",
        ] {
            let (size, lines) = fit_button_label(&canvas, label, 520, 30.0);
            let max_width = 520.0 - 28.0;
            assert!(lines.len() <= 2);
            assert!(size >= (30.0_f32 * 0.45).max(11.0));
            for line in &lines {
                assert!(
                    canvas.text_width(line, size, true) <= max_width + 0.01,
                    "label line {line:?} at {size}px exceeded {max_width}"
                );
            }
        }
    }

    #[test]
    fn layout_overrides_replace_template_rects() {
        let overrides = MenuLayoutOverrides {
            play: Some([100, 200, 500, 90]),
            scenes: Some([700, 200, 500, 90]),
            titles: Some([1300, 200, 500, 90]),
            back: Some([800, 950, 320, 70]),
        };
        let main = main_layout_with_overrides(MenuTemplate::Classic, true, &overrides);
        assert_eq!(main.play.w, 500);
        assert_eq!(main.play.x, 100);
        assert_eq!(main.scenes.x, 700);
        assert_eq!(main.titles.unwrap().x, 1300);
        let single = main_layout_with_overrides(MenuTemplate::Classic, false, &overrides);
        assert!(single.titles.is_none());
        let scenes = scenes_layout_with_overrides(MenuTemplate::Classic, 3, &overrides);
        assert_eq!(scenes.back.x, 800);
        assert_eq!(scenes.back.w, 320);
    }

    #[test]
    fn full_main_layout_reflows_extras_within_frame_and_navs_are_valid() {
        for template in MenuTemplate::ALL {
            for has_titles in [false, true] {
                for has_special in [false, true] {
                    for has_setup in [false, true] {
                        let full = main_layout_full(
                            template,
                            has_titles,
                            has_special,
                            has_setup,
                            &MenuLayoutOverrides::default(),
                        );
                        let mut rects = vec![full.play, full.scenes];
                        if let Some(rect) = full.titles {
                            rects.push(rect);
                        }
                        if let Some(rect) = full.special {
                            rects.push(rect);
                        }
                        if let Some(rect) = full.setup {
                            rects.push(rect);
                        }
                        let expected = 2
                            + usize::from(has_titles)
                            + usize::from(has_special)
                            + usize::from(has_setup);
                        assert_eq!(rects.len(), expected, "{template:?}");
                        for rect in &rects {
                            assert!(
                                rect.x as u32 + rect.w as u32 <= LOGICAL_WIDTH,
                                "{template:?} rect out of width: {rect:?}"
                            );
                            assert!(
                                rect.y as u32 + rect.h as u32 <= LOGICAL_HEIGHT,
                                "{template:?} rect out of height: {rect:?}"
                            );
                        }
                        let navs = rect_navs(&rects);
                        assert_eq!(navs.len(), rects.len());
                        for nav in navs {
                            for target in nav.into_iter().flatten() {
                                assert!(target < rects.len());
                            }
                        }
                    }
                }
            }
        }
        // Without extras, full layout matches the legacy layout exactly.
        let legacy = main_layout_with_overrides(
            MenuTemplate::Classic,
            true,
            &MenuLayoutOverrides::default(),
        );
        let full = main_layout_full(
            MenuTemplate::Classic,
            true,
            false,
            false,
            &MenuLayoutOverrides::default(),
        );
        assert_eq!(full.play, legacy.play);
        assert_eq!(full.scenes, legacy.scenes);
        assert_eq!(full.titles, legacy.titles);
        assert!(full.special.is_none());
        assert!(full.setup.is_none());
    }

    #[test]
    fn full_main_layout_applies_overrides_and_extras_ignore_them() {
        let overrides = MenuLayoutOverrides {
            play: Some([100, 200, 500, 90]),
            scenes: Some([700, 200, 500, 90]),
            titles: Some([1300, 200, 500, 90]),
            back: Some([800, 950, 320, 70]),
        };
        let full = main_layout_full(MenuTemplate::Classic, false, true, true, &overrides);
        assert_eq!(full.play.x, 100);
        assert_eq!(full.scenes.x, 700);
        assert!(full.titles.is_none());
        let special = full.special.expect("special rect");
        let setup = full.setup.expect("setup rect");
        assert_ne!(special, setup);
        assert!(special.x as u32 + special.w as u32 <= LOGICAL_WIDTH);
        assert!(setup.x as u32 + setup.w as u32 <= LOGICAL_WIDTH);

        for has_special in [false, true] {
            for has_setup in [false, true] {
                let (special_extra, setup_extra) = title_list_extras_layout(has_special, has_setup);
                assert_eq!(special_extra.is_some(), has_special);
                assert_eq!(setup_extra.is_some(), has_setup);
                for rect in [special_extra, setup_extra].into_iter().flatten() {
                    assert!(rect.x as u32 + rect.w as u32 <= LOGICAL_WIDTH);
                    assert!(rect.y as u32 + rect.h as u32 <= LOGICAL_HEIGHT);
                }
            }
        }
    }
}
