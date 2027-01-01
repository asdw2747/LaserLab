use anyhow::Result;
use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::audio::resolve_audio_track;
use crate::bitrate::{self, BitrateStatus, SmartBitrateEstimate};
use crate::build::{BuildOptions, build};
use crate::features;
use crate::media::{self, MediaInfo};
use crate::presets::{self, ProjectPreset};
use crate::progress::{BuildEvent, Reporter};
use crate::project::{
    ClipKind, DiscMode, DiscSize, EncodingConfig, MAX_AUDIO_TRACKS, MAX_SERIES_EPISODES,
    MAX_SPECIAL_FEATURES, MAX_TITLES, MenuConfig, MenuTemplate, Project, SeriesConfig, TitleConfig,
};
use crate::scenes;
use crate::series;
use crate::space;
use crate::splitter::{self, SplitPlan, SplitProjectFile};
use crate::ui;
use crate::ui::inspector::InspectorTab;
use crate::ui::preview::{
    PreviewTab, SceneThumbCache, SeriesPreviewTab, SeriesPreviewTarget, color_image,
    render_previews, render_series_target, render_setup_preview, render_special_features_preview,
};
use crate::util;
use crate::version;

pub fn run(path: Option<&Path>) -> Result<()> {
    let state = GuiState::new(path.map(Path::to_path_buf));
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([1280.0, 720.0]),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        "LaserLab",
        options,
        Box::new(move |cc| {
            ui::theme::install(&cc.egui_ctx);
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

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.state.shutdown();
    }
}

impl Drop for GuiApp {
    fn drop(&mut self) {
        self.state.shutdown();
    }
}

fn join_bounded(handle: JoinHandle<()>, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    while !handle.is_finished() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    if handle.is_finished() {
        let _ = handle.join();
    }
}

#[derive(Clone)]
pub(crate) struct HistoryEntry {
    project: Project,
    dirty: bool,
}

fn recent_projects_path() -> Option<PathBuf> {
    util::config_dir().map(|dir| dir.join("recent.json"))
}

fn autosave_file_path() -> Option<PathBuf> {
    util::config_dir().map(|dir| dir.join("autosave.toml"))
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

struct TitleProbeRequest {
    title_index: usize,
    request_id: u64,
    video: PathBuf,
}

struct TitleProbeResult {
    title_index: usize,
    request_id: u64,
    video: PathBuf,
    result: std::result::Result<MediaInfo, String>,
}

/// Background worker that probes title media off the egui UI thread.
struct TitleProbeWorker {
    tx: mpsc::Sender<TitleProbeRequest>,
    rx: mpsc::Receiver<TitleProbeResult>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl TitleProbeWorker {
    fn new() -> Self {
        let (tx, req_rx) = mpsc::channel::<TitleProbeRequest>();
        let (res_tx, rx) = mpsc::channel::<TitleProbeResult>();
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let handle = std::thread::Builder::new()
            .name("title-probes".to_string())
            .spawn(move || {
                loop {
                    if worker_stop.load(Ordering::Relaxed) {
                        break;
                    }
                    let req = match req_rx.recv_timeout(Duration::from_millis(100)) {
                        Ok(req) => req,
                        Err(mpsc::RecvTimeoutError::Timeout) => continue,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    };
                    if worker_stop.load(Ordering::Relaxed) {
                        break;
                    }
                    let result = media::probe(&req.video).map_err(|err| format!("{err:#}"));
                    if res_tx
                        .send(TitleProbeResult {
                            title_index: req.title_index,
                            request_id: req.request_id,
                            video: req.video,
                            result,
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .ok();
        Self {
            tx,
            rx,
            stop,
            handle,
        }
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            join_bounded(handle, Duration::from_secs(1));
        }
    }

    fn request(&self, title_index: usize, request_id: u64, video: PathBuf) -> bool {
        self.tx
            .send(TitleProbeRequest {
                title_index,
                request_id,
                video,
            })
            .is_ok()
    }

    fn poll(&self) -> Vec<TitleProbeResult> {
        let mut out = Vec::new();
        while let Ok(result) = self.rx.try_recv() {
            out.push(result);
        }
        out
    }
}

/// Background worker that probes hardware H.264 encoders without blocking the
/// egui thread.
struct EncoderProbeWorker {
    rx: Receiver<crate::encode::HardwareSupport>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl EncoderProbeWorker {
    fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let handle = std::thread::Builder::new()
            .name("encoder-probes".to_string())
            .spawn(move || {
                let _ = tx.send(crate::encode::detect_hardware_support_with_stop(Some(
                    &worker_stop,
                )));
            })
            .ok();
        Self { rx, stop, handle }
    }

    #[cfg(test)]
    fn stub() -> Self {
        let (_tx, rx) = mpsc::channel();
        Self {
            rx,
            stop: Arc::new(AtomicBool::new(false)),
            handle: None,
        }
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            join_bounded(handle, Duration::from_secs(1));
        }
    }

    fn poll(&self) -> Option<crate::encode::HardwareSupport> {
        match self.rx.try_recv() {
            Ok(support) => Some(support),
            Err(TryRecvError::Disconnected) => Some(crate::encode::HardwareSupport::none()),
            Err(TryRecvError::Empty) => None,
        }
    }
}

#[derive(Clone)]
struct ProbeToken {
    request_id: u64,
    video: PathBuf,
}

#[derive(Default)]
struct ValidationReport {
    global_errors: Vec<String>,
    title_errors: Vec<Option<String>>,
    blockers: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CompletedBuild {
    pub output: PathBuf,
    pub iso: Option<PathBuf>,
}

impl CompletedBuild {
    pub fn from_output(output: PathBuf, iso_requested: bool) -> Self {
        let iso = if iso_requested {
            let candidate = crate::iso::iso_path(&output);
            candidate.is_file().then_some(candidate)
        } else {
            None
        };
        Self { output, iso }
    }

    /// Folder containing the finished ISO (or the BDMV-only output folder).
    pub fn open_target(&self) -> PathBuf {
        if let Some(iso) = &self.iso {
            iso.parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| self.output.clone())
        } else {
            self.output.clone()
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct PresetSaveModalState {
    pub name: String,
    pub allow_overwrite: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) enum SplitModalState {
    Complete {
        plan: SplitPlan,
        files: Vec<SplitProjectFile>,
    },
    NoSplit {
        plan: SplitPlan,
    },
    Error {
        message: String,
    },
}

pub(crate) struct GuiState {
    pub(crate) project: Project,
    pub(crate) project_path: Option<PathBuf>,
    pub(crate) dirty: bool,
    pub(crate) building: bool,
    pub(crate) cancel: Option<Arc<AtomicBool>>,
    build_thread: Option<JoinHandle<()>>,
    pub(crate) event_rx: Option<Receiver<BuildEvent>>,
    pub(crate) result_rx: Option<Receiver<Result<PathBuf>>>,
    pub(crate) status: String,
    pub(crate) log: Vec<String>,
    pub(crate) log_open: bool,
    pub(crate) progress: f32,
    pub(crate) progress_label: String,
    pub(crate) tool_error: Option<String>,
    pub(crate) selected_title: usize,
    pub(crate) media_infos: Vec<Option<MediaInfo>>,
    pub(crate) media_errors: Vec<Option<String>>,
    pub(crate) validation_errors: Vec<Option<String>>,
    probe_worker: TitleProbeWorker,
    probe_pending: Vec<Option<ProbeToken>>,
    probe_seq: u64,
    encoder_probe: EncoderProbeWorker,
    pub(crate) encoder_support: Option<crate::encode::HardwareSupport>,
    pub(crate) global_error: Option<String>,
    validation_blockers: Vec<String>,
    pub(crate) preview_tab: PreviewTab,
    pub(crate) preview_main: Option<egui::TextureHandle>,
    pub(crate) preview_scenes: Option<egui::TextureHandle>,
    pub(crate) preview_titles: Option<egui::TextureHandle>,
    pub(crate) preview_series: Option<egui::TextureHandle>,
    pub(crate) preview_special: Option<egui::TextureHandle>,
    pub(crate) preview_setup: Option<egui::TextureHandle>,
    pub(crate) series_preview_tab: SeriesPreviewTab,
    pub(crate) series_preview_detail: bool,
    pub(crate) series_preview_page: usize,
    pub(crate) special_preview_page: usize,
    pub(crate) pan_background: bool,
    pub(crate) codename_modal_open: bool,
    pub(crate) preview_stale: bool,
    pub(crate) preview_auto_pending: bool,
    pub(crate) preview_refresh_at: Option<std::time::Instant>,
    pub(crate) selected_scene: usize,
    pub(crate) pending_scene_import: bool,
    pub(crate) subtitle_import_error: Option<String>,
    pub(crate) dragging_scene: Option<usize>,
    pub(crate) scene_thumbs: Option<SceneThumbCache>,
    pub(crate) inspector_tab: InspectorTab,
    pub(crate) layout_editor: bool,
    pub(crate) undo_stack: Vec<HistoryEntry>,
    pub(crate) redo_stack: Vec<HistoryEntry>,
    last_history_at: Option<Instant>,
    last_history_pointer_down: bool,
    suppress_history_this_frame: bool,
    pub(crate) recent_projects: Vec<PathBuf>,
    autosave_due: Option<Instant>,
    pub(crate) last_autosave: Option<Instant>,
    pub(crate) bitrate_estimate: Option<SmartBitrateEstimate>,
    pub(crate) bitrate_error: Option<String>,
    pub(crate) easter_egg_cursor: usize,
    pub(crate) easter_egg_quote: Option<String>,
    pub(crate) easter_egg_until: Option<Instant>,
    pub(crate) user_presets: Vec<ProjectPreset>,
    pub(crate) preset_save_modal: Option<PresetSaveModalState>,
    pub(crate) preset_selection: usize,
    pub(crate) split_modal: Option<SplitModalState>,
    pub(crate) last_build: Option<CompletedBuild>,
    building_iso: bool,
}

impl GuiState {
    pub(crate) fn new(path: Option<PathBuf>) -> Self {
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
            build_thread: None,
            event_rx: None,
            result_rx: None,
            status,
            log,
            log_open: false,
            progress: 0.0,
            progress_label: String::new(),
            tool_error,
            selected_title: 0,
            media_infos: Vec::new(),
            media_errors: Vec::new(),
            validation_errors: Vec::new(),
            probe_worker: TitleProbeWorker::new(),
            probe_pending: Vec::new(),
            probe_seq: 0,
            encoder_probe: EncoderProbeWorker::new(),
            encoder_support: None,
            global_error: None,
            validation_blockers: Vec::new(),
            preview_tab: PreviewTab::Main,
            preview_main: None,
            preview_scenes: None,
            preview_titles: None,
            preview_series: None,
            preview_special: None,
            preview_setup: None,
            series_preview_tab: SeriesPreviewTab::Main,
            series_preview_detail: false,
            series_preview_page: 0,
            special_preview_page: 0,
            pan_background: false,
            codename_modal_open: false,
            preview_stale: true,
            preview_auto_pending: true,
            preview_refresh_at: None,
            selected_scene: 0,
            pending_scene_import: false,
            subtitle_import_error: None,
            dragging_scene: None,
            scene_thumbs: None,
            inspector_tab: InspectorTab::default(),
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
            easter_egg_cursor: 0,
            easter_egg_quote: None,
            easter_egg_until: None,
            user_presets: Vec::new(),
            preset_save_modal: None,
            preset_selection: 0,
            split_modal: None,
            last_build: None,
            building_iso: false,
        };
        state.reload_user_presets(true);
        state.refresh_sources_all();
        state
    }

    pub(crate) fn redetect_hardware_encoders(&mut self) {
        self.encoder_probe.shutdown();
        self.encoder_support = None;
        self.encoder_probe = EncoderProbeWorker::new();
    }

    pub(crate) fn shutdown(&mut self) {
        if let Some(cancel) = &self.cancel {
            cancel.store(true, Ordering::Relaxed);
        }
        util::terminate_active_children();
        if let Some(handle) = self.build_thread.take() {
            join_bounded(handle, Duration::from_secs(2));
        }
        self.probe_worker.shutdown();
        self.encoder_probe.shutdown();
        if let Some(cache) = &mut self.scene_thumbs {
            cache.shutdown();
        }
        util::terminate_active_children();
    }

    pub(crate) fn title_count(&self) -> usize {
        self.project.titles.len()
    }

    pub(crate) fn selected(&self) -> usize {
        self.selected_title
            .min(self.title_count().saturating_sub(1))
    }

    pub(crate) fn ui(&mut self, root: &mut egui::Ui) {
        self.poll_build();
        if self.scene_thumbs.is_none() {
            self.scene_thumbs = Some(SceneThumbCache::new(root.ctx().clone()));
        }
        if let Some(cache) = &mut self.scene_thumbs {
            cache.poll(root.ctx());
        }
        self.poll_probes(root.ctx());
        if self.encoder_support.is_none() {
            if let Some(support) = self.encoder_probe.poll() {
                self.encoder_support = Some(support);
                root.ctx().request_repaint();
            } else {
                root.ctx().request_repaint_after(Duration::from_millis(100));
            }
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

        crate::ui::show(root, self);

        let pointer_down = root.ctx().input(|input| input.pointer.any_down());
        self.finish_frame_history(before_project, before_dirty, pointer_down, root.ctx());
    }

    pub(crate) fn mark_layout_changed(&mut self, ctx: &egui::Context) {
        self.dirty = true;
        self.preview_stale = true;
        self.schedule_preview_refresh(ctx);
        self.revalidate_all();
    }

    pub(crate) fn change_disc_mode(&mut self, new_mode: DiscMode, ctx: &egui::Context) {
        if self.building || new_mode == self.project.disc_mode {
            return;
        }
        if new_mode == DiscMode::Movie && self.project.feature_count() > MAX_TITLES {
            self.status = format!(
                "Cannot switch to Movie mode with {} main features (limit {}); convert or remove features first.",
                self.project.feature_count(),
                MAX_TITLES
            );
            self.log.push(self.status.clone());
            return;
        }
        self.project.disc_mode = new_mode;
        if new_mode == DiscMode::Series && self.project.series.is_none() {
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
        self.preview_tab = PreviewTab::Main;
        self.series_preview_tab = SeriesPreviewTab::Main;
        self.series_preview_detail = false;
        self.series_preview_page = 0;
        self.special_preview_page = 0;
        self.pan_background = false;
        self.dirty = true;
        self.preview_stale = true;
        self.preview_auto_pending = true;
        self.preview_refresh_at = None;
        self.preview_main = None;
        self.preview_scenes = None;
        self.preview_titles = None;
        self.preview_series = None;
        self.preview_special = None;
        self.preview_setup = None;
        self.revalidate_all();
        ctx.request_repaint();
    }

    pub(crate) fn apply_disc_size(&mut self, size: DiscSize, ctx: &egui::Context) {
        if self.building || self.project.encoding.disc_size == size {
            return;
        }
        let before = self.project.encoding.disc_size;
        self.project.encoding.disc_size = size;
        if size == DiscSize::Custom {
            self.project.encoding.smart_bitrate = false;
        } else if before == DiscSize::Custom {
            self.project.encoding.smart_bitrate = true;
        }
        self.dirty = true;
        self.revalidate_all();
        ctx.request_repaint();
    }

    pub(crate) fn action_add_title(&mut self, ctx: &egui::Context) {
        if self.building {
            return;
        }
        let series_mode = self.project.disc_mode == DiscMode::Series;
        let max_titles = if series_mode {
            MAX_SERIES_EPISODES
        } else {
            MAX_TITLES
        };
        if self.project.feature_count() >= max_titles {
            return;
        }
        let number = self.project.feature_count() + 1;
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
        let idx = self.project.titles.len() - 1;
        self.selected_title = idx;
        self.selected_scene = 0;
        self.dragging_scene = None;
        self.dirty = true;
        self.preview_stale = true;
        self.preview_auto_pending = true;
        self.preview_refresh_at = None;
        self.ensure_source_vecs();
        self.probe_title_info(idx);
        self.revalidate_all();
        ctx.request_repaint();
    }

    pub(crate) fn action_add_special_feature(&mut self, ctx: &egui::Context) {
        if self.building || !self.project.special_features {
            return;
        }
        if self.project.special_feature_count() >= MAX_SPECIAL_FEATURES {
            self.status =
                format!("At most {MAX_SPECIAL_FEATURES} special feature clips are supported.");
            self.log.push(self.status.clone());
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter(
                "Bonus clip video",
                &["mp4", "mkv", "mov", "m4v", "ts", "m2ts", "avi", "webm"],
            )
            .pick_file()
        else {
            return;
        };
        let ordinal = self.project.special_feature_count();
        let (_, cleaned) = series::parse_episode_filename(&path);
        let name = if cleaned.trim().is_empty() {
            format!("Special Feature {}", ordinal + 1)
        } else {
            cleaned
        };
        let mut title = TitleConfig::new(name.clone(), path.clone());
        title.kind = ClipKind::SpecialFeature;
        title.menu_title = Some(name.clone());
        title.menu_subtitle = Some(String::new());
        title.subtitles = series::sidecar_subtitles_for(&path);
        self.project.titles.push(title);
        let idx = self.project.titles.len() - 1;
        self.selected_title = idx;
        self.selected_scene = 0;
        self.dragging_scene = None;
        self.dirty = true;
        self.preview_stale = true;
        self.preview_auto_pending = true;
        self.preview_refresh_at = None;
        self.ensure_source_vecs();
        self.probe_title_info(idx);
        self.status = format!("Added special feature: {name}");
        self.log.push(self.status.clone());
        self.revalidate_all();
        ctx.request_repaint();
    }

    pub(crate) fn action_remove_title(&mut self, ctx: &egui::Context) {
        if self.building {
            return;
        }
        let remove = self.selected();
        let removing_feature = self
            .project
            .titles
            .get(remove)
            .is_some_and(|title| title.kind == ClipKind::Feature);
        if removing_feature && self.project.feature_count() <= 1 {
            return;
        }
        if !removing_feature && self.project.feature_count() == 0 {
            return;
        }
        if self.project.titles.len() <= 1 {
            return;
        }
        self.project.titles.remove(remove);
        self.selected_title = remove.min(self.project.titles.len() - 1);
        self.selected_scene = 0;
        self.dragging_scene = None;
        self.dirty = true;
        self.preview_stale = true;
        self.preview_auto_pending = true;
        self.preview_refresh_at = None;
        self.refresh_sources_all();
        ctx.request_repaint();
    }

    pub(crate) fn select_title(&mut self, idx: usize, ctx: &egui::Context) {
        if self.building || idx >= self.project.titles.len() || idx == self.selected() {
            return;
        }
        self.selected_title = idx;
        self.selected_scene = 0;
        self.dragging_scene = None;
        self.preview_stale = true;
        self.preview_auto_pending = true;
        self.preview_refresh_at = None;
        self.ensure_source_vecs();
        if self.media_infos.get(idx).and_then(|m| m.as_ref()).is_none() && !self.is_probing(idx) {
            self.probe_title_info(idx);
        }
        self.revalidate_all();
        ctx.request_repaint();
    }

    pub(crate) fn action_batch_add_episodes(&mut self, ctx: &egui::Context) {
        if self.building || self.project.disc_mode != DiscMode::Series {
            return;
        }
        let Some(paths) = rfd::FileDialog::new()
            .add_filter(
                "Episode videos",
                &["mp4", "mkv", "mov", "m4v", "ts", "m2ts", "avi", "webm"],
            )
            .pick_files()
        else {
            return;
        };
        let remaining = MAX_SERIES_EPISODES.saturating_sub(self.project.feature_count());
        if paths.len() > remaining {
            self.status = format!(
                "Cannot add {} episode(s): only {remaining} of the {MAX_SERIES_EPISODES}-episode limit remain.",
                paths.len()
            );
            self.log.push(self.status.clone());
        } else if !paths.is_empty() {
            let existing = self.project.titles.len();
            let new_episodes = series::build_episode_titles(&paths, self.project.feature_count());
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
        ctx.request_repaint();
    }

    pub(crate) fn action_apply_episode_rules(&mut self, ctx: &egui::Context) {
        if self.building || self.project.feature_count() < 2 {
            return;
        }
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
                    report.audio_episodes, report.subtitle_tracks_updated, report.chapter_episodes
                );
                self.log.push(self.status.clone());
                self.selected_scene = 0;
                self.dragging_scene = None;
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
        ctx.request_repaint();
    }

    pub(crate) fn notify_title_edited(&mut self, ctx: &egui::Context, video_changed: bool) {
        self.dirty = true;
        self.preview_stale = true;
        if video_changed {
            let idx = self.selected();
            self.ensure_source_vecs();
            self.probe_title_info(idx);
        }
        if !self.building {
            self.schedule_preview_refresh(ctx);
        }
        self.revalidate_all();
    }

    pub(crate) fn notify_menu_changed(&mut self, ctx: &egui::Context, background_changed: bool) {
        self.dirty = true;
        self.preview_stale = true;
        if background_changed {
            self.preview_auto_pending = true;
            self.preview_refresh_at = None;
            ctx.request_repaint();
        } else if !self.building {
            self.schedule_preview_refresh(ctx);
        }
        self.revalidate_all();
    }

    pub(crate) fn notify_encoding_changed(&mut self, ctx: &egui::Context) {
        self.dirty = true;
        self.preview_stale = true;
        if !self.building {
            self.schedule_preview_refresh(ctx);
        }
        self.revalidate_all();
    }

    pub(crate) fn cycle_easter_egg(&mut self, ctx: &egui::Context) {
        let quote = version::next_easter_egg(&mut self.easter_egg_cursor);
        self.easter_egg_quote = Some(quote.to_string());
        let duration = Duration::from_secs(6);
        self.easter_egg_until = Some(Instant::now() + duration);
        ctx.request_repaint_after(duration);
    }

    pub(crate) fn easter_egg_hover_quote(&self) -> String {
        if let Some(quote) = self.easter_egg_visible_quote() {
            return quote.to_string();
        }
        version::EASTER_EGG_QUOTES[self.easter_egg_cursor % version::EASTER_EGG_QUOTES.len()]
            .to_string()
    }

    pub(crate) fn easter_egg_visible_quote(&self) -> Option<&str> {
        if self
            .easter_egg_until
            .is_some_and(|until| Instant::now() < until)
        {
            self.easter_egg_quote.as_deref()
        } else {
            None
        }
    }

    pub(crate) fn series_preview_target(&self) -> SeriesPreviewTarget {
        match self.series_preview_tab {
            SeriesPreviewTab::Main => SeriesPreviewTarget::Main,
            SeriesPreviewTab::EpisodeGrid => {
                let has_submenus = self
                    .project
                    .series
                    .as_ref()
                    .is_some_and(|series| series.episode_submenus);
                if self.series_preview_detail && has_submenus {
                    SeriesPreviewTarget::Detail(self.selected_feature_ordinal())
                } else {
                    SeriesPreviewTarget::Page(self.series_preview_page)
                }
            }
            SeriesPreviewTab::Scenes => {
                SeriesPreviewTarget::Scenes(self.selected_feature_ordinal())
            }
            SeriesPreviewTab::SpecialFeatures => {
                if features::special_features_active(&self.project) {
                    SeriesPreviewTarget::SpecialFeatures(self.special_preview_page)
                } else {
                    SeriesPreviewTarget::Main
                }
            }
            SeriesPreviewTab::Setup => {
                if features::setup_menu_active_with_media(&self.project, &self.media_infos) {
                    SeriesPreviewTarget::Setup
                } else {
                    SeriesPreviewTarget::Main
                }
            }
        }
    }

    /// 0-based ordinal among main features/episodes for previews and
    /// scene editing. Bonus clips fall back to the first main feature.
    pub(crate) fn selected_feature_ordinal(&self) -> usize {
        let idx = self.selected();
        if self
            .project
            .titles
            .get(idx)
            .is_some_and(|title| title.kind == ClipKind::Feature)
        {
            features::feature_ordinal(&self.project, idx)
        } else {
            0
        }
    }

    pub(crate) fn selected_feature_index(&self) -> usize {
        let ordinal = self.selected_feature_ordinal();
        features::feature_indices(&self.project)
            .get(ordinal)
            .copied()
            .unwrap_or(0)
    }

    pub(crate) fn has_titles(&self) -> bool {
        self.project.feature_count() > 1
    }

    pub(crate) fn ensure_source_vecs(&mut self) {
        let n = self.project.titles.len();
        self.selected_title = self.selected_title.min(n.saturating_sub(1));
        self.media_infos.resize_with(n, || None);
        self.media_errors.resize_with(n, || None);
        self.validation_errors.resize_with(n, || None);
        self.probe_pending.resize_with(n, || None);
        self.media_infos.truncate(n);
        self.media_errors.truncate(n);
        self.validation_errors.truncate(n);
        self.probe_pending.truncate(n);
    }

    pub(crate) fn refresh_sources_all(&mut self) {
        self.ensure_source_vecs();
        self.probe_pending.fill(None);
        for i in 0..self.project.titles.len() {
            self.probe_title_info(i);
        }
        self.revalidate_all();
    }

    pub(crate) fn is_probing(&self, idx: usize) -> bool {
        self.probe_pending
            .get(idx)
            .is_some_and(|pending| pending.is_some())
    }

    pub(crate) fn probe_title_info(&mut self, idx: usize) {
        if idx >= self.project.titles.len() {
            return;
        }
        self.ensure_source_vecs();
        self.media_infos[idx] = None;
        self.media_errors[idx] = None;
        self.probe_pending[idx] = None;
        let video = self.project.titles[idx].video.clone();
        if video.as_os_str().is_empty() {
            self.validation_errors[idx] = Some("Choose a source video to build this title.".into());
            return;
        }
        if !video.is_file() {
            self.media_errors[idx] = Some(format!("Video does not exist: {}", video.display()));
            return;
        }
        self.probe_seq = self.probe_seq.wrapping_add(1);
        let request_id = self.probe_seq;
        if self.probe_worker.request(idx, request_id, video.clone()) {
            self.probe_pending[idx] = Some(ProbeToken { request_id, video });
        } else {
            self.media_errors[idx] = Some("Background media probe is unavailable.".to_string());
        }
    }

    fn accept_probe_result(&mut self, result: TitleProbeResult) -> bool {
        let idx = result.title_index;
        if idx >= self.project.titles.len() || idx >= self.probe_pending.len() {
            return false;
        }
        if self.project.titles[idx].video != result.video {
            return false;
        }
        let Some(token) = self.probe_pending[idx].as_ref() else {
            return false;
        };
        if token.request_id != result.request_id || token.video != result.video {
            return false;
        }
        self.probe_pending[idx] = None;
        match result.result {
            Ok(info) => match info.check_supported_range() {
                Ok(()) => {
                    self.media_infos[idx] = Some(info);
                    self.media_errors[idx] = None;
                }
                Err(err) => {
                    self.media_infos[idx] = None;
                    self.media_errors[idx] = Some(format!("{err:#}"));
                }
            },
            Err(err) => {
                self.media_infos[idx] = None;
                self.media_errors[idx] = Some(err);
            }
        }
        true
    }

    pub(crate) fn poll_probes(&mut self, ctx: &egui::Context) {
        let results = self.probe_worker.poll();
        let mut changed = false;
        for result in results {
            if self.accept_probe_result(result) {
                changed = true;
            }
        }
        if changed {
            self.revalidate_all();
            self.preview_stale = true;
            self.preview_auto_pending = true;
            self.preview_refresh_at = None;
            ctx.request_repaint();
        }
        if self.probe_pending.iter().any(|slot| slot.is_some()) {
            ctx.request_repaint_after(Duration::from_millis(80));
        }
    }

    pub(crate) fn refresh_bitrate_state(&mut self) {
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

    fn title_blocker_label(&self, i: usize) -> String {
        let title = &self.project.titles[i];
        if !title.name.trim().is_empty() {
            return title.name.clone();
        }
        match title.kind {
            ClipKind::SpecialFeature => format!("Special Feature {}", i + 1),
            ClipKind::Feature => format!("Title {}", i + 1),
        }
    }

    /// Single validation pass used by the UI readiness pill, dock, per-row
    /// errors, and build start. All concrete blockers are returned so callers
    /// never have to reconstruct or duplicate validation rules.
    fn evaluate_validation(&self) -> ValidationReport {
        let title_count = self.project.titles.len();
        let mut global_errors = Vec::new();
        if title_count == 0 {
            global_errors.push("The project has no titles.".to_string());
        } else {
            if let Err(err) = self.project.fps() {
                global_errors.push(format!("Invalid FPS: {err:#}"));
            }
            if let Some(bg) = &self.project.menu.background {
                if !bg.as_os_str().is_empty() && !bg.is_file() {
                    global_errors.push(format!(
                        "Background picture does not exist: {}",
                        bg.display()
                    ));
                }
            }
            if let Some(music) = &self.project.menu.music {
                if !music.as_os_str().is_empty() && !music.is_file() {
                    global_errors.push(format!(
                        "Background music does not exist: {}",
                        music.display()
                    ));
                }
            }
            if let Some(bitrate) = self.project.encoding.video_bitrate {
                if !(1..=40_000_000).contains(&bitrate) {
                    global_errors
                        .push("Video bitrate must be between 1 and 40,000,000 bit/s".to_string());
                }
            }
            if let Some(bitrate) = self.project.encoding.audio_bitrate {
                if !(32_000..=640_000).contains(&bitrate) {
                    global_errors
                        .push("Audio bitrate must be between 32,000 and 640,000 bit/s".to_string());
                }
            }
            if self.project.encoding.smart_bitrate
                && self.project.encoding.disc_size == DiscSize::Custom
            {
                global_errors.push(
                    "smart_bitrate cannot be enabled when disc_size is \"custom\"".to_string(),
                );
            }
            if let Err(err) = self.project.menu.validate_branding() {
                global_errors.push(format!("{err:#}"));
            }
            if let Err(err) = self.project.validate_disc_mode() {
                global_errors.push(format!("{err:#}"));
            }
            if let Some(err) = self.project.output_guardrail_error() {
                global_errors.push(err);
            }
        }

        let mut title_errors: Vec<Option<String>> = vec![None; title_count];
        let mut blockers = Vec::new();
        if let Some(err) = &self.tool_error {
            blockers.push(format!(
                "Missing tools: {}",
                err.lines().next().unwrap_or(err)
            ));
        }
        blockers.extend(global_errors.iter().cloned());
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

        let mut probe_project = self.project.clone();
        for i in 0..title_count {
            let title = &self.project.titles[i];
            let label = self.title_blocker_label(i);
            let media_error = self.media_errors.get(i).and_then(|e| e.as_deref());
            let media_info = self.media_infos.get(i).and_then(|info| info.as_ref());
            let probing = self.is_probing(i);
            let mut title_error: Option<String> = None;
            if let Some(err) = media_error {
                blockers.push(format!("{label}: {err}"));
            } else if title.video.as_os_str().is_empty() {
                let err = "Choose a source video to build this title.".to_string();
                blockers.push(format!("{label}: {err}"));
                title_error = Some(err);
            } else if probing {
                blockers.push(format!("{label}: source video is still probing."));
            } else if let Some(info) = media_info {
                let duration = info.duration;
                let mut err = probe_project
                    .validate_title_for_build(i, duration)
                    .err()
                    .map(|err| format!("{err:#}"));
                if err.is_none() {
                    let mut expanded_streams = 0usize;
                    for (k, track) in title.audio.iter().enumerate() {
                        if info.has_audio && track.source >= info.audio_streams.len() {
                            err = Some(format!(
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
                        match resolve_audio_track(
                            track,
                            source,
                            source_index,
                            self.project.encoding.audio_bitrate.unwrap_or(192_000),
                        ) {
                            Ok(plan) => expanded_streams += plan.streams.len(),
                            Err(resolve_err) => {
                                err = Some(format!("Audio track {}: {resolve_err:#}", k + 1));
                                break;
                            }
                        }
                    }
                    // The implicit default audio rule can also expand; check
                    // its resolved count too.
                    if err.is_none() && title.audio.is_empty() {
                        let source = if info.has_audio {
                            info.audio_streams.first()
                        } else {
                            None
                        };
                        let language = source
                            .and_then(|s| s.language.as_deref())
                            .and_then(|l| crate::project::normalize_lang(l).ok())
                            .unwrap_or_else(|| "eng".to_string());
                        let cfg = crate::project::AudioTrackConfig::new(0, language, None);
                        let source_index = if info.has_audio { Some(0) } else { None };
                        match resolve_audio_track(
                            &cfg,
                            source,
                            source_index,
                            self.project.encoding.audio_bitrate.unwrap_or(192_000),
                        ) {
                            Ok(plan) => expanded_streams += plan.streams.len(),
                            Err(resolve_err) => {
                                err = Some(format!("Default audio track: {resolve_err:#}"));
                            }
                        }
                    }
                    if err.is_none() && expanded_streams > MAX_AUDIO_TRACKS {
                        err = Some(format!(
                            "expands to {} Blu-ray audio streams; at most {MAX_AUDIO_TRACKS} are supported. Use coreless_eac3_policy = \"transcode_ac3\" or \"keep_eac3_only\" / fewer audio tracks.",
                            expanded_streams
                        ));
                    }
                }
                if let Some(err) = err {
                    blockers.push(format!("{label}: {err}"));
                    title_error = Some(err);
                }
            } else {
                blockers.push(format!("{label}: source video is not ready."));
            }
            title_errors[i] = title_error;

            if title_errors[i].is_none() {
                let duration = media_info.map(|info| info.duration);
                for issue in scenes::validate_scene_times(&title.chapters, duration) {
                    blockers.push(format!("{label}: {}", issue.message));
                }
            }
        }

        ValidationReport {
            global_errors,
            title_errors,
            blockers,
        }
    }

    pub(crate) fn revalidate_all(&mut self) {
        self.ensure_source_vecs();
        self.refresh_bitrate_state();
        let report = self.evaluate_validation();
        self.global_error = report.global_errors.first().cloned();
        self.validation_errors = report.title_errors;
        self.validation_blockers = report.blockers;
        if self.status.starts_with("Cannot build — ") {
            self.status = match self.validation_blockers.first() {
                Some(first) => format!("Cannot build — {first}"),
                None => "Ready".to_string(),
            };
        }
    }

    pub(crate) fn build_blockers(&self) -> Vec<String> {
        self.validation_blockers.clone()
    }

    pub(crate) fn can_build(&self) -> bool {
        self.validation_blockers.is_empty()
    }

    pub(crate) fn refresh_preview(&mut self, ctx: &egui::Context) {
        self.preview_stale = false;
        if self.project.disc_mode == DiscMode::Series {
            let target = self.series_preview_target();
            let result = render_series_target(
                &self.project,
                target,
                self.scene_thumbs.as_ref(),
                &self.media_infos,
            );
            match result {
                Ok(image) => {
                    self.preview_series = Some(ctx.load_texture(
                        "preview-series",
                        color_image(image),
                        egui::TextureOptions::LINEAR,
                    ));
                    self.preview_main = None;
                    self.preview_scenes = None;
                    self.preview_titles = None;
                    self.preview_special = None;
                    self.preview_setup = None;
                }
                Err(err) => {
                    self.preview_series = None;
                    self.status = format!("Preview failed: {err:#}");
                }
            }
            return;
        }
        self.preview_series = None;
        let result = render_previews(
            &self.project,
            self.selected(),
            self.scene_thumbs.as_ref(),
            &self.media_infos,
        );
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
        self.preview_special = if features::special_features_active(&self.project) {
            match render_special_features_preview(
                &self.project,
                self.special_preview_page,
                self.scene_thumbs.as_ref(),
                &self.media_infos,
            ) {
                Ok(image) => Some(ctx.load_texture(
                    "preview-special",
                    color_image(image),
                    egui::TextureOptions::LINEAR,
                )),
                Err(err) => {
                    self.status = format!("Preview failed: {err:#}");
                    None
                }
            }
        } else {
            None
        };
        self.preview_setup =
            if features::setup_menu_active_with_media(&self.project, &self.media_infos) {
                match render_setup_preview(&self.project, &self.media_infos) {
                    Ok(image) => Some(ctx.load_texture(
                        "preview-setup",
                        color_image(image),
                        egui::TextureOptions::LINEAR,
                    )),
                    Err(err) => {
                        self.status = format!("Preview failed: {err:#}");
                        None
                    }
                }
            } else {
                None
            };
    }

    pub(crate) fn schedule_preview_refresh(&mut self, ctx: &egui::Context) {
        let delay = Duration::from_millis(220);
        self.preview_refresh_at = Some(std::time::Instant::now() + delay);
        ctx.request_repaint_after(delay);
    }

    pub(crate) fn record_history_before_change(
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

    pub(crate) fn finish_frame_history(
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

    pub(crate) fn schedule_autosave(&mut self, ctx: &egui::Context) {
        let delay = Duration::from_secs(3);
        self.autosave_due = Some(Instant::now() + delay);
        ctx.request_repaint_after(delay);
    }

    pub(crate) fn remember_recent(&mut self, path: &Path) {
        let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        self.recent_projects.retain(|existing| existing != &path);
        self.recent_projects.insert(0, path);
        self.recent_projects.truncate(8);
        save_recent_projects(&self.recent_projects);
    }

    pub(crate) fn after_history_restore(&mut self) {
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

    pub(crate) fn action_undo(&mut self) {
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

    pub(crate) fn action_redo(&mut self) {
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

    pub(crate) fn nudge_selected_scene(&mut self, delta: f64, ctx: &egui::Context) {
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

    pub(crate) fn handle_shortcuts(&mut self, ctx: &egui::Context) {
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

    pub(crate) fn action_new(&mut self) {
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
        self.preview_special = None;
        self.preview_setup = None;
        self.preview_tab = PreviewTab::Main;
        self.series_preview_tab = SeriesPreviewTab::Main;
        self.series_preview_detail = false;
        self.series_preview_page = 0;
        self.special_preview_page = 0;
        self.pan_background = false;
        self.codename_modal_open = false;
        self.split_modal = None;
        self.preset_save_modal = None;
        self.last_build = None;
        self.inspector_tab = InspectorTab::TitleEpisode;
        self.log_open = false;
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

    pub(crate) fn action_open(&mut self) {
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

    pub(crate) fn action_open_recent(&mut self, path: PathBuf) {
        if self.building || !self.confirm_discard() {
            return;
        }
        self.open_project_path(&path);
    }

    pub(crate) fn open_project_path(&mut self, path: &Path) {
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
                self.preview_special = None;
                self.preview_setup = None;
                self.preview_tab = PreviewTab::Main;
                self.series_preview_tab = SeriesPreviewTab::Main;
                self.series_preview_detail = false;
                self.series_preview_page = 0;
                self.special_preview_page = 0;
                self.pan_background = false;
                self.codename_modal_open = false;
                self.split_modal = None;
                self.preset_save_modal = None;
                self.last_build = None;
                self.inspector_tab = InspectorTab::TitleEpisode;
                self.log_open = false;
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

    pub(crate) fn action_save(&mut self, save_as: bool) {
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

    pub(crate) fn confirm_discard(&self) -> bool {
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

    pub(crate) fn reload_user_presets(&mut self, log_warnings: bool) {
        self.user_presets.clear();
        match presets::presets_dir() {
            Some(dir) => {
                let (loaded, warnings) = presets::load_user_presets(&dir);
                self.user_presets = loaded;
                if log_warnings {
                    for warning in warnings {
                        self.log.push(warning);
                    }
                }
            }
            None if log_warnings => {
                self.log
                    .push("No user configuration directory is available for presets.".to_string());
            }
            None => {}
        }
        let total = presets::builtin_presets().len() + self.user_presets.len();
        if self.preset_selection >= total {
            self.preset_selection = 0;
        }
    }

    pub(crate) fn all_presets(&self) -> Vec<ProjectPreset> {
        let mut presets = presets::builtin_presets();
        presets.extend(self.user_presets.iter().cloned());
        presets
    }

    pub(crate) fn apply_preset(&mut self, preset: &ProjectPreset, ctx: &egui::Context) {
        if self.building {
            return;
        }
        match preset.apply_to(&mut self.project) {
            Ok(()) => {
                self.dirty = true;
                self.preview_stale = true;
                self.preview_auto_pending = true;
                self.preview_refresh_at = None;
                self.refresh_bitrate_state();
                self.revalidate_all();
                self.status = format!("Applied preset \"{}\"", preset.name);
                self.log.push(self.status.clone());
                ctx.request_repaint();
            }
            Err(err) => {
                self.status = format!("Could not apply preset: {err:#}");
                self.log.push(self.status.clone());
            }
        }
    }

    pub(crate) fn open_preset_save_modal(&mut self) {
        if self.building {
            return;
        }
        self.preset_save_modal = Some(PresetSaveModalState {
            name: String::new(),
            allow_overwrite: false,
            error: None,
        });
    }

    pub(crate) fn confirm_preset_save_modal(&mut self) {
        let Some(modal) = self.preset_save_modal.as_ref() else {
            return;
        };
        let name = modal.name.trim().to_string();
        let allow_overwrite = modal.allow_overwrite;
        let set_error = |state: &mut Self, message: String| {
            if let Some(modal) = state.preset_save_modal.as_mut() {
                modal.error = Some(message);
            }
        };
        if name.is_empty() {
            set_error(self, "Enter a name for the preset.".to_string());
            return;
        }
        if presets::is_builtin_name(&name) {
            set_error(
                self,
                format!("\"{name}\" is a built-in preset name. Choose a different name."),
            );
            return;
        }
        if !allow_overwrite
            && self
                .user_presets
                .iter()
                .any(|preset| preset.name.eq_ignore_ascii_case(&name))
        {
            if let Some(modal) = self.preset_save_modal.as_mut() {
                modal.allow_overwrite = true;
                modal.error = Some(format!(
                    "\"{name}\" already exists. Click Save again to overwrite it."
                ));
            }
            return;
        }
        let Some(dir) = presets::presets_dir() else {
            set_error(
                self,
                "No user configuration directory is available.".to_string(),
            );
            return;
        };
        let preset = ProjectPreset::capture(&name, &self.project);
        match presets::save_user_preset(&dir, &preset) {
            Ok(path) => {
                self.preset_save_modal = None;
                self.reload_user_presets(false);
                self.status = format!("Saved preset \"{name}\" to {}", path.display());
                self.log.push(self.status.clone());
            }
            Err(err) => set_error(self, format!("{err:#}")),
        }
    }

    pub(crate) fn delete_user_preset(&mut self, name: &str) {
        if self.building {
            return;
        }
        let confirm = rfd::MessageDialog::new()
            .set_title("Delete preset")
            .set_description(format!("Delete the user preset \"{name}\"?"))
            .set_buttons(rfd::MessageButtons::YesNo)
            .show()
            == rfd::MessageDialogResult::Yes;
        if !confirm {
            return;
        }
        let Some(dir) = presets::presets_dir() else {
            self.status = "No user configuration directory is available.".to_string();
            return;
        };
        match presets::delete_user_preset(&dir, name) {
            Ok(true) => {
                self.reload_user_presets(false);
                self.status = format!("Deleted preset \"{name}\"");
                self.log.push(self.status.clone());
            }
            Ok(false) => {
                self.status = format!("Preset \"{name}\" was not found");
            }
            Err(err) => {
                self.status = format!("Could not delete preset: {err:#}");
                self.log.push(self.status.clone());
            }
        }
    }

    pub(crate) fn action_split_series(&mut self) {
        if self.building {
            return;
        }
        if self.project.disc_mode != DiscMode::Series {
            self.split_modal = Some(SplitModalState::Error {
                message: "Multi-disc splitting is available only in TV Series mode.".to_string(),
            });
            return;
        }
        if self.project_path.is_none() {
            self.action_save(false);
        }
        let Some(path) = self.project_path.clone() else {
            self.split_modal = Some(SplitModalState::Error {
                message: "Save the series project before splitting it so the per-disc project files can be written next to it.".to_string(),
            });
            return;
        };
        let plan = match splitter::plan_series_split(&self.project, &self.media_infos) {
            Ok(plan) => plan,
            Err(err) => {
                self.split_modal = Some(SplitModalState::Error {
                    message: format!("{err:#}"),
                });
                return;
            }
        };
        if !plan.needs_split() {
            self.status = format!(
                "Season fits on one {} at {:.1} Mbps — no split needed",
                plan.disc_size.label(),
                plan.floor_bps as f64 / 1_000_000.0
            );
            self.log.push(self.status.clone());
            self.split_modal = Some(SplitModalState::NoSplit { plan });
            return;
        }
        let dir = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let planned_files = match splitter::build_disc_projects(&self.project, &plan, dir) {
            Ok(files) => files,
            Err(err) => {
                self.split_modal = Some(SplitModalState::Error {
                    message: format!("{err:#}"),
                });
                return;
            }
        };
        if planned_files.iter().any(|file| file.project_path.exists()) {
            let confirm = rfd::MessageDialog::new()
                .set_title("Replace split projects")
                .set_description(format!(
                    "{} disc project file(s) already exist next to {}.\n\nReplace them?",
                    planned_files.len(),
                    path.display()
                ))
                .set_buttons(rfd::MessageButtons::YesNo)
                .show()
                == rfd::MessageDialogResult::Yes;
            if !confirm {
                return;
            }
        }
        match splitter::write_split_projects(&self.project, &plan, &path) {
            Ok(files) => {
                self.status = format!(
                    "Split season into {} discs ({})",
                    plan.disc_count(),
                    files
                        .iter()
                        .map(|file| file.project_path.display().to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                );
                self.log.push(self.status.clone());
                self.split_modal = Some(SplitModalState::Complete { plan, files });
            }
            Err(err) => {
                self.split_modal = Some(SplitModalState::Error {
                    message: format!("Could not write split projects: {err:#}"),
                });
            }
        }
    }

    pub(crate) fn start_build(&mut self, iso: bool) {
        if self.building {
            return;
        }
        self.revalidate_all();
        if !self.can_build() {
            let blockers = self.build_blockers();
            let count = blockers.len();
            self.log_open = true;
            self.log.push(format!(
                "Build blocked by {count} issue{}:",
                if count == 1 { "" } else { "s" }
            ));
            for blocker in &blockers {
                self.log.push(format!("  • {blocker}"));
            }
            self.status = format!(
                "Cannot build — {}",
                blockers
                    .first()
                    .map(String::as_str)
                    .unwrap_or("validation failed")
            );
            return;
        }
        if let Some(estimate) = self.bitrate_estimate.as_ref() {
            let video_bitrate = self
                .project
                .encoding
                .video_bitrate
                .unwrap_or(estimate.video_bitrate);
            let preflight = space::preflight_output(
                &self.project.output,
                estimate.total_duration,
                estimate.total_audio_bits,
                video_bitrate,
                estimate.estimated_iso_bytes,
                iso,
            );
            if preflight.is_blocked() {
                self.log_open = true;
                self.log.push(preflight.message.clone());
                self.status = "Cannot build — not enough free space".to_string();
                self.log.push(self.status.clone());
                rfd::MessageDialog::new()
                    .set_title("LaserLab — Free-space preflight")
                    .set_level(rfd::MessageLevel::Error)
                    .set_description(&preflight.message)
                    .show();
                return;
            }
            if preflight.is_warning() {
                let proceed = rfd::MessageDialog::new()
                    .set_title("LaserLab — Tight disk space")
                    .set_level(rfd::MessageLevel::Warning)
                    .set_description(format!("{}\n\nContinue with the build?", preflight.message))
                    .set_buttons(rfd::MessageButtons::YesNo)
                    .show()
                    == rfd::MessageDialogResult::Yes;
                self.log.push(preflight.message.clone());
                if !proceed {
                    self.status =
                        "Build cancelled before starting (free-space warning)".to_string();
                    self.log.push(self.status.clone());
                    return;
                }
            }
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
        self.building_iso = iso;
        self.last_build = None;
        self.log_open = true;
        self.progress = 0.0;
        self.progress_label = "Starting build".to_string();
        self.status = if iso {
            "Building BDMV and ISO...".to_string()
        } else {
            "Building BDMV...".to_string()
        };
        self.log.push(self.status.clone());
        let reporter = Reporter::channel(event_tx, cancel);
        let hardware_support = self.encoder_support.clone();
        self.build_thread = Some(std::thread::spawn(move || {
            let result = build(
                &project,
                &BuildOptions {
                    keep_work: false,
                    iso,
                    no_menu: false,
                    reporter,
                    hardware_support,
                },
            );
            let _ = result_tx.send(result);
        }));
    }

    pub(crate) fn poll_build(&mut self) {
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
                    let completed = CompletedBuild::from_output(path.clone(), self.building_iso);
                    if let Some(iso) = &completed.iso {
                        self.status = format!("Done: {}", iso.display());
                    } else {
                        self.status = format!("Done: {}", path.display());
                    }
                    self.log.push(format!("Done: {}", path.display()));
                    self.last_build = Some(completed);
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
            self.building_iso = false;
            if let Some(handle) = self.build_thread.take() {
                let _ = handle.join();
            }
        }
    }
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
        special_features: false,
        setup_menu: crate::project::SetupMenuMode::Auto,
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
            bg_scale: 1.0,
            bg_offset_x: 0.0,
            bg_offset_y: 0.0,
            popup_menu: false,
        },
        encoding: EncodingConfig::default(),
        titles: vec![title],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn media_info(duration: f64) -> MediaInfo {
        MediaInfo {
            duration,
            width: 1280,
            height: 720,
            fps: Some((24000, 1001)),
            avg_frame_rate: Some((24000, 1001)),
            sample_aspect_ratio: Some("1:1".to_string()),
            field_order: Some("progressive".to_string()),
            has_audio: false,
            audio_streams: Vec::new(),
            chapters: Vec::new(),
            subtitle_streams: Vec::new(),
            pix_fmt: "yuv420p".to_string(),
            color_range: Some("tv".to_string()),
            color_primaries: Some("bt709".to_string()),
            color_transfer: Some("bt709".to_string()),
            color_space: Some("bt709".to_string()),
            bits_per_raw_sample: None,
        }
    }

    fn test_state(project: Project) -> GuiState {
        GuiState {
            project,
            project_path: None,
            dirty: false,
            building: false,
            cancel: None,
            build_thread: None,
            event_rx: None,
            result_rx: None,
            status: "Ready".to_string(),
            log: Vec::new(),
            log_open: false,
            progress: 0.0,
            progress_label: String::new(),
            tool_error: None,
            selected_title: 0,
            media_infos: Vec::new(),
            media_errors: Vec::new(),
            validation_errors: Vec::new(),
            probe_worker: TitleProbeWorker::new(),
            probe_pending: Vec::new(),
            probe_seq: 0,
            encoder_probe: EncoderProbeWorker::stub(),
            encoder_support: None,
            global_error: None,
            validation_blockers: Vec::new(),
            preview_tab: PreviewTab::Main,
            preview_main: None,
            preview_scenes: None,
            preview_titles: None,
            preview_series: None,
            preview_special: None,
            preview_setup: None,
            series_preview_tab: SeriesPreviewTab::Main,
            series_preview_detail: false,
            series_preview_page: 0,
            special_preview_page: 0,
            pan_background: false,
            codename_modal_open: false,
            preview_stale: false,
            preview_auto_pending: false,
            preview_refresh_at: None,
            selected_scene: 0,
            pending_scene_import: false,
            subtitle_import_error: None,
            dragging_scene: None,
            scene_thumbs: None,
            inspector_tab: InspectorTab::default(),
            layout_editor: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            last_history_at: None,
            last_history_pointer_down: false,
            suppress_history_this_frame: false,
            recent_projects: Vec::new(),
            autosave_due: None,
            last_autosave: None,
            bitrate_estimate: None,
            bitrate_error: None,
            easter_egg_cursor: 0,
            easter_egg_quote: None,
            easter_egg_until: None,
            user_presets: Vec::new(),
            preset_save_modal: None,
            preset_selection: 0,
            split_modal: None,
            last_build: None,
            building_iso: false,
        }
    }

    #[test]
    fn build_blockers_can_build_and_start_build_share_validation_after_probe_results() {
        let dir = tempfile::tempdir().unwrap();
        let mut main = TitleConfig::new("Main Feature", "feature.mp4");
        main.chapters = vec![0.0, 20.0];
        let episode = TitleConfig::new("Episode 2", "ep2.mp4");
        let mut bonus = TitleConfig::new("Bonus Clip", "bonus.mp4");
        bonus.kind = ClipKind::SpecialFeature;
        let project = Project {
            name: "Parity Test".to_string(),
            output: dir.path().join("out"),
            menu: MenuConfig::default(),
            encoding: EncodingConfig::default(),
            disc_mode: DiscMode::Movie,
            series: None,
            special_features: true,
            setup_menu: crate::project::SetupMenuMode::Auto,
            titles: vec![main, episode, bonus],
        };
        let mut state = test_state(project);
        state.media_infos = vec![Some(media_info(12.0)), None, None];
        state.media_errors = vec![None, None, None];
        state.validation_errors = vec![None, None, None];
        state.probe_pending = vec![
            None,
            Some(ProbeToken {
                request_id: 7,
                video: PathBuf::from("ep2.mp4"),
            }),
            None,
        ];
        state.revalidate_all();

        let blockers = state.build_blockers();
        assert_eq!(blockers.len(), 3, "unexpected blockers: {blockers:?}");
        assert!(
            blockers[0].contains("Main Feature") && blockers[0].contains("chapter 2"),
            "expected main feature chapter error: {blockers:?}"
        );
        assert!(
            blockers[1].contains("Episode 2") && blockers[1].contains("still probing"),
            "expected pending episode probe blocker: {blockers:?}"
        );
        assert!(
            blockers[2].contains("Bonus Clip") && blockers[2].contains("not ready"),
            "expected special feature blocker: {blockers:?}"
        );
        assert!(!state.can_build());

        state.start_build(false);
        assert!(!state.building);
        assert_eq!(state.build_blockers(), blockers);
        assert_eq!(
            state.status,
            format!("Cannot build — {}", blockers[0]),
            "dock status must show the first concrete blocker"
        );
        assert!(!state.status.contains("Fix the validation errors"));
        assert!(state.log_open);
        for blocker in &blockers {
            assert!(
                state.log.iter().any(|line| line.contains(blocker)),
                "blocker {blocker:?} missing from log: {:?}",
                state.log
            );
        }
        assert_eq!(
            state.probe_pending[1]
                .as_ref()
                .map(|token| token.request_id),
            Some(7),
            "a blocked build click must not reset pending background probes"
        );

        let token = state.probe_pending[1].clone().unwrap();
        assert!(state.accept_probe_result(TitleProbeResult {
            title_index: 1,
            request_id: token.request_id,
            video: token.video,
            result: Ok(media_info(12.0)),
        }));
        state.revalidate_all();
        let after_probe = state.build_blockers();
        assert_eq!(
            after_probe.len(),
            2,
            "probe success should clear the episode blocker: {after_probe:?}"
        );
        assert!(
            after_probe
                .iter()
                .all(|blocker| !blocker.contains("Episode 2"))
        );
        assert_eq!(state.can_build(), after_probe.is_empty());
        assert_eq!(
            state.status,
            format!("Cannot build — {}", after_probe[0]),
            "dock status should refresh to the current first blocker after probe results"
        );
        state.start_build(false);
        assert_eq!(state.build_blockers(), after_probe);
        assert_eq!(state.status, format!("Cannot build — {}", after_probe[0]));
        assert!(!state.building);
    }
}
