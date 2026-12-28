//! Left navigator: compact Disc Summary (mode, disc size, live Smart Bitrate)
//! and the scrollable Titles / Episodes list with its compact action buttons.

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Layout, RichText, Sense, Stroke, vec2,
};

use crate::features;
use crate::gui::GuiState;
use crate::project::{
    ClipKind, DiscMode, DiscSize, MAX_SERIES_EPISODES, MAX_SPECIAL_FEATURES, MAX_TITLES,
};
use crate::ui::{theme, widgets};
use crate::{bitrate, util};

struct RowData {
    title_index: usize,
    primary: String,
    secondary: Option<String>,
    tone: widgets::Tone,
    tooltip: String,
}

pub(crate) fn show_panel(root: &mut egui::Ui, state: &mut GuiState) {
    egui::Panel::left("navigator")
        .resizable(false)
        .exact_size(250.0)
        .frame(theme::panel_frame())
        .show(root, |ui| show(ui, state));
}

fn show(ui: &mut egui::Ui, state: &mut GuiState) {
    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
    disc_summary(ui, state);
    ui.add_space(8.0);
    navigator(ui, state);
}

fn disc_summary(ui: &mut egui::Ui, state: &mut GuiState) {
    widgets::card(ui, |ui| {
        ui.label(
            RichText::new("DISC SUMMARY")
                .size(10.0)
                .strong()
                .color(theme::MUTED),
        );
        ui.add_space(6.0);

        let options = [(DiscMode::Movie, "Movie"), (DiscMode::Series, "TV Series")];
        if let Some(mode) = widgets::segmented(ui, &options, state.project.disc_mode) {
            if mode != state.project.disc_mode {
                state.change_disc_mode(mode, ui.ctx());
            }
        }
        ui.add_space(6.0);

        widgets::field_label(ui, "Disc size");
        let before = state.project.encoding.disc_size;
        let mut selected = before;
        egui::ComboBox::from_id_salt("sidebar-disc-size")
            .width(ui.available_width())
            .selected_text(selected.label())
            .show_ui(ui, |ui| {
                for size in [
                    DiscSize::Bd25,
                    DiscSize::Bd50,
                    DiscSize::Bd100,
                    DiscSize::Custom,
                ] {
                    ui.selectable_value(&mut selected, size, size.label());
                }
            });
        if selected != before {
            state.apply_disc_size(selected, ui.ctx());
        }
        ui.add_space(8.0);

        let smart_active = state.project.encoding.smart_bitrate
            && state.project.encoding.disc_size != DiscSize::Custom;
        if let Some(estimate) = &state.bitrate_estimate {
            let (status, tone) = widgets::bitrate_status(estimate, smart_active);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(if smart_active {
                        "SMART BITRATE"
                    } else {
                        "MANUAL BITRATE"
                    })
                    .size(10.0)
                    .strong()
                    .color(theme::MUTED),
                );
                widgets::badge(ui, status, tone);
            });
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{:.1}",
                        estimate.video_bitrate as f64 / 1_000_000.0
                    ))
                    .size(22.0)
                    .strong()
                    .color(theme::TEXT),
                );
                ui.label(RichText::new("Mbps").size(11.0).color(theme::MUTED));
            });
            ui.label(
                RichText::new(format!(
                    "Estimated ISO {}",
                    widgets::format_iso_size(estimate)
                ))
                .size(11.0)
                .color(theme::MUTED),
            );
            ui.add_space(4.0);
            widgets::capacity_bar(
                ui,
                widgets::capacity_fraction(estimate),
                widgets::capacity_tone(estimate, smart_active),
            );
            ui.add_space(2.0);
            if let Some(fraction) = widgets::capacity_fraction(estimate) {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{:.0}% of usable disc", fraction * 100.0))
                            .size(10.0)
                            .color(theme::MUTED),
                    );
                });
            } else {
                widgets::hint(ui, "Custom disc · no capacity limit");
            }
            if let Some(warning) = estimate.warnings.first() {
                let color = if estimate.status == bitrate::BitrateStatus::Overflow {
                    theme::DANGER
                } else {
                    theme::WARNING
                };
                ui.label(
                    RichText::new(format!("! {}", widgets::truncate_chars(warning, 34)))
                        .size(10.5)
                        .color(color),
                )
                .on_hover_text(estimate.warnings.join("\n"));
            }
        } else if let Some(err) = &state.bitrate_error {
            ui.label(
                RichText::new(format!(
                    "Bitrate estimate unavailable: {}",
                    widgets::truncate_chars(err, 60)
                ))
                .size(10.5)
                .color(theme::WARNING),
            )
            .on_hover_text(err);
        } else {
            widgets::hint(ui, "Select source media to calculate Smart Bitrate.");
        }
    });
}

fn navigator(ui: &mut egui::Ui, state: &mut GuiState) {
    let series_mode = state.project.disc_mode == DiscMode::Series;
    let feature_count = state.project.feature_count();
    let special_count = state.project.special_feature_count();
    let selected = state.selected();
    let building = state.building;

    ui.horizontal(|ui| {
        ui.label(
            RichText::new(if series_mode { "EPISODES" } else { "FEATURES" })
                .size(10.5)
                .strong()
                .color(theme::MUTED),
        );
        widgets::badge(
            ui,
            &if series_mode {
                format!("{feature_count}/{MAX_SERIES_EPISODES}")
            } else {
                format!("{feature_count}/{MAX_TITLES}")
            },
            widgets::Tone::Neutral,
        );
        if special_count > 0 {
            widgets::badge(
                ui,
                &format!("+{special_count} bonus"),
                widgets::Tone::Violet,
            );
        }
    });

    let max_titles = if series_mode {
        MAX_SERIES_EPISODES
    } else {
        MAX_TITLES
    };
    let gap = 6.0;
    let half = ((ui.available_width() - gap) * 0.5).max(60.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        let can_add = !building && feature_count < max_titles;
        if widgets::button_fixed(
            ui,
            if series_mode {
                "+ Add Episode"
            } else {
                "+ Add Feature"
            },
            widgets::ButtonKind::Secondary,
            can_add,
            half,
        )
        .on_hover_text(if series_mode {
            "Add a new episode to the main episode grid"
        } else {
            "Add a new main feature title"
        })
        .clicked()
        {
            state.action_add_title(ui.ctx());
            ui.ctx().request_repaint();
        }
        let selected_is_feature = state
            .project
            .titles
            .get(selected)
            .is_none_or(|title| title.kind == ClipKind::Feature);
        let can_remove = !building
            && state.project.titles.len() > 1
            && (!selected_is_feature || feature_count > 1);
        if widgets::button_fixed(
            ui,
            "Remove",
            widgets::ButtonKind::Secondary,
            can_remove,
            half,
        )
        .on_hover_text(if selected_is_feature && feature_count <= 1 {
            "Keep at least one main feature/episode"
        } else {
            "Remove the selected item"
        })
        .clicked()
        {
            state.action_remove_title(ui.ctx());
            ui.ctx().request_repaint();
        }
    });

    if series_mode {
        let can_batch = !building && feature_count < MAX_SERIES_EPISODES;
        if widgets::button_full(
            ui,
            "Batch Add...",
            widgets::ButtonKind::Secondary,
            can_batch,
        )
        .on_hover_text(
            "Choose several episode videos: naturally sorted filenames fill episode numbers/titles, probe streams, and attach same-basename .srt/.sup sidecars.",
        )
        .clicked()
        {
            state.action_batch_add_episodes(ui.ctx());
            ui.ctx().request_repaint();
        }
        let can_apply = !building && feature_count > 1;
        if widgets::button_full(
            ui,
            "Apply Rules to All",
            widgets::ButtonKind::Secondary,
            can_apply,
        )
        .on_hover_text(
            "Copy Episode 1 audio rules, propagate subtitle language/style rules while keeping each episode's subtitle files, and scale chapter markers proportionally to each episode's runtime. Special features are untouched.",
        )
        .clicked()
        {
            state.action_apply_episode_rules(ui.ctx());
            ui.ctx().request_repaint();
        }
    }

    let feature_rows = build_feature_rows(state, series_mode);
    let special_rows = build_special_rows(state);
    ui.add_space(2.0);
    let remaining = ui.available_height().max(0.0);
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), remaining),
        Layout::top_down(Align::LEFT),
        |ui| {
            egui::ScrollArea::vertical()
                .id_salt("title-list")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    for row in feature_rows {
                        let response = list_row(
                            ui,
                            &row.primary,
                            row.secondary.as_deref(),
                            row.title_index == selected,
                            row.tone,
                            false,
                        );
                        let response = response.on_hover_text(row.tooltip);
                        if response.clicked() && row.title_index != selected {
                            state.select_title(row.title_index, ui.ctx());
                            ui.ctx().request_repaint();
                        }
                    }

                    ui.add_space(6.0);
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("SPECIAL FEATURES")
                                .size(10.0)
                                .strong()
                                .color(theme::MUTED),
                        );
                        widgets::badge(
                            ui,
                            &format!("{special_count}/{MAX_SPECIAL_FEATURES}"),
                            widgets::Tone::Violet,
                        );
                    });
                    if state.project.special_features {
                        let can_add = !building && special_count < MAX_SPECIAL_FEATURES;
                        if widgets::button_full(
                            ui,
                            "+ Add Special Feature",
                            widgets::ButtonKind::Secondary,
                            can_add,
                        )
                        .on_hover_text(
                            "Choose a bonus clip (behind-the-scenes, trailer, blooper reel, deleted scene). It plays from the Special Features menu and is excluded from main features/episodes and Play All.",
                        )
                        .clicked()
                        {
                            state.action_add_special_feature(ui.ctx());
                            ui.ctx().request_repaint();
                        }
                    } else {
                        widgets::hint(
                            ui,
                            "Enable Special Features in Menu & Branding to author bonus clips.",
                        );
                    }
                    if !special_rows.is_empty() {
                        ui.add_space(2.0);
                    }
                    for row in special_rows {
                        let response = list_row(
                            ui,
                            &row.primary,
                            row.secondary.as_deref(),
                            row.title_index == selected,
                            row.tone,
                            true,
                        );
                        let response = response.on_hover_text(row.tooltip);
                        if response.clicked() && row.title_index != selected {
                            state.select_title(row.title_index, ui.ctx());
                            ui.ctx().request_repaint();
                        }
                    }
                });
        },
    );
}

fn row_tone(state: &GuiState, i: usize) -> widgets::Tone {
    let media_error = state.media_errors.get(i).and_then(|e| e.as_ref());
    let validation_error = state.validation_errors.get(i).and_then(|e| e.as_ref());
    if media_error.is_some() || validation_error.is_some() {
        widgets::Tone::Danger
    } else if state.is_probing(i) {
        widgets::Tone::Accent
    } else if state.media_infos.get(i).and_then(|m| m.as_ref()).is_none() {
        widgets::Tone::Warning
    } else {
        widgets::Tone::Success
    }
}

fn row_tooltip(state: &GuiState, i: usize, primary: &str, secondary: Option<&str>) -> String {
    let mut tooltip = primary.to_string();
    if let Some(detail) = secondary {
        tooltip.push('\n');
        tooltip.push_str(detail);
    }
    if state.is_probing(i) {
        tooltip.push_str("\nProbing source streams\u{2026}");
    }
    if let Some(err) = state
        .media_errors
        .get(i)
        .and_then(|e| e.as_ref())
        .or_else(|| state.validation_errors.get(i).and_then(|e| e.as_ref()))
    {
        tooltip.push('\n');
        tooltip.push_str(err);
    }
    tooltip
}

fn build_feature_rows(state: &GuiState, series_mode: bool) -> Vec<RowData> {
    let feature_indices = features::feature_indices(&state.project);
    let mut rows = Vec::with_capacity(feature_indices.len());
    for (ordinal, &i) in feature_indices.iter().enumerate() {
        let title = &state.project.titles[i];
        let tone = row_tone(state, i);
        let (primary, secondary) = if series_mode {
            let primary = format!(
                "E{:02}  {}",
                title.display_episode_number(ordinal),
                title.display_episode_title(ordinal)
            );
            let duration = state
                .media_infos
                .get(i)
                .and_then(|m| m.as_ref())
                .map(|info| util::fmt_time(info.duration));
            let scenes = title.scene_chapters().len();
            let detail = match (duration, tone) {
                (Some(runtime), _) => format!(
                    "{} · {} scene{}",
                    runtime,
                    scenes,
                    if scenes == 1 { "" } else { "s" }
                ),
                (None, _) if state.is_probing(i) => "Probing streams\u{2026}".to_string(),
                (None, widgets::Tone::Danger) => "Needs attention".to_string(),
                (None, _) => "No source video".to_string(),
            };
            (primary, Some(detail))
        } else {
            let name = if title.name.trim().is_empty() {
                format!("Title {}", ordinal + 1)
            } else {
                title.name.clone()
            };
            let secondary = state
                .is_probing(i)
                .then(|| "Probing streams\u{2026}".to_string());
            (format!("{:02}  {}", ordinal + 1, name), secondary)
        };
        let tooltip = row_tooltip(state, i, &primary, secondary.as_deref());
        rows.push(RowData {
            title_index: i,
            primary,
            secondary,
            tone,
            tooltip,
        });
    }
    rows
}

fn build_special_rows(state: &GuiState) -> Vec<RowData> {
    let special_indices = features::special_feature_indices(&state.project);
    let mut rows = Vec::with_capacity(special_indices.len());
    for (ordinal, &i) in special_indices.iter().enumerate() {
        let tone = row_tone(state, i);
        let name = features::special_feature_title(&state.project, i, ordinal);
        let primary = format!("Bonus  {name}");
        let duration = state
            .media_infos
            .get(i)
            .and_then(|m| m.as_ref())
            .map(|info| util::fmt_time(info.duration));
        let secondary = match (duration, tone) {
            (Some(runtime), _) => format!("{runtime} · bonus clip"),
            (None, _) if state.is_probing(i) => "Probing streams\u{2026}".to_string(),
            (None, widgets::Tone::Danger) => "Needs attention".to_string(),
            (None, _) => "No source video".to_string(),
        };
        let tooltip = row_tooltip(state, i, &primary, Some(&secondary));
        rows.push(RowData {
            title_index: i,
            primary,
            secondary: Some(secondary),
            tone,
            tooltip,
        });
    }
    rows
}

fn list_row(
    ui: &mut egui::Ui,
    primary: &str,
    secondary: Option<&str>,
    selected: bool,
    tone: widgets::Tone,
    bonus: bool,
) -> egui::Response {
    let height = if secondary.is_some() { 42.0 } else { 32.0 };
    let width = ui.available_width().max(120.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter_at(rect);
        if selected {
            painter.rect_filled(rect, CornerRadius::same(5), theme::SELECTION_BG);
            painter.rect_filled(
                egui::Rect::from_min_size(rect.min, vec2(3.0, rect.height())),
                CornerRadius::same(2),
                if bonus {
                    theme::DJ_PON3_CYAN
                } else {
                    theme::TWILIGHT_COBALT
                },
            );
        } else if response.hovered() {
            painter.rect_filled(rect, CornerRadius::same(5), theme::WIDGET_HOVER);
        }
        let dot = egui::pos2(rect.right() - 12.0, rect.center().y);
        painter.circle_filled(dot, 3.2, tone.fg());
        let text_x = rect.left() + 10.0;
        let text_color = if selected {
            Color32::WHITE
        } else {
            theme::TEXT
        };
        let primary_y = if secondary.is_some() {
            rect.top() + 5.0
        } else {
            rect.center().y - 8.0
        };
        painter.text(
            egui::pos2(text_x, primary_y),
            Align2::LEFT_TOP,
            widgets::truncate_chars(primary, 26),
            FontId::proportional(12.5),
            text_color,
        );
        if let Some(secondary) = secondary {
            painter.text(
                egui::pos2(text_x, rect.top() + 23.0),
                Align2::LEFT_TOP,
                widgets::truncate_chars(secondary, 30),
                FontId::proportional(10.5),
                theme::MUTED,
            );
        }
        if selected {
            painter.rect_stroke(
                rect,
                CornerRadius::same(5),
                Stroke::new(1.0, theme::TRIXIE_COBALT),
                egui::StrokeKind::Inside,
            );
        }
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
