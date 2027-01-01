//! Right inspector: four focused property tabs (`Title / Episode`,
//! `Audio & Subtitles`, `Menu & Branding`, `Encode & Output`).

use eframe::egui::{self, Align, Layout, RichText, vec2};

use crate::audio::resolve_audio_track;
use crate::features;
use crate::gui::GuiState;
use crate::media::{self, EmbeddedSubtitleInfo};
use crate::pgs::{self, SubtitlePosition};
use crate::project::{
    AudioCodec, AudioMode, AudioTrackConfig, ClipKind, DiscMode, DiscSize, Eac3CompatMode,
    MAX_AUDIO_TRACKS, MAX_SUBTITLE_TRACKS, MenuTemplate, OutputResolution, SetupMenuMode,
    SubtitleTrackConfig, VideoEncoderMode,
};
use crate::template;
use crate::ui::preview::SeriesPreviewTab;
use crate::ui::{theme, widgets};
use crate::util;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum InspectorTab {
    #[default]
    TitleEpisode,
    AudioSubtitles,
    MenuBranding,
    EncodeOutput,
}

impl InspectorTab {
    fn id(self) -> u8 {
        match self {
            InspectorTab::TitleEpisode => 0,
            InspectorTab::AudioSubtitles => 1,
            InspectorTab::MenuBranding => 2,
            InspectorTab::EncodeOutput => 3,
        }
    }
}

pub(crate) fn show_panel(root: &mut egui::Ui, state: &mut GuiState) {
    egui::Panel::right("inspector")
        .resizable(false)
        .exact_size(350.0)
        .frame(theme::panel_frame())
        .show(root, |ui| show(ui, state));
}

fn show(ui: &mut egui::Ui, state: &mut GuiState) {
    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
    let gap = 6.0;
    let cell_width = ((ui.available_width() - gap) * 0.5).max(100.0);
    let tabs = [
        (InspectorTab::TitleEpisode, "Title / Episode"),
        (InspectorTab::AudioSubtitles, "Audio & Subtitles"),
        (InspectorTab::MenuBranding, "Menu & Branding"),
        (InspectorTab::EncodeOutput, "Encode & Output"),
    ];
    let mut chosen = state.inspector_tab;
    egui::Grid::new("inspector-tabs")
        .num_columns(2)
        .spacing(vec2(gap, gap))
        .show(ui, |ui| {
            for (i, (tab, label)) in tabs.iter().enumerate() {
                if widgets::tab_button(
                    ui,
                    label,
                    state.inspector_tab == *tab,
                    true,
                    vec2(cell_width, 30.0),
                )
                .clicked()
                {
                    chosen = *tab;
                }
                if i % 2 == 1 {
                    ui.end_row();
                }
            }
        });
    state.inspector_tab = chosen;

    ui.add_space(6.0);
    if let Some(err) = state.global_error.clone() {
        widgets::card(ui, |ui| {
            ui.label(
                RichText::new(widgets::truncate_chars(&err, 74))
                    .size(11.0)
                    .color(theme::DANGER),
            )
            .on_hover_text(err);
        });
        ui.add_space(4.0);
    }

    let tab = state.inspector_tab;
    egui::ScrollArea::vertical()
        .id_salt(("inspector-scroll", tab.id()))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            match tab {
                InspectorTab::TitleEpisode => title_episode_tab(ui, state),
                InspectorTab::AudioSubtitles => audio_subtitles_tab(ui, state),
                InspectorTab::MenuBranding => menu_branding_tab(ui, state),
                InspectorTab::EncodeOutput => encode_output_tab(ui, state),
            }
            ui.add_space(8.0);
        });
}

fn title_episode_tab(ui: &mut egui::Ui, state: &mut GuiState) {
    let idx = state.selected();
    if state.project.titles.get(idx).is_none() {
        widgets::hint(ui, "The project has no titles.");
        return;
    }
    let series_mode = state.project.disc_mode == DiscMode::Series;
    let media_info = state.media_infos.get(idx).and_then(|m| m.as_ref()).cloned();
    let media_error = state.media_errors.get(idx).and_then(|e| e.clone());
    let validation_error = state.validation_errors.get(idx).and_then(|e| e.clone());
    let initial_heading = state.project.titles[idx].menu_heading(&state.project, idx);
    let initial_subtitle = state.project.titles[idx].menu_subtitle(&state.project, idx);
    let feature_count = state.project.feature_count();
    let can_mark_special = state.project.special_features;
    let episode_ordinal = features::feature_ordinal(&state.project, idx);
    let popup_effective = state.project.popup_menu_for_title(idx);

    let mut changed = false;
    let mut video_changed = false;

    {
        let title = &mut state.project.titles[idx];

        widgets::section(ui, "Source Video", |ui| {
            if widgets::labeled_path_row(
                ui,
                if title.kind == ClipKind::SpecialFeature {
                    "Bonus clip video"
                } else if series_mode {
                    "Episode video"
                } else {
                    "Video file"
                },
                &mut title.video,
                "Choose",
                widgets::PickerKind::Video,
            ) {
                changed = true;
                video_changed = true;
            }
            if let Some(info) = &media_info {
                ui.add_space(2.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(5.0, 4.0);
                    widgets::badge(
                        ui,
                        &format!("{}×{}", info.width, info.height),
                        widgets::Tone::Accent,
                    );
                    let fps_badge = info
                        .fps
                        .map(|(n, d)| format!("{:.3} fps", n as f64 / d as f64))
                        .unwrap_or_else(|| "unknown fps".to_string());
                    widgets::badge(ui, &fps_badge, widgets::Tone::Neutral);
                    widgets::badge(ui, &util::fmt_time(info.duration), widgets::Tone::Neutral);
                    widgets::badge(
                        ui,
                        &format!(
                            "{} audio stream{}",
                            info.audio_streams.len(),
                            if info.audio_streams.len() == 1 {
                                ""
                            } else {
                                "s"
                            }
                        ),
                        widgets::Tone::Cyan,
                    );
                });
                if !info.chapters.is_empty() {
                    ui.add_space(4.0);
                    let existing_scenes = title.chapters.len().saturating_sub(1);
                    let imported =
                        crate::scenes::import_embedded_chapters(&info.chapters, info.duration);
                    let imported_scenes = imported.0.len().saturating_sub(1);
                    let mut action = 0u8;
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} embedded chapter{}",
                                info.chapters.len(),
                                if info.chapters.len() == 1 { "" } else { "s" }
                            ))
                            .size(10.5)
                            .color(theme::MUTED),
                        );
                        if existing_scenes == 0 {
                            if widgets::mini_button(
                                ui,
                                &format!("Import Chapters ({})", info.chapters.len()),
                                widgets::ButtonKind::Secondary,
                                imported_scenes > 0,
                            )
                            .on_hover_text("Create scenes from embedded source chapters and titles")
                            .clicked()
                            {
                                action = 1;
                            }
                        } else {
                            if widgets::mini_button(
                                ui,
                                "Replace",
                                widgets::ButtonKind::Secondary,
                                imported_scenes > 0,
                            )
                            .on_hover_text("Replace existing scenes with embedded chapters")
                            .clicked()
                            {
                                action = 1;
                            }
                            if widgets::mini_button(
                                ui,
                                "Merge",
                                widgets::ButtonKind::Secondary,
                                imported_scenes > 0,
                            )
                            .on_hover_text("Merge embedded chapters into existing scenes")
                            .clicked()
                            {
                                action = 2;
                            }
                        }
                    });
                    if action != 0 {
                        match action {
                            1 => {
                                title.chapters = imported.0;
                                title.scene_titles = imported.1;
                            }
                            2 => {
                                let (chapters, titles) = crate::scenes::merge_embedded_chapters(
                                    &title.chapters,
                                    &title.scene_titles,
                                    &info.chapters,
                                    info.duration,
                                );
                                title.chapters = chapters;
                                title.scene_titles = titles;
                            }
                            _ => {}
                        }
                        changed = true;
                    }
                }
            } else if media_error.is_none() {
                widgets::hint(
                    ui,
                    if title.video.as_os_str().is_empty() {
                        "Choose a video to probe streams and enable the timeline."
                    } else {
                        "Probing source media…"
                    },
                );
            }
            if let Some(err) = &media_error {
                ui.label(RichText::new(err).size(11.0).color(theme::DANGER));
            }
        });
        ui.add_space(6.0);

        widgets::section(ui, "Identity", |ui| {
            let is_special = title.kind == ClipKind::SpecialFeature;
            if is_special || (can_mark_special && feature_count > 1) {
                widgets::field_label(ui, "Clip type");
                let options = [
                    (ClipKind::Feature, "Main feature/episode"),
                    (ClipKind::SpecialFeature, "Special feature"),
                ];
                if let Some(kind) = widgets::segmented(ui, &options, title.kind) {
                    if kind != title.kind {
                        title.kind = kind;
                        changed = true;
                    }
                }
                widgets::hint(
                    ui,
                    if title.kind == ClipKind::SpecialFeature {
                        "Bonus clips appear only in the Special Features menu; excluded from main title lists, episode grids and Play All."
                    } else {
                        "Main features/episodes appear on the main menu, title list/episode grid and Play All."
                    },
                );
                ui.add_space(4.0);
            }
            widgets::field_label(
                ui,
                if is_special {
                    "Bonus clip name"
                } else if series_mode {
                    "Episode name"
                } else {
                    "Title name"
                },
            );
            if widgets::text_edit_full(ui, &mut title.name).changed() {
                changed = true;
            }
            if series_mode && !is_special {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Episode #").size(11.0).color(theme::MUTED));
                    let mut number = title.episode_number.unwrap_or((episode_ordinal + 1) as u32);
                    if ui
                        .add(egui::DragValue::new(&mut number).range(1..=9999).speed(1))
                        .on_hover_text("Episode number shown on cards and detail pages")
                        .changed()
                    {
                        title.episode_number = Some(number);
                        changed = true;
                    }
                });
                widgets::field_label(ui, "Episode title");
                let mut episode_title = title.episode_title.clone().unwrap_or_default();
                if widgets::text_edit_full(ui, &mut episode_title).changed() {
                    title.episode_title = Some(episode_title);
                    changed = true;
                }
                widgets::field_label(ui, "Synopsis");
                let mut synopsis = title.synopsis.clone().unwrap_or_default();
                if widgets::multiline_edit(ui, &mut synopsis, 3).changed() {
                    title.synopsis = Some(synopsis);
                    changed = true;
                }
                widgets::hint(
                    ui,
                    "Shown on episode cards/detail pages when episode submenus are enabled.",
                );
            }
        });

        if !series_mode && title.kind == ClipKind::Feature {
            ui.add_space(6.0);
            widgets::section(ui, "Title Menu Text", |ui| {
                widgets::field_label(ui, "Heading");
                let mut heading = initial_heading.clone();
                if widgets::text_edit_full(ui, &mut heading).changed() {
                    changed = true;
                }
                if heading != initial_heading {
                    title.menu_title = Some(heading);
                }
                widgets::field_label(ui, "Subtitle");
                let mut subtitle = initial_subtitle.clone();
                if widgets::text_edit_full(ui, &mut subtitle).changed() {
                    changed = true;
                }
                if subtitle != initial_subtitle {
                    title.menu_subtitle = Some(subtitle);
                }
                widgets::hint(
                    ui,
                    "Used by the selected title's Main and Scenes menu headings.",
                );
            });
        }

        ui.add_space(6.0);
        widgets::section(ui, "In-Movie Pop-Up Menu", |ui| {
            let mut choice = title.popup_menu;
            let effective = popup_effective;
            ui.horizontal(|ui| {
                ui.label(RichText::new("Pop-Up Menu").size(11.0).color(theme::MUTED));
                let label = match choice {
                    None => "Use disc default",
                    Some(true) => "On",
                    Some(false) => "Off",
                };
                egui::ComboBox::from_id_salt(("title-popup-menu", idx))
                    .width(150.0)
                    .selected_text(label)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_value(&mut choice, None, "Use disc default")
                            .changed()
                        {
                            changed = true;
                        }
                        if ui.selectable_value(&mut choice, Some(true), "On").changed() {
                            changed = true;
                        }
                        if ui
                            .selectable_value(&mut choice, Some(false), "Off")
                            .changed()
                        {
                            changed = true;
                        }
                    });
            });
            if choice != title.popup_menu {
                title.popup_menu = choice;
                changed = true;
            }
            widgets::hint(
                ui,
                if effective {
                    "Pop-up bar will be authored into this title's movie stream (software test pending on hardware)."
                } else {
                    "Off: playback uses the normal playlist without an in-movie pop-up bar."
                },
            );
        });
    }

    if let Some(err) = &validation_error {
        if Some(err) != media_error.as_ref() {
            ui.add_space(6.0);
            widgets::section(ui, "Checks", |ui| {
                ui.label(RichText::new(err).size(11.0).color(theme::DANGER));
            });
        }
    }

    if changed || video_changed {
        state.notify_title_edited(ui.ctx(), video_changed);
    }

    if series_mode {
        ui.add_space(6.0);
        let can_split = matches!(
            state.project.encoding.disc_size,
            DiscSize::Bd25 | DiscSize::Bd50
        );
        let mut split_clicked = false;
        widgets::section(ui, "Multi-Disc Season", |ui| {
            widgets::hint(
                ui,
                "If the season exceeds one disc at the quality floor, partition naturally ordered episodes across Disc 1, Disc 2, … with separate project files and Disc_N output folders.",
            );
            if !can_split {
                widgets::hint(
                    ui,
                    "Set the disc size to BD-25 or BD-50 to split a season across multiple discs.",
                );
            }
            if widgets::compact_button(
                ui,
                "Split Season Across Discs…",
                widgets::ButtonKind::Secondary,
                can_split && !state.building,
            )
            .on_hover_text(
                "Sort episodes, balance discs, and write <series>_disc1.toml, <series>_disc2.toml, … next to the saved project",
            )
            .clicked()
            {
                split_clicked = true;
            }
        });
        if split_clicked {
            state.action_split_series();
        }
    }
}

fn audio_subtitles_tab(ui: &mut egui::Ui, state: &mut GuiState) {
    let idx = state.selected();
    if state.project.titles.get(idx).is_none() {
        widgets::hint(ui, "The project has no titles.");
        return;
    }
    let series_mode = state.project.disc_mode == DiscMode::Series;
    let audio_streams = state
        .media_infos
        .get(idx)
        .and_then(|m| m.as_ref())
        .map(|info| info.audio_streams.clone())
        .unwrap_or_default();
    let stream_labels: Vec<String> = audio_streams
        .iter()
        .enumerate()
        .map(|(si, stream)| format!("S{}: {}", si + 1, stream.summary()))
        .collect();
    let stream_channels: Vec<u32> = audio_streams.iter().map(|s| s.channels).collect();
    let default_audio_bitrate = state.project.encoding.audio_bitrate.unwrap_or(192_000);
    let default_audio_kbps = default_audio_bitrate / 1000;
    let validation_error = state.validation_errors.get(idx).and_then(|e| e.clone());
    let embedded_subtitles = state
        .media_infos
        .get(idx)
        .and_then(|m| m.as_ref())
        .map(|info| info.subtitle_streams.clone())
        .unwrap_or_default();
    let subtitle_import_error = state.subtitle_import_error.clone();
    let _ = series_mode;

    let mut changed = false;
    let mut add_subtitle_clicked = false;
    let mut extract_subtitle: Option<EmbeddedSubtitleInfo> = None;

    {
        let title = &mut state.project.titles[idx];

        widgets::section(ui, "Audio Tracks", |ui| {
            if title.audio.is_empty() {
                widgets::hint(
                    ui,
                    "No explicit audio tracks. Auto uses the first source track: copies AC-3, DTS/DTS-HD, TrueHD or Blu-ray DD+ with an AC-3 core; coreless E-AC-3 follows the Coreless E-AC-3 policy (default: AC-3 compat + untouched E-AC-3); FLAC/PCM becomes LPCM and other lossy sources become multichannel AC-3.",
                );
            }
            let mut remove_audio: Option<usize> = None;
            let mut add_audio = false;
            for (k, track) in title.audio.iter_mut().enumerate() {
                let source = if track.source < audio_streams.len() {
                    Some(&audio_streams[track.source])
                } else {
                    None
                };
                let source_index = source.map(|_| track.source);
                let resolved =
                    resolve_audio_track(track, source, source_index, default_audio_bitrate);
                let (badge_text, badge_tone) = widgets::audio_badge(track, resolved.as_ref().ok());
                theme::inset_frame().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        widgets::badge(ui, &format!("A{}", k + 1), widgets::Tone::Neutral);
                        widgets::badge(ui, &badge_text, badge_tone);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::mini_button(ui, "×", widgets::ButtonKind::Ghost, true)
                                .on_hover_text("Remove audio track")
                                .clicked()
                            {
                                remove_audio = Some(k);
                            }
                        });
                    });
                    ui.add_space(3.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Source").size(11.0).color(theme::MUTED));
                        let current = stream_labels
                            .get(track.source)
                            .cloned()
                            .unwrap_or_else(|| format!("Source {}", track.source + 1));
                        let spacing = ui.spacing().item_spacing.x;
                        let combo_w = (ui.available_width() - spacing).max(1.0);
                        let display_label = audio_source_display_label(&current, combo_w);
                        let combo = egui::ComboBox::from_id_salt(("audio-src", idx, k))
                            .width(combo_w)
                            .truncate()
                            .selected_text(display_label)
                            .show_ui(ui, |ui| {
                                for (si, label) in stream_labels.iter().enumerate() {
                                    if ui.selectable_value(&mut track.source, si, label).changed() {
                                        changed = true;
                                    }
                                }
                            });
                        combo.response.on_hover_text(&current);
                    });
                    if audio_streams.is_empty() {
                        widgets::hint(ui, "No source audio streams; Auto encodes silence.");
                    }
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Mode").size(11.0).color(theme::MUTED));
                        egui::ComboBox::from_id_salt(("audio-mode", idx, k))
                            .width(82.0)
                            .selected_text(track.mode.as_str())
                            .show_ui(ui, |ui| {
                                for mode in [AudioMode::Auto, AudioMode::Copy, AudioMode::Encode] {
                                    if ui
                                        .selectable_value(&mut track.mode, mode, mode.as_str())
                                        .changed()
                                    {
                                        changed = true;
                                    }
                                }
                            });
                        ui.add_space(4.0);
                        ui.label(RichText::new("Lang").size(11.0).color(theme::MUTED));
                        if ui
                            .add(
                                egui::TextEdit::singleline(&mut track.language)
                                    .desired_width(42.0)
                                    .text_color(theme::TEXT),
                            )
                            .on_hover_text("3-letter language code, e.g. eng or spa")
                            .changed()
                        {
                            changed = true;
                        }
                    });
                    let show_bitrate = track.mode != AudioMode::Copy
                        && !(track.mode == AudioMode::Encode && track.codec == AudioCodec::Lpcm);
                    if track.mode == AudioMode::Encode {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Codec").size(11.0).color(theme::MUTED));
                            egui::ComboBox::from_id_salt(("audio-codec", idx, k))
                                .width(78.0)
                                .selected_text(track.codec.as_str())
                                .show_ui(ui, |ui| {
                                    for codec in
                                        [AudioCodec::Auto, AudioCodec::Ac3, AudioCodec::Lpcm]
                                    {
                                        if ui
                                            .selectable_value(
                                                &mut track.codec,
                                                codec,
                                                codec.as_str(),
                                            )
                                            .changed()
                                        {
                                            changed = true;
                                        }
                                    }
                                });
                        });
                    }
                    if show_bitrate {
                        let source_channels =
                            stream_channels.get(track.source).copied().unwrap_or(2);
                        let fallback_kbps = if source_channels > 2 {
                            640
                        } else {
                            default_audio_kbps
                        };
                        let max_kbps = 640;
                        let mut kbps = track.bitrate.unwrap_or(fallback_kbps * 1000) / 1000;
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Bitrate").size(11.0).color(theme::MUTED));
                            if ui
                                .add(
                                    egui::DragValue::new(&mut kbps)
                                        .range(32..=max_kbps)
                                        .speed(8)
                                        .suffix(" kbps"),
                                )
                                .changed()
                            {
                                track.bitrate = Some(kbps * 1000);
                                changed = true;
                            }
                            widgets::badge(
                                ui,
                                if track.mode == AudioMode::Encode {
                                    "target"
                                } else {
                                    "default"
                                },
                                widgets::Tone::Neutral,
                            );
                        });
                    }
                    if let Some(info) = source {
                        if info.codec.eq_ignore_ascii_case("eac3") {
                            if !info.has_ac3_core {
                                let core = info.eac3_core_kbps.unwrap_or(0);
                                ui.label(
                                    RichText::new(format!(
                                        "Coreless E-AC-3 detected (core {core}Kbps) — strict players such as Samsung UBD-KM85C may output silence."
                                    ))
                                    .size(10.5)
                                    .color(theme::WARNING),
                                );
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("Coreless E-AC-3")
                                            .size(11.0)
                                            .color(theme::MUTED),
                                    );
                                    egui::ComboBox::from_id_salt(("coreless-eac3-policy", idx, k))
                                        .width(210.0)
                                        .selected_text(track.coreless_eac3_policy.ui_label())
                                        .show_ui(ui, |ui| {
                                            for policy in Eac3CompatMode::ALL {
                                                if ui
                                                    .selectable_value(
                                                        &mut track.coreless_eac3_policy,
                                                        policy,
                                                        policy.ui_label(),
                                                    )
                                                    .changed()
                                                {
                                                    changed = true;
                                                }
                                            }
                                        });
                                });
                                if track.mode == AudioMode::Encode {
                                    widgets::hint(
                                        ui,
                                        "Convert mode uses the selected codec; the coreless E-AC-3 policy applies to Auto/Copy passthrough.",
                                    );
                                }
                            } else if let Some(core) = info.eac3_core_kbps {
                                widgets::hint(
                                    ui,
                                    &format!(
                                        "Blu-ray DD+ with an embedded AC-3 core (core {core}Kbps) — passes through untouched."
                                    ),
                                );
                            } else {
                                widgets::hint(
                                    ui,
                                    "Blu-ray DD+ with an embedded AC-3 core — passes through untouched.",
                                );
                            }
                        }
                    }
                    match resolved {
                        Ok(resolved) => {
                            widgets::hint(ui, &resolved.description);
                            if let Some(warning) = resolved.warning {
                                ui.label(RichText::new(warning).size(10.5).color(theme::WARNING));
                            }
                            if resolved.streams.len() > 1 {
                                for (si, stream) in resolved.streams.iter().enumerate() {
                                    widgets::hint(
                                        ui,
                                        &format!("Track {}: {}", si + 1, stream.description),
                                    );
                                }
                            }
                        }
                        Err(err) => {
                            ui.label(
                                RichText::new(format!("{err:#}"))
                                    .size(10.5)
                                    .color(theme::DANGER),
                            );
                        }
                    }
                });
                ui.add_space(4.0);
            }
            if let Some(k) = remove_audio {
                if k < title.audio.len() {
                    title.audio.remove(k);
                    changed = true;
                }
            }
            if widgets::button_full(
                ui,
                "+ Add Audio Track",
                widgets::ButtonKind::Secondary,
                title.audio.len() < MAX_AUDIO_TRACKS,
            )
            .on_hover_text("Add an explicit audio track rule (up to 8 per title)")
            .clicked()
            {
                add_audio = true;
            }
            if add_audio {
                let language = audio_streams
                    .first()
                    .and_then(|s| s.language.clone())
                    .unwrap_or_else(|| "eng".to_string());
                title.audio.push(AudioTrackConfig::new(0, language, None));
                changed = true;
            }
        });

        ui.add_space(6.0);

        widgets::section(ui, "Subtitle Tracks", |ui| {
            if title.subtitles.is_empty() {
                widgets::hint(
                    ui,
                    "No subtitle tracks. Add an imported PGS .sup file, a UTF-8 .srt file, or import an embedded subtitle stream from the source video below.",
                );
            }
            let mut remove_subtitle: Option<usize> = None;
            for (k, sub) in title.subtitles.iter_mut().enumerate() {
                let (badge_text, badge_tone) = widgets::subtitle_badge(sub);
                theme::inset_frame().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        widgets::badge(ui, &format!("S{}", k + 1), widgets::Tone::Neutral);
                        widgets::badge(ui, badge_text, badge_tone);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::mini_button(ui, "×", widgets::ButtonKind::Ghost, true)
                                .on_hover_text("Remove subtitle track")
                                .clicked()
                            {
                                remove_subtitle = Some(k);
                            }
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut sub.language)
                                        .desired_width(40.0)
                                        .text_color(theme::TEXT),
                                )
                                .on_hover_text("3-letter subtitle language code")
                                .changed()
                            {
                                changed = true;
                            }
                        });
                    });
                    ui.add_space(3.0);
                    widgets::field_label(ui, "Label");
                    let mut label = sub.label.clone().unwrap_or_default();
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut label)
                                .hint_text("Optional track label (e.g. Forced, SDH)")
                                .desired_width(ui.available_width())
                                .text_color(theme::TEXT),
                        )
                        .on_hover_text("Human-readable subtitle track label shown in this list and Setup menu")
                        .changed()
                    {
                        sub.label = if label.trim().is_empty() {
                            None
                        } else {
                            Some(label)
                        };
                        changed = true;
                    }
                    ui.add_space(3.0);
                    widgets::field_label(ui, "File");
                    let mut file_text = sub.file.to_string_lossy().to_string();
                    ui.horizontal(|ui| {
                        let button_w = 66.0;
                        let field_w = (ui.available_width() - button_w - 6.0).max(70.0);
                        if ui
                            .add(
                                egui::TextEdit::singleline(&mut file_text)
                                    .desired_width(field_w)
                                    .text_color(theme::TEXT),
                            )
                            .on_hover_text(file_text.clone())
                            .changed()
                        {
                            sub.file = std::path::PathBuf::from(file_text);
                            changed = true;
                        }
                        if widgets::compact_button(
                            ui,
                            "Choose",
                            widgets::ButtonKind::Secondary,
                            true,
                        )
                        .clicked()
                        {
                            if let Some(p) = rfd::FileDialog::new()
                                .add_filter("Subtitles (SRT or PGS)", &["srt", "sup"])
                                .pick_file()
                            {
                                sub.file = p;
                                changed = true;
                            }
                        }
                    });
                    if sub.is_srt() {
                        ui.add_space(3.0);
                        widgets::group_label(ui, "SRT to PGS style");
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("Size").size(11.0).color(theme::MUTED));
                            let mut size =
                                sub.font_size.unwrap_or(pgs::DEFAULT_SUBTITLE_FONT_SIZE);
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
                                changed = true;
                            }
                            ui.add_space(4.0);
                            ui.label(RichText::new("Position").size(11.0).color(theme::MUTED));
                            let mut position = sub.position.unwrap_or_default();
                            egui::ComboBox::from_id_salt(("sub-pos", idx, k))
                                .width(78.0)
                                .selected_text(widgets::title_case(position.as_str()))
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
                                                widgets::title_case(option.as_str()),
                                            )
                                            .changed()
                                        {
                                            sub.position = Some(position);
                                            changed = true;
                                        }
                                    }
                                });
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("Outline").size(11.0).color(theme::MUTED));
                            let mut outline =
                                sub.outline.unwrap_or(pgs::DEFAULT_SUBTITLE_OUTLINE);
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
                                changed = true;
                            }
                            ui.add_space(4.0);
                            ui.label(RichText::new("Margin").size(11.0).color(theme::MUTED));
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
                                changed = true;
                            }
                            if widgets::compact_button(
                                ui,
                                "Reset style",
                                widgets::ButtonKind::Ghost,
                                true,
                            )
                            .on_hover_text("Reset SRT styling overrides for this track")
                            .clicked()
                            {
                                sub.reset_style();
                                changed = true;
                            }
                        });
                        if widgets::optional_color_row(
                            ui,
                            "Text color",
                            &mut sub.text_color,
                            [255, 255, 255],
                        ) {
                            changed = true;
                        }
                        if widgets::optional_color_row(
                            ui,
                            "Outline color",
                            &mut sub.outline_color,
                            [0, 0, 0],
                        ) {
                            changed = true;
                        }
                        widgets::hint(
                            ui,
                            "SRT cues are converted to PGS with the bundled DejaVu font when building.",
                        );
                    } else {
                        widgets::hint(ui, "Imported PGS (.sup) stream is used unchanged.");
                    }
                });
                ui.add_space(4.0);
            }
            if let Some(k) = remove_subtitle {
                if k < title.subtitles.len() {
                    title.subtitles.remove(k);
                    changed = true;
                }
            }
            if widgets::button_full(
                ui,
                "+ Add Subtitle Track",
                widgets::ButtonKind::Secondary,
                title.subtitles.len() < MAX_SUBTITLE_TRACKS,
            )
            .on_hover_text("Add an SRT or PGS subtitle track (up to 8 per title)")
            .clicked()
            {
                add_subtitle_clicked = true;
            }

            if !embedded_subtitles.is_empty() {
                ui.add_space(8.0);
                widgets::group_label(
                    ui,
                    &format!(
                        "Embedded Subtitles in Source ({})",
                        embedded_subtitles.len()
                    ),
                );
                widgets::hint(
                    ui,
                    "Extract an embedded stream into the project's subtitles/ folder and add it to this title. PGS extracts to .sup; text streams convert to .srt.",
                );
                if let Some(err) = &subtitle_import_error {
                    ui.label(RichText::new(err).size(10.5).color(theme::DANGER));
                }
                let at_limit = title.subtitles.len() >= MAX_SUBTITLE_TRACKS;
                for (ordinal, info) in embedded_subtitles.iter().enumerate() {
                    let extractable = info.is_extractable();
                    theme::inset_frame().show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let tone = if matches!(
                                info.kind(),
                                Some(media::EmbeddedSubtitleKind::Pgs)
                            ) {
                                widgets::Tone::Violet
                            } else if extractable {
                                widgets::Tone::Cyan
                            } else {
                                widgets::Tone::Neutral
                            };
                            widgets::badge(ui, &format!("E{}", ordinal + 1), widgets::Tone::Neutral);
                            widgets::badge(ui, &info.format_label(), tone);
                            let summary = info.summary();
                            ui.add(
                                egui::Label::new(
                                    RichText::new(widgets::truncate_chars(&summary, 40))
                                        .size(10.5)
                                        .color(if extractable { theme::TEXT } else { theme::MUTED }),
                                )
                                .truncate(),
                            )
                            .on_hover_text(summary.clone());
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if extractable {
                                    let enabled = !at_limit;
                                    let resp = widgets::mini_button(
                                        ui,
                                        "Import",
                                        widgets::ButtonKind::Secondary,
                                        enabled,
                                    );
                                    if enabled {
                                        if resp
                                            .on_hover_text(
                                                "Extract this stream to subtitles/ and add a subtitle track",
                                            )
                                            .clicked()
                                        {
                                            extract_subtitle = Some(info.clone());
                                        }
                                    } else {
                                        resp.on_disabled_hover_text(
                                            "This title already has 8 subtitle tracks",
                                        );
                                    }
                                } else {
                                    ui.label(
                                        RichText::new("Unsupported")
                                            .size(10.0)
                                            .color(theme::MUTED),
                                    )
                                    .on_hover_text(format!(
                                        "Embedded {} bitmap subtitles cannot be authored by LaserLab",
                                        info.codec
                                    ));
                                }
                            });
                        });
                    });
                    ui.add_space(3.0);
                }
            }
        });
    }

    if add_subtitle_clicked {
        if let Some(p) = rfd::FileDialog::new()
            .add_filter("Subtitles (SRT or PGS)", &["srt", "sup"])
            .pick_file()
        {
            if let Some(title) = state.project.titles.get_mut(idx) {
                if title.subtitles.len() < MAX_SUBTITLE_TRACKS {
                    title.subtitles.push(SubtitleTrackConfig::new(p, "eng"));
                    changed = true;
                }
            }
        }
    }

    if let Some(info) = extract_subtitle {
        if state.project.titles[idx].subtitles.len() >= MAX_SUBTITLE_TRACKS {
            state.subtitle_import_error =
                Some("This title already has the maximum of 8 subtitle tracks.".to_string());
        } else {
            let video = state.project.titles[idx].video.clone();
            let subtitle_dir = subtitle_export_dir(state);
            match media::export_embedded_subtitle(&video, &info, &subtitle_dir) {
                Ok(path) => {
                    let mut track = SubtitleTrackConfig::new(path, info.language_code());
                    track.label = info.clean_label();
                    state.project.titles[idx].subtitles.push(track);
                    state.subtitle_import_error = None;
                    let message = format!(
                        "Imported embedded {} subtitle into subtitles/",
                        info.format_label()
                    );
                    state.status = message.clone();
                    state.log.push(message);
                    changed = true;
                }
                Err(err) => {
                    let message = format!("Could not import embedded subtitle: {err:#}");
                    state.subtitle_import_error = Some(message.clone());
                    state.status = message.clone();
                    state.log.push(message);
                }
            }
        }
    }

    if let Some(err) = &validation_error {
        ui.add_space(6.0);
        widgets::section(ui, "Checks", |ui| {
            ui.label(RichText::new(err).size(11.0).color(theme::DANGER));
        });
    }

    if changed {
        state.notify_title_edited(ui.ctx(), false);
    }
}

fn menu_branding_tab(ui: &mut egui::Ui, state: &mut GuiState) {
    let series_mode = state.project.disc_mode == DiscMode::Series;
    let building = state.building;
    let mut changed = false;
    let mut background_changed = false;
    let setup_audio_plans =
        features::resolve_audio_plans_for_media(&state.project, &state.media_infos);
    let setup_plan_refs: Vec<Option<&[crate::audio::ResolvedAudio]>> = setup_audio_plans
        .iter()
        .map(|plan| plan.as_deref())
        .collect();

    {
        let project = &mut state.project;
        let special_count = project.special_feature_count();

        widgets::section(ui, "Disc Identity", |ui| {
            widgets::field_label(ui, "Project name");
            if widgets::text_edit_full(ui, &mut project.name).changed() {
                changed = true;
            }
            if series_mode {
                if let Some(series) = project.series.as_mut() {
                    widgets::field_label(ui, "Series title");
                    if widgets::text_edit_full(ui, &mut series.series_title).changed() {
                        changed = true;
                    }
                    ui.add_space(3.0);
                    let mut has_season = series.season_number.is_some();
                    let mut season = series.season_number.unwrap_or(1);
                    let mut has_disc = series.disc_number.is_some();
                    let mut disc = series.disc_number.unwrap_or(1);
                    let mut has_total = series.total_discs.is_some();
                    let mut total = series.total_discs.unwrap_or(1);
                    ui.horizontal_wrapped(|ui| {
                        if ui.checkbox(&mut has_season, "Season").changed() {
                            series.season_number = has_season.then_some(season);
                            changed = true;
                        }
                        if ui
                            .add_enabled(
                                has_season,
                                egui::DragValue::new(&mut season).range(1..=999),
                            )
                            .on_hover_text("Season number shown as \"Season X\"")
                            .changed()
                        {
                            if has_season {
                                series.season_number = Some(season);
                            }
                            changed = true;
                        }
                        ui.add_space(4.0);
                        if ui.checkbox(&mut has_disc, "Disc").changed() {
                            series.disc_number = has_disc.then_some(disc);
                            changed = true;
                        }
                        if ui
                            .add_enabled(has_disc, egui::DragValue::new(&mut disc).range(1..=999))
                            .on_hover_text("Disc number shown as \"Disc Y\"")
                            .changed()
                        {
                            if has_disc {
                                series.disc_number = Some(disc);
                            }
                            changed = true;
                        }
                        ui.add_space(4.0);
                        if ui
                            .checkbox(&mut has_total, "of discs")
                            .on_hover_text(
                                "Total discs in this multi-disc set, shown as \"Disc Y of Z\"",
                            )
                            .changed()
                        {
                            series.total_discs = has_total.then_some(total.max(1));
                            changed = true;
                        }
                        if ui
                            .add_enabled(has_total, egui::DragValue::new(&mut total).range(1..=999))
                            .on_hover_text("Total number of discs in the set")
                            .changed()
                        {
                            if has_total {
                                series.total_discs = Some(total);
                            }
                            changed = true;
                        }
                    });
                    ui.add_space(3.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Episodes per page")
                                .size(11.0)
                                .color(theme::MUTED),
                        );
                        egui::ComboBox::from_id_salt("series-per-page")
                            .width(112.0)
                            .selected_text(if series.episodes_per_page == 6 {
                                "6 per page (3×2)"
                            } else {
                                "4 per page (2×2)"
                            })
                            .show_ui(ui, |ui| {
                                for (count, label) in
                                    [(4usize, "4 per page (2×2)"), (6, "6 per page (3×2)")]
                                {
                                    if ui
                                        .selectable_value(
                                            &mut series.episodes_per_page,
                                            count,
                                            label,
                                        )
                                        .changed()
                                    {
                                        changed = true;
                                    }
                                }
                            });
                    });
                    if ui
                        .checkbox(&mut series.episode_submenus, "Episode submenus")
                        .on_hover_text(
                            "Adds an episode detail page with thumbnail, synopsis, Play Episode, Scenes / Chapters and Back to Episodes, plus per-episode scene grids.",
                        )
                        .changed()
                    {
                        changed = true;
                    }
                    widgets::hint(
                        ui,
                        "Season, Disc and total discs are optional; the subtitle shows e.g. \"Season 1 · Disc 2 of 3\" when set.",
                    );
                } else {
                    widgets::hint(
                        ui,
                        "Series configuration is missing; switch disc mode to recreate it.",
                    );
                }
            } else {
                widgets::field_label(ui, "Disc title");
                let mut title = project
                    .menu
                    .title
                    .clone()
                    .unwrap_or_else(|| project.name.clone());
                if widgets::text_edit_full(ui, &mut title).changed() {
                    project.menu.title = Some(title);
                    changed = true;
                }
                widgets::field_label(ui, "Disc subtitle");
                let mut subtitle = project.menu.subtitle.clone().unwrap_or_default();
                if widgets::text_edit_full(ui, &mut subtitle).changed() {
                    project.menu.subtitle = Some(subtitle);
                    changed = true;
                }
                widgets::hint(ui, "Shown on the movie Main menu and multi-title list.");
            }
        });

        ui.add_space(6.0);
        widgets::section(ui, "Template & Atmosphere", |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Template").size(11.0).color(theme::MUTED));
                let before = project.menu.template;
                egui::ComboBox::from_id_salt("template-select")
                    .width((ui.available_width() - 4.0).max(100.0))
                    .selected_text(widgets::title_case(project.menu.template.as_str()))
                    .show_ui(ui, |ui| {
                        for template in MenuTemplate::ALL {
                            ui.selectable_value(
                                &mut project.menu.template,
                                template,
                                widgets::title_case(template.as_str()),
                            );
                        }
                    });
                if project.menu.template != before {
                    changed = true;
                }
            });
            if widgets::labeled_optional_path_row(
                ui,
                "Background image",
                &mut project.menu.background,
                "Choose",
                widgets::PickerKind::Background,
            ) {
                background_changed = true;
                changed = true;
            }
            if widgets::labeled_optional_path_row(
                ui,
                "Background music",
                &mut project.menu.music,
                "Choose",
                widgets::PickerKind::Music,
            ) {
                changed = true;
            }
            widgets::hint(
                ui,
                "Background and music are project-wide; music loops for the menu clip length.",
            );
        });

        ui.add_space(6.0);
        widgets::section(ui, "Special Features & Setup", |ui| {
            if ui
                .checkbox(&mut project.special_features, "Special Features")
                .on_hover_text(
                    "Adds a Special Features button/menu when any clip is marked kind = \"special_feature\". Bonus clips are excluded from main feature lists/episode grids and Play All, and are still counted by Smart Bitrate.",
                )
                .changed()
            {
                changed = true;
            }
            if project.special_features {
                widgets::hint(
                    ui,
                    format!(
                        "{special_count} bonus clip{} authored. Use + Add Special Feature in the sidebar, or change a clip type under Title / Episode.",
                        if special_count == 1 { "" } else { "s" }
                    ),
                );
            } else if special_count > 0 {
                ui.label(
                    RichText::new(format!(
                        "{special_count} clip(s) are marked special_feature — enable this toggle or change their clip type before building."
                    ))
                    .size(10.5)
                    .color(theme::WARNING),
                );
            } else {
                widgets::hint(
                    ui,
                    "Off: no Special Features menu is authored. Turn on to add bonus clips (behind-the-scenes, trailers, blooper reels, deleted scenes).",
                );
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Setup Menu").size(11.0).color(theme::MUTED));
                egui::ComboBox::from_id_salt("setup-menu-mode")
                    .width(100.0)
                    .selected_text(widgets::title_case(project.setup_menu.as_str()))
                    .show_ui(ui, |ui| {
                        for mode in [SetupMenuMode::Auto, SetupMenuMode::On, SetupMenuMode::Off] {
                            if ui
                                .selectable_value(
                                    &mut project.setup_menu,
                                    mode,
                                    widgets::title_case(mode.as_str()),
                                )
                                .changed()
                            {
                                changed = true;
                            }
                        }
                    });
            });
            let setup_active = features::setup_menu_active_with_plans(project, &setup_plan_refs);
            let audio_options =
                features::setup_audio_options_with_plans(project, &setup_plan_refs).len();
            let subtitle_tracks = features::setup_subtitle_options(project)
                .len()
                .saturating_sub(1);
            widgets::hint(
                ui,
                if setup_active {
                    format!(
                        "Included: {} audio option(s), {} subtitle track(s); adds Audio & Subtitles to the Main Menu.",
                        audio_options, subtitle_tracks
                    )
                } else if project.setup_menu == SetupMenuMode::Auto {
                    "Auto: excluded while main features/episodes have one audio track and no subtitles.".to_string()
                } else {
                    "Excluded by the Off policy.".to_string()
                },
            );
            ui.add_space(4.0);
            if ui
                .checkbox(&mut project.menu.popup_menu, "In-Movie Pop-Up Menu")
                .on_hover_text(
                    "Adds an HDMV IG pop-up bar (Resume, Next Chapter, Audio, Subtitles, Main Menu) to feature/episode movie streams. Per-title overrides are in Title / Episode.",
                )
                .changed()
            {
                changed = true;
            }
            widgets::hint(
                ui,
                "Off by default so existing discs are unchanged. Feature/episode titles can override this in Title / Episode.",
            );
        });

        ui.add_space(6.0);
        widgets::section(ui, "Menu Styling", |ui| {
            let template = project.menu.template;
            let default_accent = template::default_accent(template);
            let default_heading = template::default_heading_color(template);
            let default_radius = template::default_button_radius(template);
            widgets::hint(
                ui,
                "Optional overrides; unset values use the selected template defaults.",
            );
            if widgets::optional_color_row(
                ui,
                "Accent color",
                &mut project.menu.accent_color,
                default_accent,
            ) {
                changed = true;
            }
            if widgets::optional_color_row(
                ui,
                "Heading color",
                &mut project.menu.heading_color,
                default_heading,
            ) {
                changed = true;
            }
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Background dim")
                        .size(11.0)
                        .color(theme::MUTED),
                );
                let mut dim = project.menu.background_dim.unwrap_or(0.0);
                if ui
                    .add(
                        egui::Slider::new(&mut dim, 0.0..=0.75)
                            .fixed_decimals(2)
                            .show_value(true),
                    )
                    .changed()
                {
                    project.menu.background_dim = Some(dim);
                    changed = true;
                }
            });
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Heading scale")
                        .size(11.0)
                        .color(theme::MUTED),
                );
                let mut scale = project.menu.heading_scale.unwrap_or(1.0);
                if ui
                    .add(
                        egui::Slider::new(&mut scale, 0.75..=1.35)
                            .fixed_decimals(2)
                            .show_value(true),
                    )
                    .changed()
                {
                    project.menu.heading_scale = Some(scale);
                    changed = true;
                }
            });
            let mut radius_enabled = project.menu.button_radius.is_some();
            let mut radius = project.menu.button_radius.unwrap_or(default_radius) as i32;
            ui.horizontal(|ui| {
                if ui.checkbox(&mut radius_enabled, "Button radius").changed() {
                    project.menu.button_radius =
                        radius_enabled.then_some(radius.clamp(0, 40) as u8);
                    changed = true;
                }
                ui.add_enabled_ui(radius_enabled, |ui| {
                    if ui
                        .add(egui::Slider::new(&mut radius, 0..=40).suffix(" px"))
                        .changed()
                    {
                        project.menu.button_radius = Some(radius.clamp(0, 40) as u8);
                        changed = true;
                    }
                });
            });
            if widgets::button_full(ui, "Reset Styling", widgets::ButtonKind::Secondary, true)
                .on_hover_text("Clear all menu styling overrides and use template defaults")
                .clicked()
            {
                project.menu.accent_color = None;
                project.menu.heading_color = None;
                project.menu.background_dim = None;
                project.menu.heading_scale = None;
                project.menu.button_radius = None;
                changed = true;
            }
        });

        if project.menu.background.is_some() {
            ui.add_space(6.0);
            widgets::section(ui, "Background Framing", |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Scale").size(11.0).color(theme::MUTED));
                    let mut scale = project.menu.bg_scale;
                    if ui
                        .add(
                            egui::Slider::new(&mut scale, 0.5..=3.0)
                                .fixed_decimals(2)
                                .show_value(true),
                        )
                        .on_hover_text("1.00 = cover fit; higher zooms in, lower zooms out over the canvas color")
                        .changed()
                    {
                        project.menu.bg_scale = scale;
                        background_changed = true;
                        changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Horizontal Pan (X)")
                            .size(11.0)
                            .color(theme::MUTED),
                    );
                    let mut value = project.menu.bg_offset_x;
                    if ui
                        .add(
                            egui::Slider::new(&mut value, -1.0..=1.0)
                                .fixed_decimals(2)
                                .show_value(true),
                        )
                        .on_hover_text("Normalized horizontal pan: -1 left edge, +1 right edge")
                        .changed()
                    {
                        project.menu.bg_offset_x = value;
                        background_changed = true;
                        changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Vertical Pan (Y)")
                            .size(11.0)
                            .color(theme::MUTED),
                    );
                    let mut value = project.menu.bg_offset_y;
                    if ui
                        .add(
                            egui::Slider::new(&mut value, -1.0..=1.0)
                                .fixed_decimals(2)
                                .show_value(true),
                        )
                        .on_hover_text("Normalized vertical pan: -1 top edge, +1 bottom edge")
                        .changed()
                    {
                        project.menu.bg_offset_y = value;
                        background_changed = true;
                        changed = true;
                    }
                });
                let is_default = (project.menu.bg_scale - 1.0).abs() < 1e-6
                    && project.menu.bg_offset_x.abs() < 1e-6
                    && project.menu.bg_offset_y.abs() < 1e-6;
                if widgets::compact_button(
                    ui,
                    "Reset Framing",
                    widgets::ButtonKind::Secondary,
                    !is_default,
                )
                .on_hover_text("Restore cover fit and centered pan")
                .clicked()
                {
                    project.menu.bg_scale = 1.0;
                    project.menu.bg_offset_x = 0.0;
                    project.menu.bg_offset_y = 0.0;
                    background_changed = true;
                    changed = true;
                }
                widgets::hint(
                    ui,
                    "Applied before background dim and menu artwork in previews and burned menu clips. Zoom in, then pan with sliders or by dragging the preview (Shift-drag or Pan Background toggle).",
                );
            });
        }
    }

    if state.project.menu.background.is_some() {
        ui.add_space(6.0);
        let mut pan = state.pan_background;
        widgets::section(ui, "Preview Framing", |ui| {
            if ui
                .checkbox(&mut pan, "Pan Background in Preview")
                .on_hover_text(
                    "Drag inside the preview monitor to adjust pan; hold Shift to pan temporarily",
                )
                .changed()
            {
                state.pan_background = pan;
            }
            widgets::hint(
                ui,
                "With the toggle on (or while holding Shift), drag the live preview to pan the background. Layout-editor handles take priority while editing buttons.",
            );
        });
    }

    ui.add_space(6.0);
    let mut layout_changed = false;
    widgets::section(ui, "Button Layout", |ui| {
        if series_mode {
            widgets::hint(
                ui,
                "Button layout editing applies to Movie mode Main/Scenes menus. Series grids and menus follow the selected template.",
            );
            return;
        }
        let mut edit = state.layout_editor;
        if ui
            .add_enabled(
                !building,
                egui::Checkbox::new(&mut edit, "Edit button layout"),
            )
            .on_hover_text(
                "Drag highlighted Play/Scenes/Titles or Back buttons on the live preview",
            )
            .changed()
        {
            state.layout_editor = edit;
        }
        ui.horizontal_wrapped(|ui| {
            let can_reset = !building && !state.project.menu.layout.is_empty();
            if widgets::compact_button(
                ui,
                "Reset layout",
                widgets::ButtonKind::Secondary,
                can_reset,
            )
            .on_hover_text("Restore template button positions")
            .clicked()
            {
                state.project.menu.layout = Default::default();
                layout_changed = true;
            }
            if state.layout_editor {
                widgets::badge(ui, "Editing layout", widgets::Tone::Cyan);
            } else if !state.project.menu.layout.is_empty() {
                widgets::badge(ui, "Custom layout active", widgets::Tone::Cyan);
            }
        });
        widgets::hint(
            ui,
            "Enable editing, then drag the highlighted buttons on the Main Menu or Scenes preview. Title-list grids stay automatic.",
        );
        if state.layout_editor && state.preview_tab == crate::ui::preview::PreviewTab::Titles {
            widgets::hint(ui, "Switch to Main Menu or Scenes preview to move buttons.");
        }
    });

    if changed {
        state.notify_menu_changed(ui.ctx(), background_changed);
    }
    if layout_changed {
        state.mark_layout_changed(ui.ctx());
    }
    // When switching series layout options, keep the preview pointed at the
    // first page if the page count shrinks or detail previews were disabled.
    if series_mode
        && state.series_preview_tab == SeriesPreviewTab::EpisodeGrid
        && state.series_preview_detail
        && state
            .project
            .series
            .as_ref()
            .is_some_and(|series| !series.episode_submenus)
    {
        state.series_preview_detail = false;
        state.preview_stale = true;
        state.preview_auto_pending = true;
    }
}

const SOURCE_COMBO_CHROME_WIDTH: f32 = 36.0;
const SOURCE_LABEL_APPROX_CHAR_WIDTH: f32 = 7.2;

fn audio_source_max_chars(combo_width: f32) -> usize {
    let text_width = (combo_width - SOURCE_COMBO_CHROME_WIDTH).max(24.0);
    ((text_width / SOURCE_LABEL_APPROX_CHAR_WIDTH).floor() as usize).max(4)
}

fn audio_source_display_label(full: &str, combo_width: f32) -> String {
    widgets::truncate_chars(full, audio_source_max_chars(combo_width))
}

fn encoder_status_ui(
    ui: &mut egui::Ui,
    mode: VideoEncoderMode,
    support: Option<&crate::encode::HardwareSupport>,
    redetect_requested: &mut bool,
) {
    let Some(support) = support else {
        ui.horizontal_wrapped(|ui| {
            widgets::hint(ui, "Detecting GPU H.264 encoders…");
            if widgets::compact_button(ui, "Re-detect GPU", widgets::ButtonKind::Secondary, true)
                .on_hover_text("Probe hardware H.264 encoders again")
                .clicked()
            {
                *redetect_requested = true;
            }
        });
        return;
    };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(5.0, 4.0);
        let detected = support.detected_names();
        if detected.is_empty() {
            widgets::badge(ui, "No GPU encoders detected", widgets::Tone::Neutral);
        } else {
            widgets::badge(
                ui,
                &format!("GPU ready: {}", detected.join(" · ")),
                widgets::Tone::Success,
            );
        }
        if widgets::compact_button(ui, "Re-detect GPU", widgets::ButtonKind::Secondary, true)
            .on_hover_text("Probe hardware H.264 encoders again (useful after driver changes)")
            .clicked()
        {
            *redetect_requested = true;
        }
    });
    let requested = match mode {
        VideoEncoderMode::Nvenc => Some(crate::encode::HardwareEncoder::Nvenc),
        VideoEncoderMode::Qsv => Some(crate::encode::HardwareEncoder::Qsv),
        VideoEncoderMode::Vaapi => Some(crate::encode::HardwareEncoder::Vaapi),
        VideoEncoderMode::Auto | VideoEncoderMode::X264 => None,
    };
    if let Some(hardware) = requested {
        if support.supports(hardware) {
            widgets::hint(
                ui,
                &format!(
                    "{} selected; falls back to x264 if initialization fails.",
                    hardware.display_name()
                ),
            );
        } else {
            ui.label(
                RichText::new(format!(
                    "{} not detected — builds will fall back to x264.",
                    hardware.display_name()
                ))
                .size(10.5)
                .color(theme::WARNING),
            );
        }
    } else if mode == VideoEncoderMode::Auto {
        if let Some(best) = support.best() {
            widgets::hint(
                ui,
                &format!(
                    "Auto will use {}; falls back to x264 if initialization fails.",
                    best.display_name()
                ),
            );
        } else {
            widgets::hint(ui, "No GPU H.264 encoder detected; Auto will use x264.");
        }
    } else {
        widgets::hint(ui, "x264 software encoding — best compression efficiency.");
    }
    widgets::hint(
        ui,
        "Hardware encoding accelerates title, episode, and Special Feature encodes; short menus stay x264.",
    );
}

fn preset_picker(ui: &mut egui::Ui, state: &mut GuiState) {
    let all = state.all_presets();
    if all.is_empty() {
        return;
    }
    let builtin_count = crate::presets::builtin_presets().len();
    let mut selected = state.preset_selection.min(all.len() - 1);
    let mut apply_clicked = false;
    let mut save_clicked = false;
    let mut delete_name: Option<String> = None;
    widgets::section(ui, "Project Presets", |ui| {
        widgets::hint(
            ui,
            "Presets set disc size, encoder, Smart Bitrate, menu template/theme, and the pop-up menu default. Titles and media stay untouched.",
        );
        let current = all
            .get(selected)
            .map(|preset| preset.name.clone())
            .unwrap_or_default();
        egui::ComboBox::from_id_salt("inspector-preset")
            .width((ui.available_width() - 8.0).max(120.0))
            .selected_text(widgets::truncate_chars(&current, 38))
            .show_ui(ui, |ui| {
                for (index, preset) in all.iter().enumerate() {
                    let label = if index < builtin_count {
                        format!("{}  · built-in", preset.name)
                    } else {
                        format!("{}  · user", preset.name)
                    };
                    ui.selectable_value(&mut selected, index, label);
                }
            });
        if let Some(preset) = all.get(selected) {
            widgets::hint(ui, preset.summary());
        }
        ui.horizontal_wrapped(|ui| {
            if widgets::compact_button(
                ui,
                "Apply Preset",
                widgets::ButtonKind::Primary,
                !state.building,
            )
            .clicked()
            {
                apply_clicked = true;
            }
            if widgets::compact_button(
                ui,
                "Save Current…",
                widgets::ButtonKind::Secondary,
                !state.building,
            )
            .on_hover_text("Save the current project settings as a reusable user preset")
            .clicked()
            {
                save_clicked = true;
            }
            if selected >= builtin_count {
                if let Some(preset) = all.get(selected) {
                    if widgets::compact_button(
                        ui,
                        "Delete",
                        widgets::ButtonKind::Ghost,
                        !state.building,
                    )
                    .clicked()
                    {
                        delete_name = Some(preset.name.clone());
                    }
                }
            }
        });
    });
    state.preset_selection = selected;
    if save_clicked {
        state.open_preset_save_modal();
    } else if let Some(name) = delete_name {
        state.delete_user_preset(&name);
    } else if apply_clicked {
        if let Some(preset) = all.get(selected).cloned() {
            state.apply_preset(&preset, ui.ctx());
        }
    }
}

fn encode_output_tab(ui: &mut egui::Ui, state: &mut GuiState) {
    let mut changed = false;
    let mut disc_or_smart_changed = false;
    let mut redetect_requested = false;
    let output_warning = state.project.output_guardrail_error();
    let suggested_output = state.project.suggested_output_subfolder();
    let encoder_support = state.encoder_support.clone();

    preset_picker(ui, state);
    ui.add_space(6.0);

    widgets::section(ui, "Output", |ui| {
        widgets::field_label(ui, "Output folder");
        let mut output_text = state.project.output.to_string_lossy().to_string();
        ui.horizontal(|ui| {
            let button_w = 78.0;
            let field_w = (ui.available_width() - button_w - 6.0).max(70.0);
            if ui
                .add(
                    egui::TextEdit::singleline(&mut output_text)
                        .desired_width(field_w)
                        .text_color(theme::TEXT),
                )
                .on_hover_text(output_text.clone())
                .changed()
            {
                state.project.output = std::path::PathBuf::from(output_text);
                changed = true;
            }
            if widgets::compact_button(ui, "Choose", widgets::ButtonKind::Secondary, true).clicked()
            {
                if let Some(p) = rfd::FileDialog::new().pick_folder() {
                    state.project.output = p;
                    changed = true;
                }
            }
        });
        widgets::hint(
            ui,
            "BDMV and optional ISO are written here (atomically, with cached title encodes beside it).",
        );
        if let Some(warning) = &output_warning {
            ui.label(RichText::new(warning).size(10.5).color(theme::WARNING));
            if let Some(suggested) = &suggested_output {
                if widgets::compact_button(
                    ui,
                    "Use project subfolder",
                    widgets::ButtonKind::Secondary,
                    true,
                )
                .on_hover_text(format!("Set output folder to {}", suggested.display()))
                .clicked()
                {
                    state.project.output = suggested.clone();
                    changed = true;
                }
            }
        }
    });

    ui.add_space(6.0);

    {
        let project = &mut state.project;

        widgets::section(ui, "Video Encoding", |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Resolution").size(11.0).color(theme::MUTED));
                egui::ComboBox::from_id_salt("resolution-select")
                    .width(90.0)
                    .selected_text(project.encoding.resolution.as_str())
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut project.encoding.resolution,
                            OutputResolution::P1080,
                            "1080p",
                        );
                        ui.selectable_value(
                            &mut project.encoding.resolution,
                            OutputResolution::P720,
                            "720p",
                        );
                    });
                ui.add_space(4.0);
                if ui
                    .checkbox(&mut project.encoding.fast, "Fast encode")
                    .on_hover_text("Faster/lower-quality encoder settings for drafts")
                    .changed()
                {
                    changed = true;
                }
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new("Frame rate").size(11.0).color(theme::MUTED));
                let mut fps = project
                    .encoding
                    .fps
                    .clone()
                    .unwrap_or_else(|| "24000/1001".to_string());
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut fps)
                            .desired_width(108.0)
                            .text_color(theme::TEXT),
                    )
                    .on_hover_text("24000/1001, 24/1, 25/1 or 30000/1001")
                    .changed()
                {
                    project.encoding.fps = Some(fps);
                    changed = true;
                }
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new("Encoder").size(11.0).color(theme::MUTED));
                let combo_w = (ui.available_width() - ui.spacing().item_spacing.x).max(140.0);
                egui::ComboBox::from_id_salt("encoder-select")
                    .width(combo_w)
                    .selected_text(project.encoding.encoder.label())
                    .show_ui(ui, |ui| {
                        for mode in VideoEncoderMode::ALL {
                            if ui
                                .selectable_value(&mut project.encoding.encoder, mode, mode.label())
                                .changed()
                            {
                                changed = true;
                            }
                        }
                    });
            });
            encoder_status_ui(
                ui,
                project.encoding.encoder,
                encoder_support.as_ref(),
                &mut redetect_requested,
            );
        });

        ui.add_space(6.0);
        widgets::section(ui, "Disc Budget", |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Disc size").size(11.0).color(theme::MUTED));
                let before = project.encoding.disc_size;
                egui::ComboBox::from_id_salt("encoding-disc-size")
                    .width(128.0)
                    .selected_text(project.encoding.disc_size.label())
                    .show_ui(ui, |ui| {
                        for size in [
                            DiscSize::Bd25,
                            DiscSize::Bd50,
                            DiscSize::Bd100,
                            DiscSize::Custom,
                        ] {
                            ui.selectable_value(
                                &mut project.encoding.disc_size,
                                size,
                                size.label(),
                            );
                        }
                    });
                if project.encoding.disc_size != before {
                    if project.encoding.disc_size == DiscSize::Custom {
                        project.encoding.smart_bitrate = false;
                    } else if before == DiscSize::Custom {
                        project.encoding.smart_bitrate = true;
                    }
                    disc_or_smart_changed = true;
                    changed = true;
                }
            });
            let smart_enabled = project.encoding.disc_size != DiscSize::Custom;
            let mut smart = project.encoding.smart_bitrate;
            let resp = ui
                .add_enabled(
                    smart_enabled,
                    egui::Checkbox::new(&mut smart, "Smart Bitrate"),
                )
                .on_hover_text(
                    "Automatically pick the highest safe video bitrate for the selected disc. Editing the video bitrate manually switches this off.",
                )
                .on_disabled_hover_text(
                    "Custom disc size uses a manual video bitrate with no capacity limit.",
                );
            if resp.changed() {
                project.encoding.smart_bitrate = smart;
                disc_or_smart_changed = true;
                changed = true;
            }
            let smart_active =
                project.encoding.smart_bitrate && project.encoding.disc_size != DiscSize::Custom;
            ui.horizontal(|ui| {
                ui.label(RichText::new("Video bitrate").size(11.0).color(theme::MUTED));
                let mut bitrate = project.encoding.video_bitrate.unwrap_or(20_000_000);
                let response = ui
                    .add(
                        egui::DragValue::new(&mut bitrate)
                            .range(1_000_000..=40_000_000)
                            .speed(100_000)
                            .suffix(" bit/s"),
                    )
                    .on_hover_text(if smart_active {
                        "Calculated automatically for the selected disc. Editing switches to a manual bitrate."
                    } else {
                        "Manual video bitrate."
                    });
                if response.changed() {
                    project.encoding.smart_bitrate = false;
                    project.encoding.video_bitrate = Some(bitrate);
                    changed = true;
                }
                if !smart_active
                    && widgets::compact_button(
                        ui,
                        "Default",
                        widgets::ButtonKind::Secondary,
                        true,
                    )
                    .on_hover_text("Clear the manual override")
                    .clicked()
                {
                    project.encoding.video_bitrate = None;
                    changed = true;
                }
            });
        });
    }

    if redetect_requested {
        state.redetect_hardware_encoders();
        ui.ctx().request_repaint();
    }
    if changed || disc_or_smart_changed {
        state.notify_encoding_changed(ui.ctx());
    }

    ui.add_space(6.0);
    let smart_active = state.project.encoding.smart_bitrate
        && state.project.encoding.disc_size != DiscSize::Custom;
    widgets::section(ui, "Bitrate Estimate", |ui| {
        widgets::bitrate_details(
            ui,
            state.bitrate_estimate.as_ref(),
            state.bitrate_error.as_deref(),
            smart_active,
        );
    });
}

/// Project-relative `subtitles/` folder used for extracted embedded tracks.
fn subtitle_export_dir(state: &GuiState) -> std::path::PathBuf {
    let cwd = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    let base = state
        .project_path
        .as_ref()
        .and_then(|path| path.parent())
        .filter(|path| !path.as_os_str().is_empty())
        .map(std::path::Path::to_path_buf)
        .or_else(|| {
            state
                .project
                .output
                .parent()
                .filter(|path| !path.as_os_str().is_empty())
                .map(std::path::Path::to_path_buf)
        })
        .unwrap_or_else(|| cwd.clone());
    let base = if base.is_absolute() {
        base
    } else {
        cwd.join(base)
    };
    base.join("subtitles")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_audio_source_label_is_truncated_for_combo_while_full_label_stays_on_hover() {
        let full =
            "S1: dts-hd ma 8ch 48000 Hz 24-bit 1536 kbps eng \"Dolby Atmos TrueHD surround mix\"";
        let combo_width = 240.0;
        let display = audio_source_display_label(full, combo_width);
        let max_chars = audio_source_max_chars(combo_width);
        assert!(max_chars < full.chars().count());
        assert_eq!(display.chars().count(), max_chars);
        assert!(display.ends_with('…'), "display label: {display}");
        assert!(full.chars().count() > display.chars().count());
        assert!(full.ends_with("surround mix\""));

        let short = "S1: ac3 2ch 48000 Hz eng";
        assert_eq!(audio_source_display_label(short, combo_width), short);
        assert_eq!(audio_source_display_label("", combo_width), "");
        assert!(audio_source_max_chars(20.0) >= 4);
    }
}
