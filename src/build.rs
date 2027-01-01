use anyhow::{Context, Result, bail};
use image::RgbaImage;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::audio::{ResolvedAudio, resolve_title_audio};
use crate::encode::{EncoderBackend, FilterPlan, HardwareSupport, ResolvedEncoder};
use crate::features::{self, SPECIAL_FEATURES_PER_PAGE};
use crate::hdmv::{
    AudioAttr, IgSubPath, Mark, PlayItem, VideoAttr, chapter_marks, clpi, clpi_ig_subclip,
    index_bdmv, jump_object, jump_title, movie_objects, mpls, play_pl, play_pl_mark, set_gpr,
};
use crate::ig::{Button, ig_stream};
use crate::imagegen::Canvas;
use crate::m2ts::{ClipScan, scan, set_stream_types, stream_pids, write_ig_subclip};
use crate::media::{
    IG_PID, MediaInfo, MenuEncode, MovieEncode, PG_PID, PMT_PID, VIDEO_PID, encode_menu,
    encode_movie, probe, thumbnail,
};
use crate::menu::{self, DetailAction, PageNavKind};
use crate::pgs;
use crate::popup;
use crate::progress::Reporter;
use crate::project::{
    DiscMode, DiscSize, MAX_SERIES_EPISODES, MAX_SUBTITLE_TRACKS, MAX_TITLES, OutputResolution,
    Project, TitleConfig, language_bytes,
};
use crate::scenes;
use crate::template::{
    self, MenuTheme, Rect, TitleListLayout, main_layout_full, paint_main_background,
    paint_scenes_background, rect_navs, scenes_layout_with_overrides, title_list_extras_layout,
    title_list_layout,
};
use crate::util::{copy_file, ensure_dir, fmt_time, link_or_copy};

pub struct BuildOptions {
    pub keep_work: bool,
    pub iso: bool,
    pub no_menu: bool,
    pub reporter: Reporter,
    /// Hardware encoder support already detected by the GUI startup worker.
    /// CLI builds pass `None` so preflight probes normally.
    pub hardware_support: Option<HardwareSupport>,
}

struct TitleRun {
    audio_resolved: Vec<ResolvedAudio>,
    audio_attrs: Vec<AudioAttr>,
    pg_langs: Vec<[u8; 3]>,
    movie_clip: PathBuf,
    movie_scan: ClipScan,
    movie_marks: Vec<u32>,
}

enum MenuButtonArt {
    Text,
    Scene(RgbaImage),
    EpisodeCard {
        thumbnail: RgbaImage,
        title: String,
        runtime: String,
    },
}

struct MenuButtonSpec {
    id: String,
    label: String,
    rect: Rect,
    art: MenuButtonArt,
    commands: Vec<[u8; 12]>,
    nav: [Option<usize>; 4],
}

struct MenuSpec {
    playlist_id: u16,
    background: Canvas,
    buttons: Vec<MenuButtonSpec>,
    default: usize,
    /// Minimum number of audio streams to include in this menu clip (Setup
    /// menu needs placeholders matching its options so players retain PSR1).
    required_audio_streams: usize,
    /// Placeholder PGS subtitle stream languages (Setup menu PSR2 retention).
    pg_langs: Vec<[u8; 3]>,
}

struct EncodedMenu {
    playlist_id: u16,
    item: PlayItem,
    scan: ClipScan,
}

pub fn build(project: &Project, options: &BuildOptions) -> Result<PathBuf> {
    let reporter = &options.reporter;
    reporter.check_cancel()?;
    let tools = crate::util::check_tools();
    if !tools.ok() {
        bail!("{}", tools.issues.join("\n"));
    }
    let output = project.output.clone();
    project.validate_output_folder()?;

    reporter.log(format!("LaserLab: {}", project.name));
    reporter.log(format!("  output: {}", output.display()));
    reporter.progress(0.01, "Probing source videos");

    if project.titles.is_empty() {
        bail!("the project has no titles");
    }
    let max_titles = match project.disc_mode {
        DiscMode::Series => MAX_SERIES_EPISODES,
        DiscMode::Movie => MAX_TITLES,
    };
    let feature_count = project.feature_count();
    if feature_count > max_titles {
        bail!(
            "{} mode supports at most {max_titles} {}; got {feature_count}",
            project.disc_mode.as_str(),
            if project.disc_mode == DiscMode::Series {
                "episodes"
            } else {
                "feature titles"
            },
        );
    }
    let mut infos = Vec::with_capacity(project.titles.len());
    for (i, title) in project.titles.iter().enumerate() {
        if !title.video.is_file() {
            bail!(
                "title {} video does not exist: {}",
                i + 1,
                title.video.display()
            );
        }
        let info = probe(&title.video)
            .with_context(|| format!("could not probe title {} video", title.name))?;
        let fps_text = info
            .fps
            .map(|(num, den)| format!("{:.3}", num as f64 / den as f64))
            .unwrap_or_else(|| "unknown".to_string());
        reporter.log(format!(
            "  title {}: {}x{} at {} fps, {:.2}s{}",
            title.name,
            info.width,
            info.height,
            fps_text,
            info.duration,
            if info.has_audio {
                ", audio"
            } else {
                ", no audio"
            }
        ));
        if info.duration < 1.0 {
            bail!("title {:?} is too short", title.name);
        }
        info.check_supported_range()
            .with_context(|| format!("title {:?} video format", title.name))?;
        infos.push(info);
    }
    let durations: Vec<f64> = infos.iter().map(|i| i.duration).collect();
    let mut effective = project.clone();
    effective.validate_for_build(&durations)?;

    let probed_infos: Vec<Option<MediaInfo>> = infos.iter().cloned().map(Some).collect();
    if effective.encoding.smart_bitrate && effective.encoding.disc_size != DiscSize::Custom {
        let estimate = crate::bitrate::calculate_smart_bitrate(&effective, &probed_infos)
            .context("could not calculate smart bitrate")?;
        reporter.log(format!(
            "Smart bitrate: {:.1} Mbps for {} ({} title(s), {:.1} min, peak audio {:.1} Mbps)",
            estimate.video_bitrate as f64 / 1_000_000.0,
            effective.encoding.disc_size.label(),
            effective.titles.len(),
            estimate.total_duration / 60.0,
            estimate.peak_audio_bps as f64 / 1_000_000.0,
        ));
        reporter.log(format!(
            "  estimated ISO: ~{:.1} GB / {:.1} GiB usable",
            estimate.estimated_iso_bytes as f64 / 1_000_000_000.0,
            estimate.usable_bytes.unwrap_or(0) as f64 / crate::bitrate::GIB as f64,
        ));
        for warning in &estimate.warnings {
            reporter.warn(warning.clone());
        }
        if estimate.status == crate::bitrate::BitrateStatus::Overflow {
            bail!(
                "smart bitrate cannot fit {} without overflowing: {}",
                effective.encoding.disc_size.label(),
                estimate.warnings.join(" ")
            );
        }
        effective.encoding.video_bitrate = Some(estimate.video_bitrate);
    } else if let Some(video_bitrate) = effective.encoding.video_bitrate {
        match crate::bitrate::estimate_project_size(&effective, &probed_infos, video_bitrate) {
            Ok(estimate) => {
                if let Some(usable) = estimate.usable_bytes {
                    reporter.log(format!(
                        "Manual bitrate: {:.1} Mbps; estimated ISO ~{:.1} GB / {:.1} GiB usable",
                        video_bitrate as f64 / 1_000_000.0,
                        estimate.estimated_iso_bytes as f64 / 1_000_000_000.0,
                        usable as f64 / crate::bitrate::GIB as f64,
                    ));
                } else {
                    reporter.log(format!(
                        "Manual bitrate: {:.1} Mbps; estimated ISO ~{:.1} GB (custom disc size)",
                        video_bitrate as f64 / 1_000_000.0,
                        estimate.estimated_iso_bytes as f64 / 1_000_000_000.0,
                    ));
                }
                for warning in &estimate.warnings {
                    reporter.warn(warning.clone());
                }
            }
            Err(err) => reporter.warn(format!("could not estimate disc size: {err:#}")),
        }
    }

    // Free-space preflight runs before the output folder, staging directory,
    // or `.work` directory is created or cleared.
    if let Some(video_bitrate) = effective.encoding.video_bitrate {
        match crate::bitrate::estimate_project_size(&effective, &probed_infos, video_bitrate) {
            Ok(estimate) => {
                let preflight = crate::space::preflight_output(
                    &output,
                    estimate.total_duration,
                    estimate.total_audio_bits,
                    video_bitrate,
                    estimate.estimated_iso_bytes,
                    options.iso,
                );
                crate::space::enforce(&preflight, reporter)?;
            }
            Err(err) => reporter.warn(format!(
                "could not estimate free-space requirement: {err:#}"
            )),
        }
    }

    prepare_output(&output)?;
    let staging = tempfile::Builder::new()
        .prefix(".building-")
        .tempdir_in(&output)
        .with_context(|| {
            format!(
                "could not create a build staging folder in {}",
                output.display()
            )
        })?;
    let work = output.join(".work");
    if work.exists() {
        std::fs::remove_dir_all(&work)?;
    }
    ensure_dir(&work)?;

    let project = &effective;
    let encoder = crate::encode::preflight_encoder_with_support(
        project.encoding.encoder,
        reporter,
        options.hardware_support.as_ref(),
    );

    let fps = if project.encoding.fps.is_some() {
        project.fps()?
    } else {
        infos[0].fps.ok_or_else(|| {
            anyhow::anyhow!(
                "could not determine the source frame rate for title {:?}; set [encoding] fps",
                project.titles[0].name
            )
        })?
    };
    let resolution = project.resolution();
    let video_attr = VideoAttr::from_fps_resolution(fps, resolution)?;

    let mut audio_plans = Vec::with_capacity(project.titles.len());
    for (i, title) in project.titles.iter().enumerate() {
        let info = &infos[i];
        let (audio_tracks, audio_attrs) = plan_title_audio(project, title, info)?;
        for (k, track) in audio_tracks.iter().enumerate() {
            reporter.log(format!(
                "  title {:?} audio {}: {}",
                title.name,
                k + 1,
                track.description
            ));
            if let Some(warning) = &track.warning {
                reporter.warn(format!(
                    "title {:?} audio {}: {}",
                    title.name,
                    k + 1,
                    warning
                ));
            }
        }
        let mut subtitle_paths = Vec::new();
        let mut pg_langs = Vec::new();
        if title.subtitles.len() > MAX_SUBTITLE_TRACKS {
            bail!("title {:?} has too many subtitle tracks", title.name);
        }
        for (k, sub) in title.subtitles.iter().enumerate() {
            let path = if sub.is_srt() {
                prepare_srt_subtitle(&output, resolution, fps, info.duration, sub, reporter)
                    .with_context(|| format!("title {:?} subtitle track {}", title.name, k + 1))?
            } else {
                sub.file.clone()
            };
            subtitle_paths.push(path);
            pg_langs.push(language_bytes(&sub.language));
        }
        audio_plans.push((audio_tracks, audio_attrs, subtitle_paths, pg_langs));
    }

    let n = project.titles.len();
    let mut title_runs = Vec::with_capacity(n);
    let movie_progress_span = 0.50 / n as f32;
    for i in 0..n {
        let title = &project.titles[i];
        let info = &infos[i];
        let (audio_resolved, audio_attrs, subtitle_paths, pg_langs) = audio_plans[i].clone();
        let base = 0.05 + i as f32 * movie_progress_span;
        let movie_clip = cached_movie(
            project,
            title,
            info,
            fps,
            &output,
            &audio_resolved,
            &subtitle_paths,
            &encoder,
            reporter,
            base,
            movie_progress_span,
            &format!("Encoding title {} of {}", i + 1, n),
        )?;
        reporter.log(format!("Using title encode: {}", movie_clip.display()));
        reporter.progress(0.56, "Scanning titles");
        let movie_scan = scan(&movie_clip, VIDEO_PID)
            .with_context(|| format!("could not scan encoded title {:?}", title.name))?;
        let movie_marks = chapter_marks(&title.chapters, &movie_scan);
        let scene_len = title.scene_chapters().len();
        if scene_len > 0 && movie_marks.len() < scene_len + 1 {
            bail!(
                "title {:?}: some chapter points did not land on distinct key frames",
                title.name
            );
        }
        reporter.log(format!(
            "  title {:?}: {:.2}s, {} key frames, {} chapter marks",
            title.name,
            movie_scan.end_pts.saturating_sub(movie_scan.first_pts) as f64 / 90_000.0,
            movie_scan.entries.len(),
            movie_marks.len()
        ));
        title_runs.push(TitleRun {
            audio_resolved,
            audio_attrs,
            pg_langs,
            movie_clip,
            movie_scan,
            movie_marks,
        });
    }

    if options.no_menu {
        let first_feature = features::feature_indices(project)
            .first()
            .copied()
            .unwrap_or(0);
        return build_no_menu(
            project,
            options,
            &output,
            staging.path(),
            &work,
            &title_runs[first_feature],
            &video_attr,
        );
    }

    if project.disc_mode == DiscMode::Series {
        return build_series(
            project,
            options,
            &output,
            staging.path(),
            &work,
            &title_runs,
            &video_attr,
            fps,
            reporter,
        );
    }

    reporter.log("Rendering menus...");
    reporter.progress(0.57, "Rendering menu artwork");
    let theme = MenuTheme::from_menu(&project.menu);
    let template = theme.template;
    let base_canvas = menu::base_canvas(project)?;
    let menu_seconds = match project.menu.music.as_deref() {
        Some(music) => crate::media::duration(music)?.clamp(1.0, 120.0),
        None => 1.0,
    };
    let feature_indices = features::feature_indices(project);
    let special_indices = features::special_feature_indices(project);
    let feature_count = feature_indices.len();
    if feature_count == 0 {
        bail!("movie mode needs at least one main feature");
    }
    let special_active = features::special_features_active(project);
    let special_count = if special_active {
        special_indices.len()
    } else {
        0
    };
    let resolved_audio_plans: Vec<Option<&[ResolvedAudio]>> = title_runs
        .iter()
        .map(|run| Some(run.audio_resolved.as_slice()))
        .collect();
    let setup_active = features::setup_menu_active_with_plans(project, &resolved_audio_plans);
    let feature_scene_counts: Vec<usize> = feature_indices
        .iter()
        .map(|&gi| project.titles[gi].scene_chapters().len())
        .collect();
    let feature_scene_page_counts: Vec<usize> = feature_scene_counts
        .iter()
        .map(|&count| {
            if count == 0 {
                1
            } else {
                count.div_ceil(scenes::SCENES_PER_PAGE)
            }
        })
        .collect();
    let ids = features::allocate_movie_menu_ids_with_scene_pages(
        feature_count,
        special_count,
        setup_active,
        &feature_scene_page_counts,
    )?;
    let has_titles = feature_count > 1;
    let special_pages = features::special_feature_pages(project);
    let root_title = ids.root_title();
    let graph = features::build_movie_graph(&ids, &feature_scene_counts)?;
    let scene_aux_indices = &graph.scene_aux_indices;

    let bdmv = staging.path().join("BDMV");
    let cert = staging.path().join("CERTIFICATE");
    for dir in [
        "PLAYLIST",
        "CLIPINF",
        "STREAM",
        "AUXDATA",
        "BDJO",
        "JAR",
        "META",
        "BACKUP/PLAYLIST",
        "BACKUP/CLIPINF",
        "BACKUP/BDJO",
    ] {
        ensure_dir(&bdmv.join(dir))?;
    }
    ensure_dir(&cert.join("BACKUP"))?;
    let mut popup_subpaths: Vec<Option<IgSubPath>> = vec![None; project.titles.len()];
    let mut next_clip_id = ids.total_playlists as u32 + 1;
    for (gi, run) in title_runs.iter().enumerate() {
        let playback = ids.playback_for_title(project, gi)?;
        let dest = bdmv.join(format!("STREAM/{:05}.m2ts", playback));
        link_or_copy(&run.movie_clip, &dest)?;
        if project.popup_menu_for_title(gi) {
            let subclip_id = u16::try_from(next_clip_id)
                .map_err(|_| anyhow::anyhow!("too many clips for pop-up menu sub-paths"))?;
            next_clip_id += 1;
            let mark_count = chapter_marks(&project.titles[gi].chapters, &run.movie_scan)
                .len()
                .max(1);
            let ig = popup::popup_ig_stream(
                theme,
                project.resolution(),
                &video_attr,
                run.audio_attrs.len(),
                run.pg_langs.len(),
                mark_count,
            )?;
            let clip = format!("{subclip_id:05}");
            let info = write_ig_subclip(&bdmv.join(format!("STREAM/{clip}.m2ts")), &ig)?;
            write_pair(
                &bdmv,
                &format!("CLIPINF/{clip}.clpi"),
                &clpi_ig_subclip(info.packets, info.ics_spn, info.first_pts, info.end_pts),
            )?;
            popup_subpaths[gi] = Some(IgSubPath {
                subpath_id: 0,
                subclip_id: 0,
                clip,
                in_time: (info.first_pts / 2) as u32,
                out_time: (info.end_pts / 2) as u32,
            });
        }
    }

    let menu_total = (2 * feature_count
        + usize::from(has_titles)
        + if special_active { special_pages } else { 0 }
        + usize::from(setup_active))
    .max(1) as f32;
    let menu_progress_base = 0.57;
    let menu_progress_span = 0.09 / menu_total;
    let mut menu_index = 0usize;
    let mut encoded_menus = Vec::with_capacity(menu_total as usize);
    let mut encode_one_menu = |spec: MenuSpec| -> Result<EncodedMenu> {
        let pb = menu_progress_base + menu_index as f32 * menu_progress_span;
        menu_index += 1;
        build_menu_clip(
            project,
            &bdmv,
            &work,
            &video_attr,
            spec,
            theme,
            resolution,
            menu_seconds,
            project.menu.music.as_deref(),
            fps,
            reporter,
            pb,
            menu_progress_span,
        )
    };

    reporter.log("Encoding menus...");

    // Feature Main Menus (Play / Scenes / Titles / Special Features / Setup).
    for (feature_ordinal, &gi) in feature_indices.iter().enumerate() {
        reporter.check_cancel()?;
        let title = &project.titles[gi];
        let layout = main_layout_full(
            template,
            has_titles,
            special_active,
            setup_active,
            &project.menu.layout,
        );
        let mut button_specs: Vec<(String, String, Rect, Vec<[u8; 12]>)> = vec![
            (
                "play".to_string(),
                "Play".to_string(),
                layout.play,
                vec![jump_title(ids.feature_playback[feature_ordinal])],
            ),
            (
                "scenes".to_string(),
                "Scenes".to_string(),
                layout.scenes,
                vec![jump_title(ids.feature_scenes[feature_ordinal])],
            ),
        ];
        if let Some(rect) = layout.titles {
            button_specs.push((
                "titles".to_string(),
                "Titles".to_string(),
                rect,
                vec![jump_title(root_title)],
            ));
        }
        if let Some(rect) = layout.special {
            button_specs.push((
                "special-features".to_string(),
                "Special Features".to_string(),
                rect,
                vec![jump_title(ids.special_pages[0])],
            ));
        }
        if let (Some(rect), Some(setup_id)) = (layout.setup, ids.setup_menu) {
            button_specs.push((
                "audio-subtitles".to_string(),
                "Audio & Subtitles".to_string(),
                rect,
                vec![jump_title(setup_id)],
            ));
        }
        let rects: Vec<Rect> = button_specs.iter().map(|(_, _, rect, _)| *rect).collect();
        let navs: Vec<[Option<usize>; 4]> = if special_active || setup_active {
            rect_navs(&rects)
        } else {
            stack_nav(button_specs.len(), template)
        };
        let buttons = button_specs
            .into_iter()
            .zip(navs)
            .map(|((id, label, rect, commands), nav)| MenuButtonSpec {
                id,
                label,
                rect,
                art: MenuButtonArt::Text,
                commands,
                nav,
            })
            .collect();
        let main_id = ids.feature_main[feature_ordinal];
        let heading = project.title_heading(gi);
        let subtitle = project.title_subtitle(gi);
        encoded_menus.push(encode_one_menu(MenuSpec {
            playlist_id: main_id,
            background: paint_main_background(theme, &base_canvas, &heading, &subtitle),
            buttons,
            default: 0,
            required_audio_streams: 0,
            pg_langs: Vec::new(),
        })?);
        let _ = title;
    }

    // Feature Scenes menus (paginated in clean 9-button pages when needed).
    for (feature_ordinal, &gi) in feature_indices.iter().enumerate() {
        let title = &project.titles[gi];
        let scene_times: Vec<f64> = title.scene_chapters().to_vec();
        let page_count = feature_scene_page_counts[feature_ordinal];
        let paginated = page_count > 1;
        for page in 0..page_count {
            reporter.check_cancel()?;
            let start = page * scenes::SCENES_PER_PAGE;
            let end = (start + scenes::SCENES_PER_PAGE).min(scene_times.len());
            let page_len = end.saturating_sub(start);
            let layout = if paginated {
                scenes_layout_with_overrides(template, scenes::SCENES_PER_PAGE, &Default::default())
            } else {
                scenes_layout_with_overrides(template, scene_times.len(), &project.menu.layout)
            };
            let base_subtitle = if has_titles {
                project.title_heading(gi)
            } else {
                "Select a scene".to_string()
            };
            let scene_subtitle = if paginated {
                if base_subtitle.is_empty() {
                    format!("Page {} of {}", page + 1, page_count)
                } else {
                    format!("{base_subtitle} · Page {} of {}", page + 1, page_count)
                }
            } else {
                base_subtitle
            };
            let mut buttons = Vec::with_capacity(page_len + 3);
            for slot in 0..page_len {
                let k = start + slot;
                let time = scene_times[k];
                let thumb = thumbnail(&title.video, time)?;
                let rect = layout.cell(slot);
                let nav = if paginated {
                    [None; 4]
                } else {
                    scene_nav(slot, &layout, scene_times.len())
                };
                buttons.push(MenuButtonSpec {
                    id: format!("scene-{k}"),
                    label: title.scene_display_title(k),
                    rect,
                    art: MenuButtonArt::Scene(thumb),
                    commands: vec![jump_object(scene_aux_indices[feature_ordinal][k])],
                    nav,
                });
            }
            let back_index;
            if paginated {
                let nav_rects = scenes_page_nav_rects(page > 0, page + 1 < page_count);
                let mut nav_specs: Vec<(&str, &str, Rect, u16)> = Vec::new();
                let mut nav_idx = 0usize;
                if page > 0 {
                    if let Some(id) = ids.scene_page(feature_ordinal, page - 1) {
                        nav_specs.push(("prev-page", "Prev Page", nav_rects[nav_idx], id));
                        nav_idx += 1;
                    }
                }
                if page + 1 < page_count {
                    if let Some(id) = ids.scene_page(feature_ordinal, page + 1) {
                        nav_specs.push(("next-page", "Next Page", nav_rects[nav_idx], id));
                        nav_idx += 1;
                    }
                }
                nav_specs.push((
                    "back",
                    "Back",
                    nav_rects[nav_idx],
                    ids.feature_main[feature_ordinal],
                ));
                for (id, label, rect, target) in nav_specs {
                    buttons.push(MenuButtonSpec {
                        id: id.to_string(),
                        label: label.to_string(),
                        rect,
                        art: MenuButtonArt::Text,
                        commands: vec![jump_title(target)],
                        nav: [None; 4],
                    });
                }
                let rects: Vec<Rect> = buttons.iter().map(|b| b.rect).collect();
                let navs = rect_navs(&rects);
                for (button, nav) in buttons.iter_mut().zip(navs) {
                    button.nav = nav;
                }
                back_index = buttons.len() - 1;
            } else {
                back_index = buttons.len();
                let mut back_nav = [Some(back_index); 4];
                back_nav[0] = Some(if back_index > 0 {
                    back_index - 1
                } else {
                    back_index
                });
                buttons.push(MenuButtonSpec {
                    id: "back".to_string(),
                    label: "Back".to_string(),
                    rect: layout.back,
                    art: MenuButtonArt::Text,
                    commands: vec![jump_title(ids.feature_main[feature_ordinal])],
                    nav: back_nav,
                });
            }
            let playlist_id = if page == 0 {
                ids.feature_scenes[feature_ordinal]
            } else {
                ids.scene_page(feature_ordinal, page)
                    .ok_or_else(|| anyhow::anyhow!("missing scene page playlist"))?
            };
            encoded_menus.push(encode_one_menu(MenuSpec {
                playlist_id,
                background: paint_scenes_background(theme, &base_canvas, "Scenes", &scene_subtitle),
                buttons,
                default: if page_len == 0 { back_index } else { 0 },
                required_audio_streams: 0,
                pg_langs: Vec::new(),
            })?);
        }
    }

    // Multi-feature title list (main features only; bonus clips live behind
    // the Special Features button).
    if let Some(list_id) = ids.title_list {
        reporter.check_cancel()?;
        let heading = project
            .menu
            .title
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| project.name.clone());
        let mut subtitle = project.menu.subtitle.clone().unwrap_or_default();
        if subtitle.is_empty() {
            subtitle = "Select a title".to_string();
        }
        let layout: TitleListLayout = title_list_layout(template, feature_count);
        let mut rects: Vec<Rect> = (0..feature_count).map(|k| layout.cell(k)).collect();
        let mut button_specs: Vec<(String, String, Rect, Vec<[u8; 12]>)> = feature_indices
            .iter()
            .enumerate()
            .map(|(k, &gi)| {
                (
                    format!("title-{k}"),
                    project.titles[gi].name.clone(),
                    layout.cell(k),
                    vec![jump_title(ids.feature_main[k])],
                )
            })
            .collect();
        let (special_rect, setup_rect) = title_list_extras_layout(special_active, setup_active);
        if let Some(rect) = special_rect {
            rects.push(rect);
            button_specs.push((
                "special-features".to_string(),
                "Special Features".to_string(),
                rect,
                vec![jump_title(ids.special_pages[0])],
            ));
        }
        if let (Some(rect), Some(setup_id)) = (setup_rect, ids.setup_menu) {
            rects.push(rect);
            button_specs.push((
                "audio-subtitles".to_string(),
                "Audio & Subtitles".to_string(),
                rect,
                vec![jump_title(setup_id)],
            ));
        }
        let navs = if special_active || setup_active {
            rect_navs(&rects)
        } else {
            let _ = &rects;
            grid_navs(&layout, feature_count)
        };
        let buttons = button_specs
            .into_iter()
            .zip(navs)
            .map(|((id, label, rect, commands), nav)| MenuButtonSpec {
                id,
                label,
                rect,
                art: MenuButtonArt::Text,
                commands,
                nav,
            })
            .collect();
        encoded_menus.push(encode_one_menu(MenuSpec {
            playlist_id: list_id,
            background: paint_main_background(theme, &base_canvas, &heading, &subtitle),
            buttons,
            default: 0,
            required_audio_streams: 0,
            pg_langs: Vec::new(),
        })?);
    }

    // Special Features pages.
    if special_active && special_count > 0 {
        for page in 0..special_pages {
            reporter.check_cancel()?;
            let range = menu::episode_range(special_count, SPECIAL_FEATURES_PER_PAGE, page);
            let geometry = menu::page_geometry(
                SPECIAL_FEATURES_PER_PAGE,
                range.len(),
                page > 0,
                page + 1 < special_pages,
            );
            let navs = menu::page_navs(&geometry);
            let mut buttons = Vec::with_capacity(range.len() + geometry.nav_buttons.len());
            for (slot, special_ordinal) in range.clone().enumerate() {
                let gi = special_indices[special_ordinal];
                let title = &project.titles[gi];
                let card_title = features::special_feature_title(project, gi, special_ordinal);
                let runtime = menu::format_runtime(
                    title_runs[gi]
                        .movie_scan
                        .end_pts
                        .saturating_sub(title_runs[gi].movie_scan.first_pts)
                        as f64
                        / 90_000.0,
                );
                let thumb = thumbnail(&title.video, 0.0)?;
                buttons.push(MenuButtonSpec {
                    id: format!("special-{special_ordinal}"),
                    label: card_title.clone(),
                    rect: geometry.cards[slot],
                    art: MenuButtonArt::EpisodeCard {
                        thumbnail: thumb,
                        title: card_title,
                        runtime,
                    },
                    commands: vec![jump_title(ids.special_playback[special_ordinal])],
                    nav: navs[slot],
                });
            }
            for (j, button) in geometry.nav_buttons.iter().enumerate() {
                let (id, label, target) = match button.kind {
                    PageNavKind::Prev => ("prev-page", "Prev Page", ids.special_pages[page - 1]),
                    PageNavKind::Next => ("next-page", "Next Page", ids.special_pages[page + 1]),
                    PageNavKind::Main => ("main-menu", "Main Menu", root_title),
                };
                buttons.push(MenuButtonSpec {
                    id: id.to_string(),
                    label: label.to_string(),
                    rect: button.rect,
                    art: MenuButtonArt::Text,
                    commands: vec![jump_title(target)],
                    nav: navs[range.len() + j],
                });
            }
            encoded_menus.push(encode_one_menu(MenuSpec {
                playlist_id: ids.special_pages[page],
                background: menu::special_features_background(
                    theme,
                    &base_canvas,
                    page,
                    special_pages,
                ),
                buttons,
                default: 0,
                required_audio_streams: 0,
                pg_langs: Vec::new(),
            })?);
        }
    }

    // Audio & Subtitles setup menu (SetStream buttons).
    if let Some(setup_id) = ids.setup_menu {
        reporter.check_cancel()?;
        let audio_options =
            features::setup_audio_options_with_plans(project, &resolved_audio_plans);
        let subtitle_options = features::setup_subtitle_options(project);
        let geometry = menu::setup_menu_geometry(audio_options.len(), subtitle_options.len());
        let mut buttons = Vec::with_capacity(geometry.buttons.len());
        for (index, (kind, rect)) in geometry.buttons.iter().copied().enumerate() {
            let (id, label, commands) = match kind {
                menu::SetupButtonKind::Audio(option) => (
                    format!("setup-audio-{option}"),
                    audio_options[option].label.clone(),
                    features::setup_audio_button_commands(audio_options[option].stream, setup_id),
                ),
                menu::SetupButtonKind::Subtitle(option) => (
                    format!("setup-subtitle-{option}"),
                    subtitle_options[option].label.clone(),
                    features::setup_subtitle_button_commands(
                        subtitle_options[option].stream,
                        setup_id,
                    ),
                ),
                menu::SetupButtonKind::Back => (
                    "setup-back".to_string(),
                    "Back to Main Menu".to_string(),
                    features::setup_back_commands(root_title),
                ),
            };
            buttons.push(MenuButtonSpec {
                id,
                label,
                rect,
                art: MenuButtonArt::Text,
                commands,
                nav: geometry.navs[index],
            });
        }
        encoded_menus.push(encode_one_menu(MenuSpec {
            playlist_id: setup_id,
            background: menu::setup_menu_background(
                theme,
                &base_canvas,
                audio_options.len(),
                subtitle_options.len(),
            ),
            buttons,
            default: 0,
            required_audio_streams: audio_options.len(),
            pg_langs: setup_dummy_pg_langs(project),
        })?);
    }

    reporter.log("Writing BDMV...");
    reporter.progress(0.66, "Writing BDMV structure");

    for (gi, run) in title_runs.iter().enumerate() {
        let playlist_id = ids.playback_for_title(project, gi)?;
        let scan = &run.movie_scan;
        let popup = project.popup_menu_for_title(gi);
        let marks: Vec<Mark> = chapter_marks(&project.titles[gi].chapters, scan)
            .into_iter()
            .map(|time| Mark { item: 0, time })
            .collect();
        let item = PlayItem {
            clip: format!("{playlist_id:05}"),
            in_time: (scan.first_pts / 2) as u32,
            out_time: (scan.end_pts / 2) as u32,
            video: video_attr.clone(),
            audio: run.audio_attrs.clone(),
            pg: run.pg_langs.clone(),
            ig: popup,
            ig_subpath: popup_subpaths[gi].clone(),
            still_mode: 0,
            still_time: 0,
            uo: 0,
        };
        write_pair(
            &bdmv,
            &format!("PLAYLIST/{playlist_id:05}.mpls"),
            &mpls(&[item], &marks, 0),
        )?;
        // The main movie clip has no IG stream; the pop-up lives in its
        // preloaded IG sub-path clip.
        write_pair(
            &bdmv,
            &format!("CLIPINF/{playlist_id:05}.clpi"),
            &clpi(scan, &video_attr, &run.audio_attrs, &run.pg_langs, false),
        )?;
    }
    for menu in &encoded_menus {
        let id = menu.playlist_id;
        let mark = [Mark {
            item: 0,
            time: (menu.scan.first_pts / 2) as u32,
        }];
        write_pair(
            &bdmv,
            &format!("PLAYLIST/{id:05}.mpls"),
            &mpls(&[menu.item.clone()], &mark, 0),
        )?;
        write_pair(
            &bdmv,
            &format!("CLIPINF/{id:05}.clpi"),
            &clpi(
                &menu.scan,
                &video_attr,
                &menu.item.audio,
                &menu.item.pg,
                true,
            ),
        )?;
    }

    let title_objects: Vec<u16> = (0..ids.total_playlists).collect();
    let mut interactive: Vec<usize> = Vec::new();
    for k in 0..feature_count {
        interactive.push(ids.feature_main[k] as usize - 1);
        interactive.push(ids.feature_scenes[k] as usize - 1);
    }
    if let Some(id) = ids.title_list {
        interactive.push(id as usize - 1);
    }
    for id in &ids.special_pages {
        interactive.push(*id as usize - 1);
    }
    for pages in &ids.feature_scene_extra_pages {
        for id in pages {
            interactive.push(*id as usize - 1);
        }
    }
    if let Some(id) = ids.setup_menu {
        interactive.push(id as usize - 1);
    }
    interactive.sort_unstable();
    interactive.dedup();
    write_pair(
        &bdmv,
        "index.bdmv",
        &index_bdmv(
            &title_objects,
            graph.first_play_object,
            graph.top_menu_object,
            &video_attr,
            &interactive,
        ),
    )?;
    write_pair(&bdmv, "MovieObject.bdmv", &movie_objects(&graph.objects))?;

    reporter.check_cancel()?;
    commit_staging(staging.path(), &output)?;
    drop(staging);
    if options.keep_work {
        reporter.log(format!("  work files kept in {}", work.display()));
    } else {
        std::fs::remove_dir_all(&work).ok();
    }

    reporter.log(format!("Done: {}", output.join("BDMV").display()));
    reporter.log(format!(
        "  title: {} ({} key frames)",
        fmt_time(
            title_runs[0]
                .movie_scan
                .end_pts
                .saturating_sub(title_runs[0].movie_scan.first_pts) as f64
                / 90_000.0,
        ),
        title_runs[0].movie_scan.entries.len()
    ));
    reporter.log(format!("  titles: {}", project.titles.len()));
    reporter.log(format!(
        "  scenes: {}",
        project.titles[0].scene_chapters().len()
    ));
    reporter.log(format!("  menu music: {}", project.menu.music.is_some()));
    if options.iso {
        let iso = crate::iso::write_iso(&output, &project.name, reporter)?;
        reporter.log(format!("ISO: {}", iso.display()));
    }
    reporter.progress(1.0, "Done");
    Ok(output)
}

fn setup_dummy_pg_langs(project: &Project) -> Vec<[u8; 3]> {
    let features = features::feature_indices(project);
    let max_subs = features
        .iter()
        .map(|&i| project.titles[i].subtitles.len())
        .max()
        .unwrap_or(0);
    (0..max_subs)
        .map(|k| {
            features
                .iter()
                .map(|&i| &project.titles[i])
                .find(|title| k < title.subtitles.len())
                .map(|title| language_bytes(&title.subtitles[k].language))
                .unwrap_or(*b"und")
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn build_series(
    project: &Project,
    options: &BuildOptions,
    output: &Path,
    staging: &Path,
    work: &Path,
    title_runs: &[TitleRun],
    video_attr: &VideoAttr,
    fps: (u32, u32),
    reporter: &Reporter,
) -> Result<PathBuf> {
    let series = project
        .series
        .as_ref()
        .context("series disc mode requires a [series] configuration block")?;
    let feature_indices = features::feature_indices(project);
    let special_indices = features::special_feature_indices(project);
    let n = feature_indices.len();
    if n == 0 {
        bail!("series mode requires at least one episode");
    }
    let special_active = features::special_features_active(project);
    let special_count = if special_active {
        special_indices.len()
    } else {
        0
    };
    let resolved_audio_plans: Vec<Option<&[ResolvedAudio]>> = title_runs
        .iter()
        .map(|run| Some(run.audio_resolved.as_slice()))
        .collect();
    let setup_active = features::setup_menu_active_with_plans(project, &resolved_audio_plans);
    let per_page = series.episodes_per_page;
    let page_count = menu::page_count(n, per_page);
    let submenus = series.episode_submenus;
    let has_scenes: Vec<bool> = feature_indices
        .iter()
        .map(|&gi| !project.titles[gi].scene_chapters().is_empty())
        .collect();
    let series_scene_page_counts: Vec<usize> = feature_indices
        .iter()
        .map(|&gi| {
            let count = project.titles[gi].scene_chapters().len();
            if count == 0 {
                0
            } else {
                count.div_ceil(scenes::SCENES_PER_PAGE)
            }
        })
        .collect();
    let special_pages = features::special_feature_pages(project);
    let ids = menu::allocate_series_ids_with_scene_pages(
        n,
        page_count,
        submenus,
        &has_scenes,
        special_count,
        setup_active,
        &series_scene_page_counts,
    );
    reporter.log(format!(
        "Series mode: {} episode(s), {} page(s), {} per page, episode submenus {}",
        n, page_count, per_page, submenus
    ));
    if special_active {
        reporter.log(format!(
            "  special features: {} clip(s), {} page(s)",
            special_count, special_pages
        ));
    }
    if setup_active {
        reporter.log("  setup menu: Audio & Subtitles");
    }

    let bdmv = staging.join("BDMV");
    let cert = staging.join("CERTIFICATE");
    for dir in [
        "PLAYLIST",
        "CLIPINF",
        "STREAM",
        "AUXDATA",
        "BDJO",
        "JAR",
        "META",
        "BACKUP/PLAYLIST",
        "BACKUP/CLIPINF",
        "BACKUP/BDJO",
    ] {
        ensure_dir(&bdmv.join(dir))?;
    }
    ensure_dir(&cert.join("BACKUP"))?;
    let mut playback_by_title = vec![0u16; project.titles.len()];
    for (ep, &gi) in feature_indices.iter().enumerate() {
        playback_by_title[gi] = ids.episodes[ep];
    }
    for (sp, &gi) in special_indices.iter().enumerate() {
        if sp < ids.special_playback.len() {
            playback_by_title[gi] = ids.special_playback[sp];
        }
    }
    let theme = MenuTheme::from_menu(&project.menu);
    let mut popup_subpaths: Vec<Option<IgSubPath>> = vec![None; project.titles.len()];
    let mut next_clip_id = ids.total_playlists as u32 + 1;
    for (gi, run) in title_runs.iter().enumerate() {
        let playback = playback_by_title[gi];
        if playback == 0 {
            continue;
        }
        let dest = bdmv.join(format!("STREAM/{:05}.m2ts", playback));
        link_or_copy(&run.movie_clip, &dest)?;
        if project.popup_menu_for_title(gi) {
            let subclip_id = u16::try_from(next_clip_id)
                .map_err(|_| anyhow::anyhow!("too many clips for pop-up menu sub-paths"))?;
            next_clip_id += 1;
            let mark_count = chapter_marks(&project.titles[gi].chapters, &run.movie_scan)
                .len()
                .max(1);
            let ig = popup::popup_ig_stream(
                theme,
                project.resolution(),
                video_attr,
                run.audio_attrs.len(),
                run.pg_langs.len(),
                mark_count,
            )?;
            let clip = format!("{subclip_id:05}");
            let info = write_ig_subclip(&bdmv.join(format!("STREAM/{clip}.m2ts")), &ig)?;
            write_pair(
                &bdmv,
                &format!("CLIPINF/{clip}.clpi"),
                &clpi_ig_subclip(info.packets, info.ics_spn, info.first_pts, info.end_pts),
            )?;
            popup_subpaths[gi] = Some(IgSubPath {
                subpath_id: 0,
                subclip_id: 0,
                clip,
                in_time: (info.first_pts / 2) as u32,
                out_time: (info.end_pts / 2) as u32,
            });
        }
    }

    let theme = MenuTheme::from_menu(&project.menu);
    let template = theme.template;
    let base_canvas = menu::base_canvas(project)?;
    let menu_seconds = match project.menu.music.as_deref() {
        Some(music) => crate::media::duration(music)?.clamp(1.0, 120.0),
        None => 1.0,
    };
    let mut thumbs: Vec<RgbaImage> = Vec::with_capacity(project.titles.len());
    for (i, title) in project.titles.iter().enumerate() {
        reporter.check_cancel()?;
        thumbs.push(
            thumbnail(&title.video, 0.0)
                .with_context(|| format!("could not create episode {} thumbnail", i + 1))?,
        );
    }

    // Build the MovieObject graph up front: scene playback helpers and
    // special-feature return targets are referenced while assembling menus.
    let scene_counts: Vec<usize> = feature_indices
        .iter()
        .map(|&gi| project.titles[gi].scene_chapters().len())
        .collect();
    let graph = crate::series::build_series_graph(&ids, per_page, submenus, &scene_counts)?;
    let scene_aux_indices = &graph.scene_aux_indices;

    let runtime_of = |gi: usize| {
        let scan = &title_runs[gi].movie_scan;
        menu::format_runtime(scan.end_pts.saturating_sub(scan.first_pts) as f64 / 90_000.0)
    };

    let mut specs: Vec<MenuSpec> = Vec::new();

    // Series Main Menu.
    {
        reporter.check_cancel()?;
        let layout = main_layout_full(
            template,
            false,
            special_active,
            setup_active,
            &project.menu.layout,
        );
        let mut button_specs: Vec<(String, String, Rect, Vec<[u8; 12]>)> = vec![
            (
                "play-all".to_string(),
                "Play All".to_string(),
                layout.play,
                crate::series::play_all_commands(ids.episodes[0]),
            ),
            (
                "episodes".to_string(),
                "Episodes".to_string(),
                layout.scenes,
                crate::series::normal_play_commands(ids.pages[0]),
            ),
        ];
        if let Some(rect) = layout.special {
            button_specs.push((
                "special-features".to_string(),
                "Special Features".to_string(),
                rect,
                crate::series::normal_play_commands(ids.special_pages[0]),
            ));
        }
        if let (Some(rect), Some(setup_id)) = (layout.setup, ids.setup_menu) {
            button_specs.push((
                "audio-subtitles".to_string(),
                "Audio & Subtitles".to_string(),
                rect,
                crate::series::normal_play_commands(setup_id),
            ));
        }
        let rects: Vec<Rect> = button_specs.iter().map(|(_, _, rect, _)| *rect).collect();
        let navs: Vec<[Option<usize>; 4]> = if special_active || setup_active {
            rect_navs(&rects)
        } else {
            crate::menu::two_button_nav(template).into_iter().collect()
        };
        let buttons = button_specs
            .into_iter()
            .zip(navs)
            .map(|((id, label, rect, commands), nav)| MenuButtonSpec {
                id,
                label,
                rect,
                art: MenuButtonArt::Text,
                commands,
                nav,
            })
            .collect();
        specs.push(MenuSpec {
            playlist_id: ids.series_main,
            background: menu::series_main_background(theme, &base_canvas, series),
            buttons,
            default: 0,
            required_audio_streams: 0,
            pg_langs: Vec::new(),
        });
    }

    // Episode Select pages.
    for page in 0..page_count {
        reporter.check_cancel()?;
        let range = menu::episode_range(n, per_page, page);
        let geometry = menu::page_geometry(per_page, range.len(), page > 0, page + 1 < page_count);
        let navs = menu::page_navs(&geometry);
        let mut buttons = Vec::with_capacity(range.len() + geometry.nav_buttons.len());
        for (slot, ep_index) in range.clone().enumerate() {
            let gi = feature_indices[ep_index];
            let code_title = menu::episode_code_title(project, gi);
            let runtime = runtime_of(gi);
            let target = if submenus {
                ids.details[ep_index].unwrap_or(ids.episodes[ep_index])
            } else {
                ids.episodes[ep_index]
            };
            buttons.push(MenuButtonSpec {
                id: format!("episode-{ep_index}"),
                label: code_title.clone(),
                rect: geometry.cards[slot],
                art: MenuButtonArt::EpisodeCard {
                    thumbnail: thumbs[gi].clone(),
                    title: code_title,
                    runtime,
                },
                commands: crate::series::normal_play_commands(target),
                nav: navs[slot],
            });
        }
        for (j, button) in geometry.nav_buttons.iter().enumerate() {
            let (id, label, target) = match button.kind {
                PageNavKind::Prev => ("prev-page", "Prev Page", ids.pages[page - 1]),
                PageNavKind::Next => ("next-page", "Next Page", ids.pages[page + 1]),
                PageNavKind::Main => ("main-menu", "Main Menu", ids.series_main),
            };
            buttons.push(MenuButtonSpec {
                id: id.to_string(),
                label: label.to_string(),
                rect: button.rect,
                art: MenuButtonArt::Text,
                commands: crate::series::normal_play_commands(target),
                nav: navs[range.len() + j],
            });
        }
        specs.push(MenuSpec {
            playlist_id: ids.pages[page],
            background: menu::page_background(theme, &base_canvas, series, page, page_count),
            buttons,
            default: 0,
            required_audio_streams: 0,
            pg_langs: Vec::new(),
        });
    }

    // Optional episode detail submenus.
    if submenus {
        for ep in 0..n {
            reporter.check_cancel()?;
            let gi = feature_indices[ep];
            let title = &project.titles[gi];
            let detail_id = ids.details[ep]
                .ok_or_else(|| anyhow::anyhow!("missing episode detail playlist id"))?;
            let episode_number = title.display_episode_number(ep);
            let episode_title = title.display_episode_title(ep);
            let runtime = runtime_of(gi);
            let geometry = menu::detail_geometry(has_scenes[ep]);
            let navs = menu::detail_navs(geometry.buttons.len());
            let page_id = ids.pages[menu::page_of_episode(ep, per_page)];
            let mut buttons = Vec::with_capacity(geometry.buttons.len());
            for (j, button) in geometry.buttons.iter().enumerate() {
                let (id, label, target) = match button.action {
                    DetailAction::Play => ("play-episode", "Play Episode", ids.episodes[ep]),
                    DetailAction::Scenes => (
                        "episode-scenes",
                        "Scenes / Chapters",
                        ids.scene_page(ep, 0).unwrap_or(detail_id),
                    ),
                    DetailAction::Back => ("back-episodes", "Back to Episodes", page_id),
                };
                buttons.push(MenuButtonSpec {
                    id: id.to_string(),
                    label: label.to_string(),
                    rect: button.rect,
                    art: MenuButtonArt::Text,
                    commands: crate::series::normal_play_commands(target),
                    nav: navs[j],
                });
            }
            specs.push(MenuSpec {
                playlist_id: detail_id,
                background: menu::detail_background(
                    theme,
                    &base_canvas,
                    series,
                    episode_number,
                    &episode_title,
                    &runtime,
                    title.synopsis.as_deref().unwrap_or(""),
                    Some(&thumbs[gi]),
                ),
                buttons,
                default: 0,
                required_audio_streams: 0,
                pg_langs: Vec::new(),
            });
        }
    }

    // Optional per-episode scene grids (only reachable from detail submenus).
    if submenus {
        for ep in 0..n {
            if !has_scenes[ep] {
                continue;
            }
            let gi = feature_indices[ep];
            let title = &project.titles[gi];
            let scene_times: Vec<f64> = title.scene_chapters().to_vec();
            let page_count = series_scene_page_counts[ep].max(1);
            let paginated = page_count > 1;
            let detail_id = ids.details[ep]
                .ok_or_else(|| anyhow::anyhow!("missing episode detail playlist id"))?;
            let episode_subtitle = menu::episode_code_title(project, gi);
            for page in 0..page_count {
                reporter.check_cancel()?;
                let start = page * scenes::SCENES_PER_PAGE;
                let end = (start + scenes::SCENES_PER_PAGE).min(scene_times.len());
                let page_len = end.saturating_sub(start);
                let layout = if paginated {
                    scenes_layout_with_overrides(
                        template,
                        scenes::SCENES_PER_PAGE,
                        &Default::default(),
                    )
                } else {
                    scenes_layout_with_overrides(template, scene_times.len(), &project.menu.layout)
                };
                let grid_id = ids
                    .scene_page(ep, page)
                    .ok_or_else(|| anyhow::anyhow!("missing episode scene playlist id"))?;
                let subtitle = if paginated {
                    format!("{episode_subtitle} · Page {} of {}", page + 1, page_count)
                } else {
                    episode_subtitle.clone()
                };
                let mut buttons = Vec::with_capacity(page_len + 3);
                for slot in 0..page_len {
                    let k = start + slot;
                    let time = scene_times[k];
                    let thumb = thumbnail(&title.video, time)?;
                    let nav = if paginated {
                        [None; 4]
                    } else {
                        scene_nav(slot, &layout, scene_times.len())
                    };
                    buttons.push(MenuButtonSpec {
                        id: format!("episode-{ep}-scene-{k}"),
                        label: title.scene_display_title(k),
                        rect: layout.cell(slot),
                        art: MenuButtonArt::Scene(thumb),
                        commands: vec![set_gpr(0, 0), jump_object(scene_aux_indices[ep][k])],
                        nav,
                    });
                }
                let back_index;
                if paginated {
                    let nav_rects = scenes_page_nav_rects(page > 0, page + 1 < page_count);
                    let mut nav_specs: Vec<(&str, &str, Rect, u16)> = Vec::new();
                    let mut nav_idx = 0usize;
                    if page > 0 {
                        if let Some(id) = ids.scene_page(ep, page - 1) {
                            nav_specs.push(("prev-page", "Prev Page", nav_rects[nav_idx], id));
                            nav_idx += 1;
                        }
                    }
                    if page + 1 < page_count {
                        if let Some(id) = ids.scene_page(ep, page + 1) {
                            nav_specs.push(("next-page", "Next Page", nav_rects[nav_idx], id));
                            nav_idx += 1;
                        }
                    }
                    nav_specs.push(("back", "Back", nav_rects[nav_idx], detail_id));
                    for (id, label, rect, target) in nav_specs {
                        buttons.push(MenuButtonSpec {
                            id: id.to_string(),
                            label: label.to_string(),
                            rect,
                            art: MenuButtonArt::Text,
                            commands: crate::series::normal_play_commands(target),
                            nav: [None; 4],
                        });
                    }
                    let rects: Vec<Rect> = buttons.iter().map(|b| b.rect).collect();
                    let navs = rect_navs(&rects);
                    for (button, nav) in buttons.iter_mut().zip(navs) {
                        button.nav = nav;
                    }
                    back_index = buttons.len() - 1;
                } else {
                    back_index = buttons.len();
                    let mut back_nav = [Some(back_index); 4];
                    back_nav[0] = Some(if back_index > 0 {
                        back_index - 1
                    } else {
                        back_index
                    });
                    buttons.push(MenuButtonSpec {
                        id: "back".to_string(),
                        label: "Back".to_string(),
                        rect: layout.back,
                        art: MenuButtonArt::Text,
                        commands: crate::series::normal_play_commands(detail_id),
                        nav: back_nav,
                    });
                }
                specs.push(MenuSpec {
                    playlist_id: grid_id,
                    background: paint_scenes_background(theme, &base_canvas, "Scenes", &subtitle),
                    buttons,
                    default: if page_len == 0 { back_index } else { 0 },
                    required_audio_streams: 0,
                    pg_langs: Vec::new(),
                });
            }
        }
    }

    // Special Features pages.
    if special_active && special_count > 0 {
        for page in 0..special_pages {
            reporter.check_cancel()?;
            let range = menu::episode_range(special_count, SPECIAL_FEATURES_PER_PAGE, page);
            let geometry = menu::page_geometry(
                SPECIAL_FEATURES_PER_PAGE,
                range.len(),
                page > 0,
                page + 1 < special_pages,
            );
            let navs = menu::page_navs(&geometry);
            let mut buttons = Vec::with_capacity(range.len() + geometry.nav_buttons.len());
            for (slot, special_ordinal) in range.clone().enumerate() {
                let gi = special_indices[special_ordinal];
                let card_title = features::special_feature_title(project, gi, special_ordinal);
                let runtime = runtime_of(gi);
                buttons.push(MenuButtonSpec {
                    id: format!("special-{special_ordinal}"),
                    label: card_title.clone(),
                    rect: geometry.cards[slot],
                    art: MenuButtonArt::EpisodeCard {
                        thumbnail: thumbs[gi].clone(),
                        title: card_title,
                        runtime,
                    },
                    commands: crate::series::normal_play_commands(
                        ids.special_playback[special_ordinal],
                    ),
                    nav: navs[slot],
                });
            }
            for (j, button) in geometry.nav_buttons.iter().enumerate() {
                let (id, label, target) = match button.kind {
                    PageNavKind::Prev => ("prev-page", "Prev Page", ids.special_pages[page - 1]),
                    PageNavKind::Next => ("next-page", "Next Page", ids.special_pages[page + 1]),
                    PageNavKind::Main => ("main-menu", "Main Menu", ids.series_main),
                };
                buttons.push(MenuButtonSpec {
                    id: id.to_string(),
                    label: label.to_string(),
                    rect: button.rect,
                    art: MenuButtonArt::Text,
                    commands: crate::series::normal_play_commands(target),
                    nav: navs[range.len() + j],
                });
            }
            specs.push(MenuSpec {
                playlist_id: ids.special_pages[page],
                background: menu::special_features_background(
                    theme,
                    &base_canvas,
                    page,
                    special_pages,
                ),
                buttons,
                default: 0,
                required_audio_streams: 0,
                pg_langs: Vec::new(),
            });
        }
    }

    // Audio & Subtitles setup menu (SetStream buttons).
    if let Some(setup_id) = ids.setup_menu {
        reporter.check_cancel()?;
        let audio_options =
            features::setup_audio_options_with_plans(project, &resolved_audio_plans);
        let subtitle_options = features::setup_subtitle_options(project);
        let geometry = menu::setup_menu_geometry(audio_options.len(), subtitle_options.len());
        let mut buttons = Vec::with_capacity(geometry.buttons.len());
        for (index, (kind, rect)) in geometry.buttons.iter().copied().enumerate() {
            let (id, label, commands) = match kind {
                menu::SetupButtonKind::Audio(option) => (
                    format!("setup-audio-{option}"),
                    audio_options[option].label.clone(),
                    features::setup_audio_button_commands(audio_options[option].stream, setup_id),
                ),
                menu::SetupButtonKind::Subtitle(option) => (
                    format!("setup-subtitle-{option}"),
                    subtitle_options[option].label.clone(),
                    features::setup_subtitle_button_commands(
                        subtitle_options[option].stream,
                        setup_id,
                    ),
                ),
                menu::SetupButtonKind::Back => (
                    "setup-back".to_string(),
                    "Back to Main Menu".to_string(),
                    features::setup_back_commands(ids.series_main),
                ),
            };
            buttons.push(MenuButtonSpec {
                id,
                label,
                rect,
                art: MenuButtonArt::Text,
                commands,
                nav: geometry.navs[index],
            });
        }
        specs.push(MenuSpec {
            playlist_id: setup_id,
            background: menu::setup_menu_background(
                theme,
                &base_canvas,
                audio_options.len(),
                subtitle_options.len(),
            ),
            buttons,
            default: 0,
            required_audio_streams: audio_options.len(),
            pg_langs: setup_dummy_pg_langs(project),
        });
    }

    reporter.log("Rendering menus...");
    reporter.progress(0.57, "Rendering menu artwork");
    let menu_total = specs.len().max(1) as f32;
    let menu_progress_base = 0.57;
    let menu_progress_span = 0.09 / menu_total;
    let mut encoded_menus = Vec::with_capacity(specs.len());
    for (index, spec) in specs.into_iter().enumerate() {
        let pb = menu_progress_base + index as f32 * menu_progress_span;
        encoded_menus.push(build_menu_clip(
            project,
            &bdmv,
            work,
            video_attr,
            spec,
            theme,
            project.resolution(),
            menu_seconds,
            project.menu.music.as_deref(),
            fps,
            reporter,
            pb,
            menu_progress_span,
        )?);
    }

    reporter.log("Writing BDMV...");
    reporter.progress(0.66, "Writing BDMV structure");

    for (gi, run) in title_runs.iter().enumerate() {
        let playlist_id = playback_by_title[gi];
        if playlist_id == 0 {
            continue;
        }
        let scan = &run.movie_scan;
        let popup = project.popup_menu_for_title(gi);
        let marks: Vec<Mark> = chapter_marks(&project.titles[gi].chapters, scan)
            .into_iter()
            .map(|time| Mark { item: 0, time })
            .collect();
        let item = PlayItem {
            clip: format!("{playlist_id:05}"),
            in_time: (scan.first_pts / 2) as u32,
            out_time: (scan.end_pts / 2) as u32,
            video: video_attr.clone(),
            audio: run.audio_attrs.clone(),
            pg: run.pg_langs.clone(),
            ig: popup,
            ig_subpath: popup_subpaths[gi].clone(),
            still_mode: 0,
            still_time: 0,
            uo: 0,
        };
        write_pair(
            &bdmv,
            &format!("PLAYLIST/{playlist_id:05}.mpls"),
            &mpls(&[item], &marks, 0),
        )?;
        write_pair(
            &bdmv,
            &format!("CLIPINF/{playlist_id:05}.clpi"),
            &clpi(scan, video_attr, &run.audio_attrs, &run.pg_langs, false),
        )?;
    }
    for menu in &encoded_menus {
        let id = menu.playlist_id;
        let mark = [Mark {
            item: 0,
            time: (menu.scan.first_pts / 2) as u32,
        }];
        write_pair(
            &bdmv,
            &format!("PLAYLIST/{id:05}.mpls"),
            &mpls(&[menu.item.clone()], &mark, 0),
        )?;
        write_pair(
            &bdmv,
            &format!("CLIPINF/{id:05}.clpi"),
            &clpi(
                &menu.scan,
                video_attr,
                &menu.item.audio,
                &menu.item.pg,
                true,
            ),
        )?;
    }

    // MovieObjects come from the series graph: one slot per playlist/title
    // number (1..total), plus First Play, Top Menu, cleanup and scene helpers.
    if graph.objects.len() < graph.cleanup_object as usize + 1 {
        bail!("internal error: series object count mismatch");
    }
    let title_objects: Vec<u16> = (0..ids.total_playlists).collect();
    let interactive: Vec<usize> = (1..=ids.total_playlists)
        .filter(|id| !ids.episodes.contains(id) && !ids.special_playback.contains(id))
        .map(|id| id as usize - 1)
        .collect();
    write_pair(
        &bdmv,
        "index.bdmv",
        &index_bdmv(
            &title_objects,
            graph.first_play_object,
            graph.top_menu_object,
            video_attr,
            &interactive,
        ),
    )?;
    write_pair(&bdmv, "MovieObject.bdmv", &movie_objects(&graph.objects))?;

    reporter.check_cancel()?;
    commit_staging(staging, output)?;
    if options.keep_work {
        reporter.log(format!("  work files kept in {}", work.display()));
    } else {
        std::fs::remove_dir_all(work).ok();
    }
    reporter.log(format!("Done: {}", output.join("BDMV").display()));
    reporter.log(format!("  episodes: {}", n));
    if special_active {
        reporter.log(format!("  special features: {}", special_count));
    }
    reporter.log(format!(
        "  pages: {} ({} per page, submenus {})",
        page_count, per_page, submenus
    ));
    if setup_active {
        reporter.log("  setup menu: Audio & Subtitles");
    }
    if options.iso {
        let iso = crate::iso::write_iso(output, &project.name, reporter)?;
        reporter.log(format!("ISO: {}", iso.display()));
    }
    reporter.progress(1.0, "Done");
    Ok(output.to_path_buf())
}

fn build_no_menu(
    project: &Project,
    options: &BuildOptions,
    output: &Path,
    staging: &Path,
    work: &Path,
    run: &TitleRun,
    video_attr: &VideoAttr,
) -> Result<PathBuf> {
    let reporter = &options.reporter;
    reporter.check_cancel()?;
    let bdmv = staging.join("BDMV");
    let cert = staging.join("CERTIFICATE");
    for dir in [
        "PLAYLIST",
        "CLIPINF",
        "STREAM",
        "AUXDATA",
        "BDJO",
        "JAR",
        "META",
        "BACKUP/PLAYLIST",
        "BACKUP/CLIPINF",
        "BACKUP/BDJO",
    ] {
        ensure_dir(&bdmv.join(dir))?;
    }
    ensure_dir(&cert.join("BACKUP"))?;
    link_or_copy(&run.movie_clip, &bdmv.join("STREAM/00001.m2ts"))?;
    let item = PlayItem {
        clip: "00001".to_string(),
        in_time: (run.movie_scan.first_pts / 2) as u32,
        out_time: (run.movie_scan.end_pts / 2) as u32,
        video: video_attr.clone(),
        audio: run.audio_attrs.clone(),
        pg: run.pg_langs.clone(),
        ig: false,
        ig_subpath: None,
        still_mode: 0,
        still_time: 0,
        uo: 0,
    };
    let marks: Vec<Mark> = run
        .movie_marks
        .iter()
        .map(|time| Mark {
            item: 0,
            time: *time,
        })
        .collect();
    write_pair(&bdmv, "PLAYLIST/00001.mpls", &mpls(&[item], &marks, 0))?;
    write_pair(
        &bdmv,
        "CLIPINF/00001.clpi",
        &clpi(
            &run.movie_scan,
            video_attr,
            &run.audio_attrs,
            &run.pg_langs,
            false,
        ),
    )?;
    write_pair(
        &bdmv,
        "index.bdmv",
        &index_bdmv(&[0], 1, 2, video_attr, &[]),
    )?;
    write_pair(
        &bdmv,
        "MovieObject.bdmv",
        &movie_objects(&[vec![play_pl(1)], vec![jump_title(1)], vec![jump_title(1)]]),
    )?;
    reporter.check_cancel()?;
    commit_staging(staging, output)?;
    if options.keep_work {
        reporter.log(format!("  work files kept in {}", work.display()));
    } else {
        std::fs::remove_dir_all(work).ok();
    }
    let final_bdmv = output.join("BDMV");
    reporter.log(format!(
        "Done (no-menu diagnostic): {}",
        final_bdmv.display()
    ));
    if options.iso {
        let iso = crate::iso::write_iso(output, &project.name, reporter)?;
        reporter.log(format!("ISO: {}", iso.display()));
    }
    reporter.progress(1.0, "Done");
    Ok(output.to_path_buf())
}

#[allow(clippy::too_many_arguments)]
fn build_menu_clip(
    project: &Project,
    bdmv: &Path,
    work: &Path,
    video_attr: &VideoAttr,
    spec: MenuSpec,
    theme: MenuTheme,
    resolution: OutputResolution,
    menu_seconds: f64,
    music: Option<&Path>,
    fps: (u32, u32),
    reporter: &Reporter,
    progress_base: f32,
    progress_span: f32,
) -> Result<EncodedMenu> {
    reporter.check_cancel()?;
    let id = spec.playlist_id;
    let bg_path = work.join(format!("menu-{id:05}-bg.png"));
    let sup_path = work.join(format!("menu-{id:05}.sup"));
    let clip_path = work.join(format!("menu-{id:05}.m2ts"));
    let bg = template::resize_to_resolution(&spec.background.image, resolution);
    bg.save(&bg_path)
        .with_context(|| format!("could not save {}", bg_path.display()))?;
    let mut buttons = Vec::with_capacity(spec.buttons.len());
    for b in spec.buttons {
        let rect = b.rect.scaled(resolution);
        let (normal, focus) = match b.art {
            MenuButtonArt::Text => (
                template::scale_button_to_rect(theme, &b.label, false, b.rect, resolution),
                template::scale_button_to_rect(theme, &b.label, true, b.rect, resolution),
            ),
            MenuButtonArt::Scene(thumb) => (
                template::scale_scene_button_to_rect(
                    theme, &thumb, &b.label, false, b.rect, resolution,
                ),
                template::scale_scene_button_to_rect(
                    theme, &thumb, &b.label, true, b.rect, resolution,
                ),
            ),
            MenuButtonArt::EpisodeCard {
                thumbnail,
                title,
                runtime,
            } => {
                let target = b.rect.scaled(resolution);
                let render = |focused: bool| {
                    let image = menu::render_episode_card(
                        theme,
                        &thumbnail,
                        &title,
                        &runtime,
                        focused,
                        b.rect.w as u32,
                        b.rect.h as u32,
                    );
                    if target.w as u32 == image.width() && target.h as u32 == image.height() {
                        image
                    } else {
                        image::imageops::resize(
                            &image,
                            target.w as u32,
                            target.h as u32,
                            image::imageops::FilterType::Lanczos3,
                        )
                    }
                };
                (render(false), render(true))
            }
        };
        let mut button = Button::new(&b.id, rect.x, rect.y, normal, focus, b.commands);
        button.nav = b.nav;
        buttons.push(button);
    }
    let ig = ig_stream(
        &buttons,
        video_attr.frame_rate,
        spec.default,
        resolution.width() as u16,
        resolution.height() as u16,
    )?;
    std::fs::write(&sup_path, ig)?;
    let base_audio = usize::from(music.is_some());
    let total_audio = base_audio.max(spec.required_audio_streams);
    let dummy_audio = total_audio - base_audio;
    let pg_langs = spec.pg_langs;
    let dummy_pg = pg_langs.len();
    encode_menu(&MenuEncode {
        background: &bg_path,
        sup: &sup_path,
        music,
        out: &clip_path,
        fps,
        resolution,
        seconds: menu_seconds,
        fast: project.encoding.fast,
        dummy_audio,
        dummy_pg,
        reporter,
        progress_base,
        progress_span,
    })?;
    let mut stream_types = vec![(IG_PID, 0x91)];
    for k in 0..dummy_pg {
        stream_types.push((PG_PID + k as u16, 0x90));
    }
    set_stream_types(&clip_path, &stream_types, PMT_PID)?;
    let pids = stream_pids(&clip_path, PMT_PID)?;
    if pids.get(&IG_PID) != Some(&0x91) {
        bail!(
            "menu playlist {id}: IG stream type is {:?}, expected 0x91",
            pids.get(&IG_PID)
        );
    }
    for k in 0..dummy_pg {
        let pid = PG_PID + k as u16;
        if pids.get(&pid) != Some(&0x90) {
            bail!(
                "menu playlist {id}: placeholder PG stream {pid:#06x} type is {:?}, expected 0x90",
                pids.get(&pid)
            );
        }
    }
    let scan_result = scan(&clip_path, VIDEO_PID)?;
    copy_file(&clip_path, &bdmv.join(format!("STREAM/{id:05}.m2ts")))?;
    let item = PlayItem {
        clip: format!("{id:05}"),
        in_time: (scan_result.first_pts / 2) as u32,
        out_time: (scan_result.end_pts / 2) as u32,
        video: video_attr.clone(),
        audio: vec![AudioAttr::und_ac3(2); total_audio],
        pg: pg_langs,
        ig: true,
        ig_subpath: None,
        still_mode: 2,
        still_time: 0,
        uo: 0,
    };
    Ok(EncodedMenu {
        playlist_id: id,
        item,
        scan: scan_result,
    })
}

fn stack_nav(count: usize, template: crate::project::MenuTemplate) -> Vec<[Option<usize>; 4]> {
    let horizontal = matches!(template, crate::project::MenuTemplate::Cinema);
    (0..count)
        .map(|i| {
            let mut nav = [Some(i); 4];
            if horizontal {
                nav[2] = Some(if i > 0 { i - 1 } else { i });
                nav[3] = Some(if i + 1 < count { i + 1 } else { i });
            } else {
                nav[0] = Some(if i > 0 { i - 1 } else { i });
                nav[1] = Some(if i + 1 < count { i + 1 } else { i });
            }
            nav
        })
        .collect()
}

/// Bottom navigation row for paginated Scenes menus (reuses the episode-grid
/// centered Prev/Next/Back pattern).
fn scenes_page_nav_rects(has_prev: bool, has_next: bool) -> Vec<Rect> {
    let mut kinds = Vec::new();
    if has_prev {
        kinds.push(0u8);
    }
    if has_next {
        kinds.push(1u8);
    }
    kinds.push(2u8);
    let w = if kinds.len() >= 3 { 300u32 } else { 320u32 };
    let h = 64u32;
    let gap = 30i32;
    let total = kinds.len() as i32 * w as i32 + (kinds.len() as i32 - 1) * gap;
    let x0 = (1920 - total) / 2;
    kinds
        .iter()
        .enumerate()
        .map(|(i, _)| Rect::new(x0 + i as i32 * (w as i32 + gap), 938, w, h))
        .collect()
}

fn scene_nav(i: usize, layout: &template::ScenesLayout, count: usize) -> [Option<usize>; 4] {
    let row = i / layout.cols;
    let col = i % layout.cols;
    let up = if row > 0 { i - layout.cols } else { i };
    let down = if row + 1 < layout.rows && i + layout.cols < count {
        i + layout.cols
    } else {
        count
    };
    let left = if col > 0 { i - 1 } else { i };
    let right = if col + 1 < layout.cols && i + 1 < count {
        i + 1
    } else {
        i
    };
    [Some(up), Some(down), Some(left), Some(right)]
}

fn grid_navs(layout: &TitleListLayout, count: usize) -> Vec<[Option<usize>; 4]> {
    (0..count)
        .map(|i| {
            let row = i / layout.cols;
            let col = i % layout.cols;
            let up = if row > 0 { i - layout.cols } else { i };
            let down = if row + 1 < layout.rows && i + layout.cols < count {
                i + layout.cols
            } else {
                i
            };
            let left = if col > 0 { i - 1 } else { i };
            let right = if col + 1 < layout.cols && i + 1 < count {
                i + 1
            } else {
                i
            };
            [Some(up), Some(down), Some(left), Some(right)]
        })
        .collect()
}

/// Build a one-disc playback diagnostic with the current first title.
pub fn build_diagnostic(project: &Project, options: &BuildOptions) -> Result<PathBuf> {
    let reporter = &options.reporter;
    reporter.check_cancel()?;
    let tools = crate::util::check_tools();
    if !tools.ok() {
        bail!("{}", tools.issues.join("\n"));
    }
    let output = project.output.clone();
    project.validate_output_folder()?;
    prepare_output(&output)?;
    let staging = tempfile::Builder::new()
        .prefix(".building-")
        .tempdir_in(&output)?;
    let work = output.join(".work");
    if work.exists() {
        std::fs::remove_dir_all(&work)?;
    }
    ensure_dir(&work)?;
    let title = project
        .titles
        .first()
        .ok_or_else(|| anyhow::anyhow!("the project has no titles"))?;
    let info = probe(&title.video)?;
    if info.duration < 1.0 {
        bail!("the source video is too short");
    }
    info.check_supported_range()?;
    let mut normalized = project.clone();
    normalized.titles.truncate(1);
    normalized.validate_for_build(&[info.duration])?;
    let project = &normalized;
    let title = &project.titles[0];
    let fps = if project.encoding.fps.is_some() {
        project.fps()?
    } else {
        info.fps.ok_or_else(|| {
            anyhow::anyhow!(
                "could not determine the source frame rate for title {:?}; set [encoding] fps",
                project.titles[0].name
            )
        })?
    };
    let resolution = project.resolution();
    let video_attr = VideoAttr::from_fps_resolution(fps, resolution)?;
    let (audio_resolved, audio_attrs) = plan_title_audio(project, title, &info)?;
    let encoder = crate::encode::preflight_encoder_with_support(
        project.encoding.encoder,
        reporter,
        options.hardware_support.as_ref(),
    );
    let movie_clip = cached_movie(
        project,
        title,
        &info,
        fps,
        &output,
        &audio_resolved,
        &[],
        &encoder,
        reporter,
        0.05,
        0.50,
        "Encoding title",
    )?;
    let movie_scan = scan(&movie_clip, VIDEO_PID)?;
    let movie_marks = chapter_marks(&title.chapters, &movie_scan);
    let bdmv = staging.path().join("BDMV");
    let cert = staging.path().join("CERTIFICATE");
    for dir in [
        "PLAYLIST",
        "CLIPINF",
        "STREAM",
        "AUXDATA",
        "BDJO",
        "JAR",
        "META",
        "BACKUP/PLAYLIST",
        "BACKUP/CLIPINF",
        "BACKUP/BDJO",
    ] {
        ensure_dir(&bdmv.join(dir))?;
    }
    ensure_dir(&cert.join("BACKUP"))?;
    link_or_copy(&movie_clip, &bdmv.join("STREAM/00001.m2ts"))?;

    let base = menu::base_canvas(project)?;
    let theme = MenuTheme::from_menu(&project.menu);
    let bg = paint_main_background(
        theme,
        &base,
        "Playback diagnostic",
        "Press A-F and note what happens",
    );
    let labels = [
        ("a", "A: JumpTitle 1"),
        ("b", "B: JumpObject 0"),
        ("c", "C: PlayMark only"),
        ("d", "D: PlayMark + menu"),
        ("e", "E: No-marks title"),
        ("f", "F: Direct PlayPL"),
    ];
    let commands = vec![
        jump_title(1),
        jump_object(0),
        jump_object(5),
        jump_object(6),
        jump_title(3),
        play_pl(1),
    ];
    let mut buttons = Vec::new();
    for (i, ((id, label), command)) in labels.iter().zip(commands).enumerate() {
        let rect = Rect::new(580, 360 + i as i32 * 82, 760, 72);
        let mut nav = [Some(i); 4];
        nav[0] = Some(if i > 0 { i - 1 } else { i });
        nav[1] = Some(if i + 1 < labels.len() { i + 1 } else { i });
        buttons.push(MenuButtonSpec {
            id: id.to_string(),
            label: label.to_string(),
            rect,
            art: MenuButtonArt::Text,
            commands: vec![command],
            nav,
        });
    }
    let menu = build_menu_clip(
        project,
        &bdmv,
        &work,
        &video_attr,
        MenuSpec {
            playlist_id: 2,
            background: bg,
            buttons,
            default: 0,
            required_audio_streams: 0,
            pg_langs: Vec::new(),
        },
        theme,
        resolution,
        1.0,
        None,
        fps,
        reporter,
        0.60,
        0.06,
    )?;
    let movie_item = PlayItem {
        clip: "00001".to_string(),
        in_time: (movie_scan.first_pts / 2) as u32,
        out_time: (movie_scan.end_pts / 2) as u32,
        video: video_attr.clone(),
        audio: audio_attrs.clone(),
        pg: Vec::new(),
        ig: false,
        ig_subpath: None,
        still_mode: 0,
        still_time: 0,
        uo: 0,
    };
    write_pair(
        &bdmv,
        "PLAYLIST/00001.mpls",
        &mpls(
            &[movie_item.clone()],
            &movie_marks
                .iter()
                .map(|t| Mark { item: 0, time: *t })
                .collect::<Vec<_>>(),
            0,
        ),
    )?;
    write_pair(
        &bdmv,
        "PLAYLIST/00002.mpls",
        &mpls(
            &[menu.item.clone()],
            &[Mark {
                item: 0,
                time: (menu.scan.first_pts / 2) as u32,
            }],
            0,
        ),
    )?;
    write_pair(
        &bdmv,
        "PLAYLIST/00003.mpls",
        &mpls(
            &[movie_item],
            &[Mark {
                item: 0,
                time: (movie_scan.first_pts / 2) as u32,
            }],
            0,
        ),
    )?;
    write_pair(
        &bdmv,
        "CLIPINF/00001.clpi",
        &clpi(&movie_scan, &video_attr, &audio_attrs, &[], false),
    )?;
    write_pair(
        &bdmv,
        "CLIPINF/00002.clpi",
        &clpi(&menu.scan, &video_attr, &[], &[], true),
    )?;
    write_pair(
        &bdmv,
        "CLIPINF/00003.clpi",
        &clpi(&movie_scan, &video_attr, &audio_attrs, &[], false),
    )?;
    write_pair(
        &bdmv,
        "index.bdmv",
        &index_bdmv(&[0, 1, 2], 3, 4, &video_attr, &[1]),
    )?;
    let objects = vec![
        vec![play_pl(1)],
        vec![play_pl(2)],
        vec![play_pl(3)],
        vec![jump_title(2)],
        vec![jump_title(2)],
        vec![play_pl_mark(1, 0)],
        vec![play_pl_mark(1, 0), jump_title(2)],
    ];
    write_pair(&bdmv, "MovieObject.bdmv", &movie_objects(&objects))?;
    reporter.check_cancel()?;
    commit_staging(staging.path(), &output)?;
    drop(staging);
    if options.keep_work {
        reporter.log(format!("  work files kept in {}", work.display()));
    } else {
        std::fs::remove_dir_all(&work).ok();
    }
    reporter.log(format!(
        "Diagnostic disc: {}",
        output.join("BDMV").display()
    ));
    if options.iso {
        let iso = crate::iso::write_iso(&output, "DIAGNOSTIC", reporter)?;
        reporter.log(format!("ISO: {}", iso.display()));
    }
    reporter.progress(1.0, "Done");
    Ok(output)
}

fn plan_title_audio(
    project: &Project,
    title: &TitleConfig,
    info: &MediaInfo,
) -> Result<(Vec<ResolvedAudio>, Vec<AudioAttr>)> {
    let default_bitrate = project.encoding.audio_bitrate.unwrap_or(192_000);
    let tracks = resolve_title_audio(title, info, default_bitrate)?;
    let attrs = tracks
        .iter()
        .map(|resolved| {
            AudioAttr::new(
                resolved.coding,
                resolved.channels.min(255) as u8,
                resolved.language,
                resolved.sample_rate,
                resolved.bit_depth.map(|b| b.min(255) as u8),
            )
        })
        .collect();
    Ok((tracks, attrs))
}

fn cleanup_stale_movie_temps(cache: &Path, max_age: Duration) -> Result<usize> {
    let entries = std::fs::read_dir(cache)
        .with_context(|| format!("could not read cache directory {}", cache.display()))?;
    let now = SystemTime::now();
    let mut removed = 0usize;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !(name.starts_with(".movie-") && name.ends_with(".tmp")) {
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if !metadata.is_file() {
            continue;
        }
        let Ok(modified) = metadata.modified() else {
            continue;
        };
        if now.duration_since(modified).is_ok_and(|age| age >= max_age)
            && std::fs::remove_file(entry.path()).is_ok()
        {
            removed += 1;
        }
    }
    Ok(removed)
}

fn find_cached_title<F>(
    cache: &Path,
    keys: &[String],
    mut validate: F,
    reporter: &Reporter,
) -> Result<Option<PathBuf>>
where
    F: FnMut(&Path) -> Result<()>,
{
    for key in keys {
        let path = cache.join(format!("movie-{key}.m2ts"));
        if !path.exists() {
            continue;
        }
        match validate(&path) {
            Ok(()) => return Ok(Some(path)),
            Err(err) => {
                reporter.warn(format!(
                    "Cached title is unreadable ({err}); re-encoding it."
                ));
                std::fs::remove_file(&path)
                    .with_context(|| format!("could not remove bad cache {}", path.display()))?;
            }
        }
    }
    Ok(None)
}

fn cached_movie(
    project: &Project,
    title: &crate::project::TitleConfig,
    info: &crate::media::MediaInfo,
    fps: (u32, u32),
    output: &Path,
    audio_tracks: &[ResolvedAudio],
    subtitle_tracks: &[PathBuf],
    encoder: &ResolvedEncoder,
    reporter: &Reporter,
    progress_base: f32,
    progress_span: f32,
    progress_label: &str,
) -> Result<PathBuf> {
    let cache = cache_dir(output);
    ensure_dir(&cache)?;
    if let Err(err) = cleanup_stale_movie_temps(&cache, Duration::from_secs(3600)) {
        reporter.warn(format!("Could not clean stale cache temp files: {err:#}"));
    }
    let filter_plan = crate::encode::plan_filter(info, project.resolution(), fps, false);
    let mut resolved = encoder.clone();
    if resolved.backend.is_hardware()
        && !crate::encode::hardware_cadence_supported(project.resolution(), fps)
    {
        let reason = match project.resolution() {
            OutputResolution::P720 => format!(
                "{} hardware encoding is limited to Blu-ray 50p/59.94p cadences; using x264 for {:?} at {}/{} fps",
                resolved.backend.display_name(),
                title.name,
                fps.0,
                fps.1
            ),
            OutputResolution::P1080 => format!(
                "{} cannot emit LaserLab's Blu-ray fake-interlaced 1080p cadence for {}/{} fps; using x264 for {:?}",
                resolved.backend.display_name(),
                fps.0,
                fps.1,
                title.name
            ),
        };
        reporter.warn(reason.clone());
        resolved = resolved.with_x264_fallback(reason);
    }
    let lookup_key = movie_cache_key(
        project,
        title,
        info,
        fps,
        audio_tracks,
        subtitle_tracks,
        resolved.backend,
        filter_plan,
    )?;
    let x264_fallback_key = if resolved.backend.is_hardware() {
        Some(movie_cache_key(
            project,
            title,
            info,
            fps,
            audio_tracks,
            subtitle_tracks,
            EncoderBackend::X264,
            filter_plan,
        )?)
    } else {
        None
    };
    let mut lookup_keys = vec![lookup_key.clone()];
    if let Some(key) = &x264_fallback_key {
        lookup_keys.push(key.clone());
    }
    if let Some(cached) = find_cached_title(
        &cache,
        &lookup_keys,
        |path| scan(path, VIDEO_PID).map(|_| ()),
        reporter,
    )? {
        let used_x264_fallback = x264_fallback_key
            .as_ref()
            .is_some_and(|key| cached == cache.join(format!("movie-{key}.m2ts")));
        if used_x264_fallback {
            reporter.log("Using cached x264 fallback title encode; skipping GPU retry.");
        } else {
            reporter.log("Title encode is cached; reusing it.");
        }
        reporter.progress(
            progress_base + progress_span * 0.9,
            format!("Using cached {:?}", title.name),
        );
        return Ok(cached);
    }

    let tmp = cache.join(format!(".movie-{lookup_key}.tmp"));
    if tmp.exists() {
        std::fs::remove_file(&tmp)
            .with_context(|| format!("could not remove stale cache temp {}", tmp.display()))?;
    }
    reporter.log(format!(
        "Encoding title {:?} (first build; later scene edits reuse this)...",
        title.name
    ));
    let run_encode = |resolved: &ResolvedEncoder| -> Result<crate::encode::EncoderOutcome> {
        encode_movie(&MovieEncode {
            source: &title.video,
            source_info: info,
            out: &tmp,
            fps,
            resolution: project.resolution(),
            chapters: &title.chapters,
            duration: info.duration,
            audio_tracks,
            subtitle_tracks,
            video_bitrate: project.encoding.video_bitrate,
            fast: project.encoding.fast,
            encoder: resolved,
            source_override: false,
            reporter,
            progress_base,
            progress_span,
            progress_label,
        })
    };
    let mut outcome = match run_encode(&resolved) {
        Ok(outcome) => outcome,
        Err(err) => {
            let _ = std::fs::remove_file(&tmp);
            return Err(err);
        }
    };
    if outcome.backend.is_hardware() {
        let validation = scan(&tmp, VIDEO_PID).and_then(|scan| {
            let marks = chapter_marks(&title.chapters, &scan);
            let scene_len = title.scene_chapters().len();
            if scene_len > 0 && marks.len() < scene_len + 1 {
                bail!("chapter points did not all land on distinct key frames");
            }
            Ok(())
        });
        if let Err(err) = validation {
            let reason = format!(
                "hardware-encoded title {:?} failed stream/chapter validation ({err:#}); using x264",
                title.name
            );
            reporter.warn(reason.clone());
            let _ = std::fs::remove_file(&tmp);
            let fallback = resolved.with_x264_fallback(reason);
            outcome = match run_encode(&fallback) {
                Ok(outcome) => outcome,
                Err(err) => {
                    let _ = std::fs::remove_file(&tmp);
                    return Err(err);
                }
            };
        }
    }
    if let Err(err) = scan(&tmp, VIDEO_PID) {
        let _ = std::fs::remove_file(&tmp);
        bail!("the encoded title is unreadable: {err}");
    }
    let final_key = movie_cache_key(
        project,
        title,
        info,
        fps,
        audio_tracks,
        subtitle_tracks,
        outcome.backend,
        filter_plan,
    )?;
    if let Err(err) = reporter.check_cancel() {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    let final_path = cache.join(format!("movie-{final_key}.m2ts"));
    if final_path.exists() {
        std::fs::remove_file(&final_path)
            .with_context(|| format!("could not replace cache {}", final_path.display()))?;
    }
    std::fs::rename(&tmp, &final_path)
        .with_context(|| format!("could not commit encoded title {}", final_path.display()))?;
    Ok(final_path)
}

fn prepare_srt_subtitle(
    output: &Path,
    resolution: OutputResolution,
    fps: (u32, u32),
    duration: f64,
    sub: &crate::project::SubtitleTrackConfig,
    reporter: &Reporter,
) -> Result<PathBuf> {
    use std::hash::{Hash, Hasher};
    reporter.check_cancel()?;
    let style = sub.resolved_style();
    style.validate()?;
    let source = std::fs::read(&sub.file)
        .with_context(|| format!("could not read {}", sub.file.display()))?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    const PGS_AUTHOR_VERSION: u32 = 1;
    PGS_AUTHOR_VERSION.hash(&mut hasher);
    sub.file.hash(&mut hasher);
    source.hash(&mut hasher);
    resolution.as_str().hash(&mut hasher);
    pgs::fps_to_pcs_frame_rate(fps).hash(&mut hasher);
    ((duration * 1000.0).round() as i64).hash(&mut hasher);
    style.font_size.hash(&mut hasher);
    style.position.as_str().hash(&mut hasher);
    style.outline.hash(&mut hasher);
    style.margin.hash(&mut hasher);
    style.text_color.hash(&mut hasher);
    style.outline_color.hash(&mut hasher);
    let key = format!("{:016x}", hasher.finish());
    let dir = cache_dir(output).join("subs");
    ensure_dir(&dir)?;
    let path = dir.join(format!("sub-{key}.sup"));
    if path.is_file() {
        return Ok(path);
    }
    reporter.log(format!(
        "Authoring PGS subtitle from SRT: {}",
        sub.file.display()
    ));
    let cues = pgs::write_srt_as_sup(
        &sub.file,
        &path,
        resolution.width() as u16,
        resolution.height() as u16,
        pgs::fps_to_pcs_frame_rate(fps),
        &style,
        Some(duration),
    )
    .with_context(|| format!("could not author subtitles from {}", sub.file.display()))?;
    reporter.log(format!("  {} SRT cue(s) converted to PGS", cues));
    Ok(path)
}

fn cache_dir(output: &Path) -> PathBuf {
    let name = output
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("laserlab");
    output
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(format!(".{name}-cache"))
}

fn modified_nanos(metadata: &std::fs::Metadata) -> u128 {
    metadata
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

fn movie_cache_key(
    project: &Project,
    title: &crate::project::TitleConfig,
    info: &crate::media::MediaInfo,
    fps: (u32, u32),
    audio_tracks: &[ResolvedAudio],
    subtitle_tracks: &[PathBuf],
    encoder: EncoderBackend,
    filter_plan: FilterPlan,
) -> Result<String> {
    let metadata = std::fs::metadata(&title.video)
        .with_context(|| format!("could not stat {}", title.video.display()))?;
    let modified = modified_nanos(&metadata);
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    // Bump when encoder, mux, or audio meta parameters change.
    const CACHE_VERSION: u32 = 18;
    CACHE_VERSION.hash(&mut hasher);
    encoder.id().hash(&mut hasher);
    (filter_plan as u8).hash(&mut hasher);
    title.video.hash(&mut hasher);
    metadata.len().hash(&mut hasher);
    modified.hash(&mut hasher);
    fps.hash(&mut hasher);
    project.resolution().as_str().hash(&mut hasher);
    project.encoding.video_bitrate.hash(&mut hasher);
    project.encoding.fast.hash(&mut hasher);
    info.has_audio.hash(&mut hasher);
    let duration_ms = (info.duration * 1000.0).round() as i64;
    duration_ms.hash(&mut hasher);
    title.chapters.len().hash(&mut hasher);
    for c in &title.chapters {
        c.to_bits().hash(&mut hasher);
    }
    for track in audio_tracks {
        track.source.hash(&mut hasher);
        track.source_codec.hash(&mut hasher);
        track.language.hash(&mut hasher);
        track.coding.hash(&mut hasher);
        track.channels.hash(&mut hasher);
        track.sample_rate.hash(&mut hasher);
        track.bit_depth.hash(&mut hasher);
        track
            .coreless_eac3_policy
            .map(|policy| policy.as_str())
            .hash(&mut hasher);
        match track.action {
            crate::audio::AudioAction::Copy => 0u8.hash(&mut hasher),
            crate::audio::AudioAction::Encode { codec, bitrate } => {
                1u8.hash(&mut hasher);
                codec.ffmpeg_name().hash(&mut hasher);
                bitrate.hash(&mut hasher);
            }
        }
    }
    for sub in subtitle_tracks {
        sub.hash(&mut hasher);
        if let Ok(meta) = std::fs::metadata(sub) {
            meta.len().hash(&mut hasher);
            modified_nanos(&meta).hash(&mut hasher);
        }
    }
    Ok(format!("{:016x}", hasher.finish()))
}

fn prepare_output(output: &Path) -> Result<()> {
    if output.parent().is_none() {
        bail!("refusing to use a filesystem root as the output folder");
    }
    ensure_dir(output)?;
    for name in [".work", ".cache"] {
        let path = output.join(name);
        if path.exists() {
            std::fs::remove_dir_all(&path)
                .with_context(|| format!("could not clear {}", path.display()))?;
        }
    }
    Ok(())
}

fn remove_path_if_exists(path: &Path) -> Result<()> {
    if !path.exists() {
        return Ok(());
    }
    let meta = std::fs::symlink_metadata(path)?;
    if meta.is_dir() {
        std::fs::remove_dir_all(path)?;
    } else {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

fn commit_staging(staging: &Path, output: &Path) -> Result<()> {
    commit_staging_with(staging, output, &mut |from, to| std::fs::rename(from, to))
}

fn commit_staging_with(
    staging: &Path,
    output: &Path,
    rename: &mut dyn FnMut(&Path, &Path) -> std::io::Result<()>,
) -> Result<()> {
    let new_bdmv = staging.join("BDMV");
    if !new_bdmv.is_dir() {
        bail!("the build did not produce a BDMV folder");
    }
    let new_cert = staging.join("CERTIFICATE");
    let final_bdmv = output.join("BDMV");
    let final_cert = output.join("CERTIFICATE");
    let bak_bdmv = output.join("BDMV.bak");
    let bak_cert = output.join("CERTIFICATE.bak");
    remove_path_if_exists(&bak_bdmv)
        .with_context(|| format!("could not clear stale backup {}", bak_bdmv.display()))?;
    remove_path_if_exists(&bak_cert)
        .with_context(|| format!("could not clear stale backup {}", bak_cert.display()))?;

    let had_bdmv = final_bdmv.exists();
    let had_cert = final_cert.exists();
    let mut backed_bdmv = false;
    let mut backed_cert = false;

    if had_bdmv {
        if let Err(err) = rename(&final_bdmv, &bak_bdmv) {
            return Err(err).with_context(|| format!("could not back up {}", final_bdmv.display()));
        }
        backed_bdmv = true;
    }
    if had_cert {
        if let Err(err) = rename(&final_cert, &bak_cert) {
            if backed_bdmv {
                let _ = rename(&bak_bdmv, &final_bdmv);
            }
            return Err(err).with_context(|| format!("could not back up {}", final_cert.display()));
        }
        backed_cert = true;
    }

    let restore_backups = |rename: &mut dyn FnMut(&Path, &Path) -> std::io::Result<()>| {
        if backed_bdmv {
            let _ = rename(&bak_bdmv, &final_bdmv);
        }
        if backed_cert {
            let _ = rename(&bak_cert, &final_cert);
        }
    };

    if let Err(err) = rename(&new_bdmv, &final_bdmv) {
        restore_backups(rename);
        return Err(err).with_context(|| format!("could not install {}", final_bdmv.display()));
    }
    let install_cert = new_cert.is_dir();
    if install_cert {
        if let Err(err) = rename(&new_cert, &final_cert) {
            let _ = remove_path_if_exists(&final_bdmv);
            restore_backups(rename);
            return Err(err).with_context(|| format!("could not install {}", final_cert.display()));
        }
    } else if final_cert.exists() {
        // Keep behavior consistent if a caller stages only BDMV.
        let _ = remove_path_if_exists(&final_cert);
    }

    if backed_bdmv {
        let _ = remove_path_if_exists(&bak_bdmv);
    }
    if backed_cert {
        let _ = remove_path_if_exists(&bak_cert);
    }
    Ok(())
}

fn write_pair(bdmv: &Path, rel: &str, data: &[u8]) -> Result<()> {
    let path = bdmv.join(rel);
    if let Some(parent) = path.parent() {
        ensure_dir(parent)?;
    }
    std::fs::write(&path, data)?;
    let backup = bdmv.join("BACKUP").join(rel);
    if let Some(parent) = backup.parent() {
        ensure_dir(parent)?;
    }
    std::fs::write(backup, data)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(path: &Path, text: &str) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn movie_cache_key_includes_subsecond_mtime() {
        let dir = tempfile::tempdir().unwrap();
        let video = dir.path().join("video.mkv");
        touch(&video, "video");
        let title = crate::project::TitleConfig::new("Test", &video);
        let mut project = Project {
            name: "Cache Test".to_string(),
            output: dir.path().join("out"),
            menu: crate::project::MenuConfig::default(),
            encoding: crate::project::EncodingConfig::default(),
            disc_mode: DiscMode::Movie,
            series: None,
            special_features: false,
            setup_menu: crate::project::SetupMenuMode::Auto,
            titles: vec![title.clone()],
        };
        project.titles[0].chapters = vec![0.0];
        let info = MediaInfo {
            duration: 2.0,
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
        };
        let base = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        let file = std::fs::OpenOptions::new()
            .write(true)
            .open(&video)
            .unwrap();
        file.set_modified(base + std::time::Duration::from_nanos(111))
            .unwrap();
        drop(file);
        let x264_key = movie_cache_key(
            &project,
            &title,
            &info,
            (24000, 1001),
            &[],
            &[],
            EncoderBackend::X264,
            FilterPlan::Full,
        )
        .unwrap();
        let file = std::fs::OpenOptions::new()
            .write(true)
            .open(&video)
            .unwrap();
        file.set_modified(base + std::time::Duration::from_nanos(999))
            .unwrap();
        drop(file);
        let key2 = movie_cache_key(
            &project,
            &title,
            &info,
            (24000, 1001),
            &[],
            &[],
            EncoderBackend::X264,
            FilterPlan::Full,
        )
        .unwrap();
        assert_ne!(x264_key, key2);
        let nvenc_key = movie_cache_key(
            &project,
            &title,
            &info,
            (24000, 1001),
            &[],
            &[],
            EncoderBackend::Hardware(crate::encode::HardwareEncoder::Nvenc),
            FilterPlan::Full,
        )
        .unwrap();
        assert_ne!(key2, nvenc_key);
        let bypass_key = movie_cache_key(
            &project,
            &title,
            &info,
            (24000, 1001),
            &[],
            &[],
            EncoderBackend::X264,
            FilterPlan::Bypass,
        )
        .unwrap();
        assert_ne!(key2, bypass_key);
    }

    #[test]
    fn movie_cache_key_includes_coreless_eac3_policy() {
        let dir = tempfile::tempdir().unwrap();
        let video = dir.path().join("video.mkv");
        touch(&video, "video");
        let title = crate::project::TitleConfig::new("Test", &video);
        let project = Project {
            name: "Cache Policy Test".to_string(),
            output: dir.path().join("out"),
            menu: crate::project::MenuConfig::default(),
            encoding: crate::project::EncodingConfig::default(),
            disc_mode: DiscMode::Movie,
            series: None,
            special_features: false,
            setup_menu: crate::project::SetupMenuMode::Auto,
            titles: vec![title.clone()],
        };
        let info = MediaInfo {
            duration: 2.0,
            width: 1280,
            height: 720,
            fps: Some((24000, 1001)),
            avg_frame_rate: Some((24000, 1001)),
            sample_aspect_ratio: Some("1:1".to_string()),
            field_order: Some("progressive".to_string()),
            has_audio: true,
            audio_streams: Vec::new(),
            chapters: Vec::new(),
            subtitle_streams: Vec::new(),
            pix_fmt: "yuv420p".to_string(),
            color_range: Some("tv".to_string()),
            color_primaries: Some("bt709".to_string()),
            color_transfer: Some("bt709".to_string()),
            color_space: Some("bt709".to_string()),
            bits_per_raw_sample: None,
        };
        let stream = |policy| crate::audio::ResolvedAudio {
            source: Some(0),
            source_codec: Some("eac3".to_string()),
            language: *b"eng",
            action: crate::audio::AudioAction::Copy,
            coding: crate::hdmv::CODING_EAC3,
            channels: 6,
            sample_rate: 48_000,
            bit_depth: None,
            coreless_eac3_policy: policy,
            warning: None,
            description: String::new(),
        };
        let key_for = |tracks: &[crate::audio::ResolvedAudio]| {
            movie_cache_key(
                &project,
                &title,
                &info,
                (24000, 1001),
                tracks,
                &[],
                EncoderBackend::X264,
                FilterPlan::Full,
            )
            .unwrap()
        };
        let dual = key_for(&[stream(Some(
            crate::project::Eac3CompatMode::DualAc3Fallback,
        ))]);
        let keep = key_for(&[stream(Some(crate::project::Eac3CompatMode::KeepEac3Only))]);
        let transcode = key_for(&[stream(Some(crate::project::Eac3CompatMode::TranscodeAc3))]);
        let none = key_for(&[stream(None)]);
        assert_ne!(dual, keep);
        assert_ne!(dual, transcode);
        assert_ne!(dual, none);
        assert_ne!(keep, transcode);
    }

    fn setup_commit_fixture() -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("out");
        let staging = dir.path().join("stage");
        touch(&output.join("BDMV/old.txt"), "old bdmv");
        touch(&output.join("CERTIFICATE/old.txt"), "old cert");
        touch(&staging.join("BDMV/new.txt"), "new bdmv");
        touch(&staging.join("CERTIFICATE/new.txt"), "new cert");
        (dir, output, staging)
    }

    #[test]
    fn failed_certificate_install_restores_bdmv_and_certificate_backups() {
        let (_dir, output, staging) = setup_commit_fixture();
        let mut calls = 0usize;
        let result = commit_staging_with(&staging, &output, &mut |from, to| {
            calls += 1;
            if calls == 4 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "simulated locked output",
                ));
            }
            std::fs::rename(from, to)
        });
        assert!(result.is_err());
        assert_eq!(
            std::fs::read_to_string(output.join("BDMV/old.txt")).unwrap(),
            "old bdmv"
        );
        assert_eq!(
            std::fs::read_to_string(output.join("CERTIFICATE/old.txt")).unwrap(),
            "old cert"
        );
        assert!(!output.join("BDMV.bak").exists());
        assert!(!output.join("CERTIFICATE.bak").exists());
    }

    #[test]
    fn failed_certificate_backup_restores_bdmv_backup() {
        let (_dir, output, staging) = setup_commit_fixture();
        let mut calls = 0usize;
        let result = commit_staging_with(&staging, &output, &mut |from, to| {
            calls += 1;
            if calls == 2 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "simulated locked cert",
                ));
            }
            std::fs::rename(from, to)
        });
        assert!(result.is_err());
        assert_eq!(
            std::fs::read_to_string(output.join("BDMV/old.txt")).unwrap(),
            "old bdmv"
        );
        assert_eq!(
            std::fs::read_to_string(output.join("CERTIFICATE/old.txt")).unwrap(),
            "old cert"
        );
        assert!(!output.join("BDMV.bak").exists());
        assert!(!output.join("CERTIFICATE.bak").exists());
    }

    #[test]
    fn successful_commit_replaces_outputs_and_removes_backups() {
        let (_dir, output, staging) = setup_commit_fixture();
        commit_staging(&staging, &output).unwrap();
        assert_eq!(
            std::fs::read_to_string(output.join("BDMV/new.txt")).unwrap(),
            "new bdmv"
        );
        assert_eq!(
            std::fs::read_to_string(output.join("CERTIFICATE/new.txt")).unwrap(),
            "new cert"
        );
        assert!(!output.join("BDMV/old.txt").exists());
        assert!(!output.join("CERTIFICATE/old.txt").exists());
        assert!(!output.join("BDMV.bak").exists());
        assert!(!output.join("CERTIFICATE.bak").exists());
    }

    #[test]
    fn cached_x264_fallback_is_reused_when_gpu_cache_key_misses() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("cache");
        std::fs::create_dir_all(&cache).unwrap();
        let preferred = "gpu-preferred-key";
        let x264 = "x264-fallback-key";
        let corrupt_path = cache.join(format!("movie-{preferred}.m2ts"));
        let x264_path = cache.join(format!("movie-{x264}.m2ts"));
        std::fs::write(&corrupt_path, b"corrupt gpu cache").unwrap();
        std::fs::write(&x264_path, b"valid x264 cache").unwrap();
        let keys = vec![preferred.to_string(), x264.to_string()];
        let found = find_cached_title(
            &cache,
            &keys,
            |path| {
                if path == corrupt_path {
                    bail!("simulated unreadable GPU cache");
                }
                Ok(())
            },
            &Reporter::quiet(),
        )
        .unwrap()
        .expect("x264 fallback cache should be found");
        assert_eq!(found, x264_path);
        assert!(
            !corrupt_path.exists(),
            "corrupt GPU cache entry should be removed"
        );
        assert_eq!(std::fs::read(&found).unwrap(), b"valid x264 cache");
    }

    #[test]
    fn stale_movie_temp_files_are_cleaned_but_fresh_and_real_cache_stay() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("cache");
        std::fs::create_dir_all(&cache).unwrap();
        let stale = cache.join(".movie-stale.tmp");
        let fresh = cache.join(".movie-fresh.tmp");
        let real = cache.join("movie-real.m2ts");
        std::fs::write(&stale, b"stale").unwrap();
        std::fs::write(&fresh, b"fresh").unwrap();
        std::fs::write(&real, b"real").unwrap();
        let file = std::fs::OpenOptions::new()
            .write(true)
            .open(&stale)
            .unwrap();
        file.set_modified(UNIX_EPOCH + Duration::from_secs(1))
            .unwrap();
        drop(file);

        let removed = cleanup_stale_movie_temps(&cache, Duration::from_secs(3600)).unwrap();
        assert_eq!(removed, 1);
        assert!(!stale.exists());
        assert!(fresh.exists());
        assert!(real.exists());
    }
}
