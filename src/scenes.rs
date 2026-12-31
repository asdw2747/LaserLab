use crate::util::fmt_time;

/// Scenes are shown in clean 9-button pages on Scenes menus.
pub const SCENES_PER_PAGE: usize = 9;
/// A title can have many scenes across paginated Scenes menu pages.
pub const MAX_SCENES: usize = 99;
/// Chapter array includes the fixed start marker plus scene markers.
pub const MAX_CHAPTERS: usize = MAX_SCENES + 1;
/// Minimum spacing between scene markers and neighboring markers.
pub const MIN_SCENE_GAP: f64 = 0.25;
/// Chapters must start at least this far before the end of the title.
pub const END_MARGIN: f64 = 0.05;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SceneIssue {
    /// 0-based scene index (chapter index 1..), or None for a title-level issue.
    pub scene: Option<usize>,
    pub message: String,
}

fn sorted_points(chapters: &[f64]) -> Vec<f64> {
    let mut points: Vec<f64> = chapters
        .iter()
        .copied()
        .filter(|t| t.is_finite() && *t >= 0.0)
        .collect();
    points.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    points.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    if points.is_empty() {
        points.push(0.0);
    } else if points[0] > 1e-9 {
        points.insert(0, 0.0);
    } else {
        points[0] = 0.0;
    }
    points
}

/// Clamp a dragged scene time between its neighboring markers and the title end.
///
/// `scene` is a 0-based scene index, mapping to `chapters[scene + 1]`.
pub fn clamp_scene_time(chapters: &[f64], scene: usize, time: f64, duration: f64) -> f64 {
    let idx = scene + 1;
    if idx >= chapters.len() || !time.is_finite() || !duration.is_finite() || duration <= 0.0 {
        return time;
    }
    let hard_end = (duration - END_MARGIN).max(0.0);
    let prev = if idx == 0 { 0.0 } else { chapters[idx - 1] };
    let lower = (prev + MIN_SCENE_GAP).min(hard_end);
    let upper = match chapters.get(idx + 1) {
        Some(next) => (next - MIN_SCENE_GAP).max(lower),
        None => hard_end,
    }
    .min(hard_end)
    .max(lower);
    time.clamp(lower, upper)
}

/// Pick a time for a new scene: the midpoint of the largest valid gap between markers.
pub fn add_scene_time(chapters: &[f64], duration: Option<f64>) -> Option<f64> {
    if chapters.len() >= MAX_CHAPTERS {
        return None;
    }
    let points = sorted_points(chapters);
    let Some(duration) = duration else {
        let last = points.last().copied().unwrap_or(0.0);
        return Some(last + 10.0);
    };
    if !duration.is_finite() || duration <= 0.0 {
        return None;
    }
    let end = (duration - MIN_SCENE_GAP).max(0.0);
    if end <= 0.0 {
        return None;
    }
    let mut best: Option<(f64, f64, f64, f64)> = None;
    for i in 0..points.len() {
        let a = points[i];
        let is_last = i + 1 == points.len();
        let b = if is_last { end } else { points[i + 1] };
        let lower = a + MIN_SCENE_GAP;
        let upper = if is_last { b } else { b - MIN_SCENE_GAP };
        if upper < lower || upper <= 0.0 {
            continue;
        }
        let score = upper - lower;
        let mid = (lower + upper) / 2.0;
        if best.is_none_or(|(best_score, _, _, _)| score > best_score) {
            best = Some((score, mid, lower, upper));
        }
    }
    let (_, mid, lower, upper) = best?;
    let rounded = (mid * 1000.0).round() / 1000.0;
    Some(rounded.clamp(lower, upper))
}

/// Shift a scene by `delta` seconds, clamped to valid bounds.
pub fn shift_scene_time(chapters: &mut [f64], scene: usize, delta: f64, duration: f64) -> bool {
    let idx = scene + 1;
    if idx >= chapters.len() {
        return false;
    }
    let old = chapters[idx];
    let clamped = clamp_scene_time(chapters, scene, old + delta, duration);
    let rounded = (clamped * 100.0).round() / 100.0;
    let new_time = clamp_scene_time(chapters, scene, rounded, duration);
    if (new_time - old).abs() > 1e-9 {
        chapters[idx] = new_time;
        true
    } else {
        false
    }
}

/// Clean an embedded chapter title for storage/prefill. Generic
/// `Chapter 1`-style names are treated as untitled so the UI displays
/// `Scene N` instead.
pub fn clean_chapter_title(raw: &str) -> String {
    let mut cleaned = String::with_capacity(raw.len());
    let mut pending_space = false;
    for ch in raw.chars() {
        if ch.is_control() || ch.is_whitespace() {
            pending_space = !cleaned.is_empty();
            continue;
        }
        if pending_space {
            cleaned.push(' ');
            pending_space = false;
        }
        cleaned.push(ch);
    }
    let trimmed = cleaned.trim();
    if is_generic_chapter_title(trimmed) {
        return String::new();
    }
    trimmed.chars().take(120).collect()
}

fn is_generic_chapter_title(title: &str) -> bool {
    let lower = title.trim().to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("chapter") else {
        return false;
    };
    let rest = rest.trim();
    !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit())
}

/// Convert embedded container chapters into LaserLab chapters (fixed 0.0
/// start marker + scene points) and aligned scene titles. Values are clamped
/// to the valid scene window, sorted, deduplicated with `MIN_SCENE_GAP`, and
/// capped at `MAX_SCENES`.
pub fn import_embedded_chapters(
    media_chapters: &[crate::media::EmbeddedChapter],
    duration: f64,
) -> (Vec<f64>, Vec<String>) {
    merge_embedded_chapters(&[], &[], media_chapters, duration)
}

/// Merge embedded chapters with existing scene times/titles. Existing scenes
/// win collisions; imported points that fall too close are skipped.
pub fn merge_embedded_chapters(
    existing_chapters: &[f64],
    existing_titles: &[String],
    media_chapters: &[crate::media::EmbeddedChapter],
    duration: f64,
) -> (Vec<f64>, Vec<String>) {
    #[derive(Clone)]
    struct Candidate {
        time: f64,
        title: String,
        existing: bool,
    }
    let mut candidates = Vec::new();
    for (i, time) in existing_chapters.iter().copied().enumerate() {
        if !time.is_finite() || time < 0.0 {
            continue;
        }
        let title = existing_titles
            .get(i)
            .map(|s| clean_chapter_title(s))
            .unwrap_or_default();
        candidates.push(Candidate {
            time,
            title,
            existing: true,
        });
    }
    if duration.is_finite() && duration > 0.0 {
        let hard_end = (duration - END_MARGIN - 0.001).max(0.0);
        for chapter in media_chapters {
            if !chapter.start_time.is_finite() || chapter.start_time < 0.0 {
                continue;
            }
            if chapter.start_time <= 1e-6 {
                continue;
            }
            let title = chapter
                .title
                .as_deref()
                .map(clean_chapter_title)
                .unwrap_or_default();
            candidates.push(Candidate {
                time: chapter.start_time.clamp(0.0, hard_end),
                title,
                existing: false,
            });
        }
    }
    candidates.sort_by(|a, b| {
        a.time
            .partial_cmp(&b.time)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut out: Vec<Candidate> = Vec::new();
    for mut candidate in candidates {
        if candidate.time <= 1e-6 {
            if out.is_empty() {
                out.push(Candidate {
                    time: 0.0,
                    title: String::new(),
                    existing: candidate.existing,
                });
            }
            continue;
        }
        let duration_limit = if duration.is_finite() && duration > 0.0 {
            (duration - END_MARGIN).max(0.0)
        } else {
            f64::INFINITY
        };
        if candidate.time >= duration_limit {
            candidate.time = (duration_limit - 0.001).max(0.0);
        }
        if let Some(last) = out.last_mut() {
            let gap = candidate.time - last.time;
            if gap + 1e-9 < MIN_SCENE_GAP {
                if candidate.existing && !last.existing {
                    let time = candidate.time.max(last.time + MIN_SCENE_GAP);
                    if time < duration_limit {
                        candidate.time = time;
                        *last = candidate;
                    }
                }
                continue;
            }
        }
        if out.len() >= MAX_CHAPTERS {
            break;
        }
        out.push(candidate);
    }
    if out.is_empty() || out[0].time > 1e-9 {
        out.insert(
            0,
            Candidate {
                time: 0.0,
                title: String::new(),
                existing: true,
            },
        );
    } else {
        out[0].time = 0.0;
        out[0].title.clear();
    }
    let chapters = out.iter().map(|c| c.time).collect();
    let titles = out.iter().map(|c| c.title.clone()).collect();
    (chapters, titles)
}

/// Evenly spaced chapter times (0s plus up to four scenes) for a known duration.
pub fn auto_chapters(duration: f64) -> Option<Vec<f64>> {
    if !duration.is_finite() || duration <= 0.0 {
        return None;
    }
    let end_limit = (duration - END_MARGIN).max(0.0);
    let mut out = vec![0.0];
    for i in 1..=4 {
        let t = (duration * i as f64 / 5.0 * 100.0).round() / 100.0;
        let prev = *out.last().unwrap_or(&0.0);
        if t < end_limit && t - prev >= MIN_SCENE_GAP {
            out.push(t);
        }
    }
    (out.len() > 1).then_some(out)
}

/// Collect editor-friendly problems without sorting or deduplicating the times.
pub fn validate_scene_times(chapters: &[f64], duration: Option<f64>) -> Vec<SceneIssue> {
    let mut issues = Vec::new();
    let scene_count = chapters.len().saturating_sub(1);
    if scene_count > MAX_SCENES {
        issues.push(SceneIssue {
            scene: None,
            message: format!(
                "A title supports at most {MAX_SCENES} scenes; currently {scene_count}."
            ),
        });
    }
    if chapters.is_empty() {
        issues.push(SceneIssue {
            scene: None,
            message: "The title has no start marker.".to_string(),
        });
        return issues;
    }
    let end_limit = duration
        .filter(|d| d.is_finite() && *d > 0.0)
        .map(|d| (d - END_MARGIN).max(0.0));
    for (i, time) in chapters.iter().enumerate().skip(1) {
        let scene = i - 1;
        let number = scene + 1;
        if !time.is_finite() {
            issues.push(SceneIssue {
                scene: Some(scene),
                message: format!("Scene {number} time is not a finite number."),
            });
            continue;
        }
        if *time < 0.0 {
            issues.push(SceneIssue {
                scene: Some(scene),
                message: format!("Scene {number} time is negative ({time:.2}s)."),
            });
            continue;
        }
        let prev = chapters[i - 1];
        if prev.is_finite() {
            let gap = *time - prev;
            if gap < -1e-9 {
                issues.push(SceneIssue {
                    scene: Some(scene),
                    message: format!(
                        "Scene {number} ({time:.2}s) is earlier than the previous marker ({prev:.2}s)."
                    ),
                });
            } else if gap + 1e-9 < MIN_SCENE_GAP {
                issues.push(SceneIssue {
                    scene: Some(scene),
                    message: format!(
                        "Scene {number} ({time:.2}s) is too close to the previous marker (minimum {MIN_SCENE_GAP:.2}s apart)."
                    ),
                });
            }
        }
        if let Some(limit) = end_limit {
            if *time >= limit {
                let label = duration.map(fmt_time).unwrap_or_default();
                issues.push(SceneIssue {
                    scene: Some(scene),
                    message: format!(
                        "Scene {number} ({time:.2}s) is at or beyond the end of the title ({label})."
                    ),
                });
            }
        }
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_scene_uses_largest_gap() {
        assert_eq!(add_scene_time(&[0.0], Some(20.0)), Some(10.0));
        assert_eq!(add_scene_time(&[0.0], None), Some(10.0));
        let t = add_scene_time(&[0.0, 2.0, 5.0, 9.0], Some(12.0)).unwrap();
        assert!((t - 7.0).abs() < 1e-9);
        let t = add_scene_time(&[0.0, 5.0, 10.0], Some(20.0)).unwrap();
        assert!((10.25..=19.75).contains(&t), "unexpected insertion {t}");
    }

    #[test]
    fn add_scene_respects_limits_and_short_titles() {
        let full: Vec<f64> = (0..MAX_CHAPTERS).map(|i| i as f64).collect();
        assert_eq!(add_scene_time(&full, Some(200.0)), None);
        assert!(add_scene_time(&full[..MAX_CHAPTERS - 1], Some(200.0)).is_some());
        assert_eq!(add_scene_time(&[0.0], Some(0.3)), None);
        assert_eq!(add_scene_time(&[0.0], Some(0.0)), None);
    }

    #[test]
    fn clamp_enforces_neighbor_and_end_bounds() {
        let chapters = [0.0, 5.0, 10.0, 15.0];
        let first = clamp_scene_time(&chapters, 0, 0.0, 30.0);
        assert!((first - 0.25).abs() < 1e-9);
        let middle_low = clamp_scene_time(&chapters, 1, 0.0, 30.0);
        assert!((middle_low - 5.25).abs() < 1e-9);
        let middle_high = clamp_scene_time(&chapters, 1, 100.0, 30.0);
        assert!((middle_high - 14.75).abs() < 1e-9);
        let last_high = clamp_scene_time(&chapters, 2, 100.0, 30.0);
        assert!((last_high - 29.95).abs() < 1e-9);
    }

    #[test]
    fn shift_scene_time_clamps_to_bounds() {
        let mut chapters = [0.0, 2.0, 5.0];
        assert!(shift_scene_time(&mut chapters, 0, 1.0, 12.0));
        assert!((chapters[1] - 3.0).abs() < 1e-9);
        assert!(shift_scene_time(&mut chapters, 0, 100.0, 12.0));
        assert!((chapters[1] - 4.75).abs() < 1e-9);
        assert!(!shift_scene_time(&mut chapters, 0, 5.0, 12.0));
    }

    #[test]
    fn validation_flags_order_spacing_end_and_count() {
        assert!(validate_scene_times(&[0.0, 2.0, 5.0, 9.0], Some(12.0)).is_empty());

        let issues = validate_scene_times(&[0.0, 1.0, 0.5], None);
        assert!(issues.iter().any(|i| i.scene == Some(1)));

        let issues = validate_scene_times(&[0.0, 1.0, 1.1], None);
        assert!(
            issues
                .iter()
                .any(|i| i.scene == Some(1) && i.message.contains("too close"))
        );

        let issues = validate_scene_times(&[0.0, 2.0], Some(2.0));
        assert!(
            issues
                .iter()
                .any(|i| i.scene == Some(0) && i.message.contains("end"))
        );

        let too_many: Vec<f64> = (0..=MAX_SCENES + 1).map(|i| i as f64).collect();
        let issues = validate_scene_times(&too_many, Some(500.0));
        assert!(
            issues
                .iter()
                .any(|i| i.scene.is_none() && i.message.contains("at most"))
        );
    }

    #[test]
    fn embedded_chapter_import_preserves_titles_and_clamps_out_of_range() {
        use crate::media::EmbeddedChapter;
        let embedded = vec![
            EmbeddedChapter {
                start_time: 0.0,
                title: Some("Opening".to_string()),
            },
            EmbeddedChapter {
                start_time: 12.5,
                title: Some("  Chapter 2\nTitle  ".to_string()),
            },
            EmbeddedChapter {
                start_time: 30.0,
                title: Some("Chapter 3".to_string()),
            },
            EmbeddedChapter {
                start_time: 400.0,
                title: Some("Too Late".to_string()),
            },
            EmbeddedChapter {
                start_time: 400.5,
                title: Some("Also Too Late".to_string()),
            },
        ];
        let (chapters, titles) = import_embedded_chapters(&embedded, 60.0);
        assert_eq!(chapters[0], 0.0);
        assert_eq!(titles[0], "");
        assert_eq!(chapters[1], 12.5);
        assert_eq!(titles[1], "Chapter 2 Title");
        // Generic "Chapter 3" is treated as untitled; out-of-range chapters
        // are clamped inside the valid end margin and a colliding clamp is
        // dropped.
        assert_eq!(chapters.len(), 4);
        assert_eq!(titles[2], "");
        assert_eq!(titles[3], "Too Late");
        assert!(chapters[3] < 60.0 - END_MARGIN);
        assert!(validate_scene_times(&chapters, Some(60.0)).is_empty());

        let (only_start, only_titles) = import_embedded_chapters(&[], 60.0);
        assert_eq!(only_start, vec![0.0]);
        assert_eq!(only_titles, vec![String::new()]);

        // Merge keeps existing scenes and adds new embedded chapters.
        let existing_titles = vec![String::new(), "Existing".to_string()];
        let (merged, merged_titles) =
            merge_embedded_chapters(&[0.0, 20.0], &existing_titles, &embedded, 60.0);
        assert!(merged.contains(&20.0));
        assert!(merged.contains(&12.5));
        assert!(merged_titles.iter().any(|t| t == "Existing"));
    }

    #[test]
    fn auto_chapters_are_even_and_bounded() {
        let chapters = auto_chapters(25.0).unwrap();
        assert_eq!(chapters, vec![0.0, 5.0, 10.0, 15.0, 20.0]);
        assert!(auto_chapters(0.0).is_none());
        let tiny = auto_chapters(0.3).unwrap_or_else(|| vec![0.0]);
        assert!(tiny.len() <= 2);
        for t in tiny.iter().skip(1) {
            assert!(*t < 0.3 - END_MARGIN);
        }
    }
}
