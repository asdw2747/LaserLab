//! Shared planning helpers for v0.4.0 disc extras:
//! - feature vs. special-feature clip classification
//! - Audio & Subtitles setup menu policy/options
//! - movie playlist/object planning for Special Features and Setup menus

use anyhow::{Result, bail};

use crate::audio::{ResolvedAudio, resolve_title_audio};
use crate::hdmv::{self, jump_title, play_pl, play_pl_mark};
use crate::media::MediaInfo;
use crate::project::{
    AudioCodec, ClipKind, MAX_SPECIAL_FEATURES, Project, SetupMenuMode, TitleConfig, normalize_lang,
};

/// Fixed card count per Special Features page (2x2, independent of the
/// series `episodes_per_page` option).
pub const SPECIAL_FEATURES_PER_PAGE: usize = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecialMenuIds {
    pub playback: Vec<u16>,
    pub pages: Vec<u16>,
    pub setup_menu: Option<u16>,
}

pub fn feature_indices(project: &Project) -> Vec<usize> {
    project
        .titles
        .iter()
        .enumerate()
        .filter(|(_, title)| title.kind == ClipKind::Feature)
        .map(|(i, _)| i)
        .collect()
}

pub fn special_feature_indices(project: &Project) -> Vec<usize> {
    project
        .titles
        .iter()
        .enumerate()
        .filter(|(_, title)| title.kind == ClipKind::SpecialFeature)
        .map(|(i, _)| i)
        .collect()
}

/// 0-based ordinal of `title_index` among main features/episodes.
pub fn feature_ordinal(project: &Project, title_index: usize) -> usize {
    project
        .titles
        .iter()
        .take(title_index)
        .filter(|title| title.kind == ClipKind::Feature)
        .count()
}

/// 0-based ordinal of `title_index` among special-feature clips.
pub fn special_ordinal(project: &Project, title_index: usize) -> usize {
    project
        .titles
        .iter()
        .take(title_index)
        .filter(|title| title.kind == ClipKind::SpecialFeature)
        .count()
}

/// True when the Special Features menu should be authored: the disc toggle is
/// on and at least one bonus clip exists.
pub fn special_features_active(project: &Project) -> bool {
    project.special_features
        && project
            .titles
            .iter()
            .any(|title| title.kind == ClipKind::SpecialFeature)
}

pub fn special_feature_pages(project: &Project) -> usize {
    let count = project
        .titles
        .iter()
        .filter(|title| title.kind == ClipKind::SpecialFeature)
        .count();
    if count == 0 {
        0
    } else {
        count.div_ceil(SPECIAL_FEATURES_PER_PAGE)
    }
}

pub fn special_feature_title(
    project: &Project,
    title_index: usize,
    special_ordinal: usize,
) -> String {
    project
        .titles
        .get(title_index)
        .map(|title| {
            let name = title.name.trim();
            if name.is_empty() {
                format!("Special Feature {}", special_ordinal + 1)
            } else {
                name.to_string()
            }
        })
        .unwrap_or_else(|| format!("Special Feature {}", special_ordinal + 1))
}

/// Number of effective audio streams on a main title.
pub fn effective_audio_tracks(title: &TitleConfig) -> usize {
    if title.audio.is_empty() {
        1
    } else {
        title.audio.len()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupOption {
    /// HDMV stream number (1-based for audio/subtitles, 0 = subtitles off).
    pub stream: u8,
    pub label: String,
}

fn language_display(code: &str) -> String {
    let code = normalize_lang(code).unwrap_or_else(|_| code.trim().to_ascii_lowercase());
    match code.as_str() {
        "eng" => "English".to_string(),
        "spa" => "Spanish".to_string(),
        "fra" | "fre" => "French".to_string(),
        "deu" | "ger" => "German".to_string(),
        "ita" => "Italian".to_string(),
        "por" => "Portuguese".to_string(),
        "jpn" => "Japanese".to_string(),
        "kor" => "Korean".to_string(),
        "zho" | "chi" => "Chinese".to_string(),
        "nld" | "dut" => "Dutch".to_string(),
        "swe" => "Swedish".to_string(),
        "nor" => "Norwegian".to_string(),
        "dan" => "Danish".to_string(),
        "fin" => "Finnish".to_string(),
        "pol" => "Polish".to_string(),
        "rus" => "Russian".to_string(),
        "ara" => "Arabic".to_string(),
        "hin" => "Hindi".to_string(),
        other => other.to_ascii_uppercase(),
    }
}

fn audio_rule_description(title: &TitleConfig, index: usize) -> String {
    if title.audio.is_empty() {
        return "Source default".to_string();
    }
    let Some(track) = title.audio.get(index) else {
        return "Source default".to_string();
    };
    let codec = match track.codec {
        AudioCodec::Auto => "Auto",
        other => other.as_str(),
    };
    match track.mode {
        crate::project::AudioMode::Copy => format!("{codec} passthrough"),
        crate::project::AudioMode::Encode => format!("Encode {codec}"),
        crate::project::AudioMode::Auto => format!("Auto {codec}"),
    }
}

fn plan_for_title<'a>(
    plans: &'a [Option<&'a [ResolvedAudio]>],
    title_index: usize,
) -> Option<&'a [ResolvedAudio]> {
    plans.get(title_index).and_then(|plan| *plan)
}

fn effective_audio_tracks_with_plan(title: &TitleConfig, plan: Option<&[ResolvedAudio]>) -> usize {
    match plan {
        Some(streams) if !streams.is_empty() => streams.len(),
        _ => effective_audio_tracks(title),
    }
}

fn language_from_bytes(lang: [u8; 3]) -> String {
    let code = std::str::from_utf8(&lang).unwrap_or("und");
    language_display(code)
}

/// Audio choices shown on the Setup screen, indexed by HDMV stream number,
/// using the expanded resolved stream plans where available.
pub fn setup_audio_options_with_plans(
    project: &Project,
    plans: &[Option<&[ResolvedAudio]>],
) -> Vec<SetupOption> {
    let features = feature_indices(project);
    let max_audio = features
        .iter()
        .map(|&i| effective_audio_tracks_with_plan(&project.titles[i], plan_for_title(plans, i)))
        .max()
        .unwrap_or(1)
        .clamp(1, 8);
    (0..max_audio)
        .map(|k| {
            let resolved = features
                .iter()
                .find_map(|&i| plan_for_title(plans, i).and_then(|streams| streams.get(k)));
            let label = if let Some(stream) = resolved {
                format!(
                    "{} — {}",
                    language_from_bytes(stream.language),
                    stream.stream_label()
                )
            } else {
                let reference = features
                    .iter()
                    .map(|&i| &project.titles[i])
                    .find(|title| !title.audio.is_empty() && k < title.audio.len());
                if let Some(title) = reference {
                    let track = &title.audio[k];
                    format!(
                        "Audio {} · {} · {}",
                        k + 1,
                        language_display(&track.language),
                        audio_rule_description(title, k)
                    )
                } else {
                    format!("Audio {} · Source default", k + 1)
                }
            };
            SetupOption {
                stream: (k + 1) as u8,
                label,
            }
        })
        .collect()
}

/// Audio choices shown on the Setup screen using config-only fallback data.
/// `setup_audio_options_with_plans` (build) and
/// `setup_audio_options_with_media` (GUI) include expanded stream labels.
pub fn setup_audio_options(project: &Project) -> Vec<SetupOption> {
    let plans: Vec<Option<&[ResolvedAudio]>> = vec![None; project.titles.len()];
    setup_audio_options_with_plans(project, &plans)
}

/// Resolve every title's expanded Blu-ray audio stream list when its source
/// has been probed. Pending/invalid titles produce `None` so callers can fall
/// back to config-only counts until probing/validation completes.
pub fn resolve_audio_plans_for_media(
    project: &Project,
    media_infos: &[Option<MediaInfo>],
) -> Vec<Option<Vec<ResolvedAudio>>> {
    let default_bitrate = project.encoding.audio_bitrate.unwrap_or(192_000);
    project
        .titles
        .iter()
        .enumerate()
        .map(|(i, title)| {
            let info = media_infos.get(i).and_then(|info| info.as_ref())?;
            resolve_title_audio(title, info, default_bitrate).ok()
        })
        .collect()
}

/// Convenience wrapper for GUI previews: resolve fresh plans from the current
/// `GuiState::media_infos` and return Setup audio options for expanded streams.
pub fn setup_audio_options_with_media(
    project: &Project,
    media_infos: &[Option<MediaInfo>],
) -> Vec<SetupOption> {
    let plans = resolve_audio_plans_for_media(project, media_infos);
    let refs: Vec<Option<&[ResolvedAudio]>> = plans.iter().map(|plan| plan.as_deref()).collect();
    setup_audio_options_with_plans(project, &refs)
}

/// Subtitle choices shown on the Setup screen: first `Subtitles Off` (stream
/// 0), then one option per subtitle stream number.
pub fn setup_subtitle_options(project: &Project) -> Vec<SetupOption> {
    let features = feature_indices(project);
    let max_subs = features
        .iter()
        .map(|&i| project.titles[i].subtitles.len())
        .max()
        .unwrap_or(0)
        .clamp(0, 8);
    let mut options = vec![SetupOption {
        stream: 0,
        label: "Subtitles Off".to_string(),
    }];
    for k in 0..max_subs {
        let reference = features
            .iter()
            .map(|&i| &project.titles[i])
            .find(|title| k < title.subtitles.len());
        let label = if let Some(title) = reference {
            let sub = &title.subtitles[k];
            let kind = if sub.is_srt() {
                "SRT to PGS"
            } else {
                "PGS .sup"
            };
            if let Some(label) = sub
                .label
                .as_deref()
                .map(str::trim)
                .filter(|label| !label.is_empty())
            {
                format!(
                    "Subtitle {} · {} · {} · {}",
                    k + 1,
                    language_display(&sub.language),
                    label,
                    kind
                )
            } else {
                format!(
                    "Subtitle {} · {} · {}",
                    k + 1,
                    language_display(&sub.language),
                    kind
                )
            }
        } else {
            format!("Subtitle {}", k + 1)
        };
        options.push(SetupOption {
            stream: (k + 1) as u8,
            label,
        });
    }
    options
}

/// Resolve the disc-level setup-menu policy using expanded resolved audio
/// stream plans where available.
pub fn setup_menu_active_with_plans(project: &Project, plans: &[Option<&[ResolvedAudio]>]) -> bool {
    match project.setup_menu {
        SetupMenuMode::Off => false,
        SetupMenuMode::On => true,
        SetupMenuMode::Auto => {
            let features = feature_indices(project);
            features.iter().any(|&i| {
                let title = &project.titles[i];
                effective_audio_tracks_with_plan(title, plan_for_title(plans, i)) > 1
                    || !title.subtitles.is_empty()
            })
        }
    }
}

/// Config-only fallback for `setup_menu_active_with_plans`.
pub fn setup_menu_active(project: &Project) -> bool {
    let plans: Vec<Option<&[ResolvedAudio]>> = vec![None; project.titles.len()];
    setup_menu_active_with_plans(project, &plans)
}

/// GUI/preview wrapper that resolves expanded stream plans from probed media.
pub fn setup_menu_active_with_media(project: &Project, media_infos: &[Option<MediaInfo>]) -> bool {
    let plans = resolve_audio_plans_for_media(project, media_infos);
    let refs: Vec<Option<&[ResolvedAudio]>> = plans.iter().map(|plan| plan.as_deref()).collect();
    setup_menu_active_with_plans(project, &refs)
}

pub fn setup_audio_button_commands(stream: u8, setup_title: u16) -> Vec<[u8; 12]> {
    vec![hdmv::select_audio(stream), jump_title(setup_title)]
}

pub fn setup_subtitle_button_commands(stream: u8, setup_title: u16) -> Vec<[u8; 12]> {
    vec![hdmv::select_subtitle(stream), jump_title(setup_title)]
}

pub fn setup_back_commands(root_title: u16) -> Vec<[u8; 12]> {
    vec![jump_title(root_title)]
}

/// Playlist/title allocation for a movie-mode disc. Legacy configurations
/// (no special features/setup) produce the exact same IDs as v0.1–v0.3.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MovieMenuIds {
    pub feature_playback: Vec<u16>,
    pub feature_main: Vec<u16>,
    /// First Scenes-menu page per feature.
    pub feature_scenes: Vec<u16>,
    /// Additional Scenes-menu pages for features with more than 9 scenes.
    pub feature_scene_extra_pages: Vec<Vec<u16>>,
    pub title_list: Option<u16>,
    pub special_playback: Vec<u16>,
    pub special_pages: Vec<u16>,
    pub setup_menu: Option<u16>,
    pub total_playlists: u16,
}

impl MovieMenuIds {
    pub fn root_title(&self) -> u16 {
        self.title_list.unwrap_or_else(|| self.feature_main[0])
    }

    /// Playlist/title id for a feature's Scenes-menu page (0-based).
    pub fn scene_page(&self, feature_ordinal: usize, page: usize) -> Option<u16> {
        if page == 0 {
            self.feature_scenes.get(feature_ordinal).copied()
        } else {
            self.feature_scene_extra_pages
                .get(feature_ordinal)
                .and_then(|pages| pages.get(page - 1))
                .copied()
        }
    }

    pub fn special_page_for_clip(&self, clip_ordinal: usize) -> u16 {
        let page = (clip_ordinal / SPECIAL_FEATURES_PER_PAGE)
            .min(self.special_pages.len().saturating_sub(1));
        self.special_pages[page]
    }

    /// Playlist/title number for the playback clip at a project title index.
    pub fn playback_for_title(&self, project: &Project, title_index: usize) -> Result<u16> {
        let Some(title) = project.titles.get(title_index) else {
            bail!("title index {title_index} out of range");
        };
        match title.kind {
            ClipKind::Feature => {
                let ordinal = feature_ordinal(project, title_index);
                self.feature_playback
                    .get(ordinal)
                    .copied()
                    .ok_or_else(|| anyhow::anyhow!("missing feature playback id"))
            }
            ClipKind::SpecialFeature => {
                let ordinal = special_ordinal(project, title_index);
                self.special_playback
                    .get(ordinal)
                    .copied()
                    .ok_or_else(|| anyhow::anyhow!("missing special feature playback id"))
            }
        }
    }
}

pub fn allocate_movie_menu_ids(
    feature_count: usize,
    special_count: usize,
    has_setup: bool,
) -> Result<MovieMenuIds> {
    allocate_movie_menu_ids_with_scene_pages(feature_count, special_count, has_setup, &[])
}

/// Allocate movie playlist ids. `scene_page_counts` is the total number of
/// Scenes-menu pages per feature (missing entries or values <= 1 add no extra
/// pages; extras are appended after all legacy allocations to keep existing
/// project playlist numbers stable).
pub fn allocate_movie_menu_ids_with_scene_pages(
    feature_count: usize,
    special_count: usize,
    has_setup: bool,
    scene_page_counts: &[usize],
) -> Result<MovieMenuIds> {
    if feature_count == 0 {
        bail!("movie mode needs at least one main feature");
    }
    if special_count > MAX_SPECIAL_FEATURES {
        bail!("at most {MAX_SPECIAL_FEATURES} special feature clips are supported");
    }
    let mut next = 1u16;
    let mut alloc = || -> Result<u16> {
        let id = next;
        next = next
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("too many movie playlists"))?;
        Ok(id)
    };
    let mut ids = MovieMenuIds {
        feature_playback: Vec::with_capacity(feature_count),
        feature_main: Vec::with_capacity(feature_count),
        feature_scenes: Vec::with_capacity(feature_count),
        feature_scene_extra_pages: vec![Vec::new(); feature_count],
        title_list: None,
        special_playback: Vec::with_capacity(special_count),
        special_pages: Vec::new(),
        setup_menu: None,
        total_playlists: 0,
    };
    for _ in 0..feature_count {
        ids.feature_playback.push(alloc()?);
        ids.feature_main.push(alloc()?);
        ids.feature_scenes.push(alloc()?);
    }
    if feature_count > 1 {
        ids.title_list = Some(alloc()?);
    }
    for _ in 0..special_count {
        ids.special_playback.push(alloc()?);
    }
    let page_count = if special_count == 0 {
        0
    } else {
        special_count.div_ceil(SPECIAL_FEATURES_PER_PAGE)
    };
    for _ in 0..page_count {
        ids.special_pages.push(alloc()?);
    }
    if has_setup {
        ids.setup_menu = Some(alloc()?);
    }
    for (feature_ordinal, extra_pages) in ids.feature_scene_extra_pages.iter_mut().enumerate() {
        let total_pages = scene_page_counts
            .get(feature_ordinal)
            .copied()
            .unwrap_or(1)
            .max(1);
        for _ in 1..total_pages {
            extra_pages.push(alloc()?);
        }
    }
    ids.total_playlists = next - 1;
    Ok(ids)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MovieGraph {
    pub first_play_object: u16,
    pub top_menu_object: u16,
    pub scene_aux_indices: Vec<Vec<u16>>,
    pub objects: Vec<Vec<[u8; 12]>>,
}

/// Build the MovieObject graph for a movie-mode disc.
///
/// Object indices `0..total_playlists` map 1:1 to playlists 1..=total.
/// Special feature playback objects play the bonus clip and return to the
/// Special Features page that contains it.
pub fn build_movie_graph(ids: &MovieMenuIds, feature_scene_counts: &[usize]) -> Result<MovieGraph> {
    if feature_scene_counts.len() != ids.feature_playback.len() {
        bail!("internal error: feature scene count does not match feature count");
    }
    let mut objects: Vec<Vec<[u8; 12]>> = (1..=ids.total_playlists)
        .map(|id| vec![play_pl(id)])
        .collect();
    for (clip_ordinal, playlist_id) in ids.special_playback.iter().copied().enumerate() {
        let page = ids.special_page_for_clip(clip_ordinal);
        objects[playlist_id as usize - 1] = vec![play_pl(playlist_id), jump_title(page)];
    }
    let first_play_object = objects.len() as u16;
    objects.push(vec![jump_title(ids.root_title())]);
    let top_menu_object = objects.len() as u16;
    objects.push(vec![jump_title(ids.root_title())]);

    let mut scene_aux_indices = vec![Vec::new(); ids.feature_playback.len()];
    for (feature_ordinal, count) in feature_scene_counts.iter().copied().enumerate() {
        for scene in 0..count {
            let index = u16::try_from(objects.len())
                .map_err(|_| anyhow::anyhow!("too many movie objects"))?;
            scene_aux_indices[feature_ordinal].push(index);
            objects.push(vec![
                play_pl_mark(ids.feature_playback[feature_ordinal], (scene + 1) as u16),
                jump_title(ids.feature_main[feature_ordinal]),
            ]);
        }
    }
    Ok(MovieGraph {
        first_play_object,
        top_menu_object,
        scene_aux_indices,
        objects,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hdmv::if_gpr_equal;
    use crate::project::{AudioMode, AudioTrackConfig, DiscMode, MenuConfig, SubtitleTrackConfig};
    use std::path::PathBuf;

    fn base_project() -> Project {
        let mut project = Project {
            name: "Test".to_string(),
            output: PathBuf::from("out"),
            menu: MenuConfig::default(),
            encoding: Default::default(),
            disc_mode: DiscMode::Movie,
            series: None,
            special_features: false,
            setup_menu: SetupMenuMode::Auto,
            titles: Vec::new(),
        };
        let mut first = TitleConfig::new("Feature", "feature.mp4");
        first
            .audio
            .push(AudioTrackConfig::new(0, "eng", Some(448_000)));
        project.titles.push(first);
        project
    }

    fn special(name: &str) -> TitleConfig {
        let mut title = TitleConfig::new(name, format!("{name}.mp4"));
        title.kind = ClipKind::SpecialFeature;
        title
    }

    #[test]
    fn classification_and_active_flags_follow_kinds() {
        let mut project = base_project();
        project.titles.push(special("Bloopers"));
        project
            .titles
            .push(TitleConfig::new("Second", "second.mp4"));
        assert_eq!(feature_indices(&project), vec![0, 2]);
        assert_eq!(special_feature_indices(&project), vec![1]);
        assert_eq!(feature_ordinal(&project, 2), 1);
        assert_eq!(special_ordinal(&project, 1), 0);
        assert!(!special_features_active(&project));
        project.special_features = true;
        assert!(special_features_active(&project));
        assert_eq!(special_feature_pages(&project), 1);
        assert_eq!(special_feature_title(&project, 1, 0), "Bloopers");
    }

    #[test]
    fn setup_menu_policy_and_options_use_main_features_only() {
        let mut project = base_project();
        // Auto: one audio track and no subtitles -> not needed.
        assert!(!setup_menu_active(&project));
        project.setup_menu = SetupMenuMode::On;
        assert!(setup_menu_active(&project));
        project.setup_menu = SetupMenuMode::Off;
        assert!(!setup_menu_active(&project));

        project.setup_menu = SetupMenuMode::Auto;
        project.titles[0]
            .subtitles
            .push(SubtitleTrackConfig::new("en.srt", "eng"));
        assert!(setup_menu_active(&project));

        // A special feature with extra tracks does not trigger Auto setup.
        let mut project = base_project();
        let mut bonus = special("Bonus");
        bonus
            .audio
            .push(AudioTrackConfig::new(1, "spa", Some(192_000)));
        bonus
            .subtitles
            .push(SubtitleTrackConfig::new("bonus.srt", "eng"));
        project.titles.push(bonus);
        assert!(!setup_menu_active(&project));

        // Explicit second audio + subtitles produce options from the feature.
        let mut second = AudioTrackConfig::new(1, "spa", Some(192_000));
        second.mode = AudioMode::Copy;
        project.titles[0].audio.push(second);
        project.titles[0]
            .subtitles
            .push(SubtitleTrackConfig::new("en.sup", "eng"));
        assert!(setup_menu_active(&project));
        let audio = setup_audio_options(&project);
        assert_eq!(audio.len(), 2);
        assert_eq!(audio[0].stream, 1);
        assert!(audio[0].label.contains("English"));
        assert!(audio[1].label.contains("Spanish"));
        let subs = setup_subtitle_options(&project);
        assert_eq!(subs[0].stream, 0);
        assert_eq!(subs[0].label, "Subtitles Off");
        assert_eq!(subs[1].stream, 1);
        assert!(subs[1].label.contains("English"));
    }

    #[test]
    fn movie_ids_match_legacy_when_extras_are_absent() {
        let ids = allocate_movie_menu_ids(3, 0, false).unwrap();
        assert_eq!(ids.feature_playback, vec![1, 4, 7]);
        assert_eq!(ids.feature_main, vec![2, 5, 8]);
        assert_eq!(ids.feature_scenes, vec![3, 6, 9]);
        assert_eq!(ids.title_list, Some(10));
        assert_eq!(ids.total_playlists, 10);
        assert!(ids.special_playback.is_empty());
        assert!(ids.setup_menu.is_none());
        let single = allocate_movie_menu_ids(1, 0, false).unwrap();
        assert_eq!(single.total_playlists, 3);
        assert_eq!(single.root_title(), 2);
    }

    #[test]
    fn movie_scene_pagination_appends_extra_pages_without_shifting_legacy_ids() {
        let legacy = allocate_movie_menu_ids(1, 0, true).unwrap();
        assert_eq!(legacy.feature_scenes, vec![3]);
        assert_eq!(legacy.setup_menu, Some(4));
        assert_eq!(legacy.total_playlists, 4);
        assert_eq!(legacy.scene_page(0, 0), Some(3));
        assert_eq!(legacy.scene_page(0, 1), None);

        let paged = allocate_movie_menu_ids_with_scene_pages(1, 0, true, &[2]).unwrap();
        assert_eq!(paged.feature_scenes, vec![3]);
        assert_eq!(paged.setup_menu, Some(4));
        assert_eq!(paged.feature_scene_extra_pages, vec![vec![5]]);
        assert_eq!(paged.total_playlists, 5);
        assert_eq!(paged.scene_page(0, 0), Some(3));
        assert_eq!(paged.scene_page(0, 1), Some(5));
    }

    #[test]
    fn movie_ids_and_graph_route_special_clips_back_to_their_page() {
        let ids = allocate_movie_menu_ids(2, 5, true).unwrap();
        // Legacy feature/title-list IDs stay stable; extras follow.
        assert_eq!(ids.feature_main, vec![2, 5]);
        assert_eq!(ids.title_list, Some(7));
        assert_eq!(ids.special_playback, vec![8, 9, 10, 11, 12]);
        assert_eq!(ids.special_pages, vec![13, 14]);
        assert_eq!(ids.setup_menu, Some(15));
        assert_eq!(ids.total_playlists, 15);
        assert_eq!(ids.special_page_for_clip(0), 13);
        assert_eq!(ids.special_page_for_clip(3), 13);
        assert_eq!(ids.special_page_for_clip(4), 14);

        let graph = build_movie_graph(&ids, &[2, 0]).unwrap();
        assert_eq!(graph.first_play_object, 15);
        assert_eq!(graph.top_menu_object, 16);
        assert_eq!(graph.objects[15], vec![jump_title(ids.root_title())]);
        assert_eq!(graph.objects[16], vec![jump_title(ids.root_title())]);
        // Special clip 5 (index 4) returns to page 14.
        assert_eq!(graph.objects[11], vec![play_pl(12), jump_title(14)]);
        // Feature 1 scene helpers return to its main menu.
        assert_eq!(graph.scene_aux_indices[0], vec![17, 18]);
        assert_eq!(graph.objects[17], vec![play_pl_mark(1, 1), jump_title(2)]);
        assert_eq!(graph.objects[18], vec![play_pl_mark(1, 2), jump_title(2)]);
        assert!(graph.scene_aux_indices[1].is_empty());
        // Special playback objects do not use GPR0 / Play All branching.
        assert!(
            graph.objects[10]
                .iter()
                .all(|cmd| *cmd != if_gpr_equal(0, 1))
        );
    }

    #[test]
    fn setup_commands_encode_setstream_and_reenter_setup() {
        let audio = setup_audio_button_commands(2, 17);
        assert_eq!(audio.len(), 2);
        assert_eq!(
            audio[0],
            [0x51, 0xC0, 0x00, 0x01, 0x80, 0x02, 0x00, 0x00, 0, 0, 0, 0]
        );
        assert_eq!(audio[1], jump_title(17));
        let sub_on = setup_subtitle_button_commands(3, 17);
        assert_eq!(
            sub_on[0],
            [0x51, 0xC0, 0x00, 0x01, 0x00, 0x00, 0xC0, 0x03, 0, 0, 0, 0]
        );
        let sub_off = setup_subtitle_button_commands(0, 17);
        assert_eq!(
            sub_off[0],
            [0x51, 0xC0, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0, 0, 0, 0]
        );
        assert_eq!(setup_back_commands(7), vec![jump_title(7)]);
    }

    fn coreless_eac3_info() -> MediaInfo {
        MediaInfo {
            duration: 60.0,
            width: 1920,
            height: 1080,
            fps: Some((24000, 1001)),
            avg_frame_rate: Some((24000, 1001)),
            sample_aspect_ratio: Some("1:1".to_string()),
            field_order: Some("progressive".to_string()),
            has_audio: true,
            audio_streams: vec![crate::media::AudioStreamInfo {
                codec: "eac3".to_string(),
                profile: Some("Dolby Digital Plus + Dolby Atmos".to_string()),
                channels: 6,
                channel_layout: Some("5.1".to_string()),
                sample_rate: Some(48_000),
                bit_depth: None,
                bit_rate: Some(640_000),
                language: Some("eng".to_string()),
                title: None,
                eac3_core_kbps: Some(0),
                has_ac3_core: false,
            }],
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

    #[test]
    fn setup_options_reflect_expanded_coreless_eac3_streams_and_labels() {
        use crate::project::Eac3CompatMode;

        let mut project = base_project();
        let info = coreless_eac3_info();
        let infos = vec![Some(info.clone())];
        let plans = resolve_audio_plans_for_media(&project, &infos);
        let refs: Vec<Option<&[ResolvedAudio]>> =
            plans.iter().map(|plan| plan.as_deref()).collect();

        // One configured coreless E-AC-3 rule expands to AC-3 compat + E-AC-3,
        // so Auto setup becomes active and exposes both streams/labels.
        assert!(setup_menu_active_with_plans(&project, &refs));
        assert!(setup_menu_active_with_media(&project, &infos));
        let options = setup_audio_options_with_plans(&project, &refs);
        assert_eq!(options.len(), 2);
        assert_eq!(options[0].stream, 1);
        assert_eq!(options[0].label, "English — AC-3 5.1 (Compat)");
        assert_eq!(options[1].stream, 2);
        assert_eq!(options[1].label, "English — E-AC-3 5.1");
        let media_options = setup_audio_options_with_media(&project, &infos);
        assert_eq!(media_options, options);

        // Keep-only: one E-AC-3 stream, no Auto Setup unless something else
        // triggers it; label stays E-AC-3.
        project.titles[0].audio[0].coreless_eac3_policy = Eac3CompatMode::KeepEac3Only;
        let plans = resolve_audio_plans_for_media(&project, &infos);
        let refs: Vec<Option<&[ResolvedAudio]>> =
            plans.iter().map(|plan| plan.as_deref()).collect();
        assert!(!setup_menu_active_with_plans(&project, &refs));
        let options = setup_audio_options_with_plans(&project, &refs);
        assert_eq!(options.len(), 1);
        assert_eq!(options[0].label, "English — E-AC-3 5.1");

        // Transcode-only: one AC-3 compatibility stream.
        project.titles[0].audio[0].coreless_eac3_policy = Eac3CompatMode::TranscodeAc3;
        let plans = resolve_audio_plans_for_media(&project, &infos);
        let refs: Vec<Option<&[ResolvedAudio]>> =
            plans.iter().map(|plan| plan.as_deref()).collect();
        assert!(!setup_menu_active_with_plans(&project, &refs));
        let options = setup_audio_options_with_plans(&project, &refs);
        assert_eq!(options.len(), 1);
        assert_eq!(options[0].label, "English — AC-3 5.1 (Compat)");
    }
}
