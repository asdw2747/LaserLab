//! Left navigator: compact Disc Summary (mode, disc size, live Smart Bitrate)
//! and the scrollable Titles / Episodes list with its compact action buttons.

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Layout, RichText, Sense, Stroke, vec2,
};

use crate::gui::GuiState;
use crate::project::{DiscMode, DiscSize, MAX_SERIES_EPISODES, MAX_TITLES};
use crate::ui::{theme, widgets};
use crate::{bitrate, util};

struct RowData {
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
    let count = state.project.titles.len();
    let selected = state.selected();
    let building = state.building;

    ui.horizontal(|ui| {
        ui.label(
            RichText::new(if series_mode { "EPISODES" } else { "TITLES" })
                .size(10.5)
                .strong()
                .color(theme::MUTED),
        );
        widgets::badge(
            ui,
            &if series_mode {
                format!("{count}/{MAX_SERIES_EPISODES}")
            } else {
                format!("{count}/{MAX_TITLES}")
            },
            widgets::Tone::Neutral,
        );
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
        let can_add = !building && count < max_titles;
        if widgets::button_fixed(
            ui,
            if series_mode {
                "+ Add Episode"
            } else {
                "+ Add Title"
            },
            widgets::ButtonKind::Secondary,
            can_add,
            half,
        )
        .on_hover_text(if series_mode {
            "Add a new episode"
        } else {
            "Add a new title"
        })
        .clicked()
        {
            state.action_add_title(ui.ctx());
            ui.ctx().request_repaint();
        }
        let can_remove = !building && count > 1;
        if widgets::button_fixed(
            ui,
            "Remove",
            widgets::ButtonKind::Secondary,
            can_remove,
            half,
        )
        .on_hover_text("Remove the selected item")
        .clicked()
        {
            state.action_remove_title(ui.ctx());
            ui.ctx().request_repaint();
        }
    });

    if series_mode {
        let can_batch = !building && count < MAX_SERIES_EPISODES;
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
        let can_apply = !building && count > 1;
        if widgets::button_full(
            ui,
            "Apply Rules to All",
            widgets::ButtonKind::Secondary,
            can_apply,
        )
        .on_hover_text(
            "Copy Episode 1 audio rules, propagate subtitle language/style rules while keeping each episode's subtitle files, and scale chapter markers proportionally to each episode's runtime.",
        )
        .clicked()
        {
            state.action_apply_episode_rules(ui.ctx());
            ui.ctx().request_repaint();
        }
    }

    let rows = build_rows(state, series_mode);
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
                    for (i, row) in rows.into_iter().enumerate() {
                        let response = list_row(
                            ui,
                            &row.primary,
                            row.secondary.as_deref(),
                            i == selected,
                            row.tone,
                        );
                        let response = response.on_hover_text(row.tooltip);
                        if response.clicked() && i != selected {
                            state.select_title(i, ui.ctx());
                            ui.ctx().request_repaint();
                        }
                    }
                });
        },
    );
}

fn build_rows(state: &GuiState, series_mode: bool) -> Vec<RowData> {
    let mut rows = Vec::with_capacity(state.project.titles.len());
    for (i, title) in state.project.titles.iter().enumerate() {
        let media_error = state.media_errors.get(i).and_then(|e| e.as_ref());
        let validation_error = state.validation_errors.get(i).and_then(|e| e.as_ref());
        let tone = if media_error.is_some() || validation_error.is_some() {
            widgets::Tone::Danger
        } else if state.media_infos.get(i).and_then(|m| m.as_ref()).is_none() {
            widgets::Tone::Warning
        } else {
            widgets::Tone::Success
        };
        let (primary, secondary) = if series_mode {
            let primary = format!(
                "E{:02}  {}",
                title.display_episode_number(i),
                title.display_episode_title(i)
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
                (None, widgets::Tone::Danger) => "Needs attention".to_string(),
                (None, _) => "No source video".to_string(),
            };
            (primary, Some(detail))
        } else {
            let name = if title.name.trim().is_empty() {
                format!("Title {}", i + 1)
            } else {
                title.name.clone()
            };
            (format!("{:02}  {}", i + 1, name), None)
        };
        let mut tooltip = primary.clone();
        if let Some(detail) = &secondary {
            tooltip.push('\n');
            tooltip.push_str(detail);
        }
        if let Some(err) = media_error.or(validation_error) {
            tooltip.push('\n');
            tooltip.push_str(err);
        }
        rows.push(RowData {
            primary,
            secondary,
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
                theme::TWILIGHT_COBALT,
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
