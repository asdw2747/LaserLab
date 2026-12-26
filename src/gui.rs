use anyhow::Result;
use eframe::egui;
use image::RgbaImage;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use crate::audio::resolve_audio_track;
use crate::bitrate::{self, BitrateStatus, SmartBitrateEstimate};
use crate::build::{BuildOptions, build};
use crate::imagegen::Canvas;
use crate::media::{self, MediaInfo};
use crate::menu as series_menu;
use crate::pgs::{self, SubtitlePosition};
use crate::progress::{BuildEvent, Reporter};
use crate::project::{
    AudioCodec, AudioMode, AudioTrackConfig, DiscMode, DiscSize, EncodingConfig, MAX_AUDIO_TRACKS,
    MAX_SERIES_EPISODES, MAX_SUBTITLE_TRACKS, MAX_TITLES, MenuConfig, MenuTemplate,
    OutputResolution, Project, SeriesConfig, SubtitleTrackConfig, TitleConfig,
};
use crate::scenes::{self, MAX_SCENES};
use crate::series;
use crate::template::{
    self, MenuTheme, Rect, main_layout_with_overrides, paint_main_background,
    paint_scenes_background, scenes_layout_with_overrides, title_list_layout,
};
use crate::util;

pub fn run(path: Option<&Path>) -> Result<()> {
    let state = GuiState::new(path.map(Path::to_path_buf));
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1220.0, 860.0])
            .with_min_inner_size([960.0, 680.0]),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        "LaserLab",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_theme(egui::Theme::Dark);
            let mut style = (*cc.egui_ctx.global_style()).clone();
            style.visuals = egui::Visuals::dark();
            let text = egui::Color32::from_rgb(232, 236, 244);
            style.visuals.override_text_color = Some(text);
            style.visuals.selection.stroke.color = text;
            style.visuals.selection.bg_fill = egui::Color32::from_rgb(42, 92, 170);
            for widget in [
                &mut style.visuals.widgets.inactive,
                &mut style.visuals.widgets.hovered,
                &mut style.visuals.widgets.active,
                &mut style.visuals.widgets.open,
            ] {
                widget.fg_stroke.color = text;
            }
            style.spacing.item_spacing = egui::vec2(8.0, 6.0);
            cc.egui_ctx.set_global_style(style);
            Ok(Box::new(GuiApp { state }))
        }),
    )
    .map_err(|e| anyhow::anyhow!("could not open the editor: {e}"))
}

struct GuiApp {
    state: GuiState,
}

impl eframe::App for GuiApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.state.ui(ui);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PreviewTab {
    Main,
    Scenes,
    Titles,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SeriesPreviewKind {
    Main,
    Page,
    Detail,
}

#[derive(Clone)]
struct HistoryEntry {
    project: Project,
    dirty: bool,
}

fn config_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("LASERLAB_CONFIG_DIR") {
        return Some(PathBuf::from(dir));
    }
    #[cfg(windows)]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return Some(PathBuf::from(appdata).join("LaserLab"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            return Some(
                PathBuf::from(home)
                    .join("Library")
                    .join("Application Support")
                    .join("LaserLab"),
            );
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(dir) = std::env::var_os("XDG_CONFIG_HOME") {
            return Some(PathBuf::from(dir).join("laserlab"));
        }
        if let Some(home) = std::env::var_os("HOME") {
            return Some(PathBuf::from(home).join(".config").join("laserlab"));
        }
    }
    None
}

fn recent_projects_path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join("recent.json"))
}

fn autosave_file_path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join("autosave.toml"))
}

fn load_recent_projects() -> Vec<PathBuf> {
    let Some(path) = recent_projects_path() else {
        return Vec::new();
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    serde_json::from_str::<Vec<PathBuf>>(&text).unwrap_or_default()
}

fn save_recent_projects(paths: &[PathBuf]) {
    let Some(path) = recent_projects_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(paths) {
        let _ = std::fs::write(path, json);
    }
}

fn clear_autosave_file() {
    if let Some(path) = autosave_file_path() {
        let _ = std::fs::remove_file(path);
    }
}

fn write_autosave(project: &Project) -> Result<()> {
    let path = autosave_file_path()
        .ok_or_else(|| anyhow::anyhow!("no configuration directory is available for autosave"))?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let cwd = std::env::current_dir()?;
    let mut snapshot = project.clone();
    snapshot.absolutize_paths(&cwd);
    let tmp = path.with_file_name("autosave.toml.tmp");
    snapshot.save(&tmp)?;
    if path.exists() {
        std::fs::remove_file(&path)?;
    }
    std::fs::rename(&tmp, &path)?;
    Ok(())
}

/// Offer to recover an autosave left by an earlier session.
fn recover_autosave_if_any() -> Option<Project> {
    let path = autosave_file_path()?;
    if !path.is_file() {
        return None;
    }
    let loaded = Project::load(&path).ok();
    let Some(project) = loaded else {
        let _ = std::fs::remove_file(&path);
        return None;
    };
    let recover = rfd::MessageDialog::new()
        .set_title("LaserLab autosave")
        .set_level(rfd::MessageLevel::Info)
        .set_description("An autosaved project from an earlier session was found.\n\nRecover it?")
        .set_buttons(rfd::MessageButtons::YesNo)
        .show()
        == rfd::MessageDialogResult::Yes;
    if recover {
        Some(project)
    } else {
        let _ = std::fs::remove_file(&path);
        None
    }
}

struct GuiState {
    project: Project,
    project_path: Option<PathBuf>,
    dirty: bool,
    building: bool,
    cancel: Option<Arc<AtomicBool>>,
    event_rx: Option<Receiver<BuildEvent>>,
    result_rx: Option<Receiver<Result<PathBuf>>>,
    status: String,
    log: Vec<String>,
    progress: f32,
    progress_label: String,
    tool_error: Option<String>,
    selected_title: usize,
    media_infos: Vec<Option<MediaInfo>>,
    media_errors: Vec<Option<String>>,
    validation_errors: Vec<Option<String>>,
    global_error: Option<String>,
    preview_tab: PreviewTab,
    preview_main: Option<egui::TextureHandle>,
    preview_scenes: Option<egui::TextureHandle>,
    preview_titles: Option<egui::TextureHandle>,
    preview_series: Option<egui::TextureHandle>,
    series_preview_kind: SeriesPreviewKind,
    series_preview_page: usize,
    series_preview_episode: usize,
    preview_stale: bool,
    preview_auto_pending: bool,
    preview_refresh_at: Option<std::time::Instant>,
    selected_scene: usize,
    dragging_scene: Option<usize>,
    scene_thumbs: Option<SceneThumbCache>,
    undo_stack: Vec<HistoryEntry>,
    redo_stack: Vec<HistoryEntry>,
    last_history_at: Option<Instant>,
    last_history_pointer_down: bool,
    suppress_history_this_frame: bool,
    recent_projects: Vec<PathBuf>,
    autosave_due: Option<Instant>,
    last_autosave: Option<Instant>,
    layout_editor: bool,
    bitrate_estimate: Option<SmartBitrateEstimate>,
    bitrate_error: Option<String>,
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

struct SceneThumbCache {
    tx: mpsc::Sender<SceneThumbRequest>,
    rx: mpsc::Receiver<SceneThumbResult>,
    entries: HashMap<SceneThumbKey, SceneThumbEntry>,
    pending: usize,
}

impl SceneThumbCache {
    fn new(ctx: egui::Context) -> Self {
        let (tx, req_rx) = mpsc::channel::<SceneThumbRequest>();
        let (res_tx, rx) = mpsc::channel::<SceneThumbResult>();
        let _ = std::thread::Builder::new()
            .name("scene-thumbnails".to_string())
            .spawn(move || {
                while let Ok(req) = req_rx.recv() {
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
            });
        Self {
            tx,
            rx,
            entries: HashMap::new(),
            pending: 0,
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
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

    fn cached_image(&self, video: &Path, time: f64) -> Option<RgbaImage> {
        let key = SceneThumbKey::new(video, time);
        match self.entries.get(&key) {
            Some(SceneThumbEntry::Ready { image, .. }) => Some(image.clone()),
            _ => None,
        }
    }

    fn failed(&self, video: &Path, time: f64) -> bool {
        let key = SceneThumbKey::new(video, time);
        matches!(self.entries.get(&key), Some(SceneThumbEntry::Failed))
    }

    fn texture(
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

impl GuiState {
    fn new(path: Option<PathBuf>) -> Self {
        let tools = util::check_tools();
        let tool_error = if tools.ok() {
            None
        } else {
            Some(tools.issues.join("\n"))
        };
        let (mut project, project_path, mut status, mut log) = match path {
            Some(path) => match Project::load(&path) {
                Ok(project) => (project, Some(path), "Ready".to_string(), Vec::new()),
                Err(err) => (
                    new_project(),
                    None,
                    format!("Could not open {}: {err:#}", path.display()),
                    vec![format!("Could not open {}: {err:#}", path.display())],
                ),
            },
            None => (new_project(), None, "New project".to_string(), Vec::new()),
        };
        let mut dirty = false;
        let mut recovered = false;
        if let Some(recovered_project) = recover_autosave_if_any() {
            project = recovered_project;
            dirty = true;
            recovered = true;
            status = "Recovered autosaved project".to_string();
            log.push(status.clone());
        }
        let recent_projects = load_recent_projects();
        let mut state = Self {
            project,
            project_path,
            dirty,
            building: false,
            cancel: None,
            event_rx: None,
            result_rx: None,
            status,
            log,
            progress: 0.0,
            progress_label: String::new(),
            tool_error,
            selected_title: 0,
            media_infos: Vec::new(),
            media_errors: Vec::new(),
            validation_errors: Vec::new(),
            global_error: None,
            preview_tab: PreviewTab::Main,
            preview_main: None,
            preview_scenes: None,
            preview_titles: None,
            preview_series: None,
            series_preview_kind: SeriesPreviewKind::Main,
            series_preview_page: 0,
            series_preview_episode: 0,
            preview_stale: true,
            preview_auto_pending: true,
            preview_refresh_at: None,
            selected_scene: 0,
            dragging_scene: None,
            scene_thumbs: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            last_history_at: None,
            last_history_pointer_down: false,
            suppress_history_this_frame: false,
            recent_projects,
            autosave_due: if recovered {
                Some(Instant::now() + Duration::from_secs(3))
            } else {
                None
            },
            last_autosave: None,
            layout_editor: false,
            bitrate_estimate: None,
            bitrate_error: None,
        };
        state.refresh_sources_all();
        state
    }

    fn title_count(&self) -> usize {
        self.project.titles.len()
    }

    fn selected(&self) -> usize {
        self.selected_title
            .min(self.title_count().saturating_sub(1))
    }

    fn ui(&mut self, root: &mut egui::Ui) {
        self.poll_build();
        if self.scene_thumbs.is_none() {
            self.scene_thumbs = Some(SceneThumbCache::new(root.ctx().clone()));
        }
        if let Some(cache) = &mut self.scene_thumbs {
            cache.poll(root.ctx());
        }
        if self.building {
            root.ctx().request_repaint_after(Duration::from_millis(100));
        }
        let before_project = self.project.clone();
        let before_dirty = self.dirty;
        self.suppress_history_this_frame = false;
        self.handle_shortcuts(root.ctx());
        if self.building || !self.dirty {
            self.autosave_due = None;
        } else if let Some(due) = self.autosave_due {
            let now = Instant::now();
            if now >= due {
                self.autosave_due = None;
                match write_autosave(&self.project) {
                    Ok(()) => {
                        self.last_autosave = Some(Instant::now());
                    }
                    Err(err) => {
                        self.status = format!("Autosave failed: {err:#}");
                    }
                }
            } else {
                root.ctx().request_repaint_after(due.duration_since(now));
            }
        }
        if self.preview_auto_pending {
            self.preview_auto_pending = false;
            self.preview_refresh_at = None;
            self.refresh_preview(root.ctx());
        } else if let Some(deadline) = self.preview_refresh_at {
            let now = std::time::Instant::now();
            if now >= deadline {
                self.preview_refresh_at = None;
                self.refresh_preview(root.ctx());
            } else {
                root.ctx()
                    .request_repaint_after(deadline.duration_since(now));
            }
        }

        egui::Panel::top("toolbar").show(root, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.heading("LaserLab");
                ui.label(
                    egui::RichText::new(format!("v{} · early preview", env!("CARGO_PKG_VERSION")))
                        .small()
                        .weak(),
                )
                .on_hover_text(
                    "LaserLab is an early-stage project; features and project formats may change.",
                );
                ui.separator();
                let can_edit = !self.building;
                if ui.add_enabled(can_edit, egui::Button::new("New")).clicked() {
                    self.action_new();
                }
                if ui
                    .add_enabled(can_edit, egui::Button::new("Open..."))
                    .clicked()
                {
                    self.action_open();
                }
                if ui
                    .add_enabled(can_edit, egui::Button::new("Save"))
                    .clicked()
                {
                    self.action_save(false);
                }
                if ui
                    .add_enabled(can_edit, egui::Button::new("Save As..."))
                    .clicked()
                {
                    self.action_save(true);
                }
                let can_undo = can_edit && !self.undo_stack.is_empty();
                if ui
                    .add_enabled(can_undo, egui::Button::new("Undo"))
                    .on_hover_text("Undo (Ctrl+Z)")
                    .clicked()
                {
                    self.action_undo();
                }
                let can_redo = can_edit && !self.redo_stack.is_empty();
                if ui
                    .add_enabled(can_redo, egui::Button::new("Redo"))
                    .on_hover_text("Redo (Ctrl+Y / Ctrl+Shift+Z)")
                    .clicked()
                {
                    self.action_redo();
                }
                let recent_menu = self.recent_projects.clone();
                ui.menu_button("Recent", |ui| {
                    let mut chosen = None;
                    let existing: Vec<PathBuf> = recent_menu
                        .iter()
                        .filter(|path| path.is_file())
                        .cloned()
                        .collect();
                    if existing.is_empty() {
                        ui.weak("No recent projects");
                    }
                    for path in existing {
                        let label = path
                            .file_name()
                            .map(|name| name.to_string_lossy().to_string())
                            .unwrap_or_else(|| path.display().to_string());
                        if ui
                            .button(label)
                            .on_hover_text(path.display().to_string())
                            .clicked()
                        {
                            chosen = Some(path);
                            ui.close();
                        }
                    }
                    if let Some(path) = chosen {
                        self.action_open_recent(path);
                    }
                });
                ui.separator();
                let name = self
                    .project_path
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "Untitled".to_string());
                ui.label(format!("{}{}", name, if self.dirty { " *" } else { "" }));
                if self.dirty && self.last_autosave.is_some() {
                    ui.weak("(autosaved)").on_hover_text(
                        "Unsaved changes are backed up automatically for crash recovery.",
                    );
                }
                if self.building {
                    ui.separator();
                    ui.spinner();
                    ui.label("Building...");
                }
            });
            ui.add_space(6.0);
        });

        egui::Panel::left("settings")
            .resizable(true)
            .default_size(530.0)
            .min_size(420.0)
            .show(root, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        self.settings_ui(ui);
                    });
            });

        egui::CentralPanel::default().show(root, |ui| {
            self.preview_ui(ui);
            ui.separator();
            self.build_ui(ui);
        });

        let pointer_down = root.ctx().input(|input| input.pointer.any_down());
        self.finish_frame_history(before_project, before_dirty, pointer_down, root.ctx());
    }

    fn settings_ui(&mut self, ui: &mut egui::Ui) {
        if let Some(err) = &self.tool_error {
            ui.colored_label(
                egui::Color32::from_rgb(255, 150, 150),
                "Video tools are unavailable:",
            );
            ui.label(err);
            ui.separator();
        }

        ui.heading("Project");
        ui.horizontal(|ui| {
            ui.label("Name");
            if ui
                .add(
                    egui::TextEdit::singleline(&mut self.project.name)
                        .desired_width(250.0)
                        .text_color(egui::Color32::from_rgb(232, 236, 244)),
                )
                .changed()
            {
                self.dirty = true;
            }
        });
        let mut output_changed = false;
        ui.horizontal(|ui| {
            ui.label("Output folder");
            let mut text = self.project.output.to_string_lossy().to_string();
            if ui
                .add(
                    egui::TextEdit::singleline(&mut text)
                        .desired_width(215.0)
                        .text_color(egui::Color32::from_rgb(232, 236, 244)),
                )
                .changed()
            {
                self.project.output = PathBuf::from(text);
                output_changed = true;
            }
            if ui.small_button("Choose").clicked() {
                if let Some(p) = rfd::FileDialog::new().pick_folder() {
                    self.project.output = p;
                    output_changed = true;
                }
            }
        });
        let _ = output_changed;
        let mut requested_mode = self.project.disc_mode;
        ui.horizontal(|ui| {
            ui.label("Disc mode");
            egui::ComboBox::from_id_salt("disc-mode-select")
                .selected_text(match self.project.disc_mode {
                    DiscMode::Movie => "Movie",
                    DiscMode::Series => "TV Series",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut requested_mode, DiscMode::Movie, "Movie");
                    ui.selectable_value(&mut requested_mode, DiscMode::Series, "TV Series");
                });
        });
        if requested_mode != self.project.disc_mode {
            self.change_disc_mode(requested_mode);
        }
        if self.project.disc_mode == DiscMode::Series {
            self.series_settings_ui(ui);
        }

        ui.add_space(6.0);
        ui.separator();
        self.titles_ui(ui);

        ui.add_space(6.0);
        ui.separator();
        self.menu_settings_ui(ui);

        ui.add_space(6.0);
        ui.separator();
        self.encoding_settings_ui(ui);
    }

    fn change_disc_mode(&mut self, new_mode: DiscMode) {
        if self.building || new_mode == self.project.disc_mode {
            return;
        }
        if new_mode == DiscMode::Movie && self.project.titles.len() > MAX_TITLES {
            self.status = format!(
                "Cannot switch to Movie mode with {} titles (limit {}); remove episodes first or keep TV Series mode.",
                self.project.titles.len(),
                MAX_TITLES
            );
            self.log.push(self.status.clone());
            return;
        }
        self.project.disc_mode = new_mode;
        if new_mode == DiscMode::Series {
            if self.project.series.is_none() {
                let title = self
                    .project
                    .menu
                    .title
                    .clone()
                    .filter(|title| !title.trim().is_empty())
                    .unwrap_or_else(|| self.project.name.clone());
                self.project.series = Some(SeriesConfig::new(if title.trim().is_empty() {
                    "TV Series".to_string()
                } else {
                    title
                }));
            }
            self.series_preview_kind = SeriesPreviewKind::Main;
            self.series_preview_page = 0;
            self.series_preview_episode = self.selected();
        } else {
            self.preview_tab = PreviewTab::Main;
        }
        self.dirty = true;
        self.preview_stale = true;
        self.preview_auto_pending = true;
        self.preview_refresh_at = None;
        self.preview_main = None;
        self.preview_scenes = None;
        self.preview_titles = None;
        self.preview_series = None;
        self.revalidate_all();
    }

    fn series_settings_ui(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        if let Some(series) = self.project.series.as_mut() {
            ui.add_space(4.0);
            ui.strong("Series");
            ui.horizontal(|ui| {
                ui.label("Series title");
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut series.series_title)
                            .desired_width(300.0)
                            .text_color(egui::Color32::from_rgb(232, 236, 244)),
                    )
                    .changed()
                {
                    changed = true;
                }
            });
            ui.horizontal(|ui| {
                let mut has_season = series.season_number.is_some();
                let mut season = series.season_number.unwrap_or(1);
                if ui.checkbox(&mut has_season, "Season").changed() {
                    series.season_number = has_season.then_some(season);
                    changed = true;
                }
                if ui
                    .add_enabled(has_season, egui::DragValue::new(&mut season).range(1..=999))
                    .changed()
                {
                    if has_season {
                        series.season_number = Some(season);
                    }
                    changed = true;
                }
                ui.separator();
                let mut has_disc = series.disc_number.is_some();
                let mut disc = series.disc_number.unwrap_or(1);
                if ui.checkbox(&mut has_disc, "Disc").changed() {
                    series.disc_number = has_disc.then_some(disc);
                    changed = true;
                }
                if ui
                    .add_enabled(has_disc, egui::DragValue::new(&mut disc).range(1..=999))
                    .changed()
                {
                    if has_disc {
                        series.disc_number = Some(disc);
                    }
                    changed = true;
                }
            });
            ui.horizontal(|ui| {
                ui.label("Episodes per page");
                egui::ComboBox::from_id_salt("series-per-page")
                    .selected_text(format!("{} per page", series.episodes_per_page))
                    .show_ui(ui, |ui| {
                        for count in [4usize, 6] {
                            if ui
                                .selectable_value(
                                    &mut series.episodes_per_page,
                                    count,
                                    format!("{count} per page"),
                                )
                                .changed()
                            {
                                changed = true;
                            }
                        }
                    });
                if ui
                    .checkbox(&mut series.episode_submenus, "Episode submenus")
                    .on_hover_text(
                        "Show an episode detail page with Play Episode, Scenes / Chapters, and Back to Episodes.",
                    )
                    .changed()
                {
                    changed = true;
                }
            });
        }
        if changed {
            self.dirty = true;
            self.preview_stale = true;
            self.preview_auto_pending = true;
            self.preview_refresh_at = None;
            self.revalidate_all();
        }
    }

    fn titles_ui(&mut self, ui: &mut egui::Ui) {
        let series_mode = self.project.disc_mode == DiscMode::Series;
        ui.heading(if series_mode { "Episodes" } else { "Titles" });
        let max_titles = if series_mode {
            MAX_SERIES_EPISODES
        } else {
            MAX_TITLES
        };
        let mut idx = self.selected();
        let mut new_selection = None;
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("title-select")
                .selected_text(
                    self.project
                        .titles
                        .get(idx)
                        .map(|title| {
                            if series_mode {
                                format!(
                                    "E{:02} - {}",
                                    title.display_episode_number(idx),
                                    title.display_episode_title(idx)
                                )
                            } else {
                                title.name.clone()
                            }
                        })
                        .unwrap_or_else(|| "Title".to_string()),
                )
                .show_ui(ui, |ui| {
                    for (i, title) in self.project.titles.iter().enumerate() {
                        let label = if series_mode {
                            format!(
                                "E{:02}: {}",
                                title.display_episode_number(i),
                                title.display_episode_title(i)
                            )
                        } else {
                            format!("{}: {}", i + 1, title.name)
                        };
                        if ui.selectable_label(i == idx, label).clicked() {
                            new_selection = Some(i);
                        }
                    }
                });
            if ui
                .add_enabled(
                    self.project.titles.len() < max_titles,
                    egui::Button::new(if series_mode {
                        "+ Add episode"
                    } else {
                        "+ Add title"
                    }),
                )
                .clicked()
            {
                let number = self.project.titles.len() + 1;
                let name = if series_mode {
                    format!("Episode {number}")
                } else {
                    format!("Title {number}")
                };
                let mut new_title = TitleConfig::new(name.clone(), PathBuf::new());
                if series_mode {
                    new_title.episode_number = Some(number as u32);
                    new_title.episode_title = Some(name);
                }
                self.project.titles.push(new_title);
                new_selection = Some(self.project.titles.len() - 1);
            }
            if ui
                .add_enabled(
                    self.project.titles.len() > 1,
                    egui::Button::new(if series_mode {
                        "Remove episode"
                    } else {
                        "Remove title"
                    }),
                )
                .clicked()
            {
                let remove = self.selected();
                self.project.titles.remove(remove);
                self.selected_title = remove.min(self.project.titles.len() - 1);
                self.selected_scene = 0;
                self.dragging_scene = None;
                self.dirty = true;
                self.preview_stale = true;
                self.preview_auto_pending = true;
                self.refresh_sources_all();
            }
        });
        if let Some(i) = new_selection {
            self.selected_title = i;
            self.selected_scene = 0;
            self.dragging_scene = None;
            self.dirty = true;
            self.preview_stale = true;
            self.preview_auto_pending = true;
            self.ensure_source_vecs();
            if self.media_infos.get(i).and_then(|m| m.as_ref()).is_none() {
                self.probe_title_info(i);
            }
            self.revalidate_all();
        }
        idx = self.selected();
        let Some(_) = self.project.titles.get(idx) else {
            return;
        };

        let mut batch_add = false;
        let mut apply_rules = false;
        if series_mode {
            ui.horizontal(|ui| {
                if ui.button("Batch Add Episodes...").clicked() {
                    batch_add = true;
                }
                let can_apply = self.project.titles.len() > 1;
                if ui
                    .add_enabled(
                        can_apply,
                        egui::Button::new("Apply Track & Chapter Rules to All Episodes"),
                    )
                    .on_hover_text(
                        "Copy Episode 1 audio rules, subtitle style/language rules (keeping each episode's subtitle files), and proportional chapter markers to every episode.",
                    )
                    .clicked()
                {
                    apply_rules = true;
                }
            });
            ui.small("Batch add sorts filenames naturally, fills episode numbers/titles, probes streams, and attaches same-basename .srt/.sup sidecars.");
        }
        if batch_add {
            if let Some(paths) = rfd::FileDialog::new()
                .add_filter(
                    "Episode videos",
                    &["mp4", "mkv", "mov", "m4v", "ts", "m2ts", "avi", "webm"],
                )
                .pick_files()
            {
                let remaining = MAX_SERIES_EPISODES.saturating_sub(self.project.titles.len());
                if paths.len() > remaining {
                    self.status = format!(
                        "Cannot add {} episode(s): only {remaining} of the {MAX_SERIES_EPISODES}-episode limit remain.",
                        paths.len()
                    );
                    self.log.push(self.status.clone());
                } else if !paths.is_empty() {
                    let existing = self.project.titles.len();
                    let new_episodes = series::build_episode_titles(&paths, existing);
                    let added = new_episodes.len();
                    self.project.titles.extend(new_episodes);
                    self.selected_title = existing;
                    self.selected_scene = 0;
                    self.dragging_scene = None;
                    self.dirty = true;
                    self.preview_stale = true;
                    self.preview_auto_pending = true;
                    self.preview_refresh_at = None;
                    self.ensure_source_vecs();
                    for i in existing..self.project.titles.len() {
                        self.probe_title_info(i);
                    }
                    self.status = format!("Batch-added {added} episode(s)");
                    self.log.push(self.status.clone());
                    self.revalidate_all();
                }
            }
        }
        if apply_rules {
            let durations: Vec<Option<f64>> = (0..self.project.titles.len())
                .map(|i| {
                    self.media_infos
                        .get(i)
                        .and_then(|info| info.as_ref())
                        .map(|info| info.duration)
                })
                .collect();
            match series::apply_episode_rules(&mut self.project, &durations) {
                Ok(report) => {
                    for warning in &report.warnings {
                        self.log.push(format!("warning: {warning}"));
                    }
                    self.status = format!(
                        "Applied Episode 1 rules to {} episode(s): {} subtitle track(s) updated, {} chapter set(s) applied.",
                        report.audio_episodes,
                        report.subtitle_tracks_updated,
                        report.chapter_episodes
                    );
                    self.log.push(self.status.clone());
                    self.dirty = true;
                    self.preview_stale = true;
                    self.preview_auto_pending = true;
                    self.preview_refresh_at = None;
                    self.revalidate_all();
                }
                Err(err) => {
                    self.status = format!("Could not apply Episode 1 rules: {err:#}");
                    self.log.push(self.status.clone());
                }
            }
        }
        idx = self.selected();
        let series_mode = self.project.disc_mode == DiscMode::Series;
        let Some(_) = self.project.titles.get(idx) else {
            return;
        };

        let mut title_changed = false;
        let mut video_changed = false;
        let mut add_audio = false;
        let mut add_subtitle = false;
        let mut remove_audio = None;
        let mut remove_subtitle = None;
        let audio_streams: Vec<media::AudioStreamInfo> = self
            .media_infos
            .get(idx)
            .and_then(|i| i.as_ref())
            .map(|i| i.audio_streams.clone())
            .unwrap_or_default();
        let duration = self
            .media_infos
            .get(idx)
            .and_then(|i| i.as_ref())
            .map(|i| i.duration);
        let default_audio_kbps = self.project.encoding.audio_bitrate.unwrap_or(192_000) / 1000;
        let initial_heading = self.project.titles[idx].menu_heading(&self.project, idx);
        let initial_subtitle = self.project.titles[idx].menu_subtitle(&self.project, idx);
        {
            let title = &mut self.project.titles[idx];
            ui.horizontal(|ui| {
                ui.label("Name");
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut title.name)
                            .desired_width(240.0)
                            .text_color(egui::Color32::from_rgb(232, 236, 244)),
                    )
                    .changed()
                {
                    title_changed = true;
                }
            });
            if path_row_with_picker(
                ui,
                "Video",
                &mut title.video,
                "Choose video",
                PickerKind::Video,
            ) {
                title_changed = true;
                video_changed = true;
            }
            if let Some(info) = self.media_infos.get(idx).and_then(|i| i.as_ref()) {
                ui.colored_label(
                    egui::Color32::from_rgb(150, 210, 170),
                    format!(
                        "{}x{}  •  {:.3} fps  •  {}  •  {} audio track(s)",
                        info.width,
                        info.height,
                        info.fps.0 as f64 / info.fps.1 as f64,
                        util::fmt_time(info.duration),
                        info.audio_streams.len()
                    ),
                );
            }
            if let Some(err) = self.media_errors.get(idx).and_then(|e| e.as_ref()) {
                ui.colored_label(egui::Color32::from_rgb(255, 150, 150), err);
            }
            if let Some(err) = self.validation_errors.get(idx).and_then(|e| e.as_ref()) {
                if Some(err) != self.media_errors.get(idx).and_then(|e| e.as_ref()) {
                    ui.colored_label(egui::Color32::from_rgb(255, 150, 150), err);
                }
            }

            if series_mode {
                ui.add_space(4.0);
                ui.strong("Episode metadata");
                ui.horizontal(|ui| {
                    ui.label("Episode #");
                    let mut number = title.episode_number.unwrap_or((idx + 1) as u32);
                    if ui
                        .add(egui::DragValue::new(&mut number).range(1..=9999).speed(1))
                        .changed()
                    {
                        title.episode_number = Some(number);
                        title_changed = true;
                    }
                    ui.label("Episode title");
                    let mut episode_title = title.episode_title.clone().unwrap_or_default();
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut episode_title)
                                .desired_width(240.0)
                                .text_color(egui::Color32::from_rgb(232, 236, 244)),
                        )
                        .changed()
                    {
                        title.episode_title = Some(episode_title);
                        title_changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Synopsis");
                    let mut synopsis = title.synopsis.clone().unwrap_or_default();
                    if ui
                        .add(
                            egui::TextEdit::multiline(&mut synopsis)
                                .desired_width(430.0)
                                .desired_rows(2)
                                .text_color(egui::Color32::from_rgb(232, 236, 244)),
                        )
                        .changed()
                    {
                        title.synopsis = Some(synopsis);
                        title_changed = true;
                    }
                });
            }

            ui.add_space(4.0);
            if scene_editor_ui(
                ui,
                title,
                duration,
                &mut self.selected_scene,
                &mut self.dragging_scene,
                &mut self.scene_thumbs,
            ) {
                title_changed = true;
            }

            ui.add_space(4.0);
            ui.strong("Audio tracks");
            if title.audio.is_empty() {
                ui.label("Auto: copies the first source track when compatible (AC-3, E-AC-3, DTS, TrueHD), otherwise converts to LPCM for FLAC/PCM or AC-3 for lossy sources.");
            }
            let default_audio_bitrate = default_audio_kbps * 1000;
            for (k, track) in title.audio.iter_mut().enumerate() {
                ui.group(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(format!("A{}", k + 1));
                        if audio_streams.is_empty() {
                            ui.label("no source audio");
                        } else {
                            let current = audio_streams
                                .get(track.source)
                                .map(|s| format!("S{}: {}", track.source + 1, s.summary()))
                                .unwrap_or_else(|| format!("Source {}", track.source + 1));
                            egui::ComboBox::from_id_salt(("audio-src", idx, k))
                                .selected_text(current)
                                .show_ui(ui, |ui| {
                                    for (si, s) in audio_streams.iter().enumerate() {
                                        let label = format!("S{}: {}", si + 1, s.summary());
                                        if ui
                                            .selectable_value(&mut track.source, si, label)
                                            .changed()
                                        {
                                            title_changed = true;
                                        }
                                    }
                                });
                        }
                        egui::ComboBox::from_id_salt(("audio-mode", idx, k))
                            .selected_text(track.mode.as_str())
                            .show_ui(ui, |ui| {
                                for mode in [AudioMode::Auto, AudioMode::Copy, AudioMode::Encode] {
                                    if ui
                                        .selectable_value(&mut track.mode, mode, mode.as_str())
                                        .changed()
                                    {
                                        title_changed = true;
                                    }
                                }
                            });
                        if ui.small_button("Remove").clicked() {
                            remove_audio = Some(k);
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Lang");
                        if ui
                            .add(
                                egui::TextEdit::singleline(&mut track.language)
                                    .desired_width(42.0)
                                    .text_color(egui::Color32::from_rgb(232, 236, 244)),
                            )
                            .changed()
                        {
                            title_changed = true;
                        }
                        if track.mode == AudioMode::Encode {
                            ui.label("Target");
                            egui::ComboBox::from_id_salt(("audio-codec", idx, k))
                                .selected_text(track.codec.as_str())
                                .show_ui(ui, |ui| {
                                    for codec in [
                                        AudioCodec::Auto,
                                        AudioCodec::Ac3,
                                        AudioCodec::Eac3,
                                        AudioCodec::Dts,
                                        AudioCodec::Lpcm,
                                    ] {
                                        if ui
                                            .selectable_value(
                                                &mut track.codec,
                                                codec,
                                                codec.as_str(),
                                            )
                                            .changed()
                                        {
                                            title_changed = true;
                                        }
                                    }
                                });
                        }
                        let show_bitrate = track.mode != AudioMode::Copy
                            && !(track.mode == AudioMode::Encode
                                && track.codec == AudioCodec::Lpcm);
                        if show_bitrate {
                            ui.label("Bitrate");
                            let source_channels = audio_streams
                                .get(track.source)
                                .map(|s| s.channels)
                                .unwrap_or(2);
                            let is_dts =
                                track.mode == AudioMode::Encode && track.codec == AudioCodec::Dts;
                            let fallback_kbps = if is_dts {
                                if source_channels > 2 { 1536 } else { 768 }
                            } else if source_channels > 2 {
                                640
                            } else {
                                default_audio_kbps
                            };
                            let max_kbps = if is_dts { 1536 } else { 640 };
                            let mut kbps = track.bitrate.unwrap_or(fallback_kbps * 1000) / 1000;
                            if ui
                                .add(
                                    egui::DragValue::new(&mut kbps)
                                        .range(32..=max_kbps)
                                        .speed(8)
                                        .suffix(" k"),
                                )
                                .changed()
                            {
                                track.bitrate = Some(kbps * 1000);
                                title_changed = true;
                            }
                        }
                    });
                    let source = audio_streams.get(track.source);
                    let source_index = source.map(|_| track.source);
                    match resolve_audio_track(track, source, source_index, default_audio_bitrate) {
                        Ok(resolved) => {
                            ui.small(resolved.description);
                            if let Some(warning) = resolved.warning {
                                ui.colored_label(egui::Color32::from_rgb(230, 190, 110), warning);
                            }
                        }
                        Err(err) => {
                            ui.colored_label(
                                egui::Color32::from_rgb(255, 150, 150),
                                format!("{err:#}"),
                            );
                        }
                    }
                });
            }
            if ui
                .add_enabled(
                    title.audio.len() < MAX_AUDIO_TRACKS,
                    egui::Button::new("+ Add audio track"),
                )
                .clicked()
            {
                add_audio = true;
            }

            ui.add_space(4.0);
            ui.strong("Subtitles (SRT or PGS .sup)");
            for (k, sub) in title.subtitles.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(format!("S{}", k + 1));
                    let mut file_text = sub.file.to_string_lossy().to_string();
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut file_text)
                                .desired_width(185.0)
                                .text_color(egui::Color32::from_rgb(232, 236, 244)),
                        )
                        .changed()
                    {
                        sub.file = PathBuf::from(file_text);
                        title_changed = true;
                    }
                    if ui.small_button("Choose").clicked() {
                        if let Some(p) = rfd::FileDialog::new()
                            .add_filter("Subtitles (SRT or PGS)", &["srt", "sup"])
                            .pick_file()
                        {
                            sub.file = p;
                            title_changed = true;
                        }
                    }
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut sub.language)
                                .desired_width(42.0)
                                .text_color(egui::Color32::from_rgb(232, 236, 244)),
                        )
                        .changed()
                    {
                        title_changed = true;
                    }
                    if ui.small_button("Remove").clicked() {
                        remove_subtitle = Some(k);
                    }
                });
                if sub.is_srt() {
                    ui.group(|ui| {
                        ui.horizontal(|ui| {
                            ui.label("SRT style");
                            ui.label("Size");
                            let mut size = sub.font_size.unwrap_or(pgs::DEFAULT_SUBTITLE_FONT_SIZE);
                            if ui
                                .add(
                                    egui::DragValue::new(&mut size)
                                        .range(20..=120)
                                        .speed(1)
                                        .suffix(" px"),
                                )
                                .changed()
                            {
                                sub.font_size = Some(size);
                                title_changed = true;
                            }
                            ui.label("Position");
                            let mut position = sub.position.unwrap_or_default();
                            egui::ComboBox::from_id_salt(("sub-pos", idx, k))
                                .selected_text(title_case(position.as_str()))
                                .show_ui(ui, |ui| {
                                    for option in [
                                        SubtitlePosition::Bottom,
                                        SubtitlePosition::Top,
                                        SubtitlePosition::Middle,
                                    ] {
                                        if ui
                                            .selectable_value(
                                                &mut position,
                                                option,
                                                title_case(option.as_str()),
                                            )
                                            .changed()
                                        {
                                            sub.position = Some(position);
                                            title_changed = true;
                                        }
                                    }
                                });
                        });
                        ui.horizontal(|ui| {
                            ui.label("Outline");
                            let mut outline = sub.outline.unwrap_or(pgs::DEFAULT_SUBTITLE_OUTLINE);
                            if ui
                                .add(
                                    egui::DragValue::new(&mut outline)
                                        .range(0..=10)
                                        .speed(1)
                                        .suffix(" px"),
                                )
                                .changed()
                            {
                                sub.outline = Some(outline);
                                title_changed = true;
                            }
                            ui.label("Margin");
                            let mut margin = sub.margin.unwrap_or(pgs::DEFAULT_SUBTITLE_MARGIN);
                            if ui
                                .add(
                                    egui::DragValue::new(&mut margin)
                                        .range(0..=400)
                                        .speed(1)
                                        .suffix(" px"),
                                )
                                .changed()
                            {
                                sub.margin = Some(margin);
                                title_changed = true;
                            }
                            if ui.small_button("Reset style").clicked() {
                                sub.reset_style();
                                title_changed = true;
                            }
                        });
                        ui.horizontal(|ui| {
                            if optional_color_row(
                                ui,
                                "Text color",
                                &mut sub.text_color,
                                [255, 255, 255],
                            ) {
                                title_changed = true;
                            }
                            if optional_color_row(
                                ui,
                                "Outline color",
                                &mut sub.outline_color,
                                [0, 0, 0],
                            ) {
                                title_changed = true;
                            }
                        });
                        ui.small(
                            "SRT cues are converted to PGS with the bundled font when building.",
                        );
                    });
                } else {
                    ui.small("Imported PGS (.sup) stream is used unchanged.");
                }
            }
            if ui
                .add_enabled(
                    title.subtitles.len() < MAX_SUBTITLE_TRACKS,
                    egui::Button::new("+ Add subtitle"),
                )
                .clicked()
            {
                add_subtitle = true;
            }

            if !series_mode {
                ui.add_space(4.0);
                ui.strong("Title menu text");
                let mut heading = initial_heading.clone();
                ui.horizontal(|ui| {
                    ui.label("Heading");
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut heading)
                                .desired_width(240.0)
                                .text_color(egui::Color32::from_rgb(232, 236, 244)),
                        )
                        .changed()
                    {
                        title_changed = true;
                    }
                });
                if heading != initial_heading {
                    title.menu_title = Some(heading);
                }
                let mut subtitle = initial_subtitle.clone();
                ui.horizontal(|ui| {
                    ui.label("Subtitle");
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut subtitle)
                                .desired_width(240.0)
                                .text_color(egui::Color32::from_rgb(232, 236, 244)),
                        )
                        .changed()
                    {
                        title_changed = true;
                    }
                });
                if subtitle != initial_subtitle {
                    title.menu_subtitle = Some(subtitle);
                }
            }
            if let Some(i) = remove_audio {
                if i < title.audio.len() {
                    title.audio.remove(i);
                    title_changed = true;
                }
            }
            if add_audio {
                let language = audio_streams
                    .first()
                    .and_then(|s| s.language.clone())
                    .unwrap_or_else(|| "eng".to_string());
                title.audio.push(AudioTrackConfig::new(0, language, None));
                title_changed = true;
            }
            if let Some(i) = remove_subtitle {
                if i < title.subtitles.len() {
                    title.subtitles.remove(i);
                    title_changed = true;
                }
            }
        }
        if add_subtitle {
            if let Some(p) = rfd::FileDialog::new()
                .add_filter("Subtitles (SRT or PGS)", &["srt", "sup"])
                .pick_file()
            {
                self.project.titles[idx]
                    .subtitles
                    .push(SubtitleTrackConfig::new(p, "eng"));
                title_changed = true;
            }
        }
        if title_changed {
            self.dirty = true;
            self.preview_stale = true;
        }
        if video_changed {
            self.ensure_source_vecs();
            self.probe_title_info(idx);
        }
        if title_changed || video_changed {
            if !self.building {
                self.schedule_preview_refresh(ui.ctx());
            }
            self.revalidate_all();
        }
    }

    fn menu_settings_ui(&mut self, ui: &mut egui::Ui) {
        ui.heading("Disc menu");
        let mut changed = false;
        let mut bg_changed = false;
        let mut music_changed = false;
        if path_row_optional_with_picker(
            ui,
            "Background",
            &mut self.project.menu.background,
            "Choose",
            PickerKind::Background,
        ) {
            bg_changed = true;
        }
        if path_row_optional_with_picker(
            ui,
            "Music",
            &mut self.project.menu.music,
            "Choose",
            PickerKind::Music,
        ) {
            music_changed = true;
        }
        ui.horizontal(|ui| {
            ui.label("Disc title");
            let mut title = self
                .project
                .menu
                .title
                .clone()
                .unwrap_or_else(|| self.project.name.clone());
            if ui
                .add(
                    egui::TextEdit::singleline(&mut title)
                        .desired_width(240.0)
                        .text_color(egui::Color32::from_rgb(232, 236, 244)),
                )
                .changed()
            {
                self.project.menu.title = Some(title);
                changed = true;
            }
        });
        ui.horizontal(|ui| {
            ui.label("Disc subtitle");
            let mut subtitle = self.project.menu.subtitle.clone().unwrap_or_default();
            if ui
                .add(
                    egui::TextEdit::singleline(&mut subtitle)
                        .desired_width(220.0)
                        .text_color(egui::Color32::from_rgb(232, 236, 244)),
                )
                .changed()
            {
                self.project.menu.subtitle = Some(subtitle);
                changed = true;
            }
        });
        ui.horizontal(|ui| {
            ui.label("Template");
            let before = self.project.menu.template;
            egui::ComboBox::from_id_salt("template-select")
                .selected_text(title_case(self.project.menu.template.as_str()))
                .show_ui(ui, |ui| {
                    for template in MenuTemplate::ALL {
                        ui.selectable_value(
                            &mut self.project.menu.template,
                            template,
                            title_case(template.as_str()),
                        );
                    }
                });
            if self.project.menu.template != before {
                changed = true;
            }
        });

        let template = self.project.menu.template;
        let default_accent = template::default_accent(template);
        let default_heading = template::default_heading_color(template);
        let default_radius = template::default_button_radius(template);
        let menu = &mut self.project.menu;
        ui.add_space(4.0);
        ui.strong("Menu styling");
        ui.label("Optional overrides; unset values use the selected template's defaults.");
        if optional_color_row(ui, "Accent color", &mut menu.accent_color, default_accent) {
            changed = true;
        }
        if optional_color_row(
            ui,
            "Heading color",
            &mut menu.heading_color,
            default_heading,
        ) {
            changed = true;
        }
        ui.horizontal(|ui| {
            ui.label("Background dim");
            let mut dim = menu.background_dim.unwrap_or(0.0);
            if ui
                .add(
                    egui::Slider::new(&mut dim, 0.0..=0.75)
                        .fixed_decimals(2)
                        .show_value(true),
                )
                .changed()
            {
                menu.background_dim = Some(dim);
                changed = true;
            }
        });
        ui.horizontal(|ui| {
            ui.label("Heading scale");
            let mut scale = menu.heading_scale.unwrap_or(1.0);
            if ui
                .add(
                    egui::Slider::new(&mut scale, 0.75..=1.35)
                        .fixed_decimals(2)
                        .show_value(true),
                )
                .changed()
            {
                menu.heading_scale = Some(scale);
                changed = true;
            }
        });
        let mut radius_enabled = menu.button_radius.is_some();
        let mut radius = menu.button_radius.unwrap_or(default_radius) as i32;
        ui.horizontal(|ui| {
            if ui
                .checkbox(&mut radius_enabled, "Button corner radius")
                .changed()
            {
                menu.button_radius = radius_enabled.then_some(radius.clamp(0, 40) as u8);
                changed = true;
            }
            ui.add_enabled_ui(radius_enabled, |ui| {
                if ui
                    .add(egui::Slider::new(&mut radius, 0..=40).suffix(" px"))
                    .changed()
                {
                    menu.button_radius = Some(radius.clamp(0, 40) as u8);
                    changed = true;
                }
            });
        });
        if ui.button("Reset styling to template defaults").clicked() {
            menu.accent_color = None;
            menu.heading_color = None;
            menu.background_dim = None;
            menu.heading_scale = None;
            menu.button_radius = None;
            changed = true;
        }
        if bg_changed {
            changed = true;
            self.preview_stale = true;
            self.preview_auto_pending = true;
        }
        if music_changed {
            changed = true;
        }
        if changed {
            self.dirty = true;
            self.preview_stale = true;
            self.schedule_preview_refresh(ui.ctx());
            self.revalidate_all();
        }
    }

    fn smart_bitrate_summary_ui(&self, ui: &mut egui::Ui) {
        let red = egui::Color32::from_rgb(255, 130, 130);
        let amber = egui::Color32::from_rgb(238, 190, 96);
        if let Some(estimate) = &self.bitrate_estimate {
            let smart_active = self.project.encoding.smart_bitrate
                && self.project.encoding.disc_size != DiscSize::Custom;
            let label = if smart_active {
                "Calculated bitrate"
            } else {
                "Selected bitrate"
            };
            let size_text = match estimate.usable_bytes {
                Some(usable) => format!(
                    "Estimated ISO: ~{:.1} GB / {:.1} GiB max",
                    estimate.estimated_iso_bytes as f64 / 1_000_000_000.0,
                    usable as f64 / bitrate::GIB as f64
                ),
                None => format!(
                    "Estimated ISO: ~{:.1} GB (custom disc — no capacity limit)",
                    estimate.estimated_iso_bytes as f64 / 1_000_000_000.0
                ),
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(format!(
                    "{label}: {:.1} Mbps",
                    estimate.video_bitrate as f64 / 1_000_000.0
                ));
                ui.separator();
                ui.label(size_text);
            });
            if smart_active && estimate.status == BitrateStatus::Capped {
                ui.colored_label(amber, "Video bitrate was capped for disc/mux safety.");
            }
            for warning in &estimate.warnings {
                let color = if estimate.status == BitrateStatus::Overflow {
                    red
                } else {
                    amber
                };
                ui.colored_label(color, format!("Warning: {warning}"));
            }
        } else if let Some(err) = &self.bitrate_error {
            ui.colored_label(amber, format!("Bitrate estimate unavailable: {err}"));
        }
    }

    fn encoding_settings_ui(&mut self, ui: &mut egui::Ui) {
        ui.heading("Encoding");
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.label("Resolution");
            let before = self.project.encoding.resolution;
            egui::ComboBox::from_id_salt("resolution-select")
                .selected_text(self.project.encoding.resolution.as_str())
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.project.encoding.resolution,
                        OutputResolution::P1080,
                        "1080p",
                    );
                    ui.selectable_value(
                        &mut self.project.encoding.resolution,
                        OutputResolution::P720,
                        "720p",
                    );
                });
            if self.project.encoding.resolution != before {
                changed = true;
            }
        });
        ui.horizontal(|ui| {
            ui.label("FPS");
            let mut fps = self
                .project
                .encoding
                .fps
                .clone()
                .unwrap_or_else(|| "24000/1001".to_string());
            if ui
                .add(
                    egui::TextEdit::singleline(&mut fps)
                        .desired_width(110.0)
                        .text_color(egui::Color32::from_rgb(232, 236, 244)),
                )
                .on_hover_text("24000/1001, 24/1, 25/1 or 30000/1001")
                .changed()
            {
                self.project.encoding.fps = Some(fps);
                changed = true;
            }
            if ui
                .checkbox(&mut self.project.encoding.fast, "Fast encode")
                .changed()
            {
                changed = true;
            }
        });
        let mut disc_or_smart_changed = false;
        ui.horizontal(|ui| {
            ui.label("Disc size");
            let before = self.project.encoding.disc_size;
            egui::ComboBox::from_id_salt("disc-size-select")
                .selected_text(self.project.encoding.disc_size.label())
                .show_ui(ui, |ui| {
                    for size in [
                        DiscSize::Bd25,
                        DiscSize::Bd50,
                        DiscSize::Bd100,
                        DiscSize::Custom,
                    ] {
                        ui.selectable_value(
                            &mut self.project.encoding.disc_size,
                            size,
                            size.label(),
                        );
                    }
                });
            if self.project.encoding.disc_size != before {
                if self.project.encoding.disc_size == DiscSize::Custom {
                    self.project.encoding.smart_bitrate = false;
                } else if before == DiscSize::Custom {
                    self.project.encoding.smart_bitrate = true;
                }
                disc_or_smart_changed = true;
            }
            ui.separator();
            let smart_enabled = self.project.encoding.disc_size != DiscSize::Custom;
            let mut smart = self.project.encoding.smart_bitrate;
            let smart_response = ui
                .add_enabled(
                    smart_enabled,
                    egui::Checkbox::new(&mut smart, "Smart Bitrate"),
                )
                .on_hover_text(
                    "Automatically pick the highest safe video bitrate for the selected disc. Editing the bitrate manually switches this off.",
                )
                .on_disabled_hover_text(
                    "Custom disc size uses a manual video bitrate with no capacity limit.",
                );
            if smart_response.changed() {
                self.project.encoding.smart_bitrate = smart;
                disc_or_smart_changed = true;
            }
        });
        if disc_or_smart_changed {
            self.dirty = true;
            self.revalidate_all();
        }
        ui.horizontal(|ui| {
            ui.label("Video bitrate");
            let mut bitrate = self.project.encoding.video_bitrate.unwrap_or(20_000_000);
            let smart_active = self.project.encoding.smart_bitrate
                && self.project.encoding.disc_size != DiscSize::Custom;
            let bitrate_response = ui
                .add(
                    egui::DragValue::new(&mut bitrate)
                        .range(1_000_000..=40_000_000)
                        .speed(100_000)
                        .suffix(" bit/s"),
                )
                .on_hover_text(if smart_active {
                    "Calculated automatically for the selected disc size. Editing it switches to a manual bitrate."
                } else {
                    "Manual video bitrate."
                });
            if bitrate_response.changed() {
                self.project.encoding.smart_bitrate = false;
                self.project.encoding.video_bitrate = Some(bitrate);
                changed = true;
            }
            if !smart_active && ui.button("Default").clicked() {
                self.project.encoding.video_bitrate = None;
                changed = true;
            }
        });
        if changed {
            self.dirty = true;
            self.preview_stale = true;
            self.revalidate_all();
        }
        self.smart_bitrate_summary_ui(ui);
    }

    fn mark_layout_changed(&mut self, ctx: &egui::Context) {
        self.dirty = true;
        self.preview_stale = true;
        self.schedule_preview_refresh(ctx);
        self.revalidate_all();
    }

    fn layout_editor_overlay(&mut self, ui: &mut egui::Ui, image_rect: egui::Rect) {
        if self.building {
            return;
        }
        if self.preview_tab == PreviewTab::Titles {
            ui.label(
                "Title-list buttons use the template grid. Switch to Main menu or Scenes menu to move buttons.",
            );
            return;
        }
        let template = self.project.menu.template;
        let has_titles = self.has_titles();
        // (key, label, effective logical rect, layout field index)
        let handles: Vec<(u8, &str, Rect)> = match self.preview_tab {
            PreviewTab::Main => {
                let layout =
                    main_layout_with_overrides(template, has_titles, &self.project.menu.layout);
                let mut handles = vec![(0u8, "Play", layout.play), (1u8, "Scenes", layout.scenes)];
                if let Some(titles) = layout.titles {
                    handles.push((2u8, "Titles", titles));
                }
                handles
            }
            PreviewTab::Scenes => {
                let scene_count = self
                    .project
                    .titles
                    .get(self.selected())
                    .map(|title| title.scene_chapters().len())
                    .unwrap_or(0);
                let layout =
                    scenes_layout_with_overrides(template, scene_count, &self.project.menu.layout);
                vec![(3u8, "Back", layout.back)]
            }
            PreviewTab::Titles => return,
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
                egui::vec2(logical.w as f32 * scale_x, logical.h as f32 * scale_y),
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
                        0 => self.project.menu.layout.play = Some(rect),
                        1 => self.project.menu.layout.scenes = Some(rect),
                        2 => self.project.menu.layout.titles = Some(rect),
                        3 => self.project.menu.layout.back = Some(rect),
                        _ => {}
                    }
                    changed = true;
                }
            }
            let stroke = if response.dragged() {
                egui::Stroke::new(2.5, egui::Color32::from_rgb(255, 196, 64))
            } else {
                egui::Stroke::new(1.5, egui::Color32::from_rgb(110, 200, 255))
            };
            let painter = ui.painter();
            painter.rect_stroke(screen, 2.0, stroke, egui::StrokeKind::Inside);
            let label_pos = screen.left_top() + egui::vec2(4.0, 2.0);
            painter.rect_filled(
                egui::Rect::from_min_size(
                    screen.left_top() + egui::vec2(1.0, 1.0),
                    egui::vec2(112.0, 15.0),
                ),
                2.0,
                egui::Color32::from_black_alpha(170),
            );
            painter.text(
                label_pos,
                egui::Align2::LEFT_TOP,
                format!("{label} · drag"),
                egui::FontId::proportional(11.0),
                egui::Color32::WHITE,
            );
        }
        if changed {
            self.mark_layout_changed(ui.ctx());
        }
    }

    fn series_preview_ui(&mut self, ui: &mut egui::Ui) {
        let episode_count = self.project.titles.len();
        let per_page = self
            .project
            .series
            .as_ref()
            .map(|series| series.episodes_per_page)
            .unwrap_or(4);
        let pages = series_menu::page_count(episode_count, per_page);
        let has_submenus = self
            .project
            .series
            .as_ref()
            .is_some_and(|series| series.episode_submenus);
        self.series_preview_page = self.series_preview_page.min(pages.saturating_sub(1));
        self.series_preview_episode = self
            .series_preview_episode
            .min(episode_count.saturating_sub(1));
        if !has_submenus && self.series_preview_kind == SeriesPreviewKind::Detail {
            self.series_preview_kind = SeriesPreviewKind::Main;
        }
        ui.heading("Series menu preview");
        let mut selection_changed = false;
        ui.horizontal(|ui| {
            ui.label("Preview");
            let current = match self.series_preview_kind {
                SeriesPreviewKind::Main => "Series Main Menu".to_string(),
                SeriesPreviewKind::Page => {
                    format!("Episodes — Page {}/{}", self.series_preview_page + 1, pages)
                }
                SeriesPreviewKind::Detail => format!(
                    "Episode E{:02} Detail",
                    self.project
                        .titles
                        .get(self.series_preview_episode)
                        .map(|title| title.display_episode_number(self.series_preview_episode))
                        .unwrap_or(self.series_preview_episode as u32 + 1)
                ),
            };
            egui::ComboBox::from_id_salt("series-preview-select")
                .selected_text(current)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(
                            self.series_preview_kind == SeriesPreviewKind::Main,
                            "Series Main Menu",
                        )
                        .clicked()
                    {
                        self.series_preview_kind = SeriesPreviewKind::Main;
                        selection_changed = true;
                    }
                    for page in 0..pages {
                        if ui
                            .selectable_label(
                                self.series_preview_kind == SeriesPreviewKind::Page
                                    && self.series_preview_page == page,
                                format!("Episodes — Page {}/{}", page + 1, pages),
                            )
                            .clicked()
                        {
                            self.series_preview_kind = SeriesPreviewKind::Page;
                            self.series_preview_page = page;
                            selection_changed = true;
                        }
                    }
                    if has_submenus {
                        for ep in 0..episode_count {
                            let number = self.project.titles[ep].display_episode_number(ep);
                            let title = self.project.titles[ep].display_episode_title(ep);
                            let label = format!("E{number:02} Detail — {title}");
                            if ui
                                .selectable_label(
                                    self.series_preview_kind == SeriesPreviewKind::Detail
                                        && self.series_preview_episode == ep,
                                    label,
                                )
                                .clicked()
                            {
                                self.series_preview_kind = SeriesPreviewKind::Detail;
                                self.series_preview_episode = ep;
                                selection_changed = true;
                            }
                        }
                    }
                });
            if ui.button("Refresh preview").clicked() {
                self.preview_refresh_at = None;
                self.refresh_preview(ui.ctx());
            }
            if self.preview_stale {
                ui.colored_label(
                    egui::Color32::from_rgb(230, 190, 110),
                    "Preview is out of date",
                );
            }
        });
        if selection_changed {
            self.preview_refresh_at = None;
            self.refresh_preview(ui.ctx());
        }
        if let Some(texture) = &self.preview_series {
            ui.add(
                egui::Image::new(egui::load::SizedTexture::new(
                    texture.id(),
                    egui::vec2(640.0, 360.0),
                ))
                .corner_radius(4.0),
            );
        } else {
            ui.allocate_ui(egui::vec2(640.0, 360.0), |ui| {
                ui.centered_and_justified(|ui| {
                    ui.label("Choose episode videos and refresh the preview");
                });
            });
        }
        ui.label(
            "Series previews use the active template, styling, episode metadata, and cached episode thumbnails.",
        );
    }

    fn preview_ui(&mut self, ui: &mut egui::Ui) {
        if self.project.disc_mode == DiscMode::Series {
            self.series_preview_ui(ui);
            return;
        }
        if self.preview_tab == PreviewTab::Titles && !self.has_titles() {
            self.preview_tab = PreviewTab::Main;
        }
        ui.horizontal(|ui| {
            ui.heading("Menu preview");
            ui.separator();
            ui.selectable_value(&mut self.preview_tab, PreviewTab::Main, "Main menu");
            ui.selectable_value(&mut self.preview_tab, PreviewTab::Scenes, "Scenes menu");
            if self.has_titles() {
                ui.selectable_value(&mut self.preview_tab, PreviewTab::Titles, "Title list");
            }
            if ui.button("Refresh preview").clicked() {
                self.preview_refresh_at = None;
                self.refresh_preview(ui.ctx());
            }
            if self.preview_stale {
                ui.colored_label(
                    egui::Color32::from_rgb(230, 190, 110),
                    "Preview is out of date",
                );
            }
        });
        ui.horizontal(|ui| {
            ui.add_enabled(
                !self.building,
                egui::Checkbox::new(&mut self.layout_editor, "Edit button layout"),
            );
            if self.layout_editor {
                let can_reset = !self.project.menu.layout.is_empty() && !self.building;
                if ui
                    .add_enabled(can_reset, egui::Button::new("Reset button layout"))
                    .clicked()
                {
                    self.project.menu.layout = Default::default();
                    self.mark_layout_changed(ui.ctx());
                }
                if !self.project.menu.layout.is_empty() {
                    ui.weak("Custom layout active");
                }
            }
        });
        let texture = match self.preview_tab {
            PreviewTab::Main => self.preview_main.clone(),
            PreviewTab::Scenes => self.preview_scenes.clone(),
            PreviewTab::Titles => self.preview_titles.clone(),
        };
        let mut image_rect = None;
        if let Some(texture) = texture {
            let response = ui.add(
                egui::Image::new(egui::load::SizedTexture::new(
                    texture.id(),
                    egui::vec2(640.0, 360.0),
                ))
                .corner_radius(4.0),
            );
            image_rect = Some(response.rect);
        } else {
            ui.allocate_ui(egui::vec2(640.0, 360.0), |ui| {
                ui.centered_and_justified(|ui| {
                    ui.label("Choose a video/background and refresh the preview");
                });
            });
        }
        if self.layout_editor {
            if let Some(rect) = image_rect {
                self.layout_editor_overlay(ui, rect);
            } else {
                ui.label("Refresh the preview before editing button positions.");
            }
            ui.label(
                "Drag the outlined buttons to move them. The Scenes menu Back button can be moved on its tab; title-list buttons stay on the automatic grid.",
            );
        } else {
            ui.label(
                "Previews use the selected template and current title. Scenes use video thumbnails.",
            );
        }
    }

    fn build_ui(&mut self, ui: &mut egui::Ui) {
        let blockers = self.build_blockers();
        let can_build = !self.building && blockers.is_empty();
        let blocked_hover = if blockers.is_empty() {
            "Build already in progress".to_string()
        } else {
            blockers
                .iter()
                .map(|reason| format!("• {reason}"))
                .collect::<Vec<_>>()
                .join("\n")
        };
        ui.horizontal(|ui| {
            let mut bdmv_button = ui.add_enabled(can_build, egui::Button::new("Build BDMV"));
            if !can_build {
                bdmv_button = bdmv_button.on_disabled_hover_text(&blocked_hover);
            }
            if bdmv_button.clicked() {
                self.start_build(false);
            }
            let mut iso_button = ui.add_enabled(can_build, egui::Button::new("Build BDMV + ISO"));
            if !can_build {
                iso_button = iso_button.on_disabled_hover_text(&blocked_hover);
            }
            if iso_button.clicked() {
                self.start_build(true);
            }
            if self.building {
                if ui.button("Cancel").clicked() {
                    if let Some(cancel) = &self.cancel {
                        cancel.store(true, Ordering::Relaxed);
                    }
                    self.status = "Cancelling build...".to_string();
                    self.log.push(self.status.clone());
                }
            } else if ui
                .add_enabled(
                    self.project.output.is_dir(),
                    egui::Button::new("Open output folder"),
                )
                .clicked()
            {
                open_folder(&self.project.output);
            }
            if ui.button("Save project").clicked() {
                self.action_save(false);
            }
        });
        if !self.building && !blockers.is_empty() {
            for blocker in blockers.iter().take(4) {
                ui.colored_label(
                    egui::Color32::from_rgb(255, 150, 150),
                    format!("Build blocked: {blocker}"),
                );
            }
            if blockers.len() > 4 {
                ui.label(format!(
                    "... and {} more validation issue(s).",
                    blockers.len() - 4
                ));
            }
        }
        if self.building || self.progress > 0.0 {
            ui.add(
                egui::ProgressBar::new(self.progress)
                    .text(format!(
                        "{:.0}%  {}",
                        self.progress * 100.0,
                        self.progress_label
                    ))
                    .animate(self.building),
            );
        }
        ui.add_space(4.0);
        ui.label(&self.status);
        ui.add_space(4.0);
        egui::ScrollArea::vertical()
            .id_salt("build-log")
            .max_height(140.0)
            .stick_to_bottom(true)
            .show(ui, |ui| {
                for line in &self.log {
                    ui.monospace(line);
                }
            });
    }

    fn has_titles(&self) -> bool {
        self.project.titles.len() > 1
    }

    fn ensure_source_vecs(&mut self) {
        let n = self.project.titles.len();
        self.selected_title = self.selected_title.min(n.saturating_sub(1));
        self.media_infos.resize_with(n, || None);
        self.media_errors.resize_with(n, || None);
        self.validation_errors.resize_with(n, || None);
        self.media_infos.truncate(n);
        self.media_errors.truncate(n);
        self.validation_errors.truncate(n);
    }

    fn refresh_sources_all(&mut self) {
        self.ensure_source_vecs();
        for i in 0..self.project.titles.len() {
            self.probe_title_info(i);
        }
        self.revalidate_all();
    }

    fn probe_title_info(&mut self, idx: usize) {
        if idx >= self.project.titles.len() {
            return;
        }
        self.media_infos[idx] = None;
        self.media_errors[idx] = None;
        let video = self.project.titles[idx].video.clone();
        if video.as_os_str().is_empty() {
            self.validation_errors[idx] = Some("Choose a source video to build this title.".into());
            return;
        }
        if !video.is_file() {
            self.media_errors[idx] = Some(format!("Video does not exist: {}", video.display()));
            return;
        }
        match media::probe(&video) {
            Ok(info) => {
                if let Err(err) = info.check_supported_range() {
                    self.media_errors[idx] = Some(format!("{err:#}"));
                    return;
                }
                self.media_infos[idx] = Some(info);
            }
            Err(err) => self.media_errors[idx] = Some(format!("{err:#}")),
        }
    }

    fn refresh_bitrate_state(&mut self) {
        let smart_active = self.project.encoding.smart_bitrate
            && self.project.encoding.disc_size != DiscSize::Custom;
        let result = if smart_active {
            bitrate::calculate_smart_bitrate(&self.project, &self.media_infos)
        } else if let Some(bitrate) = self.project.encoding.video_bitrate {
            bitrate::estimate_project_size(&self.project, &self.media_infos, bitrate)
        } else {
            Err(anyhow::anyhow!(
                "set a video bitrate or enable Smart Bitrate"
            ))
        };
        match result {
            Ok(estimate) => {
                if smart_active
                    && self.project.encoding.video_bitrate != Some(estimate.video_bitrate)
                {
                    self.project.encoding.video_bitrate = Some(estimate.video_bitrate);
                }
                self.bitrate_estimate = Some(estimate);
                self.bitrate_error = None;
            }
            Err(err) => {
                self.bitrate_estimate = None;
                self.bitrate_error = Some(format!("{err:#}"));
            }
        }
    }

    fn revalidate_all(&mut self) {
        self.ensure_source_vecs();
        self.global_error = None;
        if self.project.titles.is_empty() {
            self.global_error = Some("The project has no titles.".to_string());
            self.bitrate_estimate = None;
            self.bitrate_error = Some("the project has no titles".to_string());
            return;
        }
        if let Err(err) = self.project.fps() {
            self.global_error = Some(format!("Invalid FPS: {err:#}"));
        }
        if let Some(bg) = &self.project.menu.background {
            if !bg.as_os_str().is_empty() && !bg.is_file() {
                self.global_error = Some(format!(
                    "Background picture does not exist: {}",
                    bg.display()
                ));
            }
        }
        if let Some(music) = &self.project.menu.music {
            if !music.as_os_str().is_empty() && !music.is_file() {
                self.global_error = Some(format!(
                    "Background music does not exist: {}",
                    music.display()
                ));
            }
        }
        if let Some(bitrate) = self.project.encoding.video_bitrate {
            if !(1..=40_000_000).contains(&bitrate) {
                self.global_error =
                    Some("Video bitrate must be between 1 and 40,000,000 bit/s".to_string());
            }
        }
        if let Some(bitrate) = self.project.encoding.audio_bitrate {
            if !(32_000..=640_000).contains(&bitrate) {
                self.global_error =
                    Some("Audio bitrate must be between 32,000 and 640,000 bit/s".to_string());
            }
        }
        if self.project.encoding.smart_bitrate
            && self.project.encoding.disc_size == DiscSize::Custom
        {
            self.global_error =
                Some("smart_bitrate cannot be enabled when disc_size is \"custom\"".to_string());
        }
        if let Err(err) = self.project.menu.validate_branding() {
            self.global_error = Some(format!("{err:#}"));
        }
        if let Err(err) = self.project.validate_disc_mode() {
            self.global_error = Some(format!("{err:#}"));
        }
        let mut probe_project = self.project.clone();
        for i in 0..self.project.titles.len() {
            self.validation_errors[i] = None;
            let duration = match self.media_infos[i].as_ref() {
                Some(info) => info.duration,
                None => continue,
            };
            if let Err(err) = probe_project.validate_title_for_build(i, duration) {
                self.validation_errors[i] = Some(format!("{err:#}"));
                continue;
            }
            if self.validation_errors[i].is_none() {
                if let Some(info) = self.media_infos[i].as_ref() {
                    for (k, track) in self.project.titles[i].audio.iter().enumerate() {
                        if info.has_audio && track.source >= info.audio_streams.len() {
                            self.validation_errors[i] = Some(format!(
                                "Audio track {} selects source stream {}, but the video has {} audio stream(s).",
                                k + 1,
                                track.source + 1,
                                info.audio_streams.len()
                            ));
                            break;
                        }
                        let source = if info.has_audio {
                            info.audio_streams.get(track.source)
                        } else {
                            None
                        };
                        let source_index = if info.has_audio {
                            Some(track.source)
                        } else {
                            None
                        };
                        if let Err(err) = resolve_audio_track(
                            track,
                            source,
                            source_index,
                            self.project.encoding.audio_bitrate.unwrap_or(192_000),
                        ) {
                            self.validation_errors[i] =
                                Some(format!("Audio track {}: {err:#}", k + 1));
                            break;
                        }
                    }
                }
            }
        }
        self.refresh_bitrate_state();
    }

    fn build_blockers(&self) -> Vec<String> {
        let mut blockers = Vec::new();
        if let Some(err) = &self.tool_error {
            blockers.push(format!(
                "Missing tools: {}",
                err.lines().next().unwrap_or(err)
            ));
        }
        if self.project.titles.is_empty() {
            blockers.push("The project has no titles.".to_string());
        }
        if let Some(err) = &self.global_error {
            blockers.push(err.clone());
        }
        if self.project.encoding.smart_bitrate
            && self.project.encoding.disc_size != DiscSize::Custom
            && let Some(estimate) = &self.bitrate_estimate
            && estimate.status == BitrateStatus::Overflow
        {
            if estimate.warnings.is_empty() {
                blockers.push(format!(
                    "Smart Bitrate cannot fit {}; choose a larger disc.",
                    self.project.encoding.disc_size.label()
                ));
            } else {
                for warning in &estimate.warnings {
                    blockers.push(format!("Smart Bitrate: {warning}"));
                }
            }
        }
        for (i, title) in self.project.titles.iter().enumerate() {
            let label = if title.name.trim().is_empty() {
                format!("Title {}", i + 1)
            } else {
                title.name.clone()
            };
            let media_error = self.media_errors.get(i).and_then(|e| e.as_ref());
            let validation_error = self.validation_errors.get(i).and_then(|e| e.as_ref());
            if let Some(err) = media_error {
                blockers.push(format!("{label}: {err}"));
            }
            if self.media_infos.get(i).and_then(|m| m.as_ref()).is_none()
                && media_error.is_none()
                && validation_error.is_none()
            {
                blockers.push(format!("{label}: source video is not ready."));
            }
            if let Some(err) = validation_error {
                if media_error != Some(err) {
                    blockers.push(format!("{label}: {err}"));
                }
            } else {
                let duration = self
                    .media_infos
                    .get(i)
                    .and_then(|info| info.as_ref())
                    .map(|info| info.duration);
                for issue in scenes::validate_scene_times(&title.chapters, duration) {
                    blockers.push(format!("{label}: {}", issue.message));
                }
            }
        }
        blockers
    }

    fn can_build(&self) -> bool {
        self.build_blockers().is_empty()
    }

    fn refresh_preview(&mut self, ctx: &egui::Context) {
        self.preview_stale = false;
        if self.project.disc_mode == DiscMode::Series {
            let result = render_series_preview(
                &self.project,
                self.series_preview_kind,
                self.series_preview_page,
                self.series_preview_episode,
                self.scene_thumbs.as_ref(),
                &self.media_infos,
            );
            match result {
                Ok(image) => {
                    self.preview_series = Some(ctx.load_texture(
                        "preview-series",
                        color_image(template::scale_preview(&image, 640, 360)),
                        egui::TextureOptions::LINEAR,
                    ));
                    self.preview_main = None;
                    self.preview_scenes = None;
                    self.preview_titles = None;
                }
                Err(err) => {
                    self.preview_series = None;
                    self.status = format!("Preview failed: {err:#}");
                }
            }
            return;
        }
        self.preview_series = None;
        let result = render_previews(&self.project, self.selected(), self.scene_thumbs.as_ref());
        match result {
            Ok((main_image, scenes_image, titles_image)) => {
                self.preview_main = Some(ctx.load_texture(
                    "preview-main",
                    color_image(main_image),
                    egui::TextureOptions::LINEAR,
                ));
                self.preview_scenes = Some(ctx.load_texture(
                    "preview-scenes",
                    color_image(scenes_image),
                    egui::TextureOptions::LINEAR,
                ));
                self.preview_titles = titles_image.map(|img| {
                    ctx.load_texture(
                        "preview-titles",
                        color_image(img),
                        egui::TextureOptions::LINEAR,
                    )
                });
            }
            Err(err) => {
                self.status = format!("Preview failed: {err:#}");
            }
        }
    }

    fn schedule_preview_refresh(&mut self, ctx: &egui::Context) {
        let delay = Duration::from_millis(220);
        self.preview_refresh_at = Some(std::time::Instant::now() + delay);
        ctx.request_repaint_after(delay);
    }

    fn record_history_before_change(
        &mut self,
        before: Project,
        before_dirty: bool,
        pointer_down: bool,
    ) {
        let now = Instant::now();
        let coalesce = self
            .last_history_at
            .is_some_and(|last| now.duration_since(last) < Duration::from_millis(800))
            || (self.last_history_pointer_down && pointer_down);
        if !coalesce {
            self.undo_stack.push(HistoryEntry {
                project: before,
                dirty: before_dirty,
            });
            if self.undo_stack.len() > 64 {
                self.undo_stack.remove(0);
            }
        }
        self.redo_stack.clear();
        self.last_history_at = Some(now);
        self.last_history_pointer_down = pointer_down;
    }

    fn finish_frame_history(
        &mut self,
        before: Project,
        before_dirty: bool,
        pointer_down: bool,
        ctx: &egui::Context,
    ) {
        let suppressed = self.suppress_history_this_frame;
        self.suppress_history_this_frame = false;
        if self.project == before || suppressed || self.building {
            return;
        }
        self.record_history_before_change(before, before_dirty, pointer_down);
        self.dirty = true;
        self.schedule_autosave(ctx);
    }

    fn schedule_autosave(&mut self, ctx: &egui::Context) {
        let delay = Duration::from_secs(3);
        self.autosave_due = Some(Instant::now() + delay);
        ctx.request_repaint_after(delay);
    }

    fn remember_recent(&mut self, path: &Path) {
        let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        self.recent_projects.retain(|existing| existing != &path);
        self.recent_projects.insert(0, path);
        self.recent_projects.truncate(8);
        save_recent_projects(&self.recent_projects);
    }

    fn after_history_restore(&mut self) {
        self.selected_title = self
            .selected_title
            .min(self.project.titles.len().saturating_sub(1));
        self.dragging_scene = None;
        self.suppress_history_this_frame = true;
        self.last_history_at = None;
        self.last_history_pointer_down = false;
        self.refresh_sources_all();
        self.preview_stale = true;
        self.preview_auto_pending = true;
        self.preview_refresh_at = None;
        if self.dirty {
            self.autosave_due = Some(Instant::now() + Duration::from_secs(3));
        } else {
            self.autosave_due = None;
            self.last_autosave = None;
            clear_autosave_file();
        }
    }

    fn action_undo(&mut self) {
        if self.building {
            return;
        }
        let Some(entry) = self.undo_stack.pop() else {
            return;
        };
        let current_project = std::mem::replace(&mut self.project, entry.project);
        let current_dirty = std::mem::replace(&mut self.dirty, entry.dirty);
        self.redo_stack.push(HistoryEntry {
            project: current_project,
            dirty: current_dirty,
        });
        self.after_history_restore();
        self.status = "Undid last change".to_string();
    }

    fn action_redo(&mut self) {
        if self.building {
            return;
        }
        let Some(entry) = self.redo_stack.pop() else {
            return;
        };
        let current_project = std::mem::replace(&mut self.project, entry.project);
        let current_dirty = std::mem::replace(&mut self.dirty, entry.dirty);
        self.undo_stack.push(HistoryEntry {
            project: current_project,
            dirty: current_dirty,
        });
        self.after_history_restore();
        self.status = "Redid change".to_string();
    }

    fn nudge_selected_scene(&mut self, delta: f64, ctx: &egui::Context) {
        let idx = self.selected();
        let Some(duration) = self
            .media_infos
            .get(idx)
            .and_then(|info| info.as_ref())
            .map(|info| info.duration)
        else {
            return;
        };
        let scene = self.selected_scene;
        let Some(title) = self.project.titles.get_mut(idx) else {
            return;
        };
        if scene >= title.scene_chapters().len() {
            return;
        }
        if scenes::shift_scene_time(&mut title.chapters, scene, delta, duration) {
            self.preview_stale = true;
            self.schedule_preview_refresh(ctx);
            self.revalidate_all();
            self.status = format!("Scene {} nudged by {delta:+.1}s", scene + 1);
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if self.building {
            return;
        }
        let text_focus = ctx.egui_wants_keyboard_input();
        if !text_focus {
            let redo = ctx.input_mut(|input| {
                input.consume_key(
                    egui::Modifiers {
                        command: true,
                        shift: true,
                        ..Default::default()
                    },
                    egui::Key::Z,
                ) || input.consume_key(egui::Modifiers::COMMAND, egui::Key::Y)
            });
            if redo {
                self.action_redo();
                return;
            }
            let undo =
                ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::Z));
            if undo {
                self.action_undo();
                return;
            }
        }
        let save = ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::S));
        if save {
            self.action_save(false);
        }
        if text_focus {
            return;
        }
        let fine_left = ctx.input_mut(|input| {
            input.consume_key(
                egui::Modifiers {
                    alt: true,
                    shift: true,
                    ..Default::default()
                },
                egui::Key::ArrowLeft,
            )
        });
        if fine_left {
            self.nudge_selected_scene(-0.1, ctx);
            return;
        }
        let fine_right = ctx.input_mut(|input| {
            input.consume_key(
                egui::Modifiers {
                    alt: true,
                    shift: true,
                    ..Default::default()
                },
                egui::Key::ArrowRight,
            )
        });
        if fine_right {
            self.nudge_selected_scene(0.1, ctx);
            return;
        }
        let coarse_left =
            ctx.input_mut(|input| input.consume_key(egui::Modifiers::ALT, egui::Key::ArrowLeft));
        if coarse_left {
            self.nudge_selected_scene(-1.0, ctx);
            return;
        }
        let coarse_right =
            ctx.input_mut(|input| input.consume_key(egui::Modifiers::ALT, egui::Key::ArrowRight));
        if coarse_right {
            self.nudge_selected_scene(1.0, ctx);
        }
    }

    fn action_new(&mut self) {
        if self.building || !self.confirm_discard() {
            return;
        }
        self.project = new_project();
        self.project_path = None;
        self.dirty = false;
        self.status = "New project".to_string();
        self.log.clear();
        self.progress = 0.0;
        self.progress_label.clear();
        self.selected_title = 0;
        self.selected_scene = 0;
        self.dragging_scene = None;
        self.scene_thumbs = None;
        self.preview_main = None;
        self.preview_scenes = None;
        self.preview_titles = None;
        self.preview_series = None;
        self.series_preview_kind = SeriesPreviewKind::Main;
        self.series_preview_page = 0;
        self.series_preview_episode = 0;
        self.preview_stale = true;
        self.preview_auto_pending = true;
        self.preview_refresh_at = None;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.last_history_at = None;
        self.last_history_pointer_down = false;
        self.suppress_history_this_frame = true;
        self.autosave_due = None;
        self.last_autosave = None;
        clear_autosave_file();
        self.refresh_sources_all();
    }

    fn action_open(&mut self) {
        if self.building || !self.confirm_discard() {
            return;
        }
        let picked = rfd::FileDialog::new()
            .add_filter("LaserLab project", &["toml"])
            .pick_file();
        let Some(path) = picked else {
            return;
        };
        self.open_project_path(&path);
    }

    fn action_open_recent(&mut self, path: PathBuf) {
        if self.building || !self.confirm_discard() {
            return;
        }
        self.open_project_path(&path);
    }

    fn open_project_path(&mut self, path: &Path) {
        match Project::load(path) {
            Ok(project) => {
                self.project = project;
                self.project_path = Some(path.to_path_buf());
                self.selected_title = 0;
                self.selected_scene = 0;
                self.dragging_scene = None;
                self.scene_thumbs = None;
                self.dirty = false;
                self.status = format!("Opened {}", path.display());
                self.log.clear();
                self.progress = 0.0;
                self.progress_label.clear();
                self.preview_main = None;
                self.preview_scenes = None;
                self.preview_titles = None;
                self.preview_series = None;
                self.series_preview_kind = SeriesPreviewKind::Main;
                self.series_preview_page = 0;
                self.series_preview_episode = 0;
                self.preview_stale = true;
                self.preview_auto_pending = true;
                self.preview_refresh_at = None;
                self.undo_stack.clear();
                self.redo_stack.clear();
                self.last_history_at = None;
                self.last_history_pointer_down = false;
                self.suppress_history_this_frame = true;
                self.autosave_due = None;
                self.last_autosave = None;
                clear_autosave_file();
                self.remember_recent(path);
                self.refresh_sources_all();
            }
            Err(err) => {
                self.status = format!("Could not open project: {err:#}");
                self.log.push(self.status.clone());
                rfd::MessageDialog::new()
                    .set_title("LaserLab")
                    .set_level(rfd::MessageLevel::Error)
                    .set_description(format!("Could not open project:\n\n{err:#}"))
                    .show();
            }
        }
    }

    fn action_save(&mut self, save_as: bool) {
        if self.building {
            return;
        }
        let path = if save_as || self.project_path.is_none() {
            let dialog = rfd::FileDialog::new()
                .add_filter("LaserLab project", &["toml"])
                .set_file_name("project.toml");
            let Some(path) = dialog.save_file() else {
                return;
            };
            path
        } else {
            self.project_path.clone().unwrap()
        };
        match self.project.save(&path) {
            Ok(()) => {
                self.project_path = Some(path.clone());
                self.dirty = false;
                self.autosave_due = None;
                self.last_autosave = None;
                clear_autosave_file();
                self.remember_recent(&path);
                self.status = format!("Saved {}", path.display());
                self.log.push(self.status.clone());
            }
            Err(err) => {
                self.status = format!("Save failed: {err:#}");
                self.log.push(self.status.clone());
                rfd::MessageDialog::new()
                    .set_title("LaserLab")
                    .set_level(rfd::MessageLevel::Error)
                    .set_description(format!("Could not save project:\n\n{err:#}"))
                    .show();
            }
        }
    }

    fn confirm_discard(&self) -> bool {
        if !self.dirty {
            return true;
        }
        rfd::MessageDialog::new()
            .set_title("Unsaved changes")
            .set_description("Discard unsaved changes to the current project?")
            .set_buttons(rfd::MessageButtons::YesNo)
            .show()
            == rfd::MessageDialogResult::Yes
    }

    fn start_build(&mut self, iso: bool) {
        if self.building {
            return;
        }
        self.refresh_sources_all();
        if !self.can_build() {
            self.status = "Fix the validation errors before building.".to_string();
            self.log.push(self.status.clone());
            return;
        }
        let path = if let Some(path) = self.project_path.clone() {
            path
        } else {
            let dialog = rfd::FileDialog::new()
                .add_filter("LaserLab project", &["toml"])
                .set_file_name("project.toml");
            let Some(path) = dialog.save_file() else {
                return;
            };
            path
        };
        if let Err(err) = self.project.save(&path) {
            self.status = format!("Could not save project: {err:#}");
            self.log.push(self.status.clone());
            return;
        }
        self.project_path = Some(path.clone());
        self.dirty = false;
        self.autosave_due = None;
        self.last_autosave = None;
        clear_autosave_file();
        self.remember_recent(&path);
        self.suppress_history_this_frame = true;
        let project = match Project::load(&path) {
            Ok(project) => project,
            Err(err) => {
                self.status = format!("Could not reload project: {err:#}");
                self.log.push(self.status.clone());
                return;
            }
        };
        self.project = project.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let (event_tx, event_rx) = mpsc::channel();
        let (result_tx, result_rx) = mpsc::channel();
        self.preview_refresh_at = None;
        self.cancel = Some(Arc::clone(&cancel));
        self.event_rx = Some(event_rx);
        self.result_rx = Some(result_rx);
        self.building = true;
        self.progress = 0.0;
        self.progress_label = "Starting build".to_string();
        self.status = if iso {
            "Building BDMV and ISO...".to_string()
        } else {
            "Building BDMV...".to_string()
        };
        self.log.push(self.status.clone());
        let reporter = Reporter::channel(event_tx, cancel);
        std::thread::spawn(move || {
            let result = build(
                &project,
                &BuildOptions {
                    keep_work: false,
                    iso,
                    no_menu: false,
                    reporter,
                },
            );
            let _ = result_tx.send(result);
        });
    }

    fn poll_build(&mut self) {
        let mut finished: Option<Result<PathBuf>> = None;
        if let Some(rx) = &self.event_rx {
            loop {
                match rx.try_recv() {
                    Ok(BuildEvent::Log(line)) => {
                        self.log.push(line);
                        if self.log.len() > 2000 {
                            let overflow = self.log.len() - 2000;
                            self.log.drain(..overflow);
                        }
                    }
                    Ok(BuildEvent::Progress { fraction, label }) => {
                        self.progress = fraction;
                        self.progress_label = label;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => break,
                }
            }
        }
        if let Some(rx) = &self.result_rx {
            match rx.try_recv() {
                Ok(result) => finished = Some(result),
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    finished = Some(Err(anyhow::anyhow!("build worker stopped unexpectedly")));
                }
            }
        }
        if let Some(result) = finished {
            if let Some(rx) = &self.event_rx {
                while let Ok(event) = rx.try_recv() {
                    match event {
                        BuildEvent::Log(line) => self.log.push(line),
                        BuildEvent::Progress { fraction, label } => {
                            self.progress = fraction;
                            self.progress_label = label;
                        }
                    }
                }
            }
            self.building = false;
            self.cancel = None;
            self.event_rx = None;
            self.result_rx = None;
            match result {
                Ok(path) => {
                    self.progress = 1.0;
                    self.progress_label = "Done".to_string();
                    self.status = format!("Done: {}", path.display());
                    self.log.push(self.status.clone());
                }
                Err(err) => {
                    let msg = format!("{err:#}");
                    if msg.contains("cancelled") {
                        self.status = "Build cancelled".to_string();
                        self.progress = 0.0;
                        self.progress_label.clear();
                    } else {
                        self.status = format!("Build failed: {msg}");
                    }
                    self.log.push(self.status.clone());
                }
            }
        }
    }
}

fn optional_color_row(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut Option<[u8; 3]>,
    default: [u8; 3],
) -> bool {
    let mut changed = false;
    let mut enabled = value.is_some();
    let mut rgb = value.unwrap_or(default);
    ui.horizontal(|ui| {
        if ui.checkbox(&mut enabled, label).changed() {
            *value = enabled.then_some(rgb);
            changed = true;
        }
        ui.add_enabled_ui(enabled, |ui| {
            if ui.color_edit_button_srgb(&mut rgb).changed() {
                *value = Some(rgb);
                changed = true;
            }
            if enabled {
                ui.label(format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]));
            }
        });
    });
    changed
}

fn timeline_bounds(rect: egui::Rect) -> (f32, f32) {
    (rect.left() + 16.0, rect.right() - 16.0)
}

fn timeline_x(rect: egui::Rect, time: f64, duration: f64) -> f32 {
    let (left, right) = timeline_bounds(rect);
    let frac = (time / duration).clamp(0.0, 1.0) as f32;
    left + frac * (right - left)
}

fn timeline_time(rect: egui::Rect, x: f32, duration: f64) -> f64 {
    let (left, right) = timeline_bounds(rect);
    let frac = ((x - left) / (right - left).max(1.0)).clamp(0.0, 1.0);
    frac as f64 * duration
}

fn nearest_scene_marker(
    chapters: &[f64],
    duration: f64,
    rect: egui::Rect,
    x: f32,
) -> Option<usize> {
    let mut best: Option<(f32, usize)> = None;
    for (k, time) in chapters.iter().skip(1).enumerate() {
        if !time.is_finite() {
            continue;
        }
        let mx = timeline_x(rect, *time, duration);
        let dist = (mx - x).abs();
        if dist <= 18.0 && best.is_none_or(|(best_dist, _)| dist < best_dist) {
            best = Some((dist, k));
        }
    }
    best.map(|(_, k)| k)
}

fn scene_editor_ui(
    ui: &mut egui::Ui,
    title: &mut TitleConfig,
    duration: Option<f64>,
    selected_scene: &mut usize,
    dragging_scene: &mut Option<usize>,
    thumbs: &mut Option<SceneThumbCache>,
) -> bool {
    let mut changed = false;
    let ctx = ui.ctx().clone();
    if thumbs.is_none() {
        *thumbs = Some(SceneThumbCache::new(ctx.clone()));
    }
    let cache = thumbs.as_mut().expect("thumbnail cache");

    let scene_count = title.chapters.len().saturating_sub(1);
    if *selected_scene >= scene_count {
        *selected_scene = scene_count.saturating_sub(1);
    }
    if scene_count == 0 {
        *selected_scene = 0;
        *dragging_scene = None;
    }

    ui.strong("Scenes & timeline");
    ui.label("Drag timeline markers or edit the scene cards. Scene numbers follow timeline order; the start marker is fixed at 0:00.");

    let known_duration = duration.filter(|d| d.is_finite() && *d > 0.0);
    if let Some(dur) = known_duration {
        let width = ui.available_width().clamp(260.0, 520.0);
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(width, 72.0), egui::Sense::click_and_drag());
        let pre_issues = scenes::validate_scene_times(&title.chapters, Some(dur));
        let invalid: std::collections::HashSet<usize> =
            pre_issues.iter().filter_map(|issue| issue.scene).collect();

        if response.drag_started() || response.clicked() {
            if let Some(pos) = response.interact_pointer_pos() {
                if let Some(k) = nearest_scene_marker(&title.chapters, dur, rect, pos.x) {
                    *selected_scene = k;
                    if response.drag_started() {
                        *dragging_scene = Some(k);
                    }
                }
            }
        }
        if response.dragged() {
            if let Some(k) = *dragging_scene {
                if let Some(pos) = response.interact_pointer_pos() {
                    let raw = timeline_time(rect, pos.x, dur);
                    let clamped = scenes::clamp_scene_time(&title.chapters, k, raw, dur);
                    let rounded = (clamped * 100.0).round() / 100.0;
                    let new_time = scenes::clamp_scene_time(&title.chapters, k, rounded, dur);
                    if let Some(slot) = title.chapters.get_mut(k + 1) {
                        if (*slot - new_time).abs() > 1e-9 {
                            *slot = new_time;
                            changed = true;
                        }
                    }
                }
            }
        }
        if response.drag_stopped() {
            *dragging_scene = None;
        }

        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 8.0, egui::Color32::from_rgb(15, 19, 27));
        painter.rect_stroke(
            rect,
            8.0,
            egui::Stroke::new(1.0, egui::Color32::from_rgb(48, 58, 78)),
            egui::StrokeKind::Inside,
        );
        let (left, right) = timeline_bounds(rect);
        let track_y = rect.top() + 40.0;
        painter.line_segment(
            [egui::pos2(left, track_y), egui::pos2(right, track_y)],
            egui::Stroke::new(3.0, egui::Color32::from_rgb(48, 58, 76)),
        );
        if let Some(selected_time) = title
            .chapters
            .get(*selected_scene + 1)
            .copied()
            .filter(|t| t.is_finite())
        {
            let x = timeline_x(rect, selected_time.max(0.0), dur);
            painter.line_segment(
                [egui::pos2(left, track_y), egui::pos2(x, track_y)],
                egui::Stroke::new(3.0, egui::Color32::from_rgb(72, 116, 178)),
            );
        }
        painter.line_segment(
            [
                egui::pos2(left, track_y - 9.0),
                egui::pos2(left, track_y + 9.0),
            ],
            egui::Stroke::new(2.0, egui::Color32::from_rgb(150, 162, 180)),
        );
        painter.circle_filled(
            egui::pos2(left, track_y),
            3.5,
            egui::Color32::from_rgb(170, 180, 196),
        );
        painter.text(
            egui::pos2(left, rect.bottom() - 8.0),
            egui::Align2::LEFT_BOTTOM,
            "0:00",
            egui::FontId::proportional(11.0),
            egui::Color32::from_rgb(130, 142, 160),
        );
        painter.text(
            egui::pos2(right, rect.bottom() - 8.0),
            egui::Align2::RIGHT_BOTTOM,
            util::fmt_time(dur),
            egui::FontId::proportional(11.0),
            egui::Color32::from_rgb(130, 142, 160),
        );
        if scene_count == 0 {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "No scene markers - use + Add scene",
                egui::FontId::proportional(12.0),
                egui::Color32::from_rgb(140, 150, 168),
            );
        } else {
            for (k, time) in title.chapters.iter().skip(1).enumerate() {
                if !time.is_finite() {
                    continue;
                }
                let x = timeline_x(rect, *time, dur);
                let selected = *selected_scene == k;
                let dragging = *dragging_scene == Some(k);
                let bad = invalid.contains(&k);
                let color = if bad {
                    egui::Color32::from_rgb(236, 104, 104)
                } else if selected || dragging {
                    egui::Color32::from_rgb(244, 186, 98)
                } else {
                    egui::Color32::from_rgb(188, 202, 222)
                };
                let radius = if selected || dragging { 6.0 } else { 4.5 };
                painter.line_segment(
                    [egui::pos2(x, track_y - 9.0), egui::pos2(x, track_y + 9.0)],
                    egui::Stroke::new(2.0, color),
                );
                painter.circle_filled(egui::pos2(x, track_y), radius, color);
                painter.text(
                    egui::pos2(x, track_y - 22.0),
                    egui::Align2::CENTER_CENTER,
                    format!("{}", k + 1),
                    egui::FontId::proportional(11.0),
                    color,
                );
            }
        }
    } else {
        ui.label("Choose a video to see the scene timeline.");
    }

    let issues = scenes::validate_scene_times(&title.chapters, duration);
    let mut remove_scene: Option<usize> = None;
    if scene_count > 0 {
        egui::ScrollArea::vertical()
            .id_salt(("scene-cards", title.video.clone()))
            .max_height(280.0)
            .show(ui, |ui| {
                for k in 0..scene_count {
                    let time = title.chapters[k + 1];
                    let issue = issues.iter().find(|issue| issue.scene == Some(k));
                    let selected = *selected_scene == k;
                    let stroke = if issue.is_some() {
                        egui::Stroke::new(1.5, egui::Color32::from_rgb(190, 84, 84))
                    } else if selected {
                        egui::Stroke::new(1.5, egui::Color32::from_rgb(236, 176, 88))
                    } else {
                        ui.visuals().widgets.noninteractive.bg_stroke
                    };
                    egui::Frame::group(ui.style())
                        .stroke(stroke)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (thumb_rect, thumb_resp) = ui.allocate_exact_size(
                                    egui::vec2(128.0, 72.0),
                                    egui::Sense::click(),
                                );
                                let texture = cache.texture(&ctx, &title.video, time);
                                if let Some(texture) = texture {
                                    ui.painter().image(
                                        texture.id(),
                                        thumb_rect,
                                        egui::Rect::from_min_max(
                                            egui::pos2(0.0, 0.0),
                                            egui::pos2(1.0, 1.0),
                                        ),
                                        egui::Color32::WHITE,
                                    );
                                } else {
                                    ui.painter().rect_filled(
                                        thumb_rect,
                                        4.0,
                                        egui::Color32::from_rgb(22, 27, 36),
                                    );
                                    let msg = if !title.video.is_file() {
                                        "No video"
                                    } else if cache.failed(&title.video, time) {
                                        "No preview"
                                    } else {
                                        "Loading preview..."
                                    };
                                    ui.painter().text(
                                        thumb_rect.center(),
                                        egui::Align2::CENTER_CENTER,
                                        msg,
                                        egui::FontId::proportional(11.0),
                                        egui::Color32::from_rgb(125, 136, 154),
                                    );
                                }
                                if thumb_resp.clicked() {
                                    *selected_scene = k;
                                }
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.strong(format!("Scene {}", k + 1));
                                        if selected {
                                            ui.small("selected");
                                        }
                                    });
                                    ui.horizontal(|ui| {
                                        ui.label("Time");
                                        let mut value = title.chapters[k + 1];
                                        let response = ui.add(
                                            egui::DragValue::new(&mut value)
                                                .speed(0.05)
                                                .range(0.0..=86_400.0)
                                                .max_decimals(2)
                                                .suffix(" s"),
                                        );
                                        if response.changed() {
                                            title.chapters[k + 1] = value;
                                            *selected_scene = k;
                                            changed = true;
                                        }
                                        ui.label(util::fmt_time(value.max(0.0)));
                                    });
                                    ui.horizontal(|ui| {
                                        if ui
                                            .add_enabled(
                                                known_duration.is_some(),
                                                egui::Button::new("-1s").small(),
                                            )
                                            .clicked()
                                        {
                                            if let Some(dur) = known_duration {
                                                if scenes::shift_scene_time(
                                                    &mut title.chapters,
                                                    k,
                                                    -1.0,
                                                    dur,
                                                ) {
                                                    *selected_scene = k;
                                                    changed = true;
                                                }
                                            }
                                        }
                                        if ui
                                            .add_enabled(
                                                known_duration.is_some(),
                                                egui::Button::new("+1s").small(),
                                            )
                                            .clicked()
                                        {
                                            if let Some(dur) = known_duration {
                                                if scenes::shift_scene_time(
                                                    &mut title.chapters,
                                                    k,
                                                    1.0,
                                                    dur,
                                                ) {
                                                    *selected_scene = k;
                                                    changed = true;
                                                }
                                            }
                                        }
                                        if ui.add(egui::Button::new("Remove").small()).clicked() {
                                            remove_scene = Some(k);
                                        }
                                    });
                                    if let Some(issue) = issue {
                                        ui.colored_label(
                                            egui::Color32::from_rgb(255, 150, 150),
                                            &issue.message,
                                        );
                                    }
                                });
                            });
                        });
                }
            });
    } else {
        ui.label("No scenes yet. Add a scene to create a Scenes button and a chapter jump.");
    }

    if let Some(k) = remove_scene {
        if k + 1 < title.chapters.len() {
            title.chapters.remove(k + 1);
            changed = true;
            let remaining = title.chapters.len().saturating_sub(1);
            if *selected_scene >= remaining {
                *selected_scene = remaining.saturating_sub(1);
            }
        }
    }

    let current_scenes = title.chapters.len().saturating_sub(1);
    let add_time = scenes::add_scene_time(&title.chapters, duration);
    let can_add = current_scenes < MAX_SCENES && (duration.is_none() || add_time.is_some());
    ui.horizontal(|ui| {
        if ui
            .add_enabled(can_add, egui::Button::new("+ Add scene"))
            .clicked()
        {
            if let Some(time) = scenes::add_scene_time(&title.chapters, duration) {
                title.chapters.push(time);
                title
                    .chapters
                    .sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                let index = title
                    .chapters
                    .iter()
                    .position(|chapter| (*chapter - time).abs() < 1e-9)
                    .unwrap_or_else(|| title.chapters.len().saturating_sub(1));
                *selected_scene = index.saturating_sub(1);
                changed = true;
            }
        }
        let auto_chapters = known_duration.and_then(scenes::auto_chapters);
        if ui
            .add_enabled(auto_chapters.is_some(), egui::Button::new("Auto chapters"))
            .clicked()
        {
            if let Some(chapters) = auto_chapters {
                title.chapters = chapters;
                *selected_scene = 0;
                *dragging_scene = None;
                changed = true;
            }
        }
        let needs_sort = title.chapters.windows(2).any(|pair| pair[1] < pair[0]);
        if ui
            .add_enabled(needs_sort, egui::Button::new("Sort times"))
            .clicked()
        {
            title
                .chapters
                .sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            changed = true;
        }
    });

    let remaining_issues = scenes::validate_scene_times(&title.chapters, duration);
    for issue in remaining_issues
        .iter()
        .filter(|issue| issue.scene.is_none())
    {
        ui.colored_label(egui::Color32::from_rgb(255, 150, 150), &issue.message);
    }
    ui.label(
        egui::RichText::new(
            "Scene times snap to nearby key frames when building; at most 9 scenes per title. Shortcuts: Alt+Left/Right nudges the selected scene by 1s (Shift = 0.1s).",
        )
        .small()
        .weak(),
    );
    changed
}

enum PickerKind {
    Video,
    Background,
    Music,
}

fn path_row_with_picker(
    ui: &mut egui::Ui,
    label: &str,
    path: &mut PathBuf,
    button_label: &str,
    kind: PickerKind,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(label);
        let mut text = path.to_string_lossy().to_string();
        if ui
            .add(
                egui::TextEdit::singleline(&mut text)
                    .desired_width(210.0)
                    .text_color(egui::Color32::from_rgb(232, 236, 244)),
            )
            .changed()
        {
            *path = PathBuf::from(text);
            changed = true;
        }
        if ui.small_button(button_label).clicked() {
            let picked = match kind {
                PickerKind::Video => rfd::FileDialog::new()
                    .add_filter(
                        "Video",
                        &["mp4", "mkv", "mov", "m4v", "ts", "m2ts", "avi", "webm"],
                    )
                    .pick_file(),
                PickerKind::Background => rfd::FileDialog::new()
                    .add_filter("Images", &["png", "jpg", "jpeg"])
                    .pick_file(),
                PickerKind::Music => rfd::FileDialog::new()
                    .add_filter("Audio", &["ac3", "mp3", "wav", "flac", "aac", "m4a", "ogg"])
                    .pick_file(),
            };
            if let Some(p) = picked {
                *path = p;
                changed = true;
            }
        }
    });
    changed
}

fn path_row_optional_with_picker(
    ui: &mut egui::Ui,
    label: &str,
    path: &mut Option<PathBuf>,
    button_label: &str,
    kind: PickerKind,
) -> bool {
    let mut working = path.clone().unwrap_or_default();
    let changed = path_row_with_picker(ui, label, &mut working, button_label, kind);
    if changed {
        *path = if working.as_os_str().is_empty() {
            None
        } else {
            Some(working)
        };
    }
    changed
}

fn new_project() -> Project {
    let output = std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("out");
    let mut title = TitleConfig::new("My Blu-ray", PathBuf::new());
    title.menu_title = Some("My Blu-ray".to_string());
    title.menu_subtitle = Some(String::new());
    Project {
        name: "My Blu-ray".to_string(),
        output,
        disc_mode: crate::project::DiscMode::Movie,
        series: None,
        menu: MenuConfig {
            background: None,
            music: None,
            title: Some("My Blu-ray".to_string()),
            subtitle: Some(String::new()),
            template: MenuTemplate::Classic,
            accent_color: None,
            heading_color: None,
            background_dim: None,
            heading_scale: None,
            button_radius: None,
            layout: Default::default(),
        },
        encoding: EncodingConfig::default(),
        titles: vec![title],
    }
}

fn title_case(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn color_image(image: RgbaImage) -> egui::ColorImage {
    egui::ColorImage::from_rgba_unmultiplied(
        [image.width() as usize, image.height() as usize],
        image.as_raw(),
    )
}

fn overlay_at(dst: &mut RgbaImage, src: &RgbaImage, x: u32, y: u32) {
    for (sx, sy, pixel) in src.enumerate_pixels() {
        let dx = x + sx;
        let dy = y + sy;
        if dx >= dst.width() || dy >= dst.height() {
            continue;
        }
        let a = pixel[3] as u32;
        if a == 0 {
            continue;
        }
        let d = dst.get_pixel_mut(dx, dy);
        for c in 0..3 {
            d[c] = ((pixel[c] as u32 * a + d[c] as u32 * (255 - a)) / 255) as u8;
        }
        d[3] = 255;
    }
}

fn overlay_rect(dst: &mut RgbaImage, src: &RgbaImage, rect: Rect) {
    overlay_at(dst, src, rect.x as u32, rect.y as u32);
}

fn scene_preview_subtitle(project: &Project, index: usize) -> String {
    if project.titles.len() > 1 {
        project.title_heading(index)
    } else {
        "Select a scene".to_string()
    }
}

fn render_previews(
    project: &Project,
    selected_title: usize,
    thumbs: Option<&SceneThumbCache>,
) -> Result<(RgbaImage, RgbaImage, Option<RgbaImage>)> {
    let idx = selected_title.min(project.titles.len().saturating_sub(1));
    let base = Canvas::background(project.menu.background.as_deref())?;
    let theme = MenuTheme::from_menu(&project.menu);
    let template = theme.template;
    let has_titles = project.titles.len() > 1;

    let heading = project.title_heading(idx);
    let subtitle = project.title_subtitle(idx);
    let mut main = paint_main_background(theme, &base, &heading, &subtitle).image;
    let layout = main_layout_with_overrides(template, has_titles, &project.menu.layout);
    overlay_rect(
        &mut main,
        &template::render_button(
            theme,
            "Play",
            false,
            layout.play.w as u32,
            layout.play.h as u32,
        ),
        layout.play,
    );
    overlay_rect(
        &mut main,
        &template::render_button(
            theme,
            "Scenes",
            false,
            layout.scenes.w as u32,
            layout.scenes.h as u32,
        ),
        layout.scenes,
    );
    if let Some(rect) = layout.titles {
        overlay_rect(
            &mut main,
            &template::render_button(theme, "Titles", false, rect.w as u32, rect.h as u32),
            rect,
        );
    }

    let title = &project.titles[idx];
    let scene_times = title.scene_chapters();
    let scenes_layout =
        scenes_layout_with_overrides(template, scene_times.len(), &project.menu.layout);
    let mut scenes = paint_scenes_background(
        theme,
        &base,
        "Scenes",
        &scene_preview_subtitle(project, idx),
    )
    .image;
    if !scene_times.is_empty() && title.video.is_file() {
        for (k, time) in scene_times.iter().enumerate() {
            let thumb = thumbs
                .and_then(|cache| cache.cached_image(&title.video, *time))
                .or_else(|| media::thumbnail(&title.video, *time).ok());
            if let Some(thumb) = thumb {
                let rect = scenes_layout.cell(k);
                let img = template::render_scene_button(
                    theme,
                    &thumb,
                    &format!("Scene {}", k + 1),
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
        let layout = title_list_layout(template, project.titles.len());
        for (k, title) in project.titles.iter().enumerate() {
            let rect = layout.cell(k);
            let img =
                template::render_button(theme, &title.name, false, rect.w as u32, rect.h as u32);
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

fn render_series_preview(
    project: &Project,
    kind: SeriesPreviewKind,
    page: usize,
    episode_index: usize,
    thumbs: Option<&SceneThumbCache>,
    media_infos: &[Option<MediaInfo>],
) -> Result<RgbaImage> {
    let base = Canvas::background(project.menu.background.as_deref())?;
    let theme = MenuTheme::from_menu(&project.menu);
    let series = project
        .series
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("series configuration is missing"))?;
    let n = project.titles.len();
    let per_page = series.episodes_per_page;
    let pages = series_menu::page_count(n, per_page);
    Ok(match kind {
        SeriesPreviewKind::Main => {
            let mut canvas = series_menu::series_main_background(theme, &base, series);
            let layout = main_layout_with_overrides(theme.template, false, &project.menu.layout);
            for (label, rect) in [("Play All", layout.play), ("Episodes", layout.scenes)] {
                let img =
                    template::render_button(theme, label, false, rect.w as u32, rect.h as u32);
                overlay_rect(&mut canvas.image, &img, rect);
            }
            canvas.image
        }
        SeriesPreviewKind::Page => {
            let page = page.min(pages.saturating_sub(1));
            let range = series_menu::episode_range(n, per_page, page);
            let geometry =
                series_menu::page_geometry(per_page, range.len(), page > 0, page + 1 < pages);
            let mut canvas = series_menu::page_background(theme, &base, series, page, pages);
            for (slot, ep_index) in range.enumerate() {
                let rect = geometry.cards[slot];
                let thumbnail = series_preview_thumbnail(project, ep_index, thumbs);
                let title = series_menu::episode_code_title(project, ep_index);
                let runtime = series_preview_runtime(project, ep_index, media_infos);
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
            canvas.image
        }
        SeriesPreviewKind::Detail => {
            let Some(ep_index) = (!project.titles.is_empty()).then(|| episode_index.min(n - 1))
            else {
                return Ok(base.image);
            };
            let title = &project.titles[ep_index];
            let number = title.display_episode_number(ep_index);
            let episode_title = title.display_episode_title(ep_index);
            let runtime = series_preview_runtime(project, ep_index, media_infos);
            let thumbnail = series_preview_thumbnail(project, ep_index, thumbs);
            let has_scenes = !title.scene_chapters().is_empty();
            let geometry = series_menu::detail_geometry(has_scenes);
            let mut canvas = series_menu::detail_background(
                theme,
                &base,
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
            canvas.image
        }
    })
}

fn open_folder(path: &Path) {
    if !path.is_dir() {
        return;
    }
    #[cfg(target_os = "linux")]
    let command = "xdg-open";
    #[cfg(target_os = "macos")]
    let command = "open";
    #[cfg(target_os = "windows")]
    let command = "explorer";
    let _ = std::process::Command::new(command).arg(path).spawn();
}
