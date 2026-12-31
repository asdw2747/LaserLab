use anyhow::{Result, bail};
use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use crate::features::{SPECIAL_FEATURES_PER_PAGE, feature_indices};
use crate::hdmv::{if_gpr_equal, jump_object, jump_title, play_pl, play_pl_mark, set_gpr};
use crate::menu::{self, SeriesMenuIds};
use crate::project::{
    MAX_SERIES_EPISODES, Project, SubtitleTrackConfig, TitleConfig, normalize_lang,
};

/// Compare two names using natural numeric ordering (`E2` before `E10`).
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let (mut i, mut j) = (0usize, 0usize);
    while i < a.len() && j < b.len() {
        if a[i].is_ascii_digit() && b[j].is_ascii_digit() {
            let si = i;
            while i < a.len() && a[i].is_ascii_digit() {
                i += 1;
            }
            let sj = j;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            let na: String = a[si..i].iter().collect();
            let nb: String = b[sj..j].iter().collect();
            let ta = na.trim_start_matches('0');
            let tb = nb.trim_start_matches('0');
            let ord = ta
                .len()
                .cmp(&tb.len())
                .then_with(|| ta.cmp(tb))
                .then_with(|| na.len().cmp(&nb.len()));
            if ord != Ordering::Equal {
                return ord;
            }
            continue;
        }
        let ca = a[i].to_ascii_lowercase();
        let cb = b[j].to_ascii_lowercase();
        if ca != cb {
            return ca.cmp(&cb);
        }
        i += 1;
        j += 1;
    }
    (a.len() - i).cmp(&(b.len() - j)).then_with(|| {
        let sa: String = a.iter().collect();
        let sb: String = b.iter().collect();
        sa.cmp(&sb)
    })
}

pub fn sort_episode_paths(paths: &mut [PathBuf]) {
    paths.sort_by(|a, b| natural_cmp(&a.to_string_lossy(), &b.to_string_lossy()));
}

fn parse_season_episode_pattern(lower: &[char]) -> Option<(usize, usize, u32)> {
    // Patterns: S01E02, S1 E2, 1x02 (with optional separators).
    let n = lower.len();
    let mut i = 0usize;
    while i < n {
        if lower[i] == 's' && (i == 0 || !lower[i - 1].is_ascii_alphanumeric()) {
            let mut j = i + 1;
            let start_s = j;
            while j < n && lower[j].is_ascii_digit() {
                j += 1;
            }
            if j > start_s {
                let mut k = j;
                while k < n && matches!(lower[k], ' ' | '.' | '_' | '-') {
                    k += 1;
                }
                if k < n && lower[k] == 'e' {
                    let start_e = k + 1;
                    let mut e = start_e;
                    while e < n && lower[e].is_ascii_digit() {
                        e += 1;
                    }
                    if e > start_e {
                        let num: u32 = lower[start_e..e].iter().collect::<String>().parse().ok()?;
                        return Some((i, e, num));
                    }
                }
            }
        }
        if lower[i].is_ascii_digit() && (i == 0 || !lower[i - 1].is_ascii_alphanumeric()) {
            let start_s = i;
            let mut j = i;
            while j < n && lower[j].is_ascii_digit() {
                j += 1;
            }
            if j < n && lower[j] == 'x' {
                let start_e = j + 1;
                let mut e = start_e;
                while e < n && lower[e].is_ascii_digit() {
                    e += 1;
                }
                if e > start_e {
                    let num: u32 = lower[start_e..e].iter().collect::<String>().parse().ok()?;
                    return Some((start_s, e, num));
                }
            }
        }
        i += 1;
    }
    None
}

/// Extract an episode number and a cleaned, human-readable episode title from
/// a video filename.
pub fn parse_episode_filename(path: &Path) -> (Option<u32>, String) {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let lower: Vec<char> = stem.chars().map(|c| c.to_ascii_lowercase()).collect();
    let (number, marker) = match parse_season_episode_pattern(&lower) {
        Some((start, end, num)) => (Some(num), Some((start, end))),
        None => (None, None),
    };
    // Blank everything up to the end of the episode marker: this drops the
    // series-name prefix along with S01E02 / 1x02 so only the episode title
    // remains. Files without a marker keep their whole stem.
    let mut remaining = String::new();
    for (idx, ch) in stem.chars().enumerate() {
        if let Some((_, end)) = marker
            && idx < end
        {
            remaining.push(' ');
        } else {
            remaining.push(ch);
        }
    }
    let tags = [
        "1080p", "720p", "2160p", "480p", "576p", "4k", "uhd", "x264", "x265", "h264", "h265",
        "hevc", "avc", "web-dl", "webdl", "webrip", "bluray", "blu-ray", "brrip", "bdrip", "xvid",
        "divx", "aac", "ac3", "eac3", "dts", "dtshd", "truehd", "hdr", "hdr10", "dv", "sdr",
        "10bit", "8bit", "proper", "repack", "remux", "internal", "multi", "web", "dl", "webdl",
        "blu", "ray", "hd", "hdtv", "pdtv", "dvdrip", "hdrip",
    ];
    let mut words = Vec::new();
    for raw in remaining.split(|c: char| {
        c.is_whitespace() || matches!(c, '.' | '_' | '-' | '(' | ')' | '[' | ']' | '{' | '}')
    }) {
        let cleaned: String = raw
            .chars()
            .filter(|c| c.is_alphanumeric() || matches!(c, '\'' | '&'))
            .collect();
        if cleaned.is_empty() {
            continue;
        }
        let lower_word = cleaned.to_ascii_lowercase();
        if tags.contains(&lower_word.as_str()) {
            continue;
        }
        if lower_word.len() <= 2 && lower_word.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let mut chars = cleaned.chars();
        let first = chars.next().unwrap().to_uppercase().collect::<String>();
        let rest = chars.as_str().to_ascii_lowercase();
        words.push(format!("{first}{rest}"));
    }
    (number, words.join(" ").trim().to_string())
}

fn two_letter_language(code: &str) -> Option<&'static str> {
    Some(match code.to_ascii_lowercase().as_str() {
        "en" => "eng",
        "es" => "spa",
        "fr" => "fra",
        "de" => "deu",
        "it" => "ita",
        "pt" => "por",
        "nl" => "nld",
        "sv" => "swe",
        "no" | "nb" => "nor",
        "da" => "dan",
        "fi" => "fin",
        "pl" => "pol",
        "cs" => "ces",
        "sk" => "slk",
        "hu" => "hun",
        "ro" => "ron",
        "tr" => "tur",
        "ru" => "rus",
        "uk" => "ukr",
        "el" => "ell",
        "he" => "heb",
        "ar" => "ara",
        "hi" => "hin",
        "ja" => "jpn",
        "ko" => "kor",
        "zh" => "zho",
        _ => return None,
    })
}

fn language_from_stem_suffix(suffix: &str) -> Option<String> {
    let suffix = suffix.trim_start_matches(['.', '_', '-']);
    if suffix.is_empty() {
        return Some("eng".to_string());
    }
    if let Ok(lang) = normalize_lang(suffix) {
        return Some(lang);
    }
    two_letter_language(suffix).map(str::to_string)
}

/// Find same-basename sidecar `.srt`/`.sup` subtitles for an episode video.
pub fn sidecar_subtitles_for(video: &Path) -> Vec<SubtitleTrackConfig> {
    let Some(dir) = video.parent() else {
        return Vec::new();
    };
    let Some(stem) = video.file_stem().and_then(|s| s.to_str()) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let stem_lower = stem.to_ascii_lowercase();
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase());
        if !matches!(ext.as_deref(), Some("srt") | Some("sup")) {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let file_stem_lower = stem.to_ascii_lowercase();
        let language = if file_stem_lower == stem_lower {
            Some("eng".to_string())
        } else if let Some(rest) = file_stem_lower
            .strip_prefix(&format!("{stem_lower}."))
            .or_else(|| file_stem_lower.strip_prefix(&format!("{stem_lower}_")))
            .or_else(|| file_stem_lower.strip_prefix(&format!("{stem_lower}-")))
        {
            language_from_stem_suffix(rest)
        } else {
            None
        };
        if let Some(language) = language {
            found.push((path, language));
        }
    }
    found.sort_by(|a, b| natural_cmp(&a.0.to_string_lossy(), &b.0.to_string_lossy()));
    found
        .into_iter()
        .map(|(path, language)| SubtitleTrackConfig::new(path, language))
        .collect()
}

/// Create episode title entries from selected files after natural sorting.
/// Existing episodes are not modified.
pub fn build_episode_titles(paths: &[PathBuf], existing_count: usize) -> Vec<TitleConfig> {
    let mut sorted = paths.to_vec();
    sort_episode_paths(&mut sorted);
    let fallback_start = existing_count as u32 + 1;
    sorted
        .into_iter()
        .enumerate()
        .map(|(i, path)| {
            let (parsed_number, cleaned) = parse_episode_filename(&path);
            let number = parsed_number.unwrap_or(fallback_start + i as u32);
            let title_text = if cleaned.is_empty() {
                format!("Episode {number}")
            } else {
                cleaned
            };
            let mut title = TitleConfig::new(title_text.clone(), &path);
            title.episode_number = Some(number);
            title.episode_title = Some(title_text);
            title.subtitles = sidecar_subtitles_for(&path);
            title
        })
        .collect()
}

/// Play All button command list: GPR0=1 then jump to Episode 1.
pub fn play_all_commands(first_episode: u16) -> Vec<[u8; 12]> {
    vec![set_gpr(0, 1), jump_title(first_episode)]
}

/// Episodes / grid buttons: GPR0=0 then jump to the target title.
pub fn normal_play_commands(target_title: u16) -> Vec<[u8; 12]> {
    vec![set_gpr(0, 0), jump_title(target_title)]
}

/// First Play / Top Menu: reset GPR0=0 and return to Series Main.
pub fn reset_to_series_main_commands(series_main: u16) -> Vec<[u8; 12]> {
    vec![set_gpr(0, 0), jump_title(series_main)]
}

/// MovieObject for an episode playlist: play it, then inspect GPR0.
///
/// GPR0 == 1 continues to the next episode (or the cleanup object after the
/// final episode); GPR0 == 0 returns to the episode's Select page.
pub fn episode_playback_object(
    playlist_id: u16,
    next_episode: Option<u16>,
    cleanup_object: u16,
    page_title: u16,
) -> Vec<[u8; 12]> {
    let mut commands = vec![play_pl(playlist_id), if_gpr_equal(0, 1)];
    match next_episode {
        Some(next) => commands.push(jump_title(next)),
        None => commands.push(jump_object(cleanup_object)),
    }
    commands.push(jump_title(page_title));
    commands
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeriesGraph {
    pub first_play_object: u16,
    pub top_menu_object: u16,
    pub cleanup_object: u16,
    /// One entry per episode (parallel to the episode list): object indices of
    /// the per-scene playback helpers. Empty when submenus are disabled or the
    /// episode has no scenes.
    pub scene_aux_indices: Vec<Vec<u16>>,
    pub objects: Vec<Vec<[u8; 12]>>,
}

/// Build the series HDMV MovieObject graph from the allocated menu IDs.
///
/// Object indices `0..total_playlists` map 1:1 to playlists
/// `1..=total_playlists` (and therefore to titles `1..=total_playlists`).
/// First Play, Top Menu, the final Play All cleanup helper, and the optional
/// per-scene playback helpers follow.
pub fn build_series_graph(
    ids: &SeriesMenuIds,
    per_page: usize,
    submenus: bool,
    scene_counts: &[usize],
) -> Result<SeriesGraph> {
    let n = ids.episodes.len();
    if scene_counts.len() != n {
        bail!("internal error: scene count does not match episode count");
    }
    if ids.pages.is_empty() {
        bail!("internal error: series menu needs at least one episode page");
    }
    let base = ids.total_playlists as usize;
    if base < n {
        bail!("internal error: invalid series playlist allocation");
    }
    let to_u16 = |value: usize| {
        u16::try_from(value).map_err(|_| anyhow::anyhow!("too many series movie objects"))
    };
    let first_play_object = to_u16(base)?;
    let top_menu_object = to_u16(base + 1)?;
    let cleanup_object = to_u16(base + 2)?;

    let mut objects: Vec<Vec<[u8; 12]>> = Vec::new();
    for playlist_id in 1..=ids.total_playlists {
        if let Some(ep_index) = ids.episodes.iter().position(|id| *id == playlist_id) {
            let page = menu::page_of_episode(ep_index, per_page);
            let page_id = *ids.pages.get(page).ok_or_else(|| {
                anyhow::anyhow!("episode {} maps to a missing page", ep_index + 1)
            })?;
            objects.push(episode_playback_object(
                playlist_id,
                ids.episodes.get(ep_index + 1).copied(),
                cleanup_object,
                page_id,
            ));
        } else if let Some(special_ord) = ids
            .special_playback
            .iter()
            .position(|id| *id == playlist_id)
        {
            // Bonus clip playback returns to the Special Features page that
            // contains it; it does not participate in Play All / GPR0 chaining.
            let page = *ids
                .special_pages
                .get(special_ord / SPECIAL_FEATURES_PER_PAGE)
                .ok_or_else(|| anyhow::anyhow!("special feature clip maps to a missing page"))?;
            objects.push(vec![play_pl(playlist_id), jump_title(page)]);
        } else {
            // Series Main, episode pages, detail pages, scene grids, Special
            // Features pages and Setup simply play their menu playlist;
            // button commands drive navigation.
            objects.push(vec![play_pl(playlist_id)]);
        }
    }
    if objects.len() != base {
        bail!("internal error: series base object count mismatch");
    }
    // First Play, Top Menu, and the Play All final cleanup object all reset
    // GPR0 and return to the Series Main menu.
    for _ in 0..3 {
        objects.push(reset_to_series_main_commands(ids.series_main));
    }

    let mut scene_aux_indices = vec![Vec::new(); n];
    if submenus {
        for (i, count) in scene_counts.iter().copied().enumerate() {
            if count == 0 {
                continue;
            }
            let detail_id =
                ids.details.get(i).copied().flatten().ok_or_else(|| {
                    anyhow::anyhow!("episode {} is missing a detail playlist", i + 1)
                })?;
            let playlist_id = *ids
                .episodes
                .get(i)
                .ok_or_else(|| anyhow::anyhow!("episode {} is missing a playlist", i + 1))?;
            for k in 0..count {
                let index = to_u16(objects.len())?;
                scene_aux_indices[i].push(index);
                let mark = u16::try_from(k + 1)
                    .map_err(|_| anyhow::anyhow!("episode {} has too many scenes", i + 1))?;
                objects.push(vec![play_pl_mark(playlist_id, mark), jump_title(detail_id)]);
            }
        }
    }

    Ok(SeriesGraph {
        first_play_object,
        top_menu_object,
        cleanup_object,
        scene_aux_indices,
        objects,
    })
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct RulePropagationReport {
    pub audio_episodes: usize,
    pub subtitle_tracks_updated: usize,
    pub chapter_episodes: usize,
    pub warnings: Vec<String>,
}

/// Copy Episode 1's audio rules, subtitle style/language rules (keeping each
/// episode's own subtitle files), and proportional chapter markers.
pub fn apply_episode_rules(
    project: &mut Project,
    durations: &[Option<f64>],
) -> Result<RulePropagationReport> {
    let features = feature_indices(project);
    if features.len() < 2 {
        bail!("need at least two episodes to apply Episode 1 rules");
    }
    let first_index = features[0];
    let first = project.titles[first_index].clone();
    if first.audio.len() > crate::project::MAX_AUDIO_TRACKS {
        bail!("Episode 1 has too many audio tracks");
    }
    let mut report = RulePropagationReport::default();
    let first_scene_fractions: Vec<f64> = match durations.get(first_index).copied().flatten() {
        Some(base_duration) if base_duration.is_finite() && base_duration > 0.0 => first
            .scene_chapters()
            .iter()
            .filter(|t| t.is_finite() && **t > 0.0 && **t < base_duration)
            .map(|t| t / base_duration)
            .collect(),
        _ => Vec::new(),
    };
    if !first.scene_chapters().is_empty() && first_scene_fractions.is_empty() {
        report.warnings.push(
            "Episode 1 has no usable duration; chapter times were not propagated.".to_string(),
        );
    }
    for (ordinal, &title_index) in features.iter().enumerate().skip(1) {
        let title = &mut project.titles[title_index];
        title.audio = first.audio.clone();
        report.audio_episodes += 1;

        for (k, target_sub) in title.subtitles.iter_mut().enumerate() {
            let source = first.subtitles.get(k).or_else(|| {
                first
                    .subtitles
                    .iter()
                    .find(|source| source.language == target_sub.language)
            });
            if let Some(source) = source {
                target_sub.language = source.language.clone();
                target_sub.font_size = source.font_size;
                target_sub.position = source.position;
                target_sub.outline = source.outline;
                target_sub.margin = source.margin;
                target_sub.text_color = source.text_color;
                target_sub.outline_color = source.outline_color;
                report.subtitle_tracks_updated += 1;
            }
        }

        if !first_scene_fractions.is_empty() {
            let Some(duration) = durations.get(title_index).copied().flatten() else {
                report.warnings.push(format!(
                    "Episode {} has no known duration; chapters left unchanged.",
                    ordinal + 1
                ));
                continue;
            };
            if !duration.is_finite() || duration <= 0.0 {
                report.warnings.push(format!(
                    "Episode {} has an invalid duration; chapters left unchanged.",
                    ordinal + 1
                ));
                continue;
            }
            let mut chapters = vec![0.0];
            for fraction in &first_scene_fractions {
                let t = ((fraction * duration) * 1000.0).round() / 1000.0;
                if t >= crate::scenes::MIN_SCENE_GAP
                    && t < duration - crate::scenes::END_MARGIN
                    && chapters
                        .last()
                        .is_none_or(|prev| t - prev >= crate::scenes::MIN_SCENE_GAP)
                {
                    chapters.push(t);
                }
            }
            chapters.truncate(crate::scenes::MAX_CHAPTERS);
            title.chapters = chapters;
            title.scene_titles = vec![String::new(); title.chapters.len()];
            title.sync_scene_titles();
            report.chapter_episodes += 1;
        }
    }
    if features.len() > MAX_SERIES_EPISODES {
        report.warnings.push(format!(
            "Series has {} episodes; the supported maximum is {MAX_SERIES_EPISODES}.",
            features.len()
        ));
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pgs::SubtitlePosition;
    use crate::project::{AudioCodec, AudioMode, AudioTrackConfig};

    #[test]
    fn natural_sort_orders_episodes_numerically() {
        let mut files: Vec<PathBuf> = [
            "Show.S01E10.mkv",
            "Show.S01E2.mkv",
            "Show.S01E1.mkv",
            "Show.S01E03.mkv",
        ]
        .into_iter()
        .map(PathBuf::from)
        .collect();
        sort_episode_paths(&mut files);
        let names: Vec<String> = files
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert_eq!(
            names,
            vec![
                "Show.S01E1.mkv",
                "Show.S01E2.mkv",
                "Show.S01E03.mkv",
                "Show.S01E10.mkv"
            ]
        );
    }

    #[test]
    fn parses_episode_numbers_and_cleans_titles() {
        let (num, title) = parse_episode_filename(Path::new(
            "Series.Name.S02E03.The_Big.Idea.1080p.WEB-DL.x264.mkv",
        ));
        assert_eq!(num, Some(3));
        assert_eq!(title, "The Big Idea");
        let (num, title) = parse_episode_filename(Path::new("1x07 - pilot.mkv"));
        assert_eq!(num, Some(7));
        assert_eq!(title, "Pilot");
        let (num, title) = parse_episode_filename(Path::new("clip without marker.mkv"));
        assert_eq!(num, None);
        assert_eq!(title, "Clip Without Marker");
    }

    #[test]
    fn batch_add_populates_titles_and_sidecars() {
        let dir = tempfile::tempdir().unwrap();
        let p1 = dir.path().join("Show.S01E02.Second.mp4");
        let p2 = dir.path().join("Show.S01E01.First.mp4");
        std::fs::write(&p1, b"x").unwrap();
        std::fs::write(&p2, b"x").unwrap();
        std::fs::write(dir.path().join("Show.S01E01.First.srt"), "").unwrap();
        std::fs::write(dir.path().join("Show.S01E01.First.spa.sup"), "").unwrap();
        let episodes = build_episode_titles(&[p1, p2], 0);
        assert_eq!(episodes.len(), 2);
        assert_eq!(episodes[0].episode_number, Some(1));
        assert_eq!(episodes[0].episode_title.as_deref(), Some("First"));
        assert_eq!(episodes[0].subtitles.len(), 2);
        assert_eq!(episodes[0].subtitles[0].language, "spa");
        assert_eq!(episodes[0].subtitles[1].language, "eng");
        assert_eq!(episodes[1].episode_number, Some(2));

        let fallback = build_episode_titles(
            &[
                dir.path().join("S01E05.Fifth.mp4"),
                dir.path().join("extra.mp4"),
            ],
            1,
        );
        assert_eq!(fallback[0].episode_number, Some(2));
        assert_eq!(fallback[1].episode_number, Some(5));
    }

    #[test]
    fn propagation_copies_audio_subtitle_rules_and_chapters() {
        let dir = tempfile::tempdir().unwrap();
        let mut project = Project {
            name: "Series".to_string(),
            output: dir.path().join("out"),
            menu: Default::default(),
            encoding: Default::default(),
            disc_mode: crate::project::DiscMode::Series,
            series: Some(crate::project::SeriesConfig::new("Show")),
            special_features: false,
            setup_menu: crate::project::SetupMenuMode::Auto,
            titles: Vec::new(),
        };
        let mut ep1 = TitleConfig::new("First", "one.mkv");
        ep1.audio.push(AudioTrackConfig {
            source: 1,
            language: "spa".to_string(),
            bitrate: Some(448_000),
            mode: AudioMode::Encode,
            codec: AudioCodec::Ac3,
            coreless_eac3_policy: Default::default(),
        });
        let mut sub1 = SubtitleTrackConfig::new("ep1.srt", "eng");
        sub1.font_size = Some(60);
        sub1.position = Some(SubtitlePosition::Top);
        sub1.text_color = Some([250, 220, 100]);
        ep1.subtitles.push(sub1);
        ep1.chapters = vec![0.0, 60.0, 120.0];
        let mut ep2 = TitleConfig::new("Second", "two.mkv");
        let mut sub2 = SubtitleTrackConfig::new("ep2.srt", "eng");
        sub2.font_size = Some(40);
        ep2.subtitles.push(sub2);
        ep2.chapters = vec![0.0, 10.0];
        project.titles = vec![ep1, ep2];
        let report = apply_episode_rules(&mut project, &[Some(300.0), Some(150.0)]).unwrap();
        assert_eq!(report.audio_episodes, 1);
        assert_eq!(report.subtitle_tracks_updated, 1);
        assert_eq!(report.chapter_episodes, 1);
        assert_eq!(project.titles[1].audio.len(), 1);
        assert_eq!(project.titles[1].audio[0].language, "spa");
        assert_eq!(
            project.titles[1].subtitles[0].file,
            PathBuf::from("ep2.srt")
        );
        assert_eq!(project.titles[1].subtitles[0].font_size, Some(60));
        assert_eq!(
            project.titles[1].subtitles[0].position,
            Some(SubtitlePosition::Top)
        );
        assert_eq!(project.titles[1].chapters, vec![0.0, 30.0, 60.0]);
    }

    #[test]
    fn series_playback_commands_encode_gpr0_state_machine() {
        use crate::hdmv::{if_gpr_equal, jump_object, jump_title, play_pl, set_gpr};

        assert_eq!(play_all_commands(1), vec![set_gpr(0, 1), jump_title(1)]);
        assert_eq!(normal_play_commands(5), vec![set_gpr(0, 0), jump_title(5)]);
        assert_eq!(
            reset_to_series_main_commands(4),
            vec![set_gpr(0, 0), jump_title(4)]
        );

        let first = episode_playback_object(1, Some(2), 14, 5);
        assert_eq!(
            first,
            vec![play_pl(1), if_gpr_equal(0, 1), jump_title(2), jump_title(5)]
        );
        let last = episode_playback_object(3, None, 14, 5);
        assert_eq!(
            last,
            vec![
                play_pl(3),
                if_gpr_equal(0, 1),
                jump_object(14),
                jump_title(5)
            ]
        );
        // Sanity-check the compare byte layout (0x48 0x40 0x02 0x00, GPR, value).
        assert_eq!(first[1], [0x48, 0x40, 0x02, 0x00, 0, 0, 0, 0, 0, 0, 0, 1]);
        assert_eq!(last[2], jump_object(14));
    }

    #[test]
    fn series_graph_links_pages_submenus_scenes_and_cleanup() {
        use crate::hdmv::{jump_object, jump_title, play_pl, play_pl_mark};
        use crate::menu::{allocate_series_ids, page_count, page_of_episode};

        for &(episodes, per_page) in &[
            (1usize, 4usize),
            (4, 4),
            (6, 4),
            (6, 6),
            (10, 4),
            (10, 6),
            (24, 4),
            (24, 6),
        ] {
            for submenus in [false, true] {
                let pages = page_count(episodes, per_page);
                let scene_counts: Vec<usize> = (0..episodes)
                    .map(|i| if i % 3 == 0 { 2 } else { i % 2 })
                    .collect();
                let has_scenes: Vec<bool> = scene_counts.iter().map(|c| *c > 0).collect();
                let ids = allocate_series_ids(episodes, pages, submenus, &has_scenes);
                let graph = build_series_graph(&ids, per_page, submenus, &scene_counts).unwrap();
                let scene_objects: usize = if submenus {
                    scene_counts.iter().sum()
                } else {
                    0
                };
                assert_eq!(
                    graph.first_play_object as usize,
                    ids.total_playlists as usize
                );
                assert_eq!(graph.top_menu_object, graph.first_play_object + 1);
                assert_eq!(graph.cleanup_object, graph.first_play_object + 2);
                assert_eq!(
                    graph.objects.len(),
                    ids.total_playlists as usize + 3 + scene_objects,
                    "{episodes} episodes, {per_page}/page, submenus {submenus}"
                );

                // Episodes play their own playlist, then branch on GPR0.
                for (i, ep_id) in ids.episodes.iter().copied().enumerate() {
                    let obj = &graph.objects[ep_id as usize - 1];
                    let page_id = ids.pages[page_of_episode(i, per_page)];
                    assert_eq!(obj[0], play_pl(ep_id));
                    assert_eq!(obj[1], if_gpr_equal(0, 1));
                    if i + 1 < episodes {
                        assert_eq!(obj[2], jump_title(ids.episodes[i + 1]));
                    } else {
                        assert_eq!(obj[2], jump_object(graph.cleanup_object));
                    }
                    assert_eq!(obj[3], jump_title(page_id));
                    assert_eq!(obj.len(), 4);
                }

                // Menu objects simply play their menu playlist.
                assert_eq!(
                    graph.objects[ids.series_main as usize - 1],
                    vec![play_pl(ids.series_main)]
                );
                for page_id in &ids.pages {
                    assert_eq!(
                        graph.objects[*page_id as usize - 1],
                        vec![play_pl(*page_id)]
                    );
                }

                // First Play, Top Menu and the Play All cleanup reset GPR0.
                for object in [
                    graph.first_play_object,
                    graph.top_menu_object,
                    graph.cleanup_object,
                ] {
                    assert_eq!(
                        graph.objects[object as usize],
                        reset_to_series_main_commands(ids.series_main)
                    );
                }

                // Optional detail pages, scene grids and scene helpers.
                let mut next = graph.cleanup_object as usize + 1;
                for i in 0..episodes {
                    let expected = if submenus { scene_counts[i] } else { 0 };
                    assert_eq!(graph.scene_aux_indices[i].len(), expected);
                    if submenus {
                        let detail_id = ids.details[i].unwrap();
                        assert_eq!(
                            graph.objects[detail_id as usize - 1],
                            vec![play_pl(detail_id)]
                        );
                        if scene_counts[i] > 0 {
                            let grid_id = ids.scene_grids[i].unwrap();
                            assert_eq!(graph.objects[grid_id as usize - 1], vec![play_pl(grid_id)]);
                        }
                    } else {
                        assert!(ids.details[i].is_none());
                    }
                    for (k, index) in graph.scene_aux_indices[i].iter().copied().enumerate() {
                        assert_eq!(index as usize, next);
                        next += 1;
                        let detail_id = ids.details[i].unwrap();
                        assert_eq!(
                            graph.objects[index as usize],
                            vec![
                                play_pl_mark(ids.episodes[i], (k + 1) as u16),
                                jump_title(detail_id)
                            ]
                        );
                    }
                }
                assert_eq!(next, graph.objects.len());

                // Every control-flow target stays inside the disc's graph.
                for obj in &graph.objects {
                    for cmd in obj {
                        if cmd[0] == 0x21 {
                            let target = u32::from_be_bytes(cmd[4..8].try_into().unwrap());
                            if cmd[1] == 0x81 {
                                assert!((1..=ids.total_playlists as u32).contains(&target));
                            } else if cmd[1] == 0x80 {
                                assert!((target as usize) < graph.objects.len());
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn series_graph_handles_special_features_and_setup_without_play_all_leak() {
        use crate::menu::allocate_series_ids_full;
        let ids = allocate_series_ids_full(2, 1, false, &[false, false], 5, true);
        assert_eq!(ids.episodes, vec![1, 2]);
        assert_eq!(ids.series_main, 3);
        assert_eq!(ids.pages, vec![4]);
        assert_eq!(ids.special_playback, vec![5, 6, 7, 8, 9]);
        assert_eq!(ids.special_pages, vec![10, 11]);
        assert_eq!(ids.setup_menu, Some(12));
        let graph = build_series_graph(&ids, 4, false, &[0, 0]).unwrap();
        // Episodes keep the GPR0 Play All chain and never list special clips.
        assert_eq!(
            graph.objects[0],
            vec![play_pl(1), if_gpr_equal(0, 1), jump_title(2), jump_title(4)]
        );
        assert_eq!(
            graph.objects[1],
            vec![
                play_pl(2),
                if_gpr_equal(0, 1),
                jump_object(graph.cleanup_object),
                jump_title(4)
            ]
        );
        // Special clip playback returns to the page containing it.
        assert_eq!(graph.objects[4], vec![play_pl(5), jump_title(10)]);
        assert_eq!(graph.objects[8], vec![play_pl(9), jump_title(11)]);
        // Pages + setup remain plain PlayPL menu objects.
        assert_eq!(graph.objects[9], vec![play_pl(10)]);
        assert_eq!(graph.objects[10], vec![play_pl(11)]);
        assert_eq!(graph.objects[11], vec![play_pl(12)]);
        assert_eq!(graph.first_play_object, 12);
        assert_eq!(graph.top_menu_object, 13);
        assert_eq!(graph.cleanup_object, 14);
        assert_eq!(graph.objects.len(), 15);
        // Legacy allocation (no extras) is unchanged.
        let legacy = crate::menu::allocate_series_ids(2, 1, false, &[false, false]);
        assert_eq!(legacy.total_playlists, 4);
        assert!(legacy.special_playback.is_empty());
        assert!(legacy.setup_menu.is_none());
    }

    #[test]
    fn rule_propagation_skips_special_features() {
        let mut project = Project {
            name: "Series".to_string(),
            output: "out".into(),
            menu: Default::default(),
            encoding: Default::default(),
            disc_mode: crate::project::DiscMode::Series,
            series: Some(crate::project::SeriesConfig::new("Show")),
            special_features: true,
            setup_menu: crate::project::SetupMenuMode::Auto,
            titles: Vec::new(),
        };
        let mut ep1 = TitleConfig::new("First", "one.mkv");
        ep1.audio.push(AudioTrackConfig {
            source: 0,
            language: "spa".to_string(),
            bitrate: Some(448_000),
            mode: AudioMode::Encode,
            codec: AudioCodec::Ac3,
            coreless_eac3_policy: Default::default(),
        });
        ep1.chapters = vec![0.0, 60.0];
        let mut ep2 = TitleConfig::new("Second", "two.mkv");
        ep2.chapters = vec![0.0, 10.0];
        let mut bonus = TitleConfig::new("Bonus", "bonus.mkv");
        bonus.kind = crate::project::ClipKind::SpecialFeature;
        bonus.chapters = vec![0.0, 5.0];
        project.titles = vec![ep1, bonus, ep2];
        let durations = [Some(300.0), Some(20.0), Some(150.0)];
        let report = apply_episode_rules(&mut project, &durations).unwrap();
        assert_eq!(report.audio_episodes, 1);
        assert_eq!(report.chapter_episodes, 1);
        // Episode 2 (global index 2) receives Episode 1 rules...
        assert_eq!(project.titles[2].audio.len(), 1);
        assert_eq!(project.titles[2].chapters, vec![0.0, 30.0]);
        // ...while the interleaved bonus clip is untouched.
        assert!(project.titles[1].audio.is_empty());
        assert_eq!(project.titles[1].chapters, vec![0.0, 5.0]);
    }
}
