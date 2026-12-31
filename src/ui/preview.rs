//! Live menu preview: thumbnail cache, movie/series preview renderers, the
//! dark monitor bezel, preview tabs and the button-layout editing overlay.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::Result;
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Stroke, vec2};
use image::RgbaImage;

use crate::features::{self, SPECIAL_FEATURES_PER_PAGE};
use crate::gui::GuiState;
use crate::imagegen::Canvas;
use crate::media::{self, MediaInfo};
use crate::menu as series_menu;
use crate::project::{ClipKind, DiscMode, Project};
use crate::template::{
    self, MenuTheme, Rect, main_layout_full, paint_main_background, paint_scenes_background,
    scenes_layout_with_overrides, title_list_extras_layout, title_list_layout,
};
use crate::ui::{theme, widgets};

/// Movie-mode preview pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PreviewTab {
    #[default]
    Main,
    Scenes,
    Titles,
    SpecialFeatures,
    Setup,
}

/// Series-mode quick preview tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SeriesPreviewTab {
    #[default]
    Main,
    EpisodeGrid,
    Scenes,
    SpecialFeatures,
    Setup,
}

/// Concrete series menu preview to render.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeriesPreviewTarget {
    Main,
    Page(usize),
    Detail(usize),
    Scenes(usize),
    SpecialFeatures(usize),
    Setup,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct SceneThumbKey {
    video: PathBuf,
    millis: u64,
}

impl SceneThumbKey {
    fn new(video: &Path, time: f64) -> Self {
        Self {
            video: video.to_path_buf(),
            millis: (time.max(0.0) * 1000.0).round() as u64,
        }
    }
}

enum SceneThumbEntry {
    Pending,
    Ready {
        texture: egui::TextureHandle,
        image: RgbaImage,
    },
    Failed,
}

struct SceneThumbRequest {
    key: SceneThumbKey,
    video: PathBuf,
    time: f64,
}

struct SceneThumbResult {
    key: SceneThumbKey,
    result: std::result::Result<RgbaImage, String>,
}

/// Asynchronous scene thumbnail cache shared by the timeline deck and the
/// menu preview renderers.
pub(crate) struct SceneThumbCache {
    tx: std::sync::mpsc::Sender<SceneThumbRequest>,
    rx: std::sync::mpsc::Receiver<SceneThumbResult>,
    entries: HashMap<SceneThumbKey, SceneThumbEntry>,
    pending: usize,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl SceneThumbCache {
    pub(crate) fn new(ctx: egui::Context) -> Self {
        let (tx, req_rx) = std::sync::mpsc::channel::<SceneThumbRequest>();
        let (res_tx, rx) = std::sync::mpsc::channel::<SceneThumbResult>();
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let handle = std::thread::Builder::new()
            .name("scene-thumbnails".to_string())
            .spawn(move || {
                loop {
                    if worker_stop.load(Ordering::Relaxed) {
                        break;
                    }
                    let req = match req_rx.recv_timeout(Duration::from_millis(100)) {
                        Ok(req) => req,
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                    };
                    if worker_stop.load(Ordering::Relaxed) {
                        break;
                    }
                    let result =
                        media::thumbnail(&req.video, req.time).map_err(|err| format!("{err:#}"));
                    if res_tx
                        .send(SceneThumbResult {
                            key: req.key,
                            result,
                        })
                        .is_err()
                    {
                        break;
                    }
                    ctx.request_repaint();
                }
            })
            .ok();
        Self {
            tx,
            rx,
            entries: HashMap::new(),
            pending: 0,
            stop,
            handle,
        }
    }

    pub(crate) fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let deadline = Instant::now() + Duration::from_secs(1);
            while !handle.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            if handle.is_finished() {
                let _ = handle.join();
            }
        }
    }

    pub(crate) fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(result) = self.rx.try_recv() {
            self.pending = self.pending.saturating_sub(1);
            let entry = match result.result {
                Ok(image) => {
                    let texture = ctx.load_texture(
                        format!("scene-thumb-{}", result.key.millis),
                        color_image(image.clone()),
                        egui::TextureOptions::LINEAR,
                    );
                    SceneThumbEntry::Ready { texture, image }
                }
                Err(_) => SceneThumbEntry::Failed,
            };
            self.entries.insert(result.key, entry);
        }
    }

    pub(crate) fn cached_image(&self, video: &Path, time: f64) -> Option<RgbaImage> {
        let key = SceneThumbKey::new(video, time);
        match self.entries.get(&key) {
            Some(SceneThumbEntry::Ready { image, .. }) => Some(image.clone()),
            _ => None,
        }
    }

    pub(crate) fn failed(&self, video: &Path, time: f64) -> bool {
        let key = SceneThumbKey::new(video, time);
        matches!(self.entries.get(&key), Some(SceneThumbEntry::Failed))
    }

    pub(crate) fn texture(
        &mut self,
        ctx: &egui::Context,
        video: &Path,
        time: f64,
    ) -> Option<egui::TextureHandle> {
        if video.as_os_str().is_empty() || !video.is_file() || !time.is_finite() {
            return None;
        }
        let key = SceneThumbKey::new(video, time);
        match self.entries.get(&key) {
            Some(SceneThumbEntry::Ready { texture, .. }) => return Some(texture.clone()),
            Some(SceneThumbEntry::Pending) | Some(SceneThumbEntry::Failed) => return None,
            None => {}
        }
        if self.pending >= 2 {
            return None;
        }
        if self.entries.len() > 160 {
            self.entries
                .retain(|k, entry| k.video == video || matches!(entry, SceneThumbEntry::Pending));
            if self.entries.len() > 160 {
                let mut ready: Vec<SceneThumbKey> = self
                    .entries
                    .iter()
                    .filter(|(_, entry)| matches!(entry, SceneThumbEntry::Ready { .. }))
                    .map(|(k, _)| k.clone())
                    .collect();
                ready.sort_by_key(|k| k.millis);
                let excess = self.entries.len().saturating_sub(120);
                for key in ready.into_iter().take(excess) {
                    self.entries.remove(&key);
                }
            }
        }
        self.entries.insert(key.clone(), SceneThumbEntry::Pending);
        self.pending += 1;
        if self
            .tx
            .send(SceneThumbRequest {
                key: key.clone(),
                video: video.to_path_buf(),
                time: time.max(0.0),
            })
            .is_err()
        {
            self.pending = self.pending.saturating_sub(1);
            self.entries.insert(key, SceneThumbEntry::Failed);
            return None;
        }
        ctx.request_repaint_after(Duration::from_millis(80));
        None
    }
}

pub(crate) fn color_image(image: RgbaImage) -> egui::ColorImage {
    egui::ColorImage::from_rgba_unmultiplied(
        [image.width() as usize, image.height() as usize],
        image.as_raw(),
    )
}

fn overlay_at(dst: &mut RgbaImage, src: &RgbaImage, x: u32, y: u32) {
    for (sx, sy, pixel) in src.enumerate_pixels() {
        let dx = x + sx;
        let dy = y + sy;
        if dx < dst.width() && dy < dst.height() {
            let out = dst.get_pixel_mut(dx, dy);
            let a = pixel.0[3] as f32 / 255.0;
            if a >= 1.0 {
                *out = *pixel;
            } else if a > 0.0 {
                for c in 0..3 {
                    out.0[c] = (pixel.0[c] as f32 * a + out.0[c] as f32 * (1.0 - a)).round() as u8;
                }
                out.0[3] = 255;
            }
        }
    }
}

fn overlay_rect(dst: &mut RgbaImage, src: &RgbaImage, rect: Rect) {
    overlay_at(dst, src, rect.x as u32, rect.y as u32);
}

fn scene_preview_subtitle(project: &Project, index: usize) -> String {
    if project.feature_count() > 1 {
        project.title_heading(index)
    } else {
        "Select a scene".to_string()
    }
}

pub(crate) fn render_previews(
    project: &Project,
    selected_title: usize,
    thumbs: Option<&SceneThumbCache>,
    media_infos: &[Option<MediaInfo>],
) -> Result<(RgbaImage, RgbaImage, Option<RgbaImage>)> {
    let feature_indices = features::feature_indices(project);
    let special_active = features::special_features_active(project);
    let setup_active = features::setup_menu_active_with_media(project, media_infos);
    let idx = if project
        .titles
        .get(selected_title)
        .is_some_and(|title| title.kind == ClipKind::Feature)
    {
        selected_title
    } else {
        feature_indices.first().copied().unwrap_or(0)
    };
    let base = series_menu::base_canvas(project)?;
    let theme = MenuTheme::from_menu(&project.menu);
    let template = theme.template;
    let has_titles = feature_indices.len() > 1;

    let heading = project.title_heading(idx);
    let subtitle = project.title_subtitle(idx);
    let mut main = paint_main_background(theme, &base, &heading, &subtitle).image;
    let layout = main_layout_full(
        template,
        has_titles,
        special_active,
        setup_active,
        &project.menu.layout,
    );
    let draw_main_button = |main: &mut RgbaImage, label: &str, rect: Rect| {
        overlay_rect(
            main,
            &template::render_button(theme, label, false, rect.w as u32, rect.h as u32),
            rect,
        );
    };
    draw_main_button(&mut main, "Play", layout.play);
    draw_main_button(&mut main, "Scenes", layout.scenes);
    if let Some(rect) = layout.titles {
        draw_main_button(&mut main, "Titles", rect);
    }
    if let Some(rect) = layout.special {
        draw_main_button(&mut main, "Special Features", rect);
    }
    if let Some(rect) = layout.setup {
        draw_main_button(&mut main, "Audio & Subtitles", rect);
    }

    let title = &project.titles[idx];
    let scene_times = title.scene_chapters();
    let scene_pages = if scene_times.is_empty() {
        1
    } else {
        scene_times.len().div_ceil(crate::scenes::SCENES_PER_PAGE)
    };
    let scenes_layout = scenes_layout_with_overrides(
        template,
        if scene_times.len() > crate::scenes::SCENES_PER_PAGE {
            crate::scenes::SCENES_PER_PAGE
        } else {
            scene_times.len()
        },
        &project.menu.layout,
    );
    let mut scenes_subtitle = scene_preview_subtitle(project, idx);
    if scene_pages > 1 {
        scenes_subtitle = format!("{scenes_subtitle} · Page 1 of {scene_pages}");
    }
    let mut scenes = paint_scenes_background(theme, &base, "Scenes", &scenes_subtitle).image;
    if !scene_times.is_empty() && title.video.is_file() {
        for (k, time) in scene_times
            .iter()
            .take(crate::scenes::SCENES_PER_PAGE)
            .enumerate()
        {
            let thumb = thumbs
                .and_then(|cache| cache.cached_image(&title.video, *time))
                .or_else(|| media::thumbnail(&title.video, *time).ok());
            if let Some(thumb) = thumb {
                let rect = scenes_layout.cell(k);
                let img = template::render_scene_button(
                    theme,
                    &thumb,
                    &title.scene_display_title(k),
                    false,
                    rect.w as u32,
                    rect.h as u32,
                );
                overlay_rect(&mut scenes, &img, rect);
            }
        }
    }
    overlay_rect(
        &mut scenes,
        &template::render_button(
            theme,
            "Back",
            false,
            scenes_layout.back.w as u32,
            scenes_layout.back.h as u32,
        ),
        scenes_layout.back,
    );

    let titles_preview = if has_titles {
        let list_heading = project
            .menu
            .title
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| project.name.clone());
        let mut list_subtitle = project.menu.subtitle.clone().unwrap_or_default();
        if list_subtitle.is_empty() {
            list_subtitle = "Select a title".to_string();
        }
        let mut image = paint_main_background(theme, &base, &list_heading, &list_subtitle).image;
        let layout = title_list_layout(template, feature_indices.len());
        for (k, &gi) in feature_indices.iter().enumerate() {
            let rect = layout.cell(k);
            let img = template::render_button(
                theme,
                &project.titles[gi].name,
                false,
                rect.w as u32,
                rect.h as u32,
            );
            overlay_rect(&mut image, &img, rect);
        }
        let (special_rect, setup_rect) = title_list_extras_layout(special_active, setup_active);
        if let Some(rect) = special_rect {
            let img = template::render_button(
                theme,
                "Special Features",
                false,
                rect.w as u32,
                rect.h as u32,
            );
            overlay_rect(&mut image, &img, rect);
        }
        if let Some(rect) = setup_rect {
            let img = template::render_button(
                theme,
                "Audio & Subtitles",
                false,
                rect.w as u32,
                rect.h as u32,
            );
            overlay_rect(&mut image, &img, rect);
        }
        Some(image)
    } else {
        None
    };

    let preview_size = |img: &RgbaImage| template::scale_preview(img, 640, 360);
    Ok((
        preview_size(&main),
        preview_size(&scenes),
        titles_preview.as_ref().map(preview_size),
    ))
}

/// Preview of the paginated Special Features bonus-clip grid.
pub(crate) fn render_special_features_preview(
    project: &Project,
    page: usize,
    thumbs: Option<&SceneThumbCache>,
    media_infos: &[Option<MediaInfo>],
) -> Result<RgbaImage> {
    let base = series_menu::base_canvas(project)?;
    let theme = MenuTheme::from_menu(&project.menu);
    let specials = features::special_feature_indices(project);
    let count = specials.len();
    let pages = features::special_feature_pages(project).max(1);
    let page = page.min(pages.saturating_sub(1));
    let mut canvas = series_menu::special_features_background(theme, &base, page, pages);
    if count > 0 {
        let range = series_menu::episode_range(count, SPECIAL_FEATURES_PER_PAGE, page);
        let geometry = series_menu::page_geometry(
            SPECIAL_FEATURES_PER_PAGE,
            range.len(),
            page > 0,
            page + 1 < pages,
        );
        for (slot, special_ordinal) in range.enumerate() {
            let gi = specials[special_ordinal];
            let thumbnail = series_preview_thumbnail(project, gi, thumbs);
            let title = features::special_feature_title(project, gi, special_ordinal);
            let runtime = series_preview_runtime(project, gi, media_infos);
            let rect = geometry.cards[slot];
            let card = series_menu::render_episode_card(
                theme,
                &thumbnail,
                &title,
                &runtime,
                false,
                rect.w as u32,
                rect.h as u32,
            );
            overlay_rect(&mut canvas.image, &card, rect);
        }
        for button in &geometry.nav_buttons {
            let label = match button.kind {
                series_menu::PageNavKind::Prev => "Prev Page",
                series_menu::PageNavKind::Next => "Next Page",
                series_menu::PageNavKind::Main => "Main Menu",
            };
            let img = template::render_button(
                theme,
                label,
                false,
                button.rect.w as u32,
                button.rect.h as u32,
            );
            overlay_rect(&mut canvas.image, &img, button.rect);
        }
    }
    Ok(template::scale_preview(&canvas.image, 640, 360))
}

/// Preview of the interactive Audio & Subtitles setup page.
pub(crate) fn render_setup_preview(
    project: &Project,
    media_infos: &[Option<MediaInfo>],
) -> Result<RgbaImage> {
    let base = series_menu::base_canvas(project)?;
    let theme = MenuTheme::from_menu(&project.menu);
    let audio_options = features::setup_audio_options_with_media(project, media_infos);
    let subtitle_options = features::setup_subtitle_options(project);
    let geometry = series_menu::setup_menu_geometry(audio_options.len(), subtitle_options.len());
    let mut canvas = series_menu::setup_menu_background(
        theme,
        &base,
        audio_options.len(),
        subtitle_options.len(),
    );
    for (kind, rect) in &geometry.buttons {
        let label = match kind {
            series_menu::SetupButtonKind::Audio(index) => audio_options[*index].label.as_str(),
            series_menu::SetupButtonKind::Subtitle(index) => {
                subtitle_options[*index].label.as_str()
            }
            series_menu::SetupButtonKind::Back => "Back to Main Menu",
        };
        let img = template::render_button(theme, label, false, rect.w as u32, rect.h as u32);
        overlay_rect(&mut canvas.image, &img, *rect);
    }
    Ok(template::scale_preview(&canvas.image, 640, 360))
}

fn series_preview_runtime(
    project: &Project,
    index: usize,
    media_infos: &[Option<MediaInfo>],
) -> String {
    let duration = media_infos
        .get(index)
        .and_then(|info| info.as_ref())
        .map(|info| info.duration)
        .or_else(|| {
            project
                .titles
                .get(index)
                .and_then(|title| media::duration(&title.video).ok())
        })
        .unwrap_or(0.0);
    series_menu::format_runtime(duration)
}

fn series_preview_thumbnail(
    project: &Project,
    index: usize,
    thumbs: Option<&SceneThumbCache>,
) -> RgbaImage {
    let Some(title) = project.titles.get(index) else {
        return image::RgbaImage::new(16, 9);
    };
    thumbs
        .and_then(|cache| cache.cached_image(&title.video, 0.0))
        .or_else(|| media::thumbnail(&title.video, 0.0).ok())
        .unwrap_or_else(|| image::RgbaImage::from_pixel(16, 9, image::Rgba([22, 28, 40, 255])))
}

fn render_series_main(
    project: &Project,
    theme: MenuTheme,
    base: &Canvas,
    media_infos: &[Option<MediaInfo>],
) -> Result<RgbaImage> {
    let series = project
        .series
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("series configuration is missing"))?;
    let mut canvas = series_menu::series_main_background(theme, base, series);
    let special_active = features::special_features_active(project);
    let setup_active = features::setup_menu_active_with_media(project, media_infos);
    let layout = main_layout_full(
        theme.template,
        false,
        special_active,
        setup_active,
        &project.menu.layout,
    );
    let mut buttons = vec![("Play All", layout.play), ("Episodes", layout.scenes)];
    if let Some(rect) = layout.special {
        buttons.push(("Special Features", rect));
    }
    if let Some(rect) = layout.setup {
        buttons.push(("Audio & Subtitles", rect));
    }
    for (label, rect) in buttons {
        let img = template::render_button(theme, label, false, rect.w as u32, rect.h as u32);
        overlay_rect(&mut canvas.image, &img, rect);
    }
    Ok(canvas.image)
}

fn render_series_page(
    project: &Project,
    page: usize,
    theme: MenuTheme,
    base: &Canvas,
    thumbs: Option<&SceneThumbCache>,
    media_infos: &[Option<MediaInfo>],
) -> Result<RgbaImage> {
    let series = project
        .series
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("series configuration is missing"))?;
    let feature_indices = features::feature_indices(project);
    let n = feature_indices.len();
    let per_page = series.episodes_per_page;
    let pages = series_menu::page_count(n, per_page);
    let page = page.min(pages.saturating_sub(1));
    let range = series_menu::episode_range(n, per_page, page);
    let geometry = series_menu::page_geometry(per_page, range.len(), page > 0, page + 1 < pages);
    let mut canvas = series_menu::page_background(theme, base, series, page, pages);
    for (slot, ep_index) in range.enumerate() {
        let gi = feature_indices[ep_index];
        let rect = geometry.cards[slot];
        let thumbnail = series_preview_thumbnail(project, gi, thumbs);
        let title = series_menu::episode_code_title(project, gi);
        let runtime = series_preview_runtime(project, gi, media_infos);
        let card = series_menu::render_episode_card(
            theme,
            &thumbnail,
            &title,
            &runtime,
            false,
            rect.w as u32,
            rect.h as u32,
        );
        overlay_rect(&mut canvas.image, &card, rect);
    }
    for button in &geometry.nav_buttons {
        let label = match button.kind {
            series_menu::PageNavKind::Prev => "Prev Page",
            series_menu::PageNavKind::Next => "Next Page",
            series_menu::PageNavKind::Main => "Main Menu",
        };
        let img = template::render_button(
            theme,
            label,
            false,
            button.rect.w as u32,
            button.rect.h as u32,
        );
        overlay_rect(&mut canvas.image, &img, button.rect);
    }
    Ok(canvas.image)
}

fn render_series_detail(
    project: &Project,
    episode_index: usize,
    theme: MenuTheme,
    base: &Canvas,
    thumbs: Option<&SceneThumbCache>,
    media_infos: &[Option<MediaInfo>],
) -> Result<RgbaImage> {
    let series = project
        .series
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("series configuration is missing"))?;
    let feature_indices = features::feature_indices(project);
    let n = feature_indices.len();
    let Some(ep_ordinal) = (n > 0).then(|| episode_index.min(n - 1)) else {
        return Ok(base.image.clone());
    };
    let gi = feature_indices[ep_ordinal];
    let title = &project.titles[gi];
    let number = title.display_episode_number(ep_ordinal);
    let episode_title = title.display_episode_title(ep_ordinal);
    let runtime = series_preview_runtime(project, gi, media_infos);
    let thumbnail = series_preview_thumbnail(project, gi, thumbs);
    let has_scenes = !title.scene_chapters().is_empty();
    let geometry = series_menu::detail_geometry(has_scenes);
    let mut canvas = series_menu::detail_background(
        theme,
        base,
        series,
        number,
        &episode_title,
        &runtime,
        title.synopsis.as_deref().unwrap_or(""),
        Some(&thumbnail),
    );
    for button in &geometry.buttons {
        let label = match button.action {
            series_menu::DetailAction::Play => "Play Episode",
            series_menu::DetailAction::Scenes => "Scenes / Chapters",
            series_menu::DetailAction::Back => "Back to Episodes",
        };
        let img = template::render_button(
            theme,
            label,
            false,
            button.rect.w as u32,
            button.rect.h as u32,
        );
        overlay_rect(&mut canvas.image, &img, button.rect);
    }
    Ok(canvas.image)
}

fn render_series_scenes(
    project: &Project,
    episode_index: usize,
    theme: MenuTheme,
    base: &Canvas,
    thumbs: Option<&SceneThumbCache>,
) -> Result<RgbaImage> {
    let feature_indices = features::feature_indices(project);
    let Some(ep_ordinal) =
        (!feature_indices.is_empty()).then(|| episode_index.min(feature_indices.len() - 1))
    else {
        return Ok(base.image.clone());
    };
    let ep_index = feature_indices[ep_ordinal];
    let title = &project.titles[ep_index];
    let scene_times = title.scene_chapters();
    let scene_pages = if scene_times.is_empty() {
        1
    } else {
        scene_times.len().div_ceil(crate::scenes::SCENES_PER_PAGE)
    };
    let layout = scenes_layout_with_overrides(
        theme.template,
        if scene_times.len() > crate::scenes::SCENES_PER_PAGE {
            crate::scenes::SCENES_PER_PAGE
        } else {
            scene_times.len()
        },
        &project.menu.layout,
    );
    let mut subtitle = series_menu::episode_code_title(project, ep_index);
    if scene_pages > 1 {
        subtitle = format!("{subtitle} · Page 1 of {scene_pages}");
    }
    let mut canvas = paint_scenes_background(theme, base, "Scenes", &subtitle);
    if !scene_times.is_empty() && title.video.is_file() {
        for (k, time) in scene_times
            .iter()
            .take(crate::scenes::SCENES_PER_PAGE)
            .enumerate()
        {
            let thumb = thumbs
                .and_then(|cache| cache.cached_image(&title.video, *time))
                .or_else(|| media::thumbnail(&title.video, *time).ok());
            if let Some(thumb) = thumb {
                let rect = layout.cell(k);
                let img = template::render_scene_button(
                    theme,
                    &thumb,
                    &title.scene_display_title(k),
                    false,
                    rect.w as u32,
                    rect.h as u32,
                );
                overlay_rect(&mut canvas.image, &img, rect);
            }
        }
    }
    overlay_rect(
        &mut canvas.image,
        &template::render_button(
            theme,
            "Back",
            false,
            layout.back.w as u32,
            layout.back.h as u32,
        ),
        layout.back,
    );
    Ok(canvas.image)
}

pub(crate) fn render_series_target(
    project: &Project,
    target: SeriesPreviewTarget,
    thumbs: Option<&SceneThumbCache>,
    media_infos: &[Option<MediaInfo>],
) -> Result<RgbaImage> {
    let theme = MenuTheme::from_menu(&project.menu);
    let image = match target {
        SeriesPreviewTarget::SpecialFeatures(page) => {
            return render_special_features_preview(project, page, thumbs, media_infos);
        }
        SeriesPreviewTarget::Setup => return render_setup_preview(project, media_infos),
        _ => {
            let base = series_menu::base_canvas(project)?;
            match target {
                SeriesPreviewTarget::Main => {
                    render_series_main(project, theme, &base, media_infos)?
                }
                SeriesPreviewTarget::Page(page) => {
                    render_series_page(project, page, theme, &base, thumbs, media_infos)?
                }
                SeriesPreviewTarget::Detail(episode) => {
                    render_series_detail(project, episode, theme, &base, thumbs, media_infos)?
                }
                SeriesPreviewTarget::Scenes(episode) => {
                    render_series_scenes(project, episode, theme, &base, thumbs)?
                }
                SeriesPreviewTarget::SpecialFeatures(_) | SeriesPreviewTarget::Setup => {
                    unreachable!()
                }
            }
        }
    };
    Ok(template::scale_preview(&image, 640, 360))
}

/// Fit a 16:9 preview inside the available width/height.
pub(crate) fn fit_16x9(max_width: f32, max_height: f32) -> egui::Vec2 {
    let max_width = max_width.max(160.0).min(960.0);
    let max_height = max_height.max(90.0);
    let width = max_width.min(max_height * 16.0 / 9.0);
    vec2(width, width * 9.0 / 16.0)
}

pub(crate) fn show(ui: &mut egui::Ui, state: &mut GuiState) {
    show_header(ui, state);
    ui.add_space(6.0);

    let bezel_padding = 8.0;
    let gap_before_timeline = 8.0;
    let avail = ui.available_size();
    let max_image_height =
        (avail.y - super::timeline::MIN_HEIGHT - gap_before_timeline - bezel_padding * 2.0)
            .max(120.0);
    let max_image_width = (avail.x - bezel_padding * 2.0).max(180.0);
    let image_size = fit_16x9(max_image_width, max_image_height);

    let texture = match state.project.disc_mode {
        DiscMode::Movie => match state.preview_tab {
            PreviewTab::Main => state.preview_main.clone(),
            PreviewTab::Scenes => state.preview_scenes.clone(),
            PreviewTab::Titles => state.preview_titles.clone(),
            PreviewTab::SpecialFeatures => state.preview_special.clone(),
            PreviewTab::Setup => state.preview_setup.clone(),
        },
        DiscMode::Series => state.preview_series.clone(),
    };

    let mut image_rect: Option<egui::Rect> = None;
    let mut has_image = false;
    let mut bezel_response: Option<egui::Response> = None;
    let pan_available = state.project.menu.background.is_some()
        && !state.building
        && (state.pan_background || ui.input(|input| input.modifiers.shift));
    let bezel_size = image_size + vec2(bezel_padding * 2.0, bezel_padding * 2.0);
    ui.vertical_centered(|ui| {
        let (bezel_rect, response) = ui.allocate_exact_size(
            bezel_size,
            if pan_available {
                egui::Sense::drag()
            } else {
                egui::Sense::hover()
            },
        );
        bezel_response = Some(if pan_available {
            response.on_hover_cursor(egui::CursorIcon::Grab)
        } else {
            response
        });
        let painter = ui.painter_at(bezel_rect);
        painter.rect(
            bezel_rect,
            CornerRadius::same(theme::RADIUS),
            theme::MONITOR,
            Stroke::new(1.0, theme::HAIRLINE),
            egui::StrokeKind::Inside,
        );
        let inner = egui::Rect::from_min_size(
            bezel_rect.min + vec2(bezel_padding, bezel_padding),
            image_size,
        );
        if let Some(texture) = &texture {
            painter.image(
                texture.id(),
                inner,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
            has_image = true;
        } else {
            painter.rect_filled(inner, CornerRadius::same(4), theme::CANVAS);
            let message = if state.building {
                "Preview is paused while building"
            } else if state.project.disc_mode == DiscMode::Series {
                "Choose episode videos and refresh the preview"
            } else {
                "Choose a video/background and refresh the preview"
            };
            painter.text(
                inner.center(),
                Align2::CENTER_CENTER,
                message,
                FontId::proportional(12.0),
                theme::MUTED,
            );
        }
        image_rect = Some(inner);
    });

    if matches!(state.preview_tab, PreviewTab::Main | PreviewTab::Scenes)
        && state.project.disc_mode == DiscMode::Movie
        && state.layout_editor
        && has_image
        && let Some(rect) = image_rect
    {
        layout_editor_overlay(ui, state, rect);
    }
    if let (Some(rect), Some(response)) = (image_rect, bezel_response.as_ref())
        && pan_available
        && response.dragged()
    {
        let delta = response.drag_delta();
        let dx = delta.x / rect.width().max(1.0) * 2.0;
        let dy = delta.y / rect.height().max(1.0) * 2.0;
        let before_x = state.project.menu.bg_offset_x;
        let before_y = state.project.menu.bg_offset_y;
        state.project.menu.bg_offset_x = (before_x + dx).clamp(-1.0, 1.0);
        state.project.menu.bg_offset_y = (before_y + dy).clamp(-1.0, 1.0);
        if (state.project.menu.bg_offset_x - before_x).abs() > 1e-6
            || (state.project.menu.bg_offset_y - before_y).abs() > 1e-6
        {
            state.notify_menu_changed(ui.ctx(), true);
        }
    }
    ui.add_space(gap_before_timeline);
}

fn show_header(ui: &mut egui::Ui, state: &mut GuiState) {
    let series_mode = state.project.disc_mode == DiscMode::Series;
    let special_active = features::special_features_active(&state.project);
    let setup_active = features::setup_menu_active_with_media(&state.project, &state.media_infos);
    let mut refresh_now = false;

    if series_mode {
        match state.series_preview_tab {
            SeriesPreviewTab::SpecialFeatures if !special_active => {
                state.series_preview_tab = SeriesPreviewTab::Main;
            }
            SeriesPreviewTab::Setup if !setup_active => {
                state.series_preview_tab = SeriesPreviewTab::Main;
            }
            _ => {}
        }
    } else {
        if state.preview_tab == PreviewTab::Titles && !state.has_titles() {
            state.preview_tab = PreviewTab::Main;
        }
        if state.preview_tab == PreviewTab::SpecialFeatures && !special_active {
            state.preview_tab = PreviewTab::Main;
        }
        if state.preview_tab == PreviewTab::Setup && !setup_active {
            state.preview_tab = PreviewTab::Main;
        }
    }

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if series_mode {
            let mut options = vec![
                (SeriesPreviewTab::Main, "Main Menu"),
                (SeriesPreviewTab::EpisodeGrid, "Episode Grid"),
                (SeriesPreviewTab::Scenes, "Scenes"),
            ];
            if special_active {
                options.push((SeriesPreviewTab::SpecialFeatures, "Special Features"));
            }
            if setup_active {
                options.push((SeriesPreviewTab::Setup, "Setup"));
            }
            if let Some(tab) = widgets::segmented(ui, &options, state.series_preview_tab) {
                if tab != state.series_preview_tab {
                    state.series_preview_tab = tab;
                    if tab == SeriesPreviewTab::EpisodeGrid {
                        state.series_preview_detail = false;
                    }
                    refresh_now = true;
                }
            }
        } else {
            let mut options = vec![
                (PreviewTab::Main, "Main Menu"),
                (PreviewTab::Scenes, "Scenes"),
            ];
            if state.has_titles() {
                options.push((PreviewTab::Titles, "Title List"));
            }
            if special_active {
                options.push((PreviewTab::SpecialFeatures, "Special Features"));
            }
            if setup_active {
                options.push((PreviewTab::Setup, "Setup"));
            }
            if let Some(tab) = widgets::segmented(ui, &options, state.preview_tab) {
                if tab != state.preview_tab {
                    state.preview_tab = tab;
                    refresh_now = true;
                }
            }
        }
        if widgets::compact_button(ui, "Refresh", widgets::ButtonKind::Secondary, true).clicked() {
            refresh_now = true;
        }
        if state.preview_stale {
            widgets::badge(ui, "Preview stale", widgets::Tone::Warning);
        }
        if state.project.disc_mode == DiscMode::Movie
            && state.layout_editor
            && matches!(state.preview_tab, PreviewTab::Main | PreviewTab::Scenes)
        {
            widgets::badge(ui, "Editing layout", widgets::Tone::Cyan);
        }
        if state.project.menu.background.is_some()
            && (state.pan_background || ui.input(|input| input.modifiers.shift))
        {
            widgets::badge(ui, "Drag preview to pan background", widgets::Tone::Cyan);
        }
    });

    show_preview_context(ui, state, &mut refresh_now);

    if refresh_now && !state.building {
        state.preview_refresh_at = None;
        state.refresh_preview(ui.ctx());
    }
}

fn special_page_chips(ui: &mut egui::Ui, state: &mut GuiState, refresh_now: &mut bool) {
    let count = features::special_feature_indices(&state.project).len();
    let pages = features::special_feature_pages(&state.project).max(1);
    state.special_preview_page = state.special_preview_page.min(pages.saturating_sub(1));
    ui.horizontal_wrapped(|ui| {
        widgets::hint(
            ui,
            &format!("{} bonus clip{}", count, if count == 1 { "" } else { "s" }),
        );
        if pages > 1 {
            widgets::hint(ui, "Page");
            for page in 0..pages {
                if widgets::tab_button(
                    ui,
                    &format!("{}", page + 1),
                    state.special_preview_page == page,
                    true,
                    vec2(24.0, 21.0),
                )
                .on_hover_text(format!("Special Features page {} of {}", page + 1, pages))
                .clicked()
                {
                    state.special_preview_page = page;
                    *refresh_now = true;
                }
            }
        }
    });
}

fn show_preview_context(ui: &mut egui::Ui, state: &mut GuiState, refresh_now: &mut bool) {
    let series_mode = state.project.disc_mode == DiscMode::Series;
    if series_mode {
        match state.series_preview_tab {
            SeriesPreviewTab::Main => {}
            SeriesPreviewTab::EpisodeGrid => show_series_episode_context(ui, state, refresh_now),
            SeriesPreviewTab::Scenes => {
                let has_submenus = state
                    .project
                    .series
                    .as_ref()
                    .is_some_and(|series| series.episode_submenus);
                let ordinal = state.selected_feature_ordinal();
                let selected = state.selected_feature_index();
                ui.horizontal_wrapped(|ui| {
                    if let Some(title) = state.project.titles.get(selected) {
                        widgets::hint(
                            ui,
                            &format!(
                                "E{:02} · {}",
                                title.display_episode_number(ordinal),
                                widgets::truncate_chars(&title.display_episode_title(ordinal), 28)
                            ),
                        );
                        if !has_submenus {
                            widgets::badge(
                                ui,
                                "Episode submenus are off — scene grids are not authored",
                                widgets::Tone::Warning,
                            );
                        } else if title.scene_chapters().is_empty() {
                            widgets::badge(
                                ui,
                                "No scene markers — add scenes below",
                                widgets::Tone::Warning,
                            );
                        }
                    }
                });
            }
            SeriesPreviewTab::SpecialFeatures => special_page_chips(ui, state, refresh_now),
            SeriesPreviewTab::Setup => setup_context(ui, state),
        }
    } else {
        match state.preview_tab {
            PreviewTab::SpecialFeatures => special_page_chips(ui, state, refresh_now),
            PreviewTab::Setup => setup_context(ui, state),
            _ => {}
        }
    }
}

fn setup_context(ui: &mut egui::Ui, state: &GuiState) {
    let audio = features::setup_audio_options_with_media(&state.project, &state.media_infos).len();
    let subtitles = features::setup_subtitle_options(&state.project)
        .len()
        .saturating_sub(1);
    ui.horizontal_wrapped(|ui| {
        widgets::hint(
            ui,
            &format!(
                "{audio} audio option{} · {subtitles} subtitle track{} · SetStream updates PSR1/PSR2",
                if audio == 1 { "" } else { "s" },
                if subtitles == 1 { "" } else { "s" }
            ),
        );
    });
}

fn show_series_episode_context(ui: &mut egui::Ui, state: &mut GuiState, refresh_now: &mut bool) {
    let episode_count = features::feature_indices(&state.project).len();
    let per_page = state
        .project
        .series
        .as_ref()
        .map(|series| series.episodes_per_page)
        .unwrap_or(4);
    let pages = series_menu::page_count(episode_count, per_page).max(1);
    state.series_preview_page = state.series_preview_page.min(pages.saturating_sub(1));
    let has_submenus = state
        .project
        .series
        .as_ref()
        .is_some_and(|series| series.episode_submenus);
    let selected_ep_ordinal = state.selected_feature_ordinal();
    ui.horizontal_wrapped(|ui| {
        widgets::hint(ui, "Page");
        for page in 0..pages {
            let active = !state.series_preview_detail && state.series_preview_page == page;
            if widgets::tab_button(ui, &format!("{}", page + 1), active, true, vec2(24.0, 21.0))
                .on_hover_text(format!("Episode grid page {} of {}", page + 1, pages))
                .clicked()
            {
                state.series_preview_page = page;
                state.series_preview_detail = false;
                *refresh_now = true;
            }
        }
        ui.add_space(4.0);
        let episode_label = state
            .project
            .titles
            .get(state.selected_feature_index())
            .map(|title| {
                format!(
                    "Detail · E{:02}",
                    title.display_episode_number(selected_ep_ordinal)
                )
            })
            .unwrap_or_else(|| "Detail".to_string());
        let response = widgets::tab_button(
            ui,
            &episode_label,
            state.series_preview_detail,
            has_submenus,
            vec2(0.0, 21.0),
        );
        if response.clicked() {
            state.series_preview_detail = !state.series_preview_detail;
            *refresh_now = true;
        }
        if !has_submenus {
            response.on_disabled_hover_text(
                "Enable Episode submenus in Menu & Branding to preview detail pages.",
            );
        }
        if state.series_preview_detail {
            if let Some(title) = state.project.titles.get(state.selected_feature_index()) {
                widgets::hint(
                    ui,
                    &widgets::truncate_chars(&title.display_episode_title(selected_ep_ordinal), 24),
                );
            }
        }
    });
}

fn layout_editor_overlay(ui: &mut egui::Ui, state: &mut GuiState, image_rect: egui::Rect) {
    if state.building {
        return;
    }
    let template = state.project.menu.template;
    let has_titles = state.has_titles();
    let handles: Vec<(u8, &str, Rect)> = match state.preview_tab {
        PreviewTab::Main => {
            let special_active = features::special_features_active(&state.project);
            let setup_active =
                features::setup_menu_active_with_media(&state.project, &state.media_infos);
            let layout = main_layout_full(
                template,
                has_titles,
                special_active,
                setup_active,
                &state.project.menu.layout,
            );
            let mut handles = vec![(0u8, "Play", layout.play), (1u8, "Scenes", layout.scenes)];
            if let Some(titles) = layout.titles {
                handles.push((2u8, "Titles", titles));
            }
            handles
        }
        PreviewTab::Scenes => {
            let scene_count = state
                .project
                .titles
                .get(state.selected_feature_index())
                .map(|title| title.scene_chapters().len())
                .unwrap_or(0);
            let layout = scenes_layout_with_overrides(
                template,
                scene_count.min(crate::scenes::SCENES_PER_PAGE),
                &state.project.menu.layout,
            );
            vec![(3u8, "Back", layout.back)]
        }
        PreviewTab::Titles | PreviewTab::SpecialFeatures | PreviewTab::Setup => return,
    };

    let scale_x = image_rect.width() / 1920.0;
    let scale_y = image_rect.height() / 1080.0;
    if scale_x <= 0.0 || scale_y <= 0.0 {
        return;
    }
    let handle_id = ui.scope_id().with("menu-layout-handles");
    let mut changed = false;
    for (field, label, logical) in handles {
        let screen = egui::Rect::from_min_size(
            egui::pos2(
                image_rect.left() + logical.x as f32 * scale_x,
                image_rect.top() + logical.y as f32 * scale_y,
            ),
            vec2(logical.w as f32 * scale_x, logical.h as f32 * scale_y),
        );
        let response = ui
            .interact(screen, handle_id.with(field), egui::Sense::drag())
            .on_hover_cursor(egui::CursorIcon::Grab);
        if response.dragged() {
            let delta = response.drag_delta();
            let dx = (delta.x / scale_x).round() as i32;
            let dy = (delta.y / scale_y).round() as i32;
            if dx != 0 || dy != 0 {
                let max_x = (1920i32 - logical.w as i32).max(0);
                let max_y = (1080i32 - logical.h as i32).max(0);
                let x = (logical.x as i32 + dx).clamp(0, max_x) as u16;
                let y = (logical.y as i32 + dy).clamp(0, max_y) as u16;
                let rect = [x, y, logical.w, logical.h];
                match field {
                    0 => state.project.menu.layout.play = Some(rect),
                    1 => state.project.menu.layout.scenes = Some(rect),
                    2 => state.project.menu.layout.titles = Some(rect),
                    3 => state.project.menu.layout.back = Some(rect),
                    _ => {}
                }
                changed = true;
            }
        }
        let stroke = if response.dragged() {
            Stroke::new(2.5, Color32::from_rgb(255, 196, 64))
        } else {
            Stroke::new(1.5, theme::DJ_PON3_CYAN)
        };
        let painter = ui.painter();
        painter.rect_stroke(screen, 2.0, stroke, egui::StrokeKind::Inside);
        let label_pos = screen.left_top() + vec2(4.0, 2.0);
        painter.rect_filled(
            egui::Rect::from_min_size(screen.left_top() + vec2(1.0, 1.0), vec2(112.0, 15.0)),
            2.0,
            Color32::from_black_alpha(170),
        );
        painter.text(
            label_pos,
            Align2::LEFT_TOP,
            format!("{label} · drag"),
            FontId::proportional(11.0),
            Color32::WHITE,
        );
    }
    if changed {
        state.mark_layout_changed(ui.ctx());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_size_stays_sixteen_by_nine_within_bounds() {
        let wide = fit_16x9(1200.0, 900.0);
        assert_eq!(wide, vec2(960.0, 540.0));
        let narrow = fit_16x9(500.0, 900.0);
        assert_eq!(narrow, vec2(500.0, 500.0 * 9.0 / 16.0));
        let short = fit_16x9(1200.0, 270.0);
        assert_eq!(short, vec2(480.0, 270.0));
        assert!((short.x / short.y - 16.0 / 9.0).abs() < 1e-4);
    }
}
