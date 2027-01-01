//! Multi-disc TV season splitter.
//!
//! Partitions naturally ordered episodes into contiguous disc groups so every
//! disc stays within the selected BD-25/BD-50 capacity while maintaining a
//! minimum Smart Bitrate quality floor. Each generated disc is a normal
//! project with its own `Disc_N` output folder and `disc_number`/`total_discs`.

use anyhow::{Context, Result, bail};
use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use crate::bitrate::{
    SmartBitrateEstimate, TitleBudget, calculate_smart_bitrate_from_budgets,
    estimate_with_bitrate_from_budgets, project_budgets,
};
use crate::media::MediaInfo;
use crate::project::{ClipKind, DiscMode, DiscSize, OutputResolution, Project, TitleConfig};
use crate::series::natural_cmp;

/// Minimum target video bitrate when splitting a 1080p season across discs.
pub const SPLIT_1080P_FLOOR_BPS: u64 = 14_000_000;
/// Minimum target video bitrate when splitting a 720p season across discs.
pub const SPLIT_720P_FLOOR_BPS: u64 = 8_000_000;

pub fn split_video_floor(resolution: OutputResolution) -> u64 {
    match resolution {
        OutputResolution::P1080 => SPLIT_1080P_FLOOR_BPS,
        OutputResolution::P720 => SPLIT_720P_FLOOR_BPS,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlannedDisc {
    pub disc_number: u32,
    /// Original indices into `project.titles`, in natural episode order.
    pub episode_indices: Vec<usize>,
    /// Original indices into `project.titles`; attached to the final disc only.
    pub special_feature_indices: Vec<usize>,
    pub duration: f64,
    pub smart: SmartBitrateEstimate,
}

impl PlannedDisc {
    pub fn episode_labels(&self, project: &Project) -> Vec<String> {
        self.episode_indices
            .iter()
            .map(|&index| {
                let title = &project.titles[index];
                let number = title.display_episode_number(index);
                let heading = title.display_episode_title(index);
                format!("E{number} · {heading}")
            })
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SplitPlan {
    pub floor_bps: u64,
    pub disc_size: DiscSize,
    pub series_stem: String,
    pub discs: Vec<PlannedDisc>,
}

impl SplitPlan {
    pub fn needs_split(&self) -> bool {
        self.discs.len() > 1
    }

    pub fn total_episodes(&self) -> usize {
        self.discs
            .iter()
            .map(|disc| disc.episode_indices.len())
            .sum()
    }

    pub fn disc_count(&self) -> usize {
        self.discs.len()
    }

    pub fn episode_project_file_name(&self, disc_number: u32) -> String {
        format!("{}_disc{disc_number}.toml", self.series_stem)
    }
}

#[derive(Debug, Clone)]
pub struct SplitProjectFile {
    pub disc_number: u32,
    pub project_path: PathBuf,
    pub output: PathBuf,
    pub project: Project,
}

struct DpState {
    discs: usize,
    min_rate: u64,
    max_rate: u64,
    /// Episode count on the most recently appended disc. Used only as a final
    /// tie-break so equally good plans fill earlier discs first instead of
    /// leaving the final disc with the larger share.
    last_episodes: usize,
    prev: usize,
}

fn better(candidate: &DpState, existing: Option<&DpState>) -> bool {
    let Some(existing) = existing else {
        return true;
    };
    (
        candidate.discs,
        std::cmp::Reverse(candidate.min_rate),
        candidate.max_rate,
        candidate.last_episodes,
    ) < (
        existing.discs,
        std::cmp::Reverse(existing.min_rate),
        existing.max_rate,
        existing.last_episodes,
    )
}

fn episode_number_hint(title: &TitleConfig) -> Option<u32> {
    title.episode_number.or_else(|| {
        crate::series::parse_episode_filename(&title.video)
            .0
            .and_then(|number| u32::try_from(number).ok())
    })
}

fn episode_sort_key(title: &TitleConfig) -> String {
    title
        .episode_title
        .clone()
        .filter(|text| !text.trim().is_empty())
        .unwrap_or_else(|| title.name.clone())
}

fn sort_feature_indices(project: &Project, indices: &mut [usize]) {
    indices.sort_by(|&a, &b| {
        let ta = &project.titles[a];
        let tb = &project.titles[b];
        let by_number = match (episode_number_hint(ta), episode_number_hint(tb)) {
            (Some(na), Some(nb)) => na.cmp(&nb),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        };
        by_number
            .then_with(|| natural_cmp(&episode_sort_key(ta), &episode_sort_key(tb)))
            .then_with(|| natural_cmp(&ta.video.to_string_lossy(), &tb.video.to_string_lossy()))
            .then_with(|| a.cmp(&b))
    });
}

fn segment_budgets(
    ordered_budgets: &[TitleBudget],
    start: usize,
    end: usize,
    include_specials: bool,
    special_budgets: &[TitleBudget],
) -> Vec<TitleBudget> {
    let mut budgets = ordered_budgets[start..end].to_vec();
    if include_specials {
        budgets.extend_from_slice(special_budgets);
    }
    budgets
}

fn disc_smart_estimate(
    disc_size: DiscSize,
    budgets: &[TitleBudget],
    floor_bps: u64,
) -> Option<SmartBitrateEstimate> {
    if budgets.is_empty() {
        return None;
    }
    let at_floor = estimate_with_bitrate_from_budgets(disc_size, budgets, floor_bps).ok()?;
    if !at_floor.fits || !at_floor.mux_fits {
        return None;
    }
    let smart = calculate_smart_bitrate_from_budgets(disc_size, budgets).ok()?;
    if !smart.fits || !smart.mux_fits || smart.video_bitrate < floor_bps {
        return None;
    }
    Some(smart)
}

fn total_duration(budgets: &[TitleBudget]) -> f64 {
    budgets.iter().map(|budget| budget.duration.max(0.0)).sum()
}

/// Build a split plan for a Series-mode project. Requires all titles to have
/// probed media information and a BD-25 or BD-50 target disc size.
pub fn plan_series_split(project: &Project, infos: &[Option<MediaInfo>]) -> Result<SplitPlan> {
    if project.disc_mode != DiscMode::Series {
        bail!("multi-disc splitting is available only in TV Series mode");
    }
    let Some(series) = &project.series else {
        bail!("series disc mode requires a [series] configuration block");
    };
    if !matches!(project.encoding.disc_size, DiscSize::Bd25 | DiscSize::Bd50) {
        bail!(
            "multi-disc splitting supports BD-25 or BD-50 targets; current disc size is {}",
            project.encoding.disc_size.label()
        );
    }
    if project.feature_count() == 0 {
        bail!("the series has no main episodes to split");
    }
    if infos.len() != project.titles.len() {
        bail!("internal error: media info count does not match project titles");
    }
    for (index, title) in project.titles.iter().enumerate() {
        if infos.get(index).and_then(|info| info.as_ref()).is_none() {
            bail!(
                "episode {:?} needs a probed source video before the season can be split",
                title.name
            );
        }
    }
    let budgets = project_budgets(project, infos)
        .context("could not calculate per-episode disc budgets for splitting")?;

    let mut episode_indices: Vec<usize> = project
        .titles
        .iter()
        .enumerate()
        .filter(|(_, title)| title.kind == ClipKind::Feature)
        .map(|(index, _)| index)
        .collect();
    sort_feature_indices(project, &mut episode_indices);
    let special_indices: Vec<usize> = project
        .titles
        .iter()
        .enumerate()
        .filter(|(_, title)| title.kind == ClipKind::SpecialFeature)
        .map(|(index, _)| index)
        .collect();

    let ordered_budgets: Vec<TitleBudget> = episode_indices
        .iter()
        .map(|&index| budgets[index])
        .collect();
    let special_budgets: Vec<TitleBudget> = special_indices
        .iter()
        .map(|&index| budgets[index])
        .collect();
    let floor_bps = split_video_floor(project.resolution());
    let disc_size = project.encoding.disc_size;
    let n = ordered_budgets.len();

    let mut dp: Vec<Option<DpState>> = (0..=n).map(|_| None).collect();
    dp[0] = Some(DpState {
        discs: 0,
        min_rate: u64::MAX,
        max_rate: 0,
        last_episodes: 0,
        prev: 0,
    });

    for end in 1..=n {
        for start in 0..end {
            let Some(previous) = dp[start].as_ref() else {
                continue;
            };
            let segment = segment_budgets(&ordered_budgets, start, end, end == n, &special_budgets);
            let Some(smart) = disc_smart_estimate(disc_size, &segment, floor_bps) else {
                continue;
            };
            let candidate = DpState {
                discs: previous.discs + 1,
                min_rate: previous.min_rate.min(smart.video_bitrate),
                max_rate: previous.max_rate.max(smart.video_bitrate),
                last_episodes: end - start,
                prev: start,
            };
            if better(&candidate, dp[end].as_ref()) {
                dp[end] = Some(candidate);
            }
        }
    }

    if dp[n].is_none() {
        for (position, &index) in episode_indices.iter().enumerate() {
            let title = &project.titles[index];
            if disc_smart_estimate(disc_size, &[ordered_budgets[position]], floor_bps).is_none() {
                bail!(
                    "episode {:?} cannot fit on {} at the {:.1} Mbps quality floor even by itself; use a larger disc target or a shorter/less demanding source",
                    title.name,
                    disc_size.label(),
                    floor_bps as f64 / 1_000_000.0
                );
            }
        }
        bail!(
            "the season cannot be split cleanly on {} while keeping every disc at {:.1} Mbps or higher{}; try a BD-50 target or move/remove special features",
            disc_size.label(),
            floor_bps as f64 / 1_000_000.0,
            if special_indices.is_empty() {
                ""
            } else {
                " (special features are placed on the final disc)"
            }
        );
    }

    let mut ranges = Vec::new();
    let mut end = n;
    while end > 0 {
        let start = dp[end].as_ref().expect("feasible DP state").prev;
        ranges.push((start, end));
        end = start;
    }
    ranges.reverse();

    let mut discs = Vec::with_capacity(ranges.len());
    for (position, (start, end)) in ranges.into_iter().enumerate() {
        let include_specials = end == n;
        let segment = segment_budgets(
            &ordered_budgets,
            start,
            end,
            include_specials,
            &special_budgets,
        );
        let smart = disc_smart_estimate(disc_size, &segment, floor_bps)
            .context("internal error: planned disc failed its bitrate check")?;
        discs.push(PlannedDisc {
            disc_number: position as u32 + 1,
            episode_indices: episode_indices[start..end].to_vec(),
            special_feature_indices: if include_specials {
                special_indices.clone()
            } else {
                Vec::new()
            },
            duration: total_duration(&segment),
            smart,
        });
    }

    Ok(SplitPlan {
        floor_bps,
        disc_size,
        series_stem: series_project_stem(&series.series_title),
        discs,
    })
}

/// Safe filename stem for `<series>_disc<n>.toml`.
pub fn series_project_stem(series_title: &str) -> String {
    let mut out = String::new();
    let mut last_sep = false;
    for ch in series_title.trim().chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' {
            out.push(ch);
            last_sep = false;
        } else if ch == '_' || ch.is_whitespace() {
            if !last_sep && !out.is_empty() {
                out.push('_');
                last_sep = true;
            }
        } else if !last_sep && !out.is_empty() {
            out.push('_');
            last_sep = true;
        }
    }
    let trimmed = out.trim_matches(|ch| ch == '_' || ch == '.' || ch == '-');
    let truncated: String = trimmed.chars().take(64).collect();
    let trimmed = truncated.trim_matches(|ch| ch == '_' || ch == '.' || ch == '-');
    if trimmed.is_empty() {
        "series".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Create the per-disc project clones without writing them to disk.
pub fn build_disc_projects(
    project: &Project,
    plan: &SplitPlan,
    project_dir: &Path,
) -> Result<Vec<SplitProjectFile>> {
    if !plan.needs_split() {
        bail!("the season already fits on one disc; no split projects were created");
    }
    let total = plan.discs.len() as u32;
    let mut built = Vec::with_capacity(plan.discs.len());
    for disc in &plan.discs {
        let mut copy = project.clone();
        copy.name = format!("{} - Disc {}", project.name, disc.disc_number);
        copy.output = project.output.join(format!("Disc_{}", disc.disc_number));
        copy.encoding.smart_bitrate = true;
        if copy.encoding.disc_size == DiscSize::Custom {
            bail!("cannot create split projects for a custom disc size");
        }
        copy.encoding.video_bitrate = None;
        {
            let series = copy
                .series
                .as_mut()
                .context("series configuration missing while building disc projects")?;
            series.disc_number = Some(disc.disc_number);
            series.total_discs = Some(total);
        }
        let mut titles = Vec::new();
        for &index in &disc.episode_indices {
            let mut title = project.titles[index].clone();
            if title.episode_number.is_none() {
                title.episode_number = Some(project.titles[index].display_episode_number(index));
            }
            titles.push(title);
        }
        for &index in &disc.special_feature_indices {
            titles.push(project.titles[index].clone());
        }
        copy.titles = titles;
        copy.validate_disc_mode()
            .with_context(|| format!("Disc {} project is invalid", disc.disc_number))?;
        copy.validate_output_folder()
            .with_context(|| format!("Disc {} output folder is invalid", disc.disc_number))?;
        let project_path = project_dir.join(plan.episode_project_file_name(disc.disc_number));
        built.push(SplitProjectFile {
            disc_number: disc.disc_number,
            project_path,
            output: copy.output.clone(),
            project: copy,
        });
    }
    Ok(built)
}

/// Write all generated disc project files next to the original project.
pub fn write_split_projects(
    project: &Project,
    plan: &SplitPlan,
    source_project_path: &Path,
) -> Result<Vec<SplitProjectFile>> {
    let dir = source_project_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let built = build_disc_projects(project, plan, dir)?;
    for file in &built {
        let tmp = file.project_path.with_extension("toml.tmp");
        file.project
            .save(&tmp)
            .with_context(|| format!("could not write {}", tmp.display()))?;
        if file.project_path.exists() {
            std::fs::remove_file(&file.project_path)
                .with_context(|| format!("could not replace {}", file.project_path.display()))?;
        }
        std::fs::rename(&tmp, &file.project_path)
            .with_context(|| format!("could not install {}", file.project_path.display()))?;
    }
    Ok(built)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::MediaInfo;
    use crate::project::{EncodingConfig, MenuConfig, SeriesConfig, SetupMenuMode};

    fn test_info(duration: f64) -> MediaInfo {
        MediaInfo {
            duration,
            width: 1920,
            height: 1080,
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

    fn episode(number: u32, title: &str, kind: ClipKind) -> TitleConfig {
        let mut entry = TitleConfig::new(title, format!("/media/S01E{number:02}.mkv"));
        entry.kind = kind;
        if kind == ClipKind::Feature {
            entry.episode_number = Some(number);
            entry.episode_title = Some(title.to_string());
        }
        entry
    }

    fn series_project(
        durations_minutes: &[f64],
        disc_size: DiscSize,
    ) -> (Project, Vec<Option<MediaInfo>>) {
        let mut titles = Vec::new();
        let mut infos = Vec::new();
        for (index, minutes) in durations_minutes.iter().enumerate() {
            titles.push(episode(
                index as u32 + 1,
                &format!("Episode {}", index + 1),
                ClipKind::Feature,
            ));
            infos.push(Some(test_info(minutes * 60.0)));
        }
        let project = Project {
            name: "My Show".to_string(),
            output: PathBuf::from("/tmp/laserlab-test/MyShow"),
            menu: MenuConfig::default(),
            encoding: EncodingConfig {
                disc_size,
                smart_bitrate: true,
                ..EncodingConfig::default()
            },
            disc_mode: DiscMode::Series,
            series: Some(SeriesConfig::new("My Show")),
            special_features: false,
            setup_menu: SetupMenuMode::Auto,
            titles,
        };
        (project, infos)
    }

    #[test]
    fn long_season_splits_into_contiguous_quality_checked_discs() {
        // 12 x 43-minute episodes is far too long for one BD-25 at 14 Mbps.
        let durations = vec![43.0; 12];
        let (project, infos) = series_project(&durations, DiscSize::Bd25);
        let plan = plan_series_split(&project, &infos).unwrap();
        assert!(plan.needs_split());
        assert_eq!(plan.floor_bps, SPLIT_1080P_FLOOR_BPS);
        assert_eq!(plan.episode_project_file_name(1), "My_Show_disc1.toml");
        let mut next_episode = 1usize;
        for (position, disc) in plan.discs.iter().enumerate() {
            assert!(disc.smart.fits);
            assert!(disc.smart.mux_fits);
            assert!(disc.smart.video_bitrate >= SPLIT_1080P_FLOOR_BPS);
            assert!(disc.duration > 0.0);
            assert_eq!(disc.disc_number, position as u32 + 1);
            assert_eq!(disc.episode_indices.first(), Some(&(next_episode - 1)));
            next_episode = *disc.episode_indices.last().unwrap() + 2;
        }
        assert_eq!(plan.total_episodes(), 12);
        let flattened: Vec<usize> = plan
            .discs
            .iter()
            .flat_map(|disc| disc.episode_indices.iter().copied())
            .collect();
        assert_eq!(flattened, (0..12).collect::<Vec<_>>());
    }

    #[test]
    fn equal_quality_tie_break_fills_the_earlier_disc_first() {
        // Three equal 78-minute episodes on a BD-25 need two discs. Both
        // [E1] / [E2, E3] and [E1, E2] / [E3] hit the same 35 Mbps cap and
        // ~18.9 Mbps weakest-disc rate; the tie-break should keep Disc 1 full.
        let (project, infos) = series_project(&[78.0, 78.0, 78.0], DiscSize::Bd25);
        let plan = plan_series_split(&project, &infos).unwrap();
        assert_eq!(plan.discs.len(), 2);
        assert_eq!(plan.discs[0].episode_indices, vec![0, 1]);
        assert_eq!(plan.discs[1].episode_indices, vec![2]);
        for disc in &plan.discs {
            assert!(disc.smart.fits);
            assert!(disc.smart.video_bitrate >= SPLIT_1080P_FLOOR_BPS);
        }
    }

    #[test]
    fn natural_order_places_e2_before_e10() {
        let (mut project, _) = series_project(&[40.0, 40.0], DiscSize::Bd25);
        project.titles = vec![
            episode(10, "Finale", ClipKind::Feature),
            episode(2, "Second", ClipKind::Feature),
        ];
        let mut infos = vec![Some(test_info(2400.0)), Some(test_info(2400.0))];
        // Make the season big enough to split by repeating long episodes.
        for number in [3u32, 4, 5, 6, 7, 8, 9, 1] {
            project.titles.push(episode(
                number,
                &format!("Episode {number}"),
                ClipKind::Feature,
            ));
            infos.push(Some(test_info(43.0 * 60.0)));
        }
        // Give the first two titles the same long duration used by the rest.
        infos[0] = Some(test_info(43.0 * 60.0));
        infos[1] = Some(test_info(43.0 * 60.0));
        let plan = plan_series_split(&project, &infos).unwrap();
        let flattened: Vec<u32> = plan
            .discs
            .iter()
            .flat_map(|disc| disc.episode_indices.iter().copied())
            .map(|index| project.titles[index].episode_number.unwrap())
            .collect();
        assert_eq!(flattened, (1..=10).collect::<Vec<_>>());
        assert!(flattened.iter().position(|&n| n == 2) < flattened.iter().position(|&n| n == 10));
    }

    #[test]
    fn short_season_fits_on_one_disc_and_writes_no_split_projects() {
        let (project, infos) = series_project(&[42.0, 42.0, 42.0], DiscSize::Bd50);
        let plan = plan_series_split(&project, &infos).unwrap();
        assert!(!plan.needs_split());
        assert_eq!(plan.discs.len(), 1);
        assert!(plan.discs[0].smart.video_bitrate >= SPLIT_1080P_FLOOR_BPS);
        let temp = tempfile::tempdir().unwrap();
        let err = build_disc_projects(&project, &plan, temp.path()).unwrap_err();
        assert!(err.to_string().contains("fits on one disc"));
        assert!(std::fs::read_dir(temp.path()).unwrap().next().is_none());
    }

    #[test]
    fn oversize_single_episode_reports_specific_error() {
        // One 6-hour episode cannot fit on BD-25 at 14 Mbps.
        let (project, infos) = series_project(&[360.0, 40.0], DiscSize::Bd25);
        let err = plan_series_split(&project, &infos).unwrap_err();
        assert!(err.to_string().contains("even by itself"), "{err:#}");
        assert!(err.to_string().contains("Episode 1"));
    }

    #[test]
    fn special_features_are_attached_only_to_the_final_disc() {
        let (mut project, mut infos) = series_project(&[43.0; 9], DiscSize::Bd25);
        project.special_features = true;
        project
            .titles
            .push(episode(0, "Bonus Featurette", ClipKind::SpecialFeature));
        infos.push(Some(test_info(20.0 * 60.0)));
        let plan = plan_series_split(&project, &infos).unwrap();
        assert!(plan.needs_split());
        let last = plan.discs.last().unwrap();
        assert_eq!(last.special_feature_indices, vec![9]);
        for disc in &plan.discs[..plan.discs.len() - 1] {
            assert!(disc.special_feature_indices.is_empty());
        }
        assert!(last.smart.fits);
        assert!(last.smart.video_bitrate >= SPLIT_1080P_FLOOR_BPS);
    }

    #[test]
    fn generated_projects_update_disc_metadata_outputs_and_round_trip() {
        let (project, infos) = series_project(&[43.0; 12], DiscSize::Bd25);
        let plan = plan_series_split(&project, &infos).unwrap();
        assert!(plan.needs_split());
        let temp = tempfile::tempdir().unwrap();
        let source_path = temp.path().join("MyShow.toml");
        project.save(&source_path).unwrap();
        let written = write_split_projects(&project, &plan, &source_path).unwrap();
        assert_eq!(written.len(), plan.discs.len());

        for (position, file) in written.iter().enumerate() {
            let number = position as u32 + 1;
            assert_eq!(file.disc_number, number);
            assert_eq!(
                file.project_path.file_name().unwrap().to_string_lossy(),
                format!("My_Show_disc{number}.toml")
            );
            assert_eq!(file.output, project.output.join(format!("Disc_{number}")));
            assert_eq!(file.project.output, file.output);
            let series = file.project.series.as_ref().unwrap();
            assert_eq!(series.disc_number, Some(number));
            assert_eq!(series.total_discs, Some(plan.discs.len() as u32));
            assert_eq!(
                series.season_disc_subtitle(),
                format!("Disc {number} of {}", plan.discs.len())
            );
            assert!(file.project.encoding.smart_bitrate);
            assert_eq!(file.project.encoding.video_bitrate, None);
            assert_eq!(file.project.disc_mode, DiscMode::Series);
            let loaded = Project::load(&file.project_path).unwrap();
            assert_eq!(
                loaded.series.as_ref().unwrap().total_discs,
                Some(plan.discs.len() as u32)
            );
            assert_eq!(
                loaded.titles.len(),
                plan.discs[position].episode_indices.len()
            );
            assert_eq!(loaded.output, project.output.join(format!("Disc_{number}")));
        }
        // Source project unchanged.
        let source = Project::load(&source_path).unwrap();
        assert_eq!(source.series.unwrap().total_discs, None);
        assert_eq!(source.titles.len(), 12);
    }

    #[test]
    fn generated_disc_episode_numbers_remain_season_wide_when_implicit() {
        let (mut project, infos) = series_project(&[43.0; 12], DiscSize::Bd25);
        for title in &mut project.titles {
            title.episode_number = None;
        }
        let plan = plan_series_split(&project, &infos).unwrap();
        let temp = tempfile::tempdir().unwrap();
        let built = build_disc_projects(&project, &plan, temp.path()).unwrap();
        let second = &built[1];
        let first_expected = plan.discs[1].episode_indices[0] + 1;
        assert_eq!(
            second.project.titles[0].episode_number,
            Some(first_expected as u32)
        );
    }

    #[test]
    fn splitter_rejects_custom_disc_sizes_and_unprobed_sources() {
        let (mut project, mut infos) = series_project(&[43.0; 3], DiscSize::Custom);
        let err = plan_series_split(&project, &infos).unwrap_err();
        assert!(err.to_string().contains("BD-25 or BD-50"));
        project.encoding.disc_size = DiscSize::Bd25;
        infos[1] = None;
        let err = plan_series_split(&project, &infos).unwrap_err();
        assert!(err.to_string().contains("needs a probed source video"));
    }

    #[test]
    fn series_stem_sanitizes_path_characters() {
        assert_eq!(series_project_stem("My Show"), "My_Show");
        assert_eq!(series_project_stem("A/B: C?"), "A_B_C");
        assert_eq!(series_project_stem("  ..  "), "series");
    }
}
