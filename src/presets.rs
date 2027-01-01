//! Reusable project presets stored as TOML files in the user's LaserLab
//! configuration directory (`presets/`).
//!
//! Presets deliberately capture only project-wide encoding, menu-theme and
//! pop-up defaults. Media paths, titles, branding text, menu layout/media and
//! disc mode stay with the project so loading a preset never replaces content.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::project::{DiscSize, MenuTemplate, Project, VideoEncoderMode};
use crate::util::config_dir;

pub const BUILTIN_NAMES: [&str; 3] = [
    "Single Movie BD-25",
    "Double Feature BD-25",
    "TV Season Box Set",
];

/// Visual menu theme overrides copied from `MenuConfig`.
#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
pub struct MenuThemePreset {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent_color: Option<[u8; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading_color: Option<[u8; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_dim: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading_scale: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub button_radius: Option<u8>,
}

impl MenuThemePreset {
    fn validate(&self) -> Result<()> {
        if let Some(dim) = self.background_dim {
            if !dim.is_finite() || !(0.0..=0.75).contains(&dim) {
                bail!("preset menu background_dim must be between 0.0 and 0.75");
            }
        }
        if let Some(scale) = self.heading_scale {
            if !scale.is_finite() || !(0.75..=1.35).contains(&scale) {
                bail!("preset menu heading_scale must be between 0.75 and 1.35");
            }
        }
        if let Some(radius) = self.button_radius {
            if radius > 40 {
                bail!("preset menu button_radius must be between 0 and 40");
            }
        }
        Ok(())
    }

    fn from_project(project: &Project) -> Self {
        let menu = &project.menu;
        Self {
            accent_color: menu.accent_color,
            heading_color: menu.heading_color,
            background_dim: menu.background_dim,
            heading_scale: menu.heading_scale,
            button_radius: menu.button_radius,
        }
    }

    fn apply_to(&self, project: &mut Project) {
        project.menu.accent_color = self.accent_color;
        project.menu.heading_color = self.heading_color;
        project.menu.background_dim = self.background_dim;
        project.menu.heading_scale = self.heading_scale;
        project.menu.button_radius = self.button_radius;
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct ProjectPreset {
    pub name: String,
    pub disc_size: DiscSize,
    pub encoder: VideoEncoderMode,
    pub smart_bitrate: bool,
    pub menu_template: MenuTemplate,
    #[serde(default)]
    pub menu_theme: MenuThemePreset,
    #[serde(default)]
    pub popup_menu: bool,
}

impl ProjectPreset {
    /// Capture the preset-relevant settings from `project`.
    pub fn capture(name: impl Into<String>, project: &Project) -> Self {
        Self {
            name: name.into(),
            disc_size: project.encoding.disc_size,
            encoder: project.encoding.encoder,
            smart_bitrate: project.encoding.smart_bitrate,
            menu_template: project.menu.template,
            menu_theme: MenuThemePreset::from_project(project),
            popup_menu: project.menu.popup_menu,
        }
    }

    pub fn validate(&self) -> Result<()> {
        let name = self.name.trim();
        if name.is_empty() {
            bail!("preset name must not be empty");
        }
        if !matches!(self.disc_size, DiscSize::Bd25 | DiscSize::Bd50) {
            bail!("presets support BD-25 or BD-50 disc sizes");
        }
        self.menu_theme.validate()?;
        Ok(())
    }

    /// Apply only the captured settings. Titles, media, branding, layout,
    /// output path and disc mode are left untouched.
    pub fn apply_to(&self, project: &mut Project) -> Result<()> {
        self.validate()?;
        project.encoding.disc_size = self.disc_size;
        project.encoding.encoder = self.encoder;
        project.encoding.smart_bitrate = self.smart_bitrate;
        if self.smart_bitrate {
            project.encoding.video_bitrate = None;
        }
        project.menu.template = self.menu_template;
        self.menu_theme.apply_to(project);
        project.menu.popup_menu = self.popup_menu;
        Ok(())
    }

    pub fn summary(&self) -> String {
        format!(
            "{} · {} · Smart Bitrate {} · {} template · Pop-up menu {}",
            self.disc_size.label(),
            self.encoder.as_str(),
            if self.smart_bitrate { "on" } else { "off" },
            self.menu_template.as_str(),
            if self.popup_menu { "on" } else { "off" },
        )
    }
}

pub fn is_builtin_name(name: &str) -> bool {
    let trimmed = name.trim();
    BUILTIN_NAMES
        .iter()
        .any(|builtin| builtin.eq_ignore_ascii_case(trimmed))
}

pub fn builtin_presets() -> Vec<ProjectPreset> {
    let theme = MenuThemePreset::default();
    vec![
        ProjectPreset {
            name: "Single Movie BD-25".to_string(),
            disc_size: DiscSize::Bd25,
            encoder: VideoEncoderMode::Auto,
            smart_bitrate: true,
            menu_template: MenuTemplate::Classic,
            menu_theme: theme.clone(),
            popup_menu: false,
        },
        ProjectPreset {
            name: "Double Feature BD-25".to_string(),
            disc_size: DiscSize::Bd25,
            encoder: VideoEncoderMode::Auto,
            smart_bitrate: true,
            menu_template: MenuTemplate::Classic,
            menu_theme: theme.clone(),
            popup_menu: true,
        },
        ProjectPreset {
            name: "TV Season Box Set".to_string(),
            disc_size: DiscSize::Bd50,
            encoder: VideoEncoderMode::Auto,
            smart_bitrate: true,
            menu_template: MenuTemplate::Classic,
            menu_theme: theme,
            popup_menu: true,
        },
    ]
}

pub fn presets_dir() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join("presets"))
}

/// Turn a preset display name into a stable ASCII file stem.
pub fn preset_file_stem(name: &str) -> String {
    let mut stem = String::new();
    let mut last_dash = false;
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            stem.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !stem.is_empty() {
            stem.push('-');
            last_dash = true;
        }
    }
    while stem.ends_with('-') {
        stem.pop();
    }
    if stem.is_empty() {
        "preset".to_string()
    } else {
        stem
    }
}

/// Load user presets from `dir`, sorted case-insensitively by name. Invalid
/// files are skipped and reported as warnings so one bad file cannot break
/// startup.
pub fn load_user_presets(dir: &Path) -> (Vec<ProjectPreset>, Vec<String>) {
    let mut presets = Vec::new();
    let mut warnings = Vec::new();
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return (presets, warnings),
        Err(err) => {
            warnings.push(format!(
                "Could not read presets folder {}: {err}",
                dir.display()
            ));
            return (presets, warnings);
        }
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("toml") {
            continue;
        }
        let parsed = std::fs::read_to_string(&path)
            .context("could not read preset file")
            .and_then(|text| {
                toml::from_str::<ProjectPreset>(&text).context("could not parse preset TOML")
            })
            .and_then(|preset| {
                if is_builtin_name(&preset.name) {
                    bail!("name conflicts with a built-in preset");
                }
                preset.validate().map(|()| preset)
            });
        match parsed {
            Ok(preset) => presets.push(preset),
            Err(err) => warnings.push(format!(
                "Skipped preset {}: {err:#}",
                path.file_name()
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or_else(|| path.display().to_string())
            )),
        }
    }
    presets.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
            .then_with(|| a.name.cmp(&b.name))
    });
    (presets, warnings)
}

/// Save a user preset to `dir/<stem>.toml`. Saving the same preset name (or
/// the same generated filename for the same display name) replaces it.
pub fn save_user_preset(dir: &Path, preset: &ProjectPreset) -> Result<PathBuf> {
    let mut preset = preset.clone();
    preset.name = preset.name.trim().to_string();
    preset.validate()?;
    if is_builtin_name(&preset.name) {
        bail!("\"{}\" is a built-in preset name", preset.name);
    }
    std::fs::create_dir_all(dir)
        .with_context(|| format!("could not create presets folder {}", dir.display()))?;
    let path = dir.join(format!("{}.toml", preset_file_stem(&preset.name)));
    if path.is_file() {
        let existing = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| toml::from_str::<ProjectPreset>(&text).ok());
        if let Some(existing) = existing {
            if !existing.name.eq_ignore_ascii_case(&preset.name) {
                bail!(
                    "preset filename {} is already used by \"{}\"; choose a different name",
                    path.display(),
                    existing.name
                );
            }
        }
    }
    let text = toml::to_string_pretty(&preset)?;
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, text)
        .with_context(|| format!("could not write preset {}", tmp.display()))?;
    if path.exists() {
        std::fs::remove_file(&path)
            .with_context(|| format!("could not replace preset {}", path.display()))?;
    }
    std::fs::rename(&tmp, &path)
        .with_context(|| format!("could not install preset {}", path.display()))?;
    Ok(path)
}

pub fn delete_user_preset(dir: &Path, name: &str) -> Result<bool> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(err).with_context(|| format!("could not read {}", dir.display())),
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("toml") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(preset) = toml::from_str::<ProjectPreset>(&text) else {
            continue;
        };
        if preset.name == name {
            std::fs::remove_file(&path)
                .with_context(|| format!("could not delete preset {}", path.display()))?;
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{MenuConfig, OutputResolution, TitleConfig};
    use std::path::PathBuf;

    fn project() -> Project {
        let mut title = TitleConfig::new("Episode 1", PathBuf::from("/media/ep1.mkv"));
        title.chapters = vec![0.0, 300.0];
        let mut project = Project {
            name: "Show".to_string(),
            output: PathBuf::from("/outputs/show"),
            menu: MenuConfig::default(),
            encoding: crate::project::EncodingConfig::default(),
            disc_mode: crate::project::DiscMode::Movie,
            series: None,
            special_features: false,
            setup_menu: crate::project::SetupMenuMode::Auto,
            titles: vec![title],
        };
        project.menu.template = MenuTemplate::Cinema;
        project.menu.accent_color = Some([10, 20, 30]);
        project.menu.background_dim = Some(0.25);
        project.menu.popup_menu = true;
        project.encoding.disc_size = DiscSize::Bd50;
        project.encoding.encoder = VideoEncoderMode::Nvenc;
        project.encoding.smart_bitrate = true;
        project.encoding.resolution = OutputResolution::P720;
        project
    }

    #[test]
    fn capture_and_apply_round_trip_only_captured_fields() {
        let source = project();
        let preset = ProjectPreset::capture("Anime Night", &source);
        assert_eq!(preset.menu_template, MenuTemplate::Cinema);
        assert_eq!(preset.menu_theme.accent_color, Some([10, 20, 30]));
        assert_eq!(preset.menu_theme.background_dim, Some(0.25));

        let mut target = project();
        target.name = "Other".to_string();
        target.output = PathBuf::from("/other");
        target.encoding.resolution = OutputResolution::P1080;
        target.menu.subtitle = Some("Keep me".to_string());
        target.menu.background = Some(PathBuf::from("/bg.png"));
        target.titles[0].name = "Untouched".to_string();
        target.titles[0].popup_menu = Some(false);
        target.menu.template = MenuTemplate::Noir;
        target.encoding.disc_size = DiscSize::Bd25;
        target.encoding.encoder = VideoEncoderMode::X264;

        preset.apply_to(&mut target).unwrap();
        assert_eq!(target.encoding.disc_size, DiscSize::Bd50);
        assert_eq!(target.encoding.encoder, VideoEncoderMode::Nvenc);
        assert_eq!(target.encoding.resolution, OutputResolution::P1080);
        assert_eq!(target.menu.template, MenuTemplate::Cinema);
        assert_eq!(target.menu.accent_color, Some([10, 20, 30]));
        assert_eq!(target.menu.background_dim, Some(0.25));
        assert!(target.menu.popup_menu);
        assert_eq!(target.name, "Other");
        assert_eq!(target.output, PathBuf::from("/other"));
        assert_eq!(target.menu.subtitle.as_deref(), Some("Keep me"));
        assert_eq!(target.menu.background, Some(PathBuf::from("/bg.png")));
        assert_eq!(target.titles[0].name, "Untouched");
        assert_eq!(target.titles[0].popup_menu, Some(false));
    }

    #[test]
    fn builtins_have_expected_names_and_defaults() {
        let builtins = builtin_presets();
        assert_eq!(
            builtins.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
            BUILTIN_NAMES
        );
        assert_eq!(builtins[0].disc_size, DiscSize::Bd25);
        assert!(builtins[0].smart_bitrate);
        assert!(!builtins[0].popup_menu);
        assert_eq!(builtins[1].disc_size, DiscSize::Bd25);
        assert!(builtins[1].popup_menu);
        assert_eq!(builtins[2].disc_size, DiscSize::Bd50);
        assert!(builtins[2].smart_bitrate);
        for preset in builtins {
            preset.validate().unwrap();
        }
    }

    #[test]
    fn user_presets_round_trip_through_config_directory() {
        let dir = tempfile::tempdir().unwrap();
        let presets_dir = dir.path().join("presets");
        let preset = ProjectPreset::capture("My Favorite!", &project());
        let path = save_user_preset(&presets_dir, &preset).unwrap();
        assert_eq!(
            path.file_name().unwrap().to_string_lossy(),
            "my-favorite.toml"
        );

        let (loaded, warnings) = load_user_presets(&presets_dir);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(loaded, vec![preset.clone()]);

        let mut updated = preset.clone();
        updated.popup_menu = false;
        save_user_preset(&presets_dir, &updated).unwrap();
        let (loaded, warnings) = load_user_presets(&presets_dir);
        assert!(warnings.is_empty());
        assert_eq!(loaded.len(), 1);
        assert!(!loaded[0].popup_menu);

        assert!(delete_user_preset(&presets_dir, "My Favorite!").unwrap());
        assert!(load_user_presets(&presets_dir).0.is_empty());
    }

    #[test]
    fn malformed_files_are_reported_and_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let presets_dir = dir.path().join("presets");
        std::fs::create_dir_all(&presets_dir).unwrap();
        std::fs::write(presets_dir.join("broken.toml"), "not valid toml = [").unwrap();
        let preset = ProjectPreset::capture("Good", &project());
        save_user_preset(&presets_dir, &preset).unwrap();
        let (loaded, warnings) = load_user_presets(&presets_dir);
        assert_eq!(loaded.len(), 1);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("broken.toml"));
    }

    #[test]
    fn preset_validation_rejects_builtin_names_and_unsupported_discs() {
        let dir = tempfile::tempdir().unwrap();
        let mut preset = ProjectPreset::capture("Single Movie BD-25", &project());
        let err = save_user_preset(dir.path(), &preset).unwrap_err();
        assert!(err.to_string().contains("built-in"));

        preset.name = "Custom".to_string();
        preset.disc_size = DiscSize::Bd100;
        assert!(preset.validate().is_err());
        preset.disc_size = DiscSize::Custom;
        assert!(preset.validate().is_err());
        preset.disc_size = DiscSize::Bd25;
        preset.smart_bitrate = false;
        preset.validate().unwrap();
    }
}
