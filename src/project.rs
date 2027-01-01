use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::pgs::{
    self, DEFAULT_SUBTITLE_FONT_SIZE, DEFAULT_SUBTITLE_MARGIN, DEFAULT_SUBTITLE_OUTLINE, PgsStyle,
    SubtitlePosition,
};
use crate::scenes::{MAX_CHAPTERS, MAX_SCENES, MIN_SCENE_GAP};
use crate::util::parse_fps;

pub const MAX_TITLES: usize = 9;
pub const MAX_SERIES_EPISODES: usize = 24;
pub const MAX_SPECIAL_FEATURES: usize = 12;
pub const MAX_AUDIO_TRACKS: usize = 8;
pub const MAX_SUBTITLE_TRACKS: usize = 8;

/// Personal library folders that must never be used directly as a build
/// output root (LaserLab writes BDMV/CERTIFICATE/ISO/cache entries there).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SharedOutputRoot {
    Home,
    Desktop,
    Downloads,
    Documents,
}

impl SharedOutputRoot {
    fn description(self) -> &'static str {
        match self {
            Self::Home => "the home folder",
            Self::Desktop => "the Desktop folder",
            Self::Downloads => "the Downloads folder",
            Self::Documents => "the Documents folder",
        }
    }
}

fn user_home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Some(profile) = std::env::var_os("USERPROFILE") {
            if !profile.is_empty() {
                return Some(PathBuf::from(profile));
            }
        }
        if let (Some(drive), Some(path)) =
            (std::env::var_os("HOMEDRIVE"), std::env::var_os("HOMEPATH"))
        {
            if !drive.is_empty() && !path.is_empty() {
                let mut home = std::ffi::OsString::from(drive);
                home.push(path);
                return Some(PathBuf::from(home));
            }
        }
    }
    std::env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
}

/// Canonicalize existing components and resolve symlinks in the longest
/// existing ancestor, so paths that do not exist yet compare consistently.
fn normalize_output_path(path: &Path) -> PathBuf {
    if let Ok(real) = std::fs::canonicalize(path) {
        return real;
    }
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    };
    let mut clean = PathBuf::new();
    for component in absolute.components() {
        use std::path::Component;
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                clean.pop();
            }
            other => clean.push(other.as_os_str()),
        }
    }
    let mut suffix: Vec<std::ffi::OsString> = Vec::new();
    let mut cursor = clean.as_path();
    loop {
        if let Ok(real) = std::fs::canonicalize(cursor) {
            let mut resolved = real;
            for part in suffix.iter().rev() {
                resolved.push(part);
            }
            return resolved;
        }
        match (cursor.parent(), cursor.file_name()) {
            (Some(parent), Some(name)) => {
                suffix.push(name.to_os_string());
                cursor = parent;
            }
            _ => break,
        }
    }
    clean
}

fn output_path_eq(a: &Path, b: &Path) -> bool {
    #[cfg(windows)]
    {
        a.to_string_lossy()
            .eq_ignore_ascii_case(&b.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        a == b
    }
}

pub(crate) fn shared_output_root_kind_in(output: &Path, home: &Path) -> Option<SharedOutputRoot> {
    let output = normalize_output_path(output);
    let home = normalize_output_path(home);
    if output_path_eq(&output, &home) {
        return Some(SharedOutputRoot::Home);
    }
    for (kind, folder) in [
        (SharedOutputRoot::Desktop, "Desktop"),
        (SharedOutputRoot::Downloads, "Downloads"),
        (SharedOutputRoot::Documents, "Documents"),
    ] {
        let candidate = normalize_output_path(&home.join(folder));
        if output_path_eq(&output, &candidate) {
            return Some(kind);
        }
    }
    None
}

fn project_output_folder_name(name: &str) -> String {
    let mut sanitized = String::new();
    for ch in name.trim().chars() {
        if ch.is_control() || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
            sanitized.push('_');
        } else {
            sanitized.push(ch);
        }
    }
    let trimmed = sanitized
        .trim()
        .trim_matches('.')
        .trim()
        .chars()
        .take(80)
        .collect::<String>();
    let trimmed = trimmed.trim().trim_matches('.').trim();
    if trimmed.is_empty() {
        "LaserLab Disc".to_string()
    } else {
        trimmed.to_string()
    }
}

fn validate_output_root(output: &Path, project_name: &str, home: Option<&Path>) -> Result<()> {
    let Some(home) = home else {
        return Ok(());
    };
    let Some(kind) = shared_output_root_kind_in(output, home) else {
        return Ok(());
    };
    let suggestion = output.join(project_output_folder_name(project_name));
    bail!(
        "output folder {} points directly to {}; choose a project-named subfolder such as {} instead of writing BDMV/ISO files into a shared folder",
        output.display(),
        kind.description(),
        suggestion.display()
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub enum OutputResolution {
    #[serde(rename = "1080p")]
    P1080,
    #[serde(rename = "720p")]
    P720,
}

impl Default for OutputResolution {
    fn default() -> Self {
        Self::P1080
    }
}

impl OutputResolution {
    pub fn width(self) -> u32 {
        match self {
            Self::P1080 => 1920,
            Self::P720 => 1280,
        }
    }
    pub fn height(self) -> u32 {
        match self {
            Self::P1080 => 1080,
            Self::P720 => 720,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::P1080 => "1080p",
            Self::P720 => "720p",
        }
    }
    pub fn is_720p(self) -> bool {
        matches!(self, Self::P720)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MenuTemplate {
    Classic,
    Minimal,
    Cinema,
    Noir,
    Ocean,
    Forest,
}

impl MenuTemplate {
    pub const ALL: [MenuTemplate; 6] = [
        MenuTemplate::Classic,
        MenuTemplate::Minimal,
        MenuTemplate::Cinema,
        MenuTemplate::Noir,
        MenuTemplate::Ocean,
        MenuTemplate::Forest,
    ];
}

impl Default for MenuTemplate {
    fn default() -> Self {
        Self::Classic
    }
}

impl MenuTemplate {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Minimal => "minimal",
            Self::Cinema => "cinema",
            Self::Noir => "noir",
            Self::Ocean => "ocean",
            Self::Forest => "forest",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DiscMode {
    #[default]
    Movie,
    Series,
}

impl DiscMode {
    pub fn is_movie(&self) -> bool {
        matches!(self, Self::Movie)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Movie => "movie",
            Self::Series => "series",
        }
    }
}

/// Whether a `[[titles]]` clip is a main feature/episode or a bonus clip
/// reachable from the Special Features menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ClipKind {
    #[default]
    Feature,
    SpecialFeature,
}

impl ClipKind {
    pub fn is_feature(&self) -> bool {
        matches!(self, Self::Feature)
    }

    pub fn is_special_feature(&self) -> bool {
        matches!(self, Self::SpecialFeature)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Feature => "feature",
            Self::SpecialFeature => "special_feature",
        }
    }
}

/// Disc-level Audio & Subtitles setup menu policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SetupMenuMode {
    /// Include the setup screen when any main feature/episode has more than
    /// one audio track or at least one subtitle track.
    #[default]
    Auto,
    /// Always include the setup screen.
    On,
    /// Never include the setup screen.
    Off,
}

impl SetupMenuMode {
    pub fn is_auto(&self) -> bool {
        matches!(self, Self::Auto)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::On => "on",
            Self::Off => "off",
        }
    }
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn scene_titles_are_empty(titles: &[String]) -> bool {
    titles.iter().all(|title| title.trim().is_empty())
}

fn default_bg_scale() -> f32 {
    1.0
}

fn is_default_bg_scale(value: &f32) -> bool {
    (*value - 1.0).abs() < f32::EPSILON
}

fn is_default_offset(value: &f32) -> bool {
    value.abs() < f32::EPSILON
}

fn default_episodes_per_page() -> usize {
    4
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct SeriesConfig {
    pub series_title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub season_number: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disc_number: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_discs: Option<u32>,
    #[serde(default = "default_episodes_per_page")]
    pub episodes_per_page: usize,
    #[serde(default)]
    pub episode_submenus: bool,
}

impl SeriesConfig {
    pub fn new(series_title: impl Into<String>) -> Self {
        Self {
            series_title: series_title.into(),
            season_number: None,
            disc_number: None,
            total_discs: None,
            episodes_per_page: 4,
            episode_submenus: false,
        }
    }

    pub fn season_disc_subtitle(&self) -> String {
        let mut parts = Vec::new();
        if let Some(season) = self.season_number {
            parts.push(format!("Season {season}"));
        }
        if let Some(disc) = self.disc_number {
            if let Some(total) = self.total_discs {
                parts.push(format!("Disc {disc} of {total}"));
            } else {
                parts.push(format!("Disc {disc}"));
            }
        }
        parts.join(" · ")
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Project {
    pub name: String,
    pub output: PathBuf,
    #[serde(default)]
    pub menu: MenuConfig,
    #[serde(default)]
    pub encoding: EncodingConfig,
    #[serde(default, skip_serializing_if = "DiscMode::is_movie")]
    pub disc_mode: DiscMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub series: Option<SeriesConfig>,
    /// Author a Special Features menu when bonus clips are marked with
    /// `kind = "special_feature"`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub special_features: bool,
    /// Interactive Audio & Subtitles setup screen policy.
    #[serde(default, skip_serializing_if = "SetupMenuMode::is_auto")]
    pub setup_menu: SetupMenuMode,
    #[serde(default)]
    pub titles: Vec<TitleConfig>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct TitleConfig {
    pub name: String,
    pub video: PathBuf,
    #[serde(default)]
    pub chapters: Vec<f64>,
    /// Optional scene titles aligned with `chapters` (index 0 is the fixed
    /// start marker and is ignored). Empty/blank entries display `Scene N`.
    #[serde(default, skip_serializing_if = "scene_titles_are_empty")]
    pub scene_titles: Vec<String>,
    /// Optional per-title override for the project-wide pop-up menu setting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub popup_menu: Option<bool>,
    #[serde(default)]
    pub audio: Vec<AudioTrackConfig>,
    #[serde(default)]
    pub subtitles: Vec<SubtitleTrackConfig>,
    #[serde(default)]
    pub menu_title: Option<String>,
    #[serde(default)]
    pub menu_subtitle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub episode_number: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub episode_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub synopsis: Option<String>,
    /// Main feature/episode (default) or Special Features bonus clip.
    #[serde(default, skip_serializing_if = "ClipKind::is_feature")]
    pub kind: ClipKind,
}

impl TitleConfig {
    pub fn new(name: impl Into<String>, video: impl Into<PathBuf>) -> Self {
        let name = name.into();
        Self {
            name: name.clone(),
            video: video.into(),
            chapters: vec![0.0],
            scene_titles: vec![String::new()],
            popup_menu: None,
            audio: Vec::new(),
            subtitles: Vec::new(),
            menu_title: Some(name),
            menu_subtitle: Some(String::new()),
            episode_number: None,
            episode_title: None,
            synopsis: None,
            kind: ClipKind::Feature,
        }
    }

    pub fn display_episode_number(&self, index: usize) -> u32 {
        self.episode_number.unwrap_or(index as u32 + 1)
    }

    pub fn display_episode_title(&self, index: usize) -> String {
        self.episode_title
            .clone()
            .filter(|title| !title.trim().is_empty())
            .unwrap_or_else(|| {
                if self.name.trim().is_empty() {
                    format!("Episode {}", index + 1)
                } else {
                    self.name.clone()
                }
            })
    }

    pub fn normalize_chapters(&mut self) -> Result<()> {
        for (i, chapter) in self.chapters.iter().enumerate() {
            if !chapter.is_finite() {
                bail!("chapter {} is not a finite number", i + 1);
            }
            if *chapter < 0.0 {
                bail!("chapter {} is negative ({chapter})", i + 1);
            }
        }
        self.sync_scene_titles();
        let mut pairs: Vec<(f64, String)> = self
            .chapters
            .iter()
            .copied()
            .zip(self.scene_titles.iter().cloned())
            .collect();
        if pairs.is_empty() {
            pairs.push((0.0, String::new()));
        }
        pairs.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut deduped: Vec<(f64, String)> = Vec::with_capacity(pairs.len());
        for (time, title) in pairs {
            if let Some(last) = deduped.last_mut()
                && (last.0 - time).abs() < 0.001
            {
                if last.1.trim().is_empty() && !title.trim().is_empty() {
                    last.1 = title;
                }
                continue;
            }
            deduped.push((time, title));
        }
        let first = deduped.first().map(|p| p.0).unwrap_or(0.0);
        if first.abs() <= 0.001 {
            deduped[0].0 = 0.0;
            deduped[0].1.clear();
        } else if first > 0.0 {
            deduped.insert(0, (0.0, String::new()));
        }
        self.chapters = deduped.iter().map(|(t, _)| *t).collect();
        self.scene_titles = deduped.into_iter().map(|(_, t)| t).collect();
        Ok(())
    }

    pub fn sync_scene_titles(&mut self) {
        if self.scene_titles.len() < self.chapters.len() {
            self.scene_titles.resize(self.chapters.len(), String::new());
        } else if self.scene_titles.len() > self.chapters.len() {
            self.scene_titles.truncate(self.chapters.len());
        }
        if self.chapters.is_empty() {
            self.scene_titles.resize(1, String::new());
        }
    }

    /// Effective title for a scene button; blank titles fall back to `Scene N`.
    pub fn scene_display_title(&self, scene_index: usize) -> String {
        self.scene_titles
            .get(scene_index + 1)
            .map(|title| title.trim())
            .filter(|title| !title.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("Scene {}", scene_index + 1))
    }

    /// Sort chapter/scene-title pairs together.
    pub fn sort_scenes(&mut self) {
        self.sync_scene_titles();
        let mut pairs: Vec<(f64, String)> = self
            .chapters
            .iter()
            .copied()
            .zip(self.scene_titles.iter().cloned())
            .collect();
        pairs.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        self.chapters = pairs.iter().map(|(t, _)| *t).collect();
        self.scene_titles = pairs.into_iter().map(|(_, title)| title).collect();
    }

    pub fn has_scenes(&self) -> bool {
        self.chapters.len() > 1
    }

    pub fn scene_chapters(&self) -> &[f64] {
        if self.chapters.len() > 1 {
            &self.chapters[1..]
        } else {
            &[]
        }
    }

    pub fn menu_heading(&self, project: &Project, _index: usize) -> String {
        if let Some(title) = &self.menu_title {
            if !title.is_empty() {
                return title.clone();
            }
        }
        // Special-feature bonus clips do not count as extra main titles, so a
        // single main feature still uses the project-level menu heading.
        if self.kind == ClipKind::Feature && project.feature_count() == 1 {
            if let Some(title) = &project.menu.title {
                if !title.is_empty() {
                    return title.clone();
                }
            }
        }
        self.name.clone()
    }

    pub fn menu_subtitle(&self, project: &Project, _index: usize) -> String {
        if let Some(subtitle) = &self.menu_subtitle {
            return subtitle.clone();
        }
        if self.kind == ClipKind::Feature && project.feature_count() == 1 {
            return project.menu.subtitle.clone().unwrap_or_default();
        }
        String::new()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AudioMode {
    #[default]
    Auto,
    Copy,
    Encode,
}

impl AudioMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Copy => "Copy (passthrough)",
            Self::Encode => "Convert",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AudioCodec {
    #[default]
    Auto,
    Ac3,
    /// Accepted for legacy copy/auto project files; E-AC-3 encoding is not
    /// supported because Blu-ray DD+ requires an embedded AC-3 core.
    Eac3,
    /// Accepted for legacy copy/auto project files; DTS encoding is not supported.
    Dts,
    Lpcm,
}

impl AudioCodec {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Ac3 => "AC-3",
            Self::Eac3 => "E-AC-3",
            Self::Dts => "DTS",
            Self::Lpcm => "LPCM",
        }
    }
}

/// Policy for coreless E-AC-3 sources (E-AC-3 without an embedded AC-3 core,
/// i.e. `core 0Kbps`). Only applied when the source is E-AC-3 and coreless;
/// compliant Blu-ray DD+ with a core always passes through untouched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, Default)]
pub enum Eac3CompatMode {
    /// Generate an AC-3 compatibility track first (Track 1, `0x81`) and keep
    /// the untouched E-AC-3 stream second (Track 2, `0x84`).
    #[default]
    #[serde(rename = "dual_ac3_fallback")]
    DualAc3Fallback,
    /// Pass through only the untouched coreless E-AC-3 stream. Strict players
    /// may output silence; the UI/build warns about this.
    #[serde(rename = "keep_eac3_only")]
    KeepEac3Only,
    /// Transcode the coreless E-AC-3 into a single AC-3 compatibility track.
    #[serde(rename = "transcode_ac3")]
    TranscodeAc3,
}

impl Eac3CompatMode {
    pub const ALL: [Self; 3] = [
        Self::DualAc3Fallback,
        Self::KeepEac3Only,
        Self::TranscodeAc3,
    ];

    pub fn is_default(&self) -> bool {
        matches!(self, Self::DualAc3Fallback)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::DualAc3Fallback => "dual_ac3_fallback",
            Self::KeepEac3Only => "keep_eac3_only",
            Self::TranscodeAc3 => "transcode_ac3",
        }
    }

    pub fn ui_label(self) -> &'static str {
        match self {
            Self::DualAc3Fallback => "Auto Fallback (AC-3 + E-AC-3)",
            Self::KeepEac3Only => "Keep E-AC-3 Only",
            Self::TranscodeAc3 => "AC-3 Only",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct AudioTrackConfig {
    #[serde(default)]
    pub source: usize,
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(default)]
    pub bitrate: Option<u64>,
    #[serde(default)]
    pub mode: AudioMode,
    #[serde(default)]
    pub codec: AudioCodec,
    /// Policy for coreless E-AC-3 sources. Defaults to `dual_ac3_fallback`
    /// and is omitted when saving so legacy project files keep their shape.
    #[serde(default, skip_serializing_if = "Eac3CompatMode::is_default")]
    pub coreless_eac3_policy: Eac3CompatMode,
}

impl AudioTrackConfig {
    pub fn new(source: usize, language: impl Into<String>, bitrate: Option<u64>) -> Self {
        Self {
            source,
            language: language.into(),
            bitrate,
            mode: AudioMode::Auto,
            codec: AudioCodec::Auto,
            coreless_eac3_policy: Eac3CompatMode::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct SubtitleTrackConfig {
    pub file: PathBuf,
    #[serde(default = "default_language")]
    pub language: String,
    /// Optional human-readable track label (for example an embedded source
    /// stream title such as "Forced" or "Full SDH").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// SRT authoring style overrides (ignored for imported `.sup` tracks).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_size: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<SubtitlePosition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outline: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub margin: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_color: Option<[u8; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outline_color: Option<[u8; 3]>,
}

impl SubtitleTrackConfig {
    pub fn new(file: impl Into<PathBuf>, language: impl Into<String>) -> Self {
        Self {
            file: file.into(),
            language: language.into(),
            label: None,
            font_size: None,
            position: None,
            outline: None,
            margin: None,
            text_color: None,
            outline_color: None,
        }
    }

    pub fn is_srt(&self) -> bool {
        self.file
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("srt"))
    }

    pub fn resolved_style(&self) -> PgsStyle {
        PgsStyle {
            font_size: self.font_size.unwrap_or(DEFAULT_SUBTITLE_FONT_SIZE),
            position: self.position.unwrap_or_default(),
            outline: self.outline.unwrap_or(DEFAULT_SUBTITLE_OUTLINE),
            margin: self.margin.unwrap_or(DEFAULT_SUBTITLE_MARGIN),
            text_color: self.text_color.unwrap_or([255, 255, 255]),
            outline_color: self.outline_color.unwrap_or([0, 0, 0]),
        }
    }

    pub fn reset_style(&mut self) {
        self.font_size = None;
        self.position = None;
        self.outline = None;
        self.margin = None;
        self.text_color = None;
        self.outline_color = None;
    }

    /// Validate the file kind, SRT syntax/style, and (for `.sup`) container readability.
    pub fn validate_with_duration(&self, duration: f64) -> Result<()> {
        if !self.file.is_file() {
            bail!("subtitle file {} does not exist", self.file.display());
        }
        if self.is_srt() {
            self.resolved_style().validate()?;
            let cues = pgs::parse_srt_file(&self.file)?;
            pgs::validate_cues(&cues, Some(duration))?;
            Ok(())
        } else {
            crate::media::validate_sup(&self.file)
        }
    }
}

fn default_language() -> String {
    "eng".to_string()
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
pub struct MenuLayoutOverrides {
    /// Optional main-menu button rectangles in 1080p logical pixels: `[x, y, w, h]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub play: Option<[u16; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scenes: Option<[u16; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub titles: Option<[u16; 4]>,
    /// Optional Scenes-menu Back button rectangle: `[x, y, w, h]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back: Option<[u16; 4]>,
}

impl MenuLayoutOverrides {
    pub fn is_empty(&self) -> bool {
        self.play.is_none() && self.scenes.is_none() && self.titles.is_none() && self.back.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct MenuConfig {
    pub background: Option<PathBuf>,
    pub music: Option<PathBuf>,
    pub title: Option<String>,
    pub subtitle: Option<String>,
    #[serde(default)]
    pub template: MenuTemplate,
    /// Optional accent RGB (0-255) for menu highlights and focused buttons.
    #[serde(default)]
    pub accent_color: Option<[u8; 3]>,
    /// Optional heading RGB override.
    #[serde(default)]
    pub heading_color: Option<[u8; 3]>,
    /// Extra background darkening, 0.0-0.75.
    #[serde(default)]
    pub background_dim: Option<f32>,
    /// Scale factor for menu headings, 0.75-1.35.
    #[serde(default)]
    pub heading_scale: Option<f32>,
    /// Optional button corner radius override in logical pixels (0-40).
    #[serde(default)]
    pub button_radius: Option<u8>,
    /// Optional custom button positions (1080p logical coordinates).
    #[serde(default)]
    pub layout: MenuLayoutOverrides,
    /// Background framing zoom (1.0 = cover fit, 0.5..=3.0).
    #[serde(
        default = "default_bg_scale",
        skip_serializing_if = "is_default_bg_scale"
    )]
    pub bg_scale: f32,
    /// Normalized horizontal background pan (-1.0..=1.0).
    #[serde(default, skip_serializing_if = "is_default_offset")]
    pub bg_offset_x: f32,
    /// Normalized vertical background pan (-1.0..=1.0).
    #[serde(default, skip_serializing_if = "is_default_offset")]
    pub bg_offset_y: f32,
    /// Author an in-movie HDMV pop-up menu (IG stream) on feature playlists.
    /// Off by default so existing validated discs remain unchanged. Individual
    /// titles can override this via `[[titles]] popup_menu = true|false`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub popup_menu: bool,
}

impl MenuConfig {
    pub fn validate_branding(&self) -> Result<()> {
        if let Some(dim) = self.background_dim {
            if !dim.is_finite() || !(0.0..=0.75).contains(&dim) {
                bail!("menu background_dim must be between 0.0 and 0.75");
            }
        }
        if let Some(scale) = self.heading_scale {
            if !scale.is_finite() || !(0.75..=1.35).contains(&scale) {
                bail!("menu heading_scale must be between 0.75 and 1.35");
            }
        }
        if let Some(radius) = self.button_radius {
            if radius > 40 {
                bail!("menu button_radius must be between 0 and 40");
            }
        }
        if !self.bg_scale.is_finite() || !(0.5..=3.0).contains(&self.bg_scale) {
            bail!("menu bg_scale must be between 0.5 and 3.0");
        }
        if !self.bg_offset_x.is_finite() || !(-1.0..=1.0).contains(&self.bg_offset_x) {
            bail!("menu bg_offset_x must be between -1.0 and 1.0");
        }
        if !self.bg_offset_y.is_finite() || !(-1.0..=1.0).contains(&self.bg_offset_y) {
            bail!("menu bg_offset_y must be between -1.0 and 1.0");
        }
        for (name, rect) in [
            ("play", self.layout.play),
            ("scenes", self.layout.scenes),
            ("titles", self.layout.titles),
            ("back", self.layout.back),
        ] {
            if let Some([x, y, w, h]) = rect {
                if w < 40 || h < 24 {
                    bail!(
                        "menu layout {name} button must be at least 40x24 logical pixels; got {w}x{h}"
                    );
                }
                if x as u32 + w as u32 > 1920 || y as u32 + h as u32 > 1080 {
                    bail!(
                        "menu layout {name} button [{x}, {y}, {w}, {h}] must stay inside the 1920x1080 frame"
                    );
                }
            }
        }
        Ok(())
    }
}

impl Default for MenuConfig {
    fn default() -> Self {
        Self {
            background: None,
            music: None,
            title: None,
            subtitle: None,
            template: MenuTemplate::Classic,
            accent_color: None,
            heading_color: None,
            background_dim: None,
            heading_scale: None,
            button_radius: None,
            layout: MenuLayoutOverrides::default(),
            bg_scale: 1.0,
            bg_offset_x: 0.0,
            bg_offset_y: 0.0,
            popup_menu: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DiscSize {
    #[default]
    Bd25,
    Bd50,
    Bd100,
    Custom,
}

impl DiscSize {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bd25 => "bd25",
            Self::Bd50 => "bd50",
            Self::Bd100 => "bd100",
            Self::Custom => "custom",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Bd25 => "BD-25 (25 GB)",
            Self::Bd50 => "BD-50 (50 GB)",
            Self::Bd100 => "BD-100 (100 GB)",
            Self::Custom => "Custom",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum VideoEncoderMode {
    /// Use the best available hardware encoder, falling back to x264.
    Auto,
    /// Software x264 (best compression efficiency and hardware-validated baseline).
    #[default]
    X264,
    /// NVIDIA NVENC (h264_nvenc).
    Nvenc,
    /// Intel Quick Sync Video (h264_qsv).
    Qsv,
    /// VA-API (h264_vaapi).
    Vaapi,
}

impl VideoEncoderMode {
    pub const ALL: [Self; 5] = [Self::Auto, Self::X264, Self::Nvenc, Self::Qsv, Self::Vaapi];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::X264 => "x264",
            Self::Nvenc => "nvenc",
            Self::Qsv => "qsv",
            Self::Vaapi => "vaapi",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto (GPU if available)",
            Self::X264 => "x264 (Software — Best Quality)",
            Self::Nvenc => "NVIDIA NVENC",
            Self::Qsv => "Intel QSV",
            Self::Vaapi => "VA-API",
        }
    }

    pub fn is_default(&self) -> bool {
        matches!(self, Self::X264)
    }
}

impl std::str::FromStr for VideoEncoderMode {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "x264" => Ok(Self::X264),
            "nvenc" => Ok(Self::Nvenc),
            "qsv" => Ok(Self::Qsv),
            "vaapi" | "va-api" => Ok(Self::Vaapi),
            other => Err(format!(
                "unknown video encoder {other:?}; choose auto, x264, nvenc, qsv, or vaapi"
            )),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct EncodingConfig {
    /// e.g. "24000/1001", "25/1", "30000/1001"
    pub fps: Option<String>,
    #[serde(default)]
    pub resolution: OutputResolution,
    /// Average/peak video bitrate in bits per second.
    pub video_bitrate: Option<u64>,
    pub audio_bitrate: Option<u64>,
    #[serde(default)]
    pub fast: bool,
    #[serde(default)]
    pub disc_size: DiscSize,
    /// Automatically choose a safe video bitrate for the selected disc size.
    #[serde(default = "default_smart_bitrate")]
    pub smart_bitrate: bool,
    /// Video H.264 encoder preference (`auto`, `x264`, `nvenc`, `qsv`, `vaapi`).
    #[serde(default, skip_serializing_if = "VideoEncoderMode::is_default")]
    pub encoder: VideoEncoderMode,
}

fn default_smart_bitrate() -> bool {
    true
}

impl Default for EncodingConfig {
    fn default() -> Self {
        Self {
            fps: None,
            resolution: OutputResolution::P1080,
            video_bitrate: None,
            audio_bitrate: None,
            fast: false,
            disc_size: DiscSize::Bd25,
            smart_bitrate: true,
            encoder: VideoEncoderMode::X264,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
struct EncodingConfigRaw {
    #[serde(default)]
    fps: Option<String>,
    #[serde(default)]
    resolution: OutputResolution,
    #[serde(default)]
    video_bitrate: Option<u64>,
    #[serde(default)]
    audio_bitrate: Option<u64>,
    #[serde(default)]
    fast: bool,
    #[serde(default)]
    disc_size: Option<DiscSize>,
    #[serde(default)]
    smart_bitrate: Option<bool>,
    #[serde(default)]
    encoder: VideoEncoderMode,
}

impl EncodingConfig {
    fn from_raw(raw: EncodingConfigRaw) -> Self {
        let disc_size = raw.disc_size.unwrap_or_default();
        let smart_bitrate = match raw.smart_bitrate {
            Some(value) => value,
            None => match raw.disc_size {
                Some(DiscSize::Custom) => false,
                Some(_) => true,
                // Legacy projects that explicitly set a bitrate without
                // mentioning a disc size keep their manual bitrate.
                None => raw.video_bitrate.is_none(),
            },
        };
        Self {
            fps: raw.fps,
            resolution: raw.resolution,
            video_bitrate: raw.video_bitrate,
            audio_bitrate: raw.audio_bitrate,
            fast: raw.fast,
            disc_size,
            smart_bitrate,
            encoder: raw.encoder,
        }
    }
}

#[derive(Deserialize)]
struct ProjectRaw {
    name: String,
    output: PathBuf,
    #[serde(default)]
    menu: MenuConfig,
    #[serde(default)]
    encoding: EncodingConfigRaw,
    #[serde(default)]
    disc_mode: DiscMode,
    #[serde(default)]
    series: Option<SeriesConfig>,
    #[serde(default)]
    special_features: bool,
    #[serde(default)]
    setup_menu: SetupMenuMode,
    #[serde(default)]
    titles: Vec<TitleConfig>,
    #[serde(default)]
    video: Option<PathBuf>,
    #[serde(default)]
    chapters: Vec<f64>,
}

impl Project {
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("could not read project {}", path.display()))?;
        let raw: ProjectRaw = toml::from_str(&text)
            .with_context(|| format!("could not parse project {}", path.display()))?;
        let mut project = Project {
            name: raw.name,
            output: raw.output,
            menu: raw.menu,
            encoding: EncodingConfig::from_raw(raw.encoding),
            disc_mode: raw.disc_mode,
            series: raw.series,
            special_features: raw.special_features,
            setup_menu: raw.setup_menu,
            titles: raw.titles,
        };
        if project.titles.is_empty() {
            let video = raw
                .video
                .context("old single-title project has no video path and no [[titles]]")?;
            let title_name = project
                .menu
                .title
                .clone()
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| project.name.clone());
            project.titles.push(TitleConfig {
                name: title_name,
                video,
                chapters: raw.chapters,
                scene_titles: Vec::new(),
                popup_menu: None,
                audio: Vec::new(),
                subtitles: Vec::new(),
                menu_title: project.menu.title.clone(),
                menu_subtitle: project.menu.subtitle.clone(),
                episode_number: None,
                episode_title: None,
                synopsis: None,
                kind: ClipKind::Feature,
            });
        }
        project.normalize(path.parent().unwrap_or_else(|| Path::new(".")))?;
        Ok(project)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .with_context(|| format!("could not create {}", parent.display()))?;
            }
        }
        let text = toml::to_string_pretty(self)?;
        std::fs::write(path, text)
            .with_context(|| format!("could not write project {}", path.display()))
    }

    /// Resolve relative media paths against `base` for standalone snapshots such
    /// as autosave recovery.
    pub fn absolutize_paths(&mut self, base: &Path) {
        fn nonempty(base: &Path, path: &Path) -> PathBuf {
            if path.as_os_str().is_empty() {
                PathBuf::new()
            } else {
                absolutize(base, path)
            }
        }
        self.output = nonempty(base, &self.output);
        if let Some(path) = &self.menu.background {
            self.menu.background = Some(nonempty(base, path));
        }
        if let Some(path) = &self.menu.music {
            self.menu.music = Some(nonempty(base, path));
        }
        for title in &mut self.titles {
            title.video = nonempty(base, &title.video);
            for subtitle in &mut title.subtitles {
                subtitle.file = nonempty(base, &subtitle.file);
            }
        }
    }

    fn normalize(&mut self, base: &Path) -> Result<()> {
        if self.titles.is_empty() {
            bail!("the project has no titles");
        }
        self.validate_disc_mode()?;
        self.output = absolutize(base, &self.output);
        if let Some(p) = &self.menu.background {
            self.menu.background = Some(absolutize(base, p));
        }
        if let Some(p) = &self.menu.music {
            self.menu.music = Some(absolutize(base, p));
        }
        if self.menu.title.is_none() {
            self.menu.title = Some(self.name.clone());
        }
        if self.menu.subtitle.is_none() {
            self.menu.subtitle = Some(String::new());
        }
        if let Some(fps) = &self.encoding.fps {
            parse_fps(fps).with_context(|| "invalid [encoding] fps")?;
        }
        for (i, title) in self.titles.iter_mut().enumerate() {
            if title.name.trim().is_empty() {
                title.name = format!("Title {}", i + 1);
            }
            title.video = absolutize(base, &title.video);
            for subtitle in &mut title.subtitles {
                subtitle.file = absolutize(base, &subtitle.file);
            }
            title.normalize_chapters()?;
            for audio in &mut title.audio {
                audio.language = normalize_lang(&audio.language)
                    .with_context(|| format!("title {:?} audio language", title.name))?;
            }
            for subtitle in &mut title.subtitles {
                subtitle.language = normalize_lang(&subtitle.language)
                    .with_context(|| format!("title {:?} subtitle language", title.name))?;
            }
        }
        Ok(())
    }

    pub fn feature_count(&self) -> usize {
        self.titles
            .iter()
            .filter(|title| title.kind == ClipKind::Feature)
            .count()
    }

    pub fn special_feature_count(&self) -> usize {
        self.titles
            .iter()
            .filter(|title| title.kind == ClipKind::SpecialFeature)
            .count()
    }

    /// Effective pop-up menu setting for a title (per-title override or the
    /// project-wide `[menu] popup_menu` default).
    pub fn popup_menu_for_title(&self, title_index: usize) -> bool {
        self.titles
            .get(title_index)
            .and_then(|title| title.popup_menu)
            .unwrap_or(self.menu.popup_menu)
    }

    pub fn validate_disc_mode(&self) -> Result<()> {
        let features = self.feature_count();
        let specials = self.special_feature_count();
        if features == 0 {
            bail!("the project needs at least one main feature/episode (kind = \"feature\")");
        }
        match self.disc_mode {
            DiscMode::Movie => {
                if features > MAX_TITLES {
                    bail!("movie mode supports at most {MAX_TITLES} main features; got {features}");
                }
            }
            DiscMode::Series => {
                if features > MAX_SERIES_EPISODES {
                    bail!(
                        "series mode supports at most {MAX_SERIES_EPISODES} episodes; got {features}"
                    );
                }
                let Some(series) = &self.series else {
                    bail!("series disc mode requires a [series] configuration block");
                };
                if series.series_title.trim().is_empty() {
                    bail!("[series] series_title must not be empty");
                }
                if !matches!(series.episodes_per_page, 4 | 6) {
                    bail!(
                        "[series] episodes_per_page must be 4 or 6; got {}",
                        series.episodes_per_page
                    );
                }
                if series.total_discs == Some(0) {
                    bail!("[series] total_discs must be at least 1");
                }
                if let (Some(disc), Some(total)) = (series.disc_number, series.total_discs) {
                    if disc == 0 {
                        bail!("[series] disc_number must be at least 1");
                    }
                    if disc > total {
                        bail!("[series] disc_number {disc} cannot exceed total_discs {total}");
                    }
                }
            }
        }
        if specials > MAX_SPECIAL_FEATURES {
            bail!(
                "at most {MAX_SPECIAL_FEATURES} special feature clips are supported; got {specials}"
            );
        }
        if specials > 0 && !self.special_features {
            bail!(
                "{specials} clip(s) are marked kind = \"special_feature\" but special_features is false; enable Special Features or change their clip type"
            );
        }
        Ok(())
    }

    pub fn validate_output_folder(&self) -> Result<()> {
        let home = user_home_dir();
        validate_output_root(&self.output, &self.name, home.as_deref())
    }

    pub(crate) fn output_guardrail_error(&self) -> Option<String> {
        self.validate_output_folder()
            .err()
            .map(|err| format!("{err:#}"))
    }

    pub(crate) fn suggested_output_subfolder(&self) -> Option<PathBuf> {
        let home = user_home_dir()?;
        shared_output_root_kind_in(&self.output, &home)?;
        Some(self.output.join(project_output_folder_name(&self.name)))
    }

    pub fn validate_for_build(&mut self, durations: &[f64]) -> Result<()> {
        if self.titles.is_empty() {
            bail!("the project has no titles");
        }
        if durations.len() != self.titles.len() {
            bail!("internal error: title duration count does not match project titles");
        }
        self.validate_disc_mode()?;
        self.validate_output_folder()?;
        if let Some(background) = &self.menu.background {
            if !background.is_file() {
                bail!(
                    "background picture does not exist: {}",
                    background.display()
                );
            }
        }
        if let Some(music) = &self.menu.music {
            if !music.is_file() {
                bail!("background music does not exist: {}", music.display());
            }
        }
        self.menu.validate_branding()?;
        self.validate_encoding()?;
        for (i, duration) in durations.iter().copied().enumerate() {
            self.validate_title_for_build(i, duration)?;
        }
        Ok(())
    }

    pub fn validate_title_for_build(&mut self, index: usize, duration: f64) -> Result<()> {
        let Some(title) = self.titles.get_mut(index) else {
            bail!("title index {index} is out of range");
        };
        title.normalize_chapters()?;
        let label = if title.name.is_empty() {
            format!("Title {}", index + 1)
        } else {
            title.name.clone()
        };
        if title.chapters.len() > MAX_CHAPTERS {
            bail!(
                "title {label:?} supports at most {MAX_SCENES} scenes ({MAX_CHAPTERS} chapter points); got {}",
                title.chapters.len()
            );
        }
        for pair in title.chapters.windows(2) {
            if pair[1] - pair[0] + 1e-9 < MIN_SCENE_GAP {
                bail!(
                    "title {label:?} has scene markers at {:.3}s and {:.3}s that are too close together (minimum {MIN_SCENE_GAP:.2}s apart)",
                    pair[0],
                    pair[1]
                );
            }
        }
        let end_limit = (duration - 0.05).max(0.0);
        for (i, chapter) in title.chapters.iter().enumerate().skip(1) {
            if *chapter >= end_limit {
                bail!(
                    "title {label:?} chapter {} at {chapter:.3}s is at or beyond the end of the title ({duration:.3}s)",
                    i + 1
                );
            }
        }
        if title.audio.len() > MAX_AUDIO_TRACKS {
            bail!(
                "title {label:?} has {} audio tracks; at most {MAX_AUDIO_TRACKS} are supported",
                title.audio.len()
            );
        }
        for (i, track) in title.audio.iter().enumerate() {
            normalize_lang(&track.language)
                .with_context(|| format!("title {label:?} audio track {} language", i + 1))?;
            if track.mode == AudioMode::Encode && track.codec == AudioCodec::Dts {
                bail!(
                    "title {label:?} audio track {}: DTS encoding is not supported; use Auto/Copy for DTS/DTS-HD passthrough or encode to AC-3/LPCM",
                    i + 1
                );
            }
            if track.mode == AudioMode::Encode && track.codec == AudioCodec::Eac3 {
                bail!(
                    "title {label:?} audio track {}: E-AC-3 encoding is not supported for Blu-ray; Dolby Digital Plus needs an embedded AC-3 core and FFmpeg only produces pure E-AC-3. Use AC-3 or LPCM (coreless E-AC-3 sources use coreless_eac3_policy in Auto/Copy)",
                    i + 1
                );
            }
            if track.mode == AudioMode::Copy
                && track.coreless_eac3_policy == Eac3CompatMode::TranscodeAc3
            {
                bail!(
                    "title {label:?} audio track {}: mode = \"copy\" cannot be combined with coreless_eac3_policy = \"transcode_ac3\"; use dual_ac3_fallback or keep_eac3_only with Copy, or use Auto/Convert for AC-3-only output",
                    i + 1
                );
            }
            if track.mode != crate::project::AudioMode::Copy {
                if let Some(bitrate) = track.bitrate {
                    let max = 640_000;
                    if !(32_000..=max).contains(&bitrate) {
                        bail!(
                            "title {label:?} audio track {} bitrate must be between 32,000 and {max} bit/s for this codec",
                            i + 1
                        );
                    }
                }
            }
        }
        if title.subtitles.len() > MAX_SUBTITLE_TRACKS {
            bail!(
                "title {label:?} has {} subtitle tracks; at most {MAX_SUBTITLE_TRACKS} are supported",
                title.subtitles.len()
            );
        }
        for (i, sub) in title.subtitles.iter().enumerate() {
            normalize_lang(&sub.language)
                .with_context(|| format!("title {label:?} subtitle track {} language", i + 1))?;
            sub.validate_with_duration(duration)
                .with_context(|| format!("title {label:?} subtitle track {}", i + 1))?;
        }
        Ok(())
    }

    pub fn validate_encoding(&self) -> Result<()> {
        if self.encoding.smart_bitrate && self.encoding.disc_size == DiscSize::Custom {
            bail!("smart_bitrate cannot be enabled when disc_size is \"custom\"");
        }
        if let Some(bitrate) = self.encoding.video_bitrate {
            if !(1..=40_000_000).contains(&bitrate) {
                bail!("video_bitrate must be between 1 and 40,000,000 bit/s");
            }
        }
        if let Some(bitrate) = self.encoding.audio_bitrate {
            if !(32_000..=640_000).contains(&bitrate) {
                bail!("audio_bitrate must be between 32,000 and 640,000 bit/s for AC-3");
            }
        }
        Ok(())
    }

    pub fn fps(&self) -> Result<(u32, u32)> {
        if let Some(fps) = &self.encoding.fps {
            parse_fps(fps)
        } else {
            // Default to 23.976, the most common film rate.
            Ok((24000, 1001))
        }
    }

    pub fn resolution(&self) -> OutputResolution {
        self.encoding.resolution
    }

    pub fn title_heading(&self, index: usize) -> String {
        self.titles
            .get(index)
            .map(|t| t.menu_heading(self, index))
            .unwrap_or_else(|| self.name.clone())
    }

    pub fn title_subtitle(&self, index: usize) -> String {
        self.titles
            .get(index)
            .map(|t| t.menu_subtitle(self, index))
            .unwrap_or_default()
    }
}

pub fn normalize_lang(lang: &str) -> Result<String> {
    let trimmed = lang.trim().to_ascii_lowercase();
    if trimmed.len() != 3 || !trimmed.bytes().all(|b| b.is_ascii_alphabetic()) {
        bail!("language {lang:?} must be a three-letter code such as \"eng\"");
    }
    Ok(trimmed)
}

pub fn language_bytes(lang: &str) -> [u8; 3] {
    let normalized = normalize_lang(lang).unwrap_or_else(|_| "und".to_string());
    let bytes = normalized.as_bytes();
    [bytes[0], bytes[1], bytes[2]]
}

fn absolutize(base: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

pub fn write_demo_project(dir: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let project = Project {
        name: "My Blu-ray".to_string(),
        output: PathBuf::from("out"),
        menu: MenuConfig {
            background: Some(PathBuf::from("background.png")),
            music: Some(PathBuf::from("music.ac3")),
            title: Some("My Blu-ray".to_string()),
            subtitle: Some("A personal disc".to_string()),
            template: MenuTemplate::Classic,
            accent_color: None,
            heading_color: None,
            background_dim: None,
            heading_scale: None,
            button_radius: None,
            layout: MenuLayoutOverrides::default(),
            bg_scale: 1.0,
            bg_offset_x: 0.0,
            bg_offset_y: 0.0,
            popup_menu: false,
        },
        encoding: EncodingConfig {
            fps: Some("24000/1001".to_string()),
            resolution: OutputResolution::P1080,
            video_bitrate: Some(20_000_000),
            audio_bitrate: Some(192_000),
            fast: false,
            disc_size: DiscSize::Bd25,
            smart_bitrate: false,
            encoder: VideoEncoderMode::X264,
        },
        disc_mode: DiscMode::Movie,
        series: None,
        special_features: false,
        setup_menu: SetupMenuMode::Auto,
        titles: vec![TitleConfig {
            name: "My Blu-ray".to_string(),
            video: PathBuf::from("feature.mp4"),
            chapters: vec![0.0, 2.0, 5.0, 9.0],
            scene_titles: Vec::new(),
            popup_menu: None,
            audio: vec![AudioTrackConfig::new(0, "eng", Some(192_000))],
            subtitles: Vec::new(),
            menu_title: Some("My Blu-ray".to_string()),
            menu_subtitle: Some("A personal disc".to_string()),
            episode_number: None,
            episode_title: None,
            synopsis: None,
            kind: ClipKind::Feature,
        }],
    };
    let path = dir.join("project.toml");
    project.save(&path)?;
    Ok(path)
}

/// Write the Pop-Up Menu hardware diagnostic preset project. Use with the
/// `init --popup-diagnostic` flow, which generates a two-audio-track demo
/// movie and two SRT subtitle tracks next to this file.
pub fn write_popup_diagnostic_project(dir: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let project = Project {
        name: "LaserLab Pop-Up Menu Diagnostic".to_string(),
        output: PathBuf::from("out-popup-diagnostic"),
        menu: MenuConfig {
            background: Some(PathBuf::from("background.png")),
            music: Some(PathBuf::from("music.ac3")),
            title: Some("Pop-Up Menu Diagnostic".to_string()),
            subtitle: Some("Resume · Next Chapter · Audio · Subtitles · Main Menu".to_string()),
            template: MenuTemplate::Classic,
            accent_color: None,
            heading_color: None,
            background_dim: None,
            heading_scale: None,
            button_radius: None,
            layout: MenuLayoutOverrides::default(),
            bg_scale: 1.0,
            bg_offset_x: 0.0,
            bg_offset_y: 0.0,
            popup_menu: true,
        },
        encoding: EncodingConfig {
            fps: Some("24000/1001".to_string()),
            resolution: OutputResolution::P720,
            video_bitrate: Some(4_000_000),
            audio_bitrate: Some(192_000),
            fast: true,
            disc_size: DiscSize::Bd25,
            smart_bitrate: false,
            encoder: VideoEncoderMode::X264,
        },
        disc_mode: DiscMode::Movie,
        series: None,
        special_features: false,
        setup_menu: SetupMenuMode::On,
        titles: vec![TitleConfig {
            name: "Pop-Up Menu Diagnostic".to_string(),
            video: PathBuf::from("feature.mp4"),
            chapters: vec![0.0, 2.0, 5.0, 9.0],
            scene_titles: vec![
                String::new(),
                "Opening".to_string(),
                "Middle".to_string(),
                "Finale".to_string(),
            ],
            popup_menu: None,
            audio: vec![
                AudioTrackConfig::new(0, "eng", Some(192_000)),
                AudioTrackConfig::new(1, "spa", Some(192_000)),
            ],
            subtitles: vec![
                SubtitleTrackConfig::new("subs-en.srt", "eng"),
                SubtitleTrackConfig::new("subs-es.srt", "spa"),
            ],
            menu_title: Some("Pop-Up Menu Diagnostic".to_string()),
            menu_subtitle: Some(
                "Test POP-UP MENU, Resume, Next Chapter, Audio, Subtitles, Main Menu".to_string(),
            ),
            episode_number: None,
            episode_title: None,
            synopsis: None,
            kind: ClipKind::Feature,
        }],
    };
    let path = dir.join("project.toml");
    project.save(&path)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(chapters: Vec<f64>) -> Project {
        let mut title = TitleConfig::new("test", "feature.mp4");
        title.chapters = chapters;
        Project {
            name: "test".to_string(),
            output: PathBuf::from("out"),
            disc_mode: DiscMode::Movie,
            series: None,
            special_features: false,
            setup_menu: SetupMenuMode::Auto,
            titles: vec![title],
            menu: MenuConfig::default(),
            encoding: EncodingConfig::default(),
        }
    }

    #[test]
    fn chapters_are_sorted_and_deduplicated() {
        let mut p = project(vec![5.0, 2.0, 2.0, 9.0]);
        p.titles[0].normalize_chapters().unwrap();
        assert_eq!(p.titles[0].chapters, vec![0.0, 2.0, 5.0, 9.0]);
    }

    #[test]
    fn chapters_must_be_finite_and_not_beyond_the_title() {
        let mut p = project(vec![0.0, 20.0]);
        assert!(p.validate_for_build(&[12.0]).is_err());
        let mut p = project(vec![0.0, f64::NAN]);
        assert!(p.titles[0].normalize_chapters().is_err());
        let mut p = project(vec![0.0, -1.0]);
        assert!(p.titles[0].normalize_chapters().is_err());
    }

    #[test]
    fn bitrates_are_validated() {
        let mut p = project(vec![0.0]);
        p.encoding.video_bitrate = Some(100_000_000);
        assert!(p.validate_for_build(&[12.0]).is_err());
        let mut p = project(vec![0.0]);
        p.titles[0]
            .audio
            .push(AudioTrackConfig::new(0, "eng", Some(1)));
        assert!(p.validate_for_build(&[12.0]).is_err());
    }

    #[test]
    fn dts_encode_is_rejected_but_copy_config_still_loads() {
        let mut p = project(vec![0.0]);
        let mut track = AudioTrackConfig::new(0, "eng", None);
        track.mode = AudioMode::Encode;
        track.codec = AudioCodec::Dts;
        p.titles[0].audio.push(track);
        let err = p.validate_for_build(&[12.0]).unwrap_err();
        assert!(format!("{err:#}").contains("DTS encoding is not supported"));

        let mut copy = project(vec![0.0]);
        let mut track = AudioTrackConfig::new(0, "eng", None);
        track.mode = AudioMode::Copy;
        track.codec = AudioCodec::Dts;
        copy.titles[0].audio.push(track);
        copy.validate_for_build(&[12.0]).unwrap();
    }

    #[test]
    fn eac3_encode_is_rejected_but_copy_config_still_loads() {
        let mut p = project(vec![0.0]);
        let mut track = AudioTrackConfig::new(0, "eng", None);
        track.mode = AudioMode::Encode;
        track.codec = AudioCodec::Eac3;
        p.titles[0].audio.push(track);
        let err = p.validate_for_build(&[12.0]).unwrap_err();
        let text = format!("{err:#}");
        assert!(text.contains("E-AC-3 encoding is not supported"), "{text}");
        assert!(text.contains("AC-3 core"), "{text}");

        let mut copy = project(vec![0.0]);
        let mut track = AudioTrackConfig::new(0, "eng", None);
        track.mode = AudioMode::Copy;
        track.codec = AudioCodec::Eac3;
        copy.titles[0].audio.push(track);
        copy.validate_for_build(&[12.0]).unwrap();
    }

    #[test]
    fn coreless_eac3_policy_defaults_and_serializes_with_approved_names() {
        let default = Eac3CompatMode::default();
        assert_eq!(default, Eac3CompatMode::DualAc3Fallback);
        assert_eq!(
            serde_json::to_string(&default).unwrap(),
            "\"dual_ac3_fallback\""
        );
        assert_eq!(
            serde_json::to_string(&Eac3CompatMode::KeepEac3Only).unwrap(),
            "\"keep_eac3_only\""
        );
        assert_eq!(
            serde_json::to_string(&Eac3CompatMode::TranscodeAc3).unwrap(),
            "\"transcode_ac3\""
        );
        assert_eq!(
            serde_json::from_str::<Eac3CompatMode>("\"dual_ac3_fallback\"").unwrap(),
            Eac3CompatMode::DualAc3Fallback
        );
        assert_eq!(
            serde_json::from_str::<Eac3CompatMode>("\"keep_eac3_only\"").unwrap(),
            Eac3CompatMode::KeepEac3Only
        );
        assert_eq!(
            serde_json::from_str::<Eac3CompatMode>("\"transcode_ac3\"").unwrap(),
            Eac3CompatMode::TranscodeAc3
        );

        // Legacy projects without the key load with the default policy, and
        // the default is omitted when serializing.
        let mut track = AudioTrackConfig::new(0, "eng", None);
        let value = serde_json::to_value(&track).unwrap();
        assert!(value.get("coreless_eac3_policy").is_none());
        track.coreless_eac3_policy = Eac3CompatMode::KeepEac3Only;
        let value = serde_json::to_value(&track).unwrap();
        assert_eq!(value["coreless_eac3_policy"], "keep_eac3_only");

        let legacy: AudioTrackConfig =
            toml::from_str("source = 0\nlanguage = \"eng\"\nmode = \"auto\"\n").unwrap();
        assert_eq!(legacy.coreless_eac3_policy, Eac3CompatMode::DualAc3Fallback);
        let configured: AudioTrackConfig = toml::from_str(
            "source = 0\nlanguage = \"eng\"\ncoreless_eac3_policy = \"transcode_ac3\"\n",
        )
        .unwrap();
        assert_eq!(
            configured.coreless_eac3_policy,
            Eac3CompatMode::TranscodeAc3
        );
    }

    #[test]
    fn copy_mode_rejects_transcode_ac3_policy_but_allows_other_policies() {
        for policy in [
            Eac3CompatMode::DualAc3Fallback,
            Eac3CompatMode::KeepEac3Only,
        ] {
            let mut p = project(vec![0.0]);
            let mut track = AudioTrackConfig::new(0, "eng", None);
            track.mode = AudioMode::Copy;
            track.coreless_eac3_policy = policy;
            p.titles[0].audio.push(track);
            p.validate_for_build(&[12.0]).unwrap();
        }

        let mut p = project(vec![0.0]);
        let mut track = AudioTrackConfig::new(0, "eng", None);
        track.mode = AudioMode::Copy;
        track.coreless_eac3_policy = Eac3CompatMode::TranscodeAc3;
        p.titles[0].audio.push(track);
        let err = p.validate_for_build(&[12.0]).unwrap_err();
        let text = format!("{err:#}");
        assert!(
            text.contains("coreless_eac3_policy = \"transcode_ac3\""),
            "{text}"
        );
        assert!(text.contains("mode = \"copy\""), "{text}");
    }

    #[test]
    fn legacy_single_title_project_loads() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("project.toml");
        std::fs::write(
            &path,
            r#"
name = "Legacy"
video = "movie.mp4"
output = "out"
chapters = [0.0, 3.0]
[menu]
template = "classic"
[encoding]
fps = "24000/1001"
"#,
        )
        .unwrap();
        let p = Project::load(&path).unwrap();
        assert_eq!(p.titles.len(), 1);
        assert_eq!(p.titles[0].video, dir.path().join("movie.mp4"));
        assert_eq!(p.titles[0].chapters, vec![0.0, 3.0]);
        assert_eq!(p.disc_mode, DiscMode::Movie);
        assert!(p.series.is_none());
        assert_eq!(p.titles[0].episode_number, None);
        assert_eq!(p.titles[0].episode_title, None);
        assert_eq!(p.titles[0].synopsis, None);
    }

    #[test]
    fn series_project_round_trips_episode_metadata_and_options() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("project.toml");
        std::fs::write(
            &path,
            r#"
name = "Series"
output = "out"
disc_mode = "series"

[series]
series_title = "My Show"
season_number = 2
disc_number = 1
total_discs = 3
episodes_per_page = 6
episode_submenus = true

[encoding]
fps = "24000/1001"

[[titles]]
name = "Episode One"
video = "ep1.mkv"
chapters = [0.0, 5.0]
episode_number = 1
episode_title = "Pilot"
synopsis = "It begins."

[[titles]]
name = "Episode Two"
video = "ep2.mkv"
episode_number = 7
"#,
        )
        .unwrap();
        let p = Project::load(&path).unwrap();
        assert_eq!(p.disc_mode, DiscMode::Series);
        let series = p.series.as_ref().unwrap();
        assert_eq!(series.series_title, "My Show");
        assert_eq!(series.season_number, Some(2));
        assert_eq!(series.disc_number, Some(1));
        assert_eq!(series.total_discs, Some(3));
        assert_eq!(series.episodes_per_page, 6);
        assert!(series.episode_submenus);
        assert_eq!(series.season_disc_subtitle(), "Season 2 · Disc 1 of 3");
        assert_eq!(p.titles[0].episode_number, Some(1));
        assert_eq!(p.titles[0].episode_title.as_deref(), Some("Pilot"));
        assert_eq!(p.titles[0].synopsis.as_deref(), Some("It begins."));
        assert_eq!(p.titles[0].video, dir.path().join("ep1.mkv"));
        assert_eq!(p.titles[1].display_episode_number(1), 7);
        assert_eq!(p.titles[1].display_episode_title(1), "Episode Two");
        p.validate_disc_mode().unwrap();

        p.save(&path).unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("disc_mode = \"series\""));
        assert!(saved.contains("series_title = \"My Show\""));
        assert!(saved.contains("episodes_per_page = 6"));
        assert!(saved.contains("episode_submenus = true"));
        assert!(saved.contains("episode_number = 7"));
        assert!(saved.contains("episode_title = \"Pilot\""));
        assert!(saved.contains("synopsis = \"It begins.\""));
        let reloaded = Project::load(&path).unwrap();
        assert_eq!(reloaded, p);
    }

    #[test]
    fn series_mode_validates_configuration_and_episode_limits() {
        let mut p = project(vec![0.0]);
        p.disc_mode = DiscMode::Series;
        // Series mode requires a [series] block.
        assert!(p.validate_disc_mode().is_err());
        p.series = Some(SeriesConfig::new("Show"));
        p.validate_disc_mode().unwrap();

        for i in 1..MAX_SERIES_EPISODES {
            p.titles.push(TitleConfig::new(
                format!("Episode {}", i + 1),
                format!("ep{i}.mp4"),
            ));
        }
        assert_eq!(p.titles.len(), 24);
        p.validate_disc_mode().unwrap();
        let durations = vec![12.0; p.titles.len()];
        p.validate_for_build(&durations).unwrap();

        p.titles.push(TitleConfig::new("Episode 25", "ep25.mp4"));
        assert!(p.validate_disc_mode().is_err());
        assert!(p.validate_for_build(&vec![12.0; p.titles.len()]).is_err());
        p.titles.pop();

        p.series.as_mut().unwrap().episodes_per_page = 5;
        assert!(p.validate_disc_mode().is_err());
        p.series.as_mut().unwrap().episodes_per_page = 4;
        p.series.as_mut().unwrap().disc_number = Some(2);
        p.series.as_mut().unwrap().total_discs = Some(3);
        p.validate_disc_mode().unwrap();
        assert_eq!(
            p.series.as_ref().unwrap().season_disc_subtitle(),
            "Disc 2 of 3"
        );
        p.series.as_mut().unwrap().disc_number = Some(4);
        assert!(p.validate_disc_mode().is_err());
        p.series.as_mut().unwrap().disc_number = Some(1);
        p.series.as_mut().unwrap().total_discs = Some(0);
        assert!(p.validate_disc_mode().is_err());
        p.series.as_mut().unwrap().total_discs = None;
        p.series.as_mut().unwrap().disc_number = None;
        p.series.as_mut().unwrap().series_title = "   ".to_string();
        assert!(p.validate_disc_mode().is_err());
        p.series = None;
        assert!(p.validate_for_build(&durations).is_err());

        // Movie mode still allows at most nine titles.
        let mut movie = project(vec![0.0]);
        for i in 1..MAX_TITLES {
            movie.titles.push(TitleConfig::new(
                format!("Title {}", i + 1),
                format!("t{i}.mp4"),
            ));
        }
        assert_eq!(movie.titles.len(), MAX_TITLES);
        movie.validate_disc_mode().unwrap();
        movie
            .validate_for_build(&vec![12.0; movie.titles.len()])
            .unwrap();
        movie.titles.push(TitleConfig::new("Too many", "t10.mp4"));
        assert!(movie.validate_disc_mode().is_err());
        assert!(
            movie
                .validate_for_build(&vec![12.0; movie.titles.len()])
                .is_err()
        );
    }

    #[test]
    fn series_subtitle_omits_missing_season_or_disc() {
        let mut series = SeriesConfig::new("Show");
        assert_eq!(series.season_disc_subtitle(), "");
        series.season_number = Some(3);
        assert_eq!(series.season_disc_subtitle(), "Season 3");
        series.season_number = None;
        series.disc_number = Some(2);
        assert_eq!(series.season_disc_subtitle(), "Disc 2");
        series.season_number = Some(1);
        assert_eq!(series.season_disc_subtitle(), "Season 1 · Disc 2");
    }

    #[test]
    fn multi_title_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = project(vec![0.0]);
        p.titles.push(TitleConfig::new("Extra", "extra.mp4"));
        p.encoding.resolution = OutputResolution::P720;
        p.menu.template = MenuTemplate::Cinema;
        let path = dir.path().join("project.toml");
        p.save(&path).unwrap();
        let loaded = Project::load(&path).unwrap();
        assert_eq!(loaded.titles.len(), 2);
        assert_eq!(loaded.titles[1].name, "Extra");
        assert_eq!(loaded.encoding.resolution, OutputResolution::P720);
        assert_eq!(loaded.menu.template, MenuTemplate::Cinema);
        // Movie projects keep the pre-0.2.0 file shape: new keys are omitted.
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("disc_mode"));
        assert!(!text.contains("[series]"));
        assert!(!text.contains("episode_number"));
        assert!(!text.contains("episode_title"));
        assert!(!text.contains("synopsis"));
        assert!(!text.contains("special_features"));
        assert!(!text.contains("setup_menu"));
        assert!(!text.contains("bg_scale"));
        assert!(!text.contains("kind ="));
    }

    #[test]
    fn single_main_feature_with_specials_uses_project_menu_text() {
        let mut p = project(vec![0.0]);
        p.menu.title = Some("Feature Presentation".to_string());
        p.menu.subtitle = Some("With special features".to_string());
        p.titles[0].menu_title = None;
        p.titles[0].menu_subtitle = None;
        let mut bonus = TitleConfig::new("Bloopers", "bonus.mp4");
        bonus.kind = ClipKind::SpecialFeature;
        bonus.menu_title = None;
        bonus.menu_subtitle = None;
        p.titles.push(bonus);
        p.special_features = true;
        assert_eq!(p.feature_count(), 1);
        assert_eq!(p.title_heading(0), "Feature Presentation");
        assert_eq!(p.title_subtitle(0), "With special features");
        assert_eq!(p.title_heading(1), "Bloopers");
        assert_eq!(p.title_subtitle(1), "");
    }

    #[test]
    fn v04_background_framing_defaults_validate_and_round_trip() {
        let mut p = project(vec![0.0]);
        assert_eq!(p.menu.bg_scale, 1.0);
        assert_eq!(p.menu.bg_offset_x, 0.0);
        assert_eq!(p.menu.bg_offset_y, 0.0);
        p.menu.bg_scale = 1.75;
        p.menu.bg_offset_x = -0.5;
        p.menu.bg_offset_y = 0.25;
        p.menu.validate_branding().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("project.toml");
        p.save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("bg_scale = 1.75"));
        assert!(text.contains("bg_offset_x = -0.5"));
        let loaded = Project::load(&path).unwrap();
        assert_eq!(loaded.menu.bg_scale, 1.75);
        assert_eq!(loaded.menu.bg_offset_x, -0.5);
        assert_eq!(loaded.menu.bg_offset_y, 0.25);

        for (scale, ox, oy) in [
            (0.49, 0.0, 0.0),
            (3.01, 0.0, 0.0),
            (f32::NAN, 0.0, 0.0),
            (1.0, 1.01, 0.0),
            (1.0, 0.0, -1.01),
            (1.0, f32::NAN, 0.0),
        ] {
            p.menu.bg_scale = scale;
            p.menu.bg_offset_x = ox;
            p.menu.bg_offset_y = oy;
            assert!(p.menu.validate_branding().is_err(), "{scale} {ox} {oy}");
        }
    }

    #[test]
    fn v04_special_features_setup_and_clip_kinds_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = project(vec![0.0]);
        let mut bonus = TitleConfig::new("Bloopers", "bloopers.mp4");
        bonus.kind = ClipKind::SpecialFeature;
        p.titles.push(bonus);
        assert_eq!(p.feature_count(), 1);
        assert_eq!(p.special_feature_count(), 1);
        // Marking clips as special features requires the disc toggle.
        assert!(p.validate_disc_mode().is_err());
        p.special_features = true;
        p.setup_menu = SetupMenuMode::On;
        p.validate_disc_mode().unwrap();
        let path = dir.path().join("project.toml");
        p.save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("special_features = true"));
        assert!(text.contains("setup_menu = \"on\""));
        assert!(text.contains("kind = \"special_feature\""));
        let loaded = Project::load(&path).unwrap();
        assert!(loaded.special_features);
        assert_eq!(loaded.setup_menu, SetupMenuMode::On);
        assert_eq!(loaded.titles[1].kind, ClipKind::SpecialFeature);
        assert_eq!(loaded.titles[0].kind, ClipKind::Feature);
        assert_eq!(loaded.feature_count(), 1);
        assert_eq!(loaded.special_feature_count(), 1);

        // Defaults for a fresh legacy-shaped project.
        let legacy = project(vec![0.0]);
        assert!(!legacy.special_features);
        assert_eq!(legacy.setup_menu, SetupMenuMode::Auto);
        assert_eq!(legacy.titles[0].kind, ClipKind::Feature);

        // More than MAX_SPECIAL_FEATURES bonus clips is rejected.
        let mut many = project(vec![0.0]);
        many.special_features = true;
        for i in 0..=MAX_SPECIAL_FEATURES {
            let mut clip = TitleConfig::new(format!("Bonus {i}"), format!("bonus{i}.mp4"));
            clip.kind = ClipKind::SpecialFeature;
            many.titles.push(clip);
        }
        assert!(many.validate_disc_mode().is_err());
        // Removing the only main feature is rejected even with bonus clips.
        let mut no_feature = p.clone();
        no_feature.titles[0].kind = ClipKind::SpecialFeature;
        assert!(no_feature.validate_disc_mode().is_err());
    }

    fn load_encoding_snippet(encoding_body: &str) -> EncodingConfig {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("project.toml");
        std::fs::write(
            &path,
            format!(
                "name = \"Encoding Test\"\noutput = \"out\"\n[[titles]]\nname = \"Main\"\nvideo = \"movie.mp4\"\n[encoding]\n{encoding_body}\n"
            ),
        )
        .unwrap();
        Project::load(&path).unwrap().encoding
    }

    #[test]
    fn disc_size_and_smart_bitrate_defaults_and_legacy_rules() {
        let default = load_encoding_snippet("fps = \"24000/1001\"");
        assert_eq!(default.disc_size, DiscSize::Bd25);
        assert!(default.smart_bitrate);

        // Legacy projects with an explicit bitrate stay manual.
        let legacy_manual = load_encoding_snippet("fps = \"24000/1001\"\nvideo_bitrate = 20000000");
        assert_eq!(legacy_manual.disc_size, DiscSize::Bd25);
        assert!(!legacy_manual.smart_bitrate);
        assert_eq!(legacy_manual.video_bitrate, Some(20_000_000));

        let explicit_disc = load_encoding_snippet("disc_size = \"bd50\"");
        assert_eq!(explicit_disc.disc_size, DiscSize::Bd50);
        assert!(explicit_disc.smart_bitrate);

        let explicit_manual = load_encoding_snippet("disc_size = \"bd100\"\nsmart_bitrate = false");
        assert_eq!(explicit_manual.disc_size, DiscSize::Bd100);
        assert!(!explicit_manual.smart_bitrate);

        let custom = load_encoding_snippet("disc_size = \"custom\"\nvideo_bitrate = 25000000");
        assert_eq!(custom.disc_size, DiscSize::Custom);
        assert!(!custom.smart_bitrate);

        let mut invalid_custom = custom.clone();
        invalid_custom.smart_bitrate = true;
        let mut p = project(vec![0.0]);
        p.encoding = invalid_custom;
        assert!(p.validate_for_build(&[12.0]).is_err());
    }

    #[test]
    fn disc_size_and_smart_bitrate_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = project(vec![0.0]);
        p.encoding.disc_size = DiscSize::Bd50;
        p.encoding.smart_bitrate = true;
        p.encoding.video_bitrate = Some(24_000_000);
        let path = dir.path().join("project.toml");
        p.save(&path).unwrap();
        let loaded = Project::load(&path).unwrap();
        assert_eq!(loaded.encoding.disc_size, DiscSize::Bd50);
        assert!(loaded.encoding.smart_bitrate);
        assert_eq!(loaded.encoding.video_bitrate, Some(24_000_000));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("disc_size = \"bd50\""));
        assert!(text.contains("smart_bitrate = true"));
    }

    #[test]
    fn menu_branding_round_trips_and_validates() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = project(vec![0.0, 2.0]);
        p.menu.template = MenuTemplate::Ocean;
        p.menu.accent_color = Some([12, 34, 56]);
        p.menu.heading_color = Some([200, 210, 220]);
        p.menu.background_dim = Some(0.35);
        p.menu.heading_scale = Some(1.2);
        p.menu.button_radius = Some(24);
        p.menu.layout.play = Some([100, 200, 500, 90]);
        p.menu.layout.back = Some([810, 960, 300, 64]);
        p.menu.validate_branding().unwrap();
        let path = dir.path().join("project.toml");
        p.save(&path).unwrap();
        let loaded = Project::load(&path).unwrap();
        assert_eq!(loaded.menu.template, MenuTemplate::Ocean);
        assert_eq!(loaded.menu.accent_color, Some([12, 34, 56]));
        assert_eq!(loaded.menu.heading_color, Some([200, 210, 220]));
        assert_eq!(loaded.menu.background_dim, Some(0.35));
        assert_eq!(loaded.menu.heading_scale, Some(1.2));
        assert_eq!(loaded.menu.button_radius, Some(24));
        assert_eq!(loaded.menu.layout.play, Some([100, 200, 500, 90]));
        assert_eq!(loaded.menu.layout.back, Some([810, 960, 300, 64]));

        p.menu.background_dim = Some(1.0);
        assert!(p.menu.validate_branding().is_err());
        p.menu.background_dim = None;
        p.menu.heading_scale = Some(0.5);
        assert!(p.menu.validate_branding().is_err());
        p.menu.heading_scale = None;
        p.menu.button_radius = Some(41);
        assert!(p.menu.validate_branding().is_err());
        p.menu.button_radius = None;
        p.menu.layout.play = Some([1800, 100, 500, 90]);
        assert!(p.menu.validate_branding().is_err());
        p.menu.layout.play = Some([100, 100, 10, 10]);
        assert!(p.menu.validate_branding().is_err());
    }

    #[test]
    fn legacy_project_defaults_new_branding_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("project.toml");
        std::fs::write(
            &path,
            r#"
name = "Legacy"
video = "movie.mp4"
output = "out"
chapters = [0.0, 3.0]
[menu]
template = "classic"
[encoding]
fps = "24000/1001"
"#,
        )
        .unwrap();
        let p = Project::load(&path).unwrap();
        assert_eq!(p.menu.accent_color, None);
        assert_eq!(p.menu.heading_color, None);
        assert_eq!(p.menu.background_dim, None);
        assert_eq!(p.menu.heading_scale, None);
        assert_eq!(p.menu.button_radius, None);
    }

    #[test]
    fn absolutize_paths_resolves_media_for_autosave_snapshots() {
        let mut p = project(vec![0.0]);
        p.output = PathBuf::from("out");
        p.titles[0].video = PathBuf::from("clips/movie.mp4");
        p.titles[0]
            .subtitles
            .push(SubtitleTrackConfig::new("subs/en.srt", "eng"));
        p.menu.background = Some(PathBuf::from("bg.png"));
        p.menu.music = Some(PathBuf::from("music.ac3"));
        p.absolutize_paths(Path::new("/work/project"));
        assert_eq!(p.output, PathBuf::from("/work/project/out"));
        assert_eq!(
            p.titles[0].video,
            PathBuf::from("/work/project/clips/movie.mp4")
        );
        assert_eq!(
            p.titles[0].subtitles[0].file,
            PathBuf::from("/work/project/subs/en.srt")
        );
        assert_eq!(
            p.menu.background,
            Some(PathBuf::from("/work/project/bg.png"))
        );
        assert_eq!(p.menu.music, Some(PathBuf::from("/work/project/music.ac3")));
    }

    #[test]
    fn scenes_too_close_together_fail_build_validation() {
        let mut p = project(vec![0.0, 1.0, 1.1]);
        assert!(p.validate_for_build(&[12.0]).is_err());
        let mut p = project(vec![0.0, 1.0, 1.5]);
        p.validate_for_build(&[12.0]).unwrap();
    }

    #[test]
    fn srt_subtitle_style_round_trips_and_validates() {
        let dir = tempfile::tempdir().unwrap();
        let srt = dir.path().join("captions.srt");
        std::fs::write(
            &srt,
            "1\n00:00:00,500 --> 00:00:02,000\nHello\n\n2\n00:00:02,500 --> 00:00:04,000\nWorld\n",
        )
        .unwrap();
        let mut p = project(vec![0.0]);
        p.titles[0]
            .subtitles
            .push(SubtitleTrackConfig::new(&srt, "eng"));
        let sub = &mut p.titles[0].subtitles[0];
        sub.label = Some("Full SDH".to_string());
        sub.font_size = Some(60);
        sub.position = Some(SubtitlePosition::Top);
        sub.outline = Some(4);
        sub.margin = Some(90);
        sub.text_color = Some([250, 240, 200]);
        sub.outline_color = Some([10, 20, 30]);
        p.validate_for_build(&[5.0]).unwrap();

        let path = dir.path().join("project.toml");
        p.save(&path).unwrap();
        let mut loaded = Project::load(&path).unwrap();
        let sub = &loaded.titles[0].subtitles[0];
        assert_eq!(sub.label.as_deref(), Some("Full SDH"));
        assert_eq!(sub.font_size, Some(60));
        assert_eq!(sub.position, Some(SubtitlePosition::Top));
        assert_eq!(sub.outline, Some(4));
        assert_eq!(sub.margin, Some(90));
        assert_eq!(sub.text_color, Some([250, 240, 200]));
        assert_eq!(sub.outline_color, Some([10, 20, 30]));
        assert!(sub.is_srt());
        loaded.validate_for_build(&[5.0]).unwrap();

        assert!(loaded.validate_for_build(&[1.5]).is_err());
        loaded.titles[0].subtitles[0].font_size = Some(5);
        assert!(loaded.validate_for_build(&[5.0]).is_err());
        loaded.titles[0].subtitles[0].reset_style();
        loaded.validate_for_build(&[5.0]).unwrap();

        std::fs::write(
            &srt,
            "1\n00:00:00,500 --> 00:00:03,000\nA\n\n2\n00:00:02,000 --> 00:00:04,000\nB\n",
        )
        .unwrap();
        let err = format!("{:#}", loaded.validate_for_build(&[5.0]).unwrap_err());
        assert!(err.contains("overlap"), "unexpected error: {err}");
    }

    #[test]
    fn audio_language_and_track_limits_are_validated() {
        let mut p = project(vec![0.0]);
        p.titles[0]
            .audio
            .push(AudioTrackConfig::new(0, "english", None));
        assert!(p.validate_for_build(&[12.0]).is_err());
        let mut p = project(vec![0.0]);
        for i in 0..=MAX_AUDIO_TRACKS {
            p.titles[0]
                .audio
                .push(AudioTrackConfig::new(i, "eng", Some(192_000)));
        }
        assert!(p.validate_for_build(&[12.0]).is_err());
    }

    #[test]
    fn video_encoder_modes_default_load_save_and_round_trip() {
        assert_eq!(EncodingConfig::default().encoder, VideoEncoderMode::X264);
        assert_eq!(
            "auto".parse::<VideoEncoderMode>().unwrap(),
            VideoEncoderMode::Auto
        );
        assert_eq!(
            "x264".parse::<VideoEncoderMode>().unwrap(),
            VideoEncoderMode::X264
        );
        assert_eq!(
            "nvenc".parse::<VideoEncoderMode>().unwrap(),
            VideoEncoderMode::Nvenc
        );
        assert_eq!(
            "qsv".parse::<VideoEncoderMode>().unwrap(),
            VideoEncoderMode::Qsv
        );
        assert_eq!(
            "vaapi".parse::<VideoEncoderMode>().unwrap(),
            VideoEncoderMode::Vaapi
        );
        assert!("bogus".parse::<VideoEncoderMode>().is_err());

        let legacy = load_encoding_snippet("fps = \"24000/1001\"");
        assert_eq!(legacy.encoder, VideoEncoderMode::X264);

        for (value, expected) in [
            ("auto", VideoEncoderMode::Auto),
            ("x264", VideoEncoderMode::X264),
            ("nvenc", VideoEncoderMode::Nvenc),
            ("qsv", VideoEncoderMode::Qsv),
            ("vaapi", VideoEncoderMode::Vaapi),
        ] {
            let loaded =
                load_encoding_snippet(&format!("fps = \"24000/1001\"\nencoder = \"{value}\""));
            assert_eq!(loaded.encoder, expected);
        }

        let dir = tempfile::tempdir().unwrap();
        let mut p = project(vec![0.0]);
        p.encoding.encoder = VideoEncoderMode::Nvenc;
        let path = dir.path().join("project.toml");
        p.save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("encoder = \"nvenc\""));
        let loaded = Project::load(&path).unwrap();
        assert_eq!(loaded.encoding.encoder, VideoEncoderMode::Nvenc);

        // Default x264 stays omitted so legacy project files keep their shape.
        let mut default = project(vec![0.0]);
        default.encoding.encoder = VideoEncoderMode::X264;
        default.save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("encoder ="));
    }

    #[test]
    fn shared_output_roots_are_detected_and_project_subfolders_are_allowed() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        for folder in ["Desktop", "Downloads", "Documents", "Videos"] {
            std::fs::create_dir_all(home.join(folder)).unwrap();
        }
        assert_eq!(
            shared_output_root_kind_in(&home, &home),
            Some(SharedOutputRoot::Home)
        );
        for (folder, kind) in [
            ("Desktop", SharedOutputRoot::Desktop),
            ("Downloads", SharedOutputRoot::Downloads),
            ("Documents", SharedOutputRoot::Documents),
        ] {
            assert_eq!(
                shared_output_root_kind_in(&home.join(folder), &home),
                Some(kind)
            );
            // Trailing separators / dot components normalize to the same root.
            assert_eq!(
                shared_output_root_kind_in(&home.join(folder).join("."), &home),
                Some(kind)
            );
        }
        for allowed in [
            home.join("Desktop").join("My Disc"),
            home.join("Downloads").join("LaserLab"),
            home.join("Documents").join("Edits").join("Disc"),
            home.join("Videos").join("Disc"),
        ] {
            assert_eq!(shared_output_root_kind_in(&allowed, &home), None);
        }

        let err = format!(
            "{:#}",
            validate_output_root(&home.join("Desktop"), "My Disc", Some(&home)).unwrap_err()
        );
        assert!(err.contains("Desktop"), "unexpected error: {err}");
        assert!(
            err.contains("project-named subfolder"),
            "unexpected error: {err}"
        );
        assert!(err.contains("My Disc"), "unexpected error: {err}");
        validate_output_root(
            &home.join("Desktop").join("My Disc"),
            "My Disc",
            Some(&home),
        )
        .unwrap();

        assert_eq!(project_output_folder_name("My Disc"), "My Disc");
        assert_eq!(project_output_folder_name("A/B: C?"), "A_B_ C_");
        assert_eq!(project_output_folder_name("  ..  "), "LaserLab Disc");
        assert_eq!(project_output_folder_name(""), "LaserLab Disc");
    }

    #[test]
    fn validate_for_build_rejects_output_pointing_at_shared_root() {
        let Some(home) = user_home_dir() else {
            return;
        };
        for folder in [None, Some("Desktop"), Some("Downloads"), Some("Documents")] {
            let mut p = project(vec![0.0]);
            p.output = match folder {
                Some(folder) => home.join(folder),
                None => home.clone(),
            };
            let err = format!("{:#}", p.validate_for_build(&[12.0]).unwrap_err());
            assert!(
                err.contains("project-named subfolder"),
                "unexpected error for {folder:?}: {err}"
            );
            assert!(
                p.suggested_output_subfolder().is_some(),
                "expected suggestion for {folder:?}"
            );
        }
        let mut p = project(vec![0.0]);
        p.output = home.join("Desktop").join("LaserLab Test Disc");
        assert!(p.suggested_output_subfolder().is_none());
        p.validate_for_build(&[12.0]).unwrap();
    }

    #[test]
    fn scene_titles_stay_aligned_when_chapters_sort_and_dedupe() {
        let mut title = TitleConfig::new("T", "video.mkv");
        title.chapters = vec![5.0, 0.0, 2.0, 2.0001];
        title.scene_titles = vec![
            "Five".to_string(),
            "".to_string(),
            "Two".to_string(),
            "Duplicate".to_string(),
        ];
        title.normalize_chapters().unwrap();
        assert_eq!(title.chapters, vec![0.0, 2.0, 5.0]);
        assert_eq!(title.scene_titles, vec!["", "Two", "Five"]);
        assert_eq!(title.scene_display_title(0), "Two");
        assert_eq!(title.scene_display_title(1), "Five");
        title.scene_titles[1].clear();
        assert_eq!(title.scene_display_title(0), "Scene 1");
    }

    #[test]
    fn popup_menu_defaults_override_and_round_trip() {
        assert!(!MenuConfig::default().popup_menu);
        let mut p = project(vec![0.0, 3.0]);
        assert!(!p.popup_menu_for_title(0));
        p.menu.popup_menu = true;
        assert!(p.popup_menu_for_title(0));
        p.titles[0].popup_menu = Some(false);
        assert!(!p.popup_menu_for_title(0));
        p.titles[0].popup_menu = Some(true);
        assert!(p.popup_menu_for_title(0));

        // Default false is omitted from serialized TOML and legacy files load
        // with the pop-up menu disabled.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("p.toml");
        let mut p = project(vec![0.0]);
        p.output = dir.path().join("out");
        p.save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("popup_menu"));
        assert!(!text.contains("scene_titles"));
        let loaded = Project::load(&path).unwrap();
        assert!(!loaded.menu.popup_menu);
        assert!(!loaded.popup_menu_for_title(0));
    }

    #[test]
    fn popup_diagnostic_preset_has_audio_subtitles_and_titles() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_popup_diagnostic_project(dir.path()).unwrap();
        let loaded = Project::load(&path).unwrap();
        assert!(loaded.menu.popup_menu);
        assert_eq!(loaded.titles.len(), 1);
        let title = &loaded.titles[0];
        assert_eq!(title.audio.len(), 2);
        assert_eq!(title.subtitles.len(), 2);
        assert_eq!(title.chapters, vec![0.0, 2.0, 5.0, 9.0]);
        assert_eq!(title.scene_display_title(0), "Opening");
        assert_eq!(title.scene_display_title(2), "Finale");
        assert!(loaded.popup_menu_for_title(0));
    }
}
