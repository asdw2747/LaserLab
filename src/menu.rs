use anyhow::Result;
use image::{RgbaImage, imageops};

use crate::imagegen::{Canvas, rounded_rect};
use crate::project::{MenuTemplate, Project, SeriesConfig};
use crate::template::{self, MenuTheme, Rect, paint_main_background, paint_scenes_background};

pub const MAX_EPISODES_PER_PAGE: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeriesMenuIds {
    /// Playlist/title numbers are contiguous starting at 1.
    pub episodes: Vec<u16>,
    pub series_main: u16,
    pub pages: Vec<u16>,
    pub details: Vec<Option<u16>>,
    /// First Scenes/Chapters page per episode (when submenus are enabled).
    pub scene_grids: Vec<Option<u16>>,
    /// Additional Scenes/Chapters pages for episodes with more than 9 scenes.
    pub scene_extra_pages: Vec<Vec<u16>>,
    /// Playback playlists for Special Features bonus clips (appended after
    /// regular menus when present).
    pub special_playback: Vec<u16>,
    /// Paginated Special Features menu playlists (4 clips per page).
    pub special_pages: Vec<u16>,
    /// Optional Audio & Subtitles setup playlist.
    pub setup_menu: Option<u16>,
    pub total_playlists: u16,
}

impl SeriesMenuIds {
    /// Playlist id for an episode's Scenes page (0-based).
    pub fn scene_page(&self, episode_index: usize, page: usize) -> Option<u16> {
        if page == 0 {
            self.scene_grids.get(episode_index).copied().flatten()
        } else {
            self.scene_extra_pages
                .get(episode_index)
                .and_then(|pages| pages.get(page - 1))
                .copied()
        }
    }
}

pub fn page_count(episode_count: usize, per_page: usize) -> usize {
    episode_count.div_ceil(per_page.max(1)).max(1)
}

pub fn page_of_episode(episode_index: usize, per_page: usize) -> usize {
    episode_index / per_page.max(1)
}

pub fn episode_range(episode_count: usize, per_page: usize, page: usize) -> std::ops::Range<usize> {
    let start = page.saturating_mul(per_page).min(episode_count);
    let end = (start + per_page).min(episode_count);
    start..end
}

pub fn allocate_series_ids(
    episode_count: usize,
    pages: usize,
    episode_submenus: bool,
    has_scenes: &[bool],
) -> SeriesMenuIds {
    allocate_series_ids_full(episode_count, pages, episode_submenus, has_scenes, 0, false)
}

pub fn allocate_series_ids_full(
    episode_count: usize,
    pages: usize,
    episode_submenus: bool,
    has_scenes: &[bool],
    special_count: usize,
    has_setup: bool,
) -> SeriesMenuIds {
    allocate_series_ids_with_scene_pages(
        episode_count,
        pages,
        episode_submenus,
        has_scenes,
        special_count,
        has_setup,
        &[],
    )
}

/// Allocate series playlist ids with optional extra Scenes-menu pages per
/// episode (>9 scenes). Extra pages are appended after all legacy allocations
/// so existing series playlist/title numbers stay stable.
#[allow(clippy::too_many_arguments)]
pub fn allocate_series_ids_with_scene_pages(
    episode_count: usize,
    pages: usize,
    episode_submenus: bool,
    has_scenes: &[bool],
    special_count: usize,
    has_setup: bool,
    scene_page_counts: &[usize],
) -> SeriesMenuIds {
    let mut next = 1u16;
    let mut alloc = || {
        let id = next;
        next = next.saturating_add(1);
        id
    };
    let episodes: Vec<u16> = (0..episode_count).map(|_| alloc()).collect();
    let series_main = alloc();
    let pages: Vec<u16> = (0..pages.max(1)).map(|_| alloc()).collect();
    let mut details = vec![None; episode_count];
    let mut scene_grids = vec![None; episode_count];
    if episode_submenus {
        for detail in &mut details {
            *detail = Some(alloc());
        }
        for (i, slot) in scene_grids.iter_mut().enumerate() {
            if has_scenes.get(i).copied().unwrap_or(false) {
                *slot = Some(alloc());
            }
        }
    }
    // v0.4.0 extras are appended so legacy series allocations stay identical.
    let special_playback: Vec<u16> = (0..special_count).map(|_| alloc()).collect();
    let special_page_count = if special_count == 0 {
        0
    } else {
        special_count.div_ceil(crate::features::SPECIAL_FEATURES_PER_PAGE)
    };
    let special_pages: Vec<u16> = (0..special_page_count).map(|_| alloc()).collect();
    let setup_menu = has_setup.then(&mut alloc);
    let mut scene_extra_pages = vec![Vec::new(); episode_count];
    if episode_submenus {
        for (i, extra) in scene_extra_pages.iter_mut().enumerate() {
            if !has_scenes.get(i).copied().unwrap_or(false) {
                continue;
            }
            let total = scene_page_counts.get(i).copied().unwrap_or(1).max(1);
            for _ in 1..total {
                extra.push(alloc());
            }
        }
    }
    SeriesMenuIds {
        episodes,
        series_main,
        pages,
        details,
        scene_grids,
        scene_extra_pages,
        special_playback,
        special_pages,
        setup_menu,
        total_playlists: next.saturating_sub(1),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageNavKind {
    Prev,
    Next,
    Main,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageNavButton {
    pub kind: PageNavKind,
    pub rect: Rect,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageGeometry {
    pub cols: usize,
    pub rows: usize,
    pub cards: Vec<Rect>,
    pub nav_buttons: Vec<PageNavButton>,
    pub main_index: usize,
}

fn centered_nav_rects(buttons: &[PageNavKind]) -> Vec<Rect> {
    if buttons.is_empty() {
        return Vec::new();
    }
    let w = if buttons.len() >= 3 { 300 } else { 320 };
    let h = 64;
    let gap = 30;
    let total = buttons.len() as i32 * w + (buttons.len() as i32 - 1) * gap;
    let x0 = (1920 - total) / 2;
    buttons
        .iter()
        .enumerate()
        .map(|(i, _)| Rect::new(x0 + i as i32 * (w + gap), 938, w as u32, h as u32))
        .collect()
}

fn page_card_rects(cols: usize, count: usize) -> Vec<Rect> {
    let (card_w, card_h, gap_x, gap_y) = if cols <= 2 {
        (640u32, 330u32, 90i32, 30i32)
    } else {
        (520u32, 330u32, 40i32, 30i32)
    };
    let rows = count.div_ceil(cols).max(1);
    let total_w = cols as i32 * card_w as i32 + (cols as i32 - 1) * gap_x;
    let start_x = (1920 - total_w) / 2;
    let total_h = rows as i32 * card_h as i32 + (rows as i32 - 1) * gap_y;
    let start_y = 220 + (680 - total_h).max(0) / 2;
    let mut cards = Vec::with_capacity(count);
    for i in 0..count {
        let row = i / cols;
        let col = i % cols;
        cards.push(Rect::new(
            start_x + col as i32 * (card_w as i32 + gap_x),
            start_y + row as i32 * (card_h as i32 + gap_y),
            card_w,
            card_h,
        ));
    }
    cards
}

pub fn page_geometry(
    per_page: usize,
    count_on_page: usize,
    has_prev: bool,
    has_next: bool,
) -> PageGeometry {
    let cols = if per_page >= 6 { 3 } else { 2 };
    let cards = page_card_rects(cols, count_on_page);
    let rows = cards.len().div_ceil(cols).max(1);
    let mut kinds = Vec::new();
    if has_prev {
        kinds.push(PageNavKind::Prev);
    }
    if has_next {
        kinds.push(PageNavKind::Next);
    }
    kinds.push(PageNavKind::Main);
    let rects = centered_nav_rects(&kinds);
    let nav_buttons: Vec<PageNavButton> = kinds
        .into_iter()
        .zip(rects)
        .map(|(kind, rect)| PageNavButton { kind, rect })
        .collect();
    let main_index = cards.len()
        + nav_buttons
            .iter()
            .position(|button| button.kind == PageNavKind::Main)
            .unwrap_or(0);
    PageGeometry {
        cols,
        rows,
        cards,
        nav_buttons,
        main_index,
    }
}

fn nearest_bottom_card(geometry: &PageGeometry, x: i32) -> Option<usize> {
    let rows = geometry.rows;
    let mut best: Option<(i32, usize)> = None;
    for (i, rect) in geometry.cards.iter().enumerate() {
        let row = i / geometry.cols;
        if row + 1 != rows {
            continue;
        }
        let cx = rect.x as i32 + rect.w as i32 / 2;
        let dist = (cx - x).abs();
        if best.is_none_or(|(d, _)| dist < d) {
            best = Some((dist, i));
        }
    }
    best.map(|(_, i)| i)
}

/// Build D-pad neighbor lists for cards followed by Prev/Next/Main buttons.
pub fn page_navs(geometry: &PageGeometry) -> Vec<[Option<usize>; 4]> {
    let card_count = geometry.cards.len();
    let nav_count = geometry.nav_buttons.len();
    let mut navs = vec![[None; 4]; card_count + nav_count];
    for i in 0..card_count {
        let row = i / geometry.cols;
        let col = i % geometry.cols;
        let up = if row > 0 {
            i.saturating_sub(geometry.cols)
        } else {
            i
        };
        let left = if col > 0 { i - 1 } else { i };
        let right = if col + 1 < geometry.cols && i + 1 < card_count {
            i + 1
        } else {
            i
        };
        let down = if row + 1 < geometry.rows && i + geometry.cols < card_count {
            i + geometry.cols
        } else {
            let rect = geometry.cards[i];
            let cx = rect.x as i32 + rect.w as i32 / 2;
            let nav_idx = geometry
                .nav_buttons
                .iter()
                .enumerate()
                .min_by_key(|(_, button)| {
                    let bx = button.rect.x as i32 + button.rect.w as i32 / 2;
                    (bx - cx).abs()
                })
                .map(|(i, _)| i)
                .unwrap_or(0);
            card_count + nav_idx
        };
        navs[i] = [Some(up), Some(down), Some(left), Some(right)];
    }
    for (j, button) in geometry.nav_buttons.iter().enumerate() {
        let idx = card_count + j;
        let left = if j > 0 { idx - 1 } else { idx };
        let right = if j + 1 < nav_count { idx + 1 } else { idx };
        let cx = button.rect.x as i32 + button.rect.w as i32 / 2;
        let up = nearest_bottom_card(geometry, cx).unwrap_or(idx);
        navs[idx] = [Some(up), Some(idx), Some(left), Some(right)];
    }
    navs
}

pub fn two_button_nav(template: MenuTemplate) -> [[Option<usize>; 4]; 2] {
    if matches!(template, MenuTemplate::Cinema) {
        [
            [Some(0), Some(0), Some(0), Some(1)],
            [Some(1), Some(1), Some(0), Some(1)],
        ]
    } else {
        [
            [Some(0), Some(1), Some(0), Some(0)],
            [Some(0), Some(1), Some(1), Some(1)],
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetailAction {
    Play,
    Scenes,
    Back,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DetailButton {
    pub action: DetailAction,
    pub rect: Rect,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetailGeometry {
    pub thumbnail: Rect,
    pub synopsis: Rect,
    pub buttons: Vec<DetailButton>,
}

pub fn detail_geometry(has_scenes: bool) -> DetailGeometry {
    let mut actions = vec![DetailAction::Play];
    if has_scenes {
        actions.push(DetailAction::Scenes);
    }
    actions.push(DetailAction::Back);
    let w = if actions.len() >= 3 { 380 } else { 420 };
    let h = 80;
    let gap = 40;
    let total = actions.len() as i32 * w + (actions.len() as i32 - 1) * gap;
    let x0 = (1920 - total) / 2;
    let buttons = actions
        .into_iter()
        .enumerate()
        .map(|(i, action)| DetailButton {
            action,
            rect: Rect::new(x0 + i as i32 * (w + gap), 845, w as u32, h as u32),
        })
        .collect();
    DetailGeometry {
        thumbnail: Rect::new(140, 240, 800, 450),
        synopsis: Rect::new(1010, 240, 770, 450),
        buttons,
    }
}

pub fn detail_navs(button_count: usize) -> Vec<[Option<usize>; 4]> {
    (0..button_count)
        .map(|i| {
            let left = if i > 0 { i - 1 } else { i };
            let right = if i + 1 < button_count { i + 1 } else { i };
            [Some(i), Some(i), Some(left), Some(right)]
        })
        .collect()
}

pub fn format_runtime(seconds: f64) -> String {
    let total = seconds.max(0.0).round() as u64;
    format!("{:02}:{:02}", total / 60, total % 60)
}

pub fn episode_code_title(project: &Project, index: usize) -> String {
    let Some(title) = project.titles.get(index) else {
        return String::new();
    };
    let ordinal = crate::features::feature_ordinal(project, index);
    format!(
        "E{:02} · {}",
        title.display_episode_number(ordinal),
        title.display_episode_title(ordinal)
    )
}

pub fn series_main_background(theme: MenuTheme, base: &Canvas, series: &SeriesConfig) -> Canvas {
    paint_main_background(
        theme,
        base,
        &series.series_title,
        &series.season_disc_subtitle(),
    )
}

pub fn page_background(
    theme: MenuTheme,
    base: &Canvas,
    series: &SeriesConfig,
    page: usize,
    pages: usize,
) -> Canvas {
    let mut parts = Vec::new();
    let season_disc = series.season_disc_subtitle();
    if !season_disc.is_empty() {
        parts.push(season_disc);
    }
    parts.push(format!("Page {}/{}", page + 1, pages.max(1)));
    paint_scenes_background(theme, base, "Episodes", &parts.join(" · "))
}

pub fn detail_background(
    theme: MenuTheme,
    base: &Canvas,
    series: &SeriesConfig,
    episode_number: u32,
    episode_title: &str,
    runtime: &str,
    synopsis: &str,
    thumbnail: Option<&RgbaImage>,
) -> Canvas {
    let heading = format!("E{episode_number:02} · {episode_title}");
    let mut subtitle_parts = vec![runtime.to_string()];
    let season_disc = series.season_disc_subtitle();
    if !season_disc.is_empty() {
        subtitle_parts.push(season_disc);
    }
    let mut canvas = paint_scenes_background(theme, base, &heading, &subtitle_parts.join(" · "));
    let geometry = detail_geometry(false);
    let thumb_rect = geometry.thumbnail;
    if let Some(thumbnail) = thumbnail {
        let thumb = cover_resize_and_round(thumbnail, thumb_rect.w as u32, thumb_rect.h as u32, 18);
        imageops::overlay(
            &mut canvas.image,
            &thumb,
            thumb_rect.x as i64,
            thumb_rect.y as i64,
        );
    }
    let accent = theme
        .accent
        .unwrap_or_else(|| template::default_accent(theme.template));
    rounded_rect(
        &mut canvas.image,
        thumb_rect.x as i32,
        thumb_rect.y as i32,
        thumb_rect.w as i32,
        thumb_rect.h as i32,
        18,
        [0, 0, 0, 0],
        Some([accent[0], accent[1], accent[2], 230]),
        3,
    );
    if !synopsis.trim().is_empty() {
        let max_width = geometry.synopsis.w as f32;
        let size = 30.0f32;
        let line_h = canvas.line_height(size, false).round().max(1.0);
        let max_lines = ((geometry.synopsis.h as f32 - 40.0) / line_h)
            .floor()
            .max(1.0) as usize;
        let mut lines = canvas.wrap_text(synopsis, max_width, size, false);
        if lines.len() > max_lines {
            lines.truncate(max_lines);
            if let Some(last) = lines.last_mut() {
                *last = canvas.ellipsize(last, max_width, size, false);
            }
        }
        let mut y = geometry.synopsis.y as i32 + 20;
        for line in lines {
            canvas.draw_text(
                &line,
                geometry.synopsis.x as i32,
                y,
                geometry.synopsis.w as i32,
                size,
                [224, 232, 240, 255],
                false,
                false,
            );
            y += line_h as i32;
        }
    }
    canvas
}

fn cover_resize(src: &RgbaImage, width: u32, height: u32) -> RgbaImage {
    let (sw, sh) = src.dimensions();
    if sw == 0 || sh == 0 || width == 0 || height == 0 {
        return RgbaImage::new(width.max(1), height.max(1));
    }
    let target_ratio = width as f32 / height as f32;
    let src_ratio = sw as f32 / sh as f32;
    let (cw, ch) = if src_ratio > target_ratio {
        ((sh as f32 * target_ratio).round() as u32, sh)
    } else {
        (sw, (sw as f32 / target_ratio).round() as u32)
    };
    let cw = cw.max(1).min(sw);
    let ch = ch.max(1).min(sh);
    let ox = (sw - cw) / 2;
    let oy = (sh - ch) / 2;
    let cropped = imageops::crop_imm(src, ox, oy, cw, ch).to_image();
    imageops::resize(&cropped, width, height, imageops::FilterType::Lanczos3)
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

fn cover_resize_and_round(src: &RgbaImage, width: u32, height: u32, radius: u32) -> RgbaImage {
    let mut image = cover_resize(src, width, height);
    round_corners(&mut image, radius);
    image
}

pub fn render_episode_card(
    theme: MenuTheme,
    thumbnail: &RgbaImage,
    code_title: &str,
    runtime: &str,
    focused: bool,
    width: u32,
    height: u32,
) -> RgbaImage {
    let mut canvas = Canvas::new(width, height);
    let a = theme
        .accent
        .unwrap_or_else(|| template::default_accent(theme.template));
    let radius = theme.button_radius.map(|r| r.min(30) as i32).unwrap_or(14);
    let fill = if focused {
        [
            (a[0] as f32 * 0.45 + 30.0) as u8,
            (a[1] as f32 * 0.45 + 30.0) as u8,
            (a[2] as f32 * 0.45 + 30.0) as u8,
            238,
        ]
    } else {
        [12, 18, 28, 232]
    };
    let border = if focused {
        [255, 255, 255, 255]
    } else {
        [
            a[0].saturating_add(70),
            a[1].saturating_add(70),
            a[2].saturating_add(70),
            225,
        ]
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
        if focused { 4 } else { 2 },
    );
    let pad = 10i32;
    let text_h = 64i32;
    let thumb_w = (width as i32 - 2 * pad).max(1) as u32;
    let thumb_h = (height as i32 - 2 * pad - text_h).max(1) as u32;
    let thumb = cover_resize_and_round(thumbnail, thumb_w, thumb_h, (radius - 5).max(2) as u32);
    imageops::overlay(&mut canvas.image, &thumb, pad as i64, pad as i64);

    let text_w = width as i32 - 24;
    let title_size = canvas.fit_text_size(code_title, 26.0, 12.0, text_w as f32, true);
    let title = if canvas.text_width(code_title, title_size, true) > text_w as f32 {
        canvas.ellipsize(code_title, text_w as f32, title_size, true)
    } else {
        code_title.to_string()
    };
    let title_y = pad + thumb_h as i32 + 7;
    canvas.draw_text(
        &title,
        12,
        title_y,
        width as i32,
        title_size,
        [246, 249, 252, 255],
        true,
        true,
    );
    canvas.draw_text(
        runtime,
        12,
        title_y + 28,
        width as i32,
        19.0,
        [188, 202, 220, 255],
        false,
        true,
    );
    canvas.image
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pagination_counts_and_ranges() {
        for per_page in [4, 6] {
            assert_eq!(page_count(1, per_page), 1);
            assert_eq!(page_count(4, per_page), 1);
            assert_eq!(page_count(6, per_page), if per_page == 4 { 2 } else { 1 });
            assert_eq!(page_count(10, per_page), if per_page == 4 { 3 } else { 2 });
            assert_eq!(episode_range(10, per_page, 0).start, 0);
            assert_eq!(page_of_episode(9, per_page), 9 / per_page);
        }
    }

    #[test]
    fn pagination_layouts_and_nav_wiring_are_valid() {
        for per_page in [4, 6] {
            for episodes in [1usize, 4, 6, 10] {
                let pages = page_count(episodes, per_page);
                for page in 0..pages {
                    let range = episode_range(episodes, per_page, page);
                    let has_prev = page > 0;
                    let has_next = page + 1 < pages;
                    let geometry = page_geometry(per_page, range.len(), has_prev, has_next);
                    assert_eq!(geometry.cards.len(), range.len());
                    let navs = page_navs(&geometry);
                    assert_eq!(navs.len(), range.len() + geometry.nav_buttons.len());
                    for rect in &geometry.cards {
                        assert!(rect.x as u32 + rect.w as u32 <= 1920);
                        assert!(rect.y as u32 + rect.h as u32 <= 1080);
                    }
                    for button in &geometry.nav_buttons {
                        assert!(button.rect.x as u32 + button.rect.w as u32 <= 1920);
                        assert!(button.rect.y as u32 + button.rect.h as u32 <= 1080);
                    }
                    let nav_len = navs.len();
                    for nav in navs {
                        for target in nav.into_iter().flatten() {
                            assert!(
                                target < nav_len,
                                "invalid nav target {target} in {pages} pages"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn series_scene_pages_append_after_legacy_allocations() {
        let legacy = allocate_series_ids_full(1, 1, true, &[true], 0, false);
        assert_eq!(legacy.scene_page(0, 0), legacy.scene_grids[0]);
        assert_eq!(legacy.scene_page(0, 1), None);
        let paged = allocate_series_ids_with_scene_pages(1, 1, true, &[true], 0, false, &[2]);
        assert_eq!(paged.scene_page(0, 0), legacy.scene_grids[0]);
        assert_eq!(paged.scene_page(0, 1), Some(legacy.total_playlists + 1));
        assert_eq!(paged.total_playlists, legacy.total_playlists + 1);
        assert_eq!(paged.scene_extra_pages.len(), 1);
        assert_eq!(paged.scene_extra_pages[0].len(), 1);
    }

    #[test]
    fn series_ids_are_contiguous_and_respect_submenus() {
        let ids = allocate_series_ids(10, 3, true, &[true; 10]);
        assert_eq!(ids.episodes.len(), 10);
        assert_eq!(ids.episodes[0], 1);
        assert_eq!(ids.series_main, 11);
        assert_eq!(ids.pages.len(), 3);
        assert_eq!(ids.pages[0], 12);
        assert_eq!(ids.details.iter().flatten().count(), 10);
        assert_eq!(ids.scene_grids.iter().flatten().count(), 10);
        assert_eq!(ids.total_playlists, 10 + 1 + 3 + 10 + 10);
        let plain = allocate_series_ids(4, 1, false, &[true; 4]);
        assert!(plain.details.iter().all(Option::is_none));
        assert!(plain.scene_grids.iter().all(Option::is_none));
        assert_eq!(plain.total_playlists, 6);
    }

    #[test]
    fn runtime_formatting_uses_total_minutes() {
        assert_eq!(format_runtime(65.2), "01:05");
        assert_eq!(format_runtime(3725.0), "62:05");
    }
}

/// Build the shared 1920x1080 menu base canvas, applying the project's
/// background framing (`bg_scale`, `bg_offset_x`, `bg_offset_y`) before the
/// template paints `background_dim` and foreground artwork.
pub fn base_canvas(project: &Project) -> Result<Canvas> {
    Canvas::framed_background(
        project.menu.background.as_deref(),
        project.menu.bg_scale,
        project.menu.bg_offset_x,
        project.menu.bg_offset_y,
    )
}

/// Background for a Special Features clip grid page.
pub fn special_features_background(
    theme: MenuTheme,
    base: &Canvas,
    page: usize,
    pages: usize,
) -> Canvas {
    let mut parts = vec!["Bonus clips".to_string()];
    if pages > 1 {
        parts.push(format!("Page {}/{}", page + 1, pages));
    }
    paint_scenes_background(theme, base, "Special Features", &parts.join(" · "))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupButtonKind {
    Audio(usize),
    Subtitle(usize),
    Back,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupGeometry {
    pub buttons: Vec<(SetupButtonKind, Rect)>,
    pub audio_label: (i32, i32),
    pub subtitle_label: (i32, i32),
    pub navs: Vec<[Option<usize>; 4]>,
}

/// Deterministic Setup-menu button grid. `audio_count` is the number of audio
/// buttons; `subtitle_count` includes the leading `Subtitles Off` button.
pub fn setup_menu_geometry(audio_count: usize, subtitle_count: usize) -> SetupGeometry {
    const REGION_X: i32 = 140;
    const REGION_W: i32 = 1640;
    const H: i32 = 62;
    const GAP_X: i32 = 16;
    const GAP_Y: i32 = 14;
    let audio_count = audio_count.max(1);
    let subtitle_count = subtitle_count.max(1);
    let cols_for = |n: usize| if n >= 4 { 4 } else { n.max(1) };
    let width_for = |cols: usize| match cols {
        1 => 520,
        2 => 420,
        3 => 400,
        _ => 380,
    };
    let grid = |kind: &dyn Fn(usize) -> SetupButtonKind, count: usize, y0: i32| {
        let cols = cols_for(count);
        let w = width_for(cols);
        let rows = count.div_ceil(cols);
        let total_w = cols as i32 * w + (cols as i32 - 1) * GAP_X;
        let x0 = REGION_X + (REGION_W - total_w) / 2;
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let row = i / cols;
            let col = i % cols;
            out.push((
                kind(i),
                Rect::new(
                    x0 + col as i32 * (w + GAP_X),
                    y0 + row as i32 * (H + GAP_Y),
                    w as u32,
                    H as u32,
                ),
            ));
        }
        (out, x0, rows as i32)
    };

    let audio_y0 = 240;
    let (audio_buttons, audio_x0, audio_rows) =
        grid(&SetupButtonKind::Audio, audio_count, audio_y0);
    let audio_bottom = audio_y0 + audio_rows * (H + GAP_Y) - GAP_Y;
    let subtitle_y0 = audio_bottom + 84;
    let (subtitle_buttons, subtitle_x0, subtitle_rows) =
        grid(&SetupButtonKind::Subtitle, subtitle_count, subtitle_y0);
    let subtitle_bottom = subtitle_y0 + subtitle_rows * (H + GAP_Y) - GAP_Y;

    let mut buttons = audio_buttons;
    buttons.extend(subtitle_buttons);
    let back_y = (subtitle_bottom + 64).clamp(760, 900).min(986);
    buttons.push((
        SetupButtonKind::Back,
        Rect::new((1920 - 420) / 2, back_y, 420, 68),
    ));
    let rects: Vec<Rect> = buttons.iter().map(|(_, rect)| *rect).collect();
    let navs = template::rect_navs(&rects);
    SetupGeometry {
        buttons,
        audio_label: (audio_x0, audio_y0 - 38),
        subtitle_label: (subtitle_x0, subtitle_y0 - 38),
        navs,
    }
}

/// Background canvas for the Audio & Subtitles setup page, including baked-in
/// section labels for the audio and subtitle button grids.
pub fn setup_menu_background(
    theme: MenuTheme,
    base: &Canvas,
    audio_count: usize,
    subtitle_count: usize,
) -> Canvas {
    let geometry = setup_menu_geometry(audio_count, subtitle_count);
    let mut canvas = paint_scenes_background(
        theme,
        base,
        "Audio & Subtitles",
        "Choose audio and subtitle streams · selections stay active",
    );
    let accent = theme
        .accent
        .unwrap_or_else(|| template::default_accent(theme.template));
    let label_color = [
        accent[0].saturating_add(90),
        accent[1].saturating_add(90),
        accent[2].saturating_add(90),
        255,
    ];
    canvas.draw_text(
        "AUDIO",
        geometry.audio_label.0,
        geometry.audio_label.1,
        600,
        20.0,
        label_color,
        true,
        false,
    );
    canvas.draw_text(
        "SUBTITLES",
        geometry.subtitle_label.0,
        geometry.subtitle_label.1,
        600,
        20.0,
        label_color,
        true,
        false,
    );
    canvas
}

#[cfg(test)]
mod setup_geometry_tests {
    use super::*;

    #[test]
    fn setup_geometry_fits_frame_and_wires_navigation() {
        for audio in [1usize, 2, 4, 8] {
            for subtitle_buttons in [1usize, 2, 5, 9] {
                let g = setup_menu_geometry(audio, subtitle_buttons);
                assert_eq!(g.buttons.len(), audio + subtitle_buttons + 1);
                let mut rects = Vec::new();
                for (i, (kind, rect)) in g.buttons.iter().enumerate() {
                    assert!(rect.x as u32 + rect.w as u32 <= 1920, "{kind:?} {rect:?}");
                    assert!(rect.y as u32 + rect.h as u32 <= 1080, "{kind:?} {rect:?}");
                    rects.push(*rect);
                    if i == audio - 1 {
                        assert!(matches!(kind, SetupButtonKind::Audio(_)));
                    }
                    if i == audio + subtitle_buttons {
                        assert!(matches!(kind, SetupButtonKind::Back));
                    }
                }
                for (i, r) in rects.iter().enumerate() {
                    for (j, other) in rects.iter().enumerate().skip(i + 1) {
                        let disjoint = r.x as i32 + r.w as i32 <= other.x as i32
                            || other.x as i32 + other.w as i32 <= r.x as i32
                            || r.y as i32 + r.h as i32 <= other.y as i32
                            || other.y as i32 + other.h as i32 <= r.y as i32;
                        assert!(disjoint, "setup buttons overlap: {i} {j}");
                    }
                }
                assert_eq!(g.navs.len(), g.buttons.len());
                for nav in &g.navs {
                    for target in nav.iter().flatten() {
                        assert!(*target < g.buttons.len());
                    }
                }
            }
        }
        // The Back button is always at least reachable from the last row.
        let g = setup_menu_geometry(2, 3);
        let back = g.buttons.len() - 1;
        assert!(g.navs.iter().any(|nav| nav.contains(&Some(back))));
    }
}
