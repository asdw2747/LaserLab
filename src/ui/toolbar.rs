//! Top toolbar: wordmark, clickable codename version pill, file/history
//! actions, project filename/dirty indicator and readiness summary.

use eframe::egui::{self, Align, Color32, CornerRadius, Layout, RichText, Sense, vec2};

use crate::gui::GuiState;
use crate::ui::{theme, widgets};
use crate::version;

pub(crate) fn show_panel(root: &mut egui::Ui, state: &mut GuiState) {
    egui::Panel::top("toolbar")
        .frame(theme::toolbar_frame())
        .show(root, |ui| show(ui, state));
}

fn show(ui: &mut egui::Ui, state: &mut GuiState) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;

        // Wordmark: accent tile with a cyan spark.
        let (rect, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::same(6), theme::TWILIGHT_COBALT);
        painter.circle_filled(rect.left_top() + vec2(6.0, 6.0), 3.0, theme::DJ_PON3_CYAN);
        painter.text(
            rect.center() + vec2(1.0, 1.0),
            egui::Align2::CENTER_CENTER,
            "L",
            egui::FontId::proportional(13.0),
            Color32::WHITE,
        );
        ui.label(
            RichText::new("LaserLab")
                .size(16.0)
                .strong()
                .color(theme::TEXT),
        );

        // Clickable release-codename pill: left-click cycles studio quotes;
        // right-click or double-click opens the Release Codenames timeline.
        // Hovering shows the quote and a clickable timeline link.
        let quote = state.easter_egg_hover_quote();
        let pill = widgets::pill_button(ui, version::VERSION_DISPLAY, widgets::Tone::Applejack);
        let pill = if state.codename_modal_open {
            pill
        } else {
            pill.on_hover_ui(|ui| {
                ui.set_max_width(330.0);
                ui.label(RichText::new(quote.clone()).color(theme::TEXT));
                ui.label(
                    RichText::new(
                        "Click: next studio quote · Double-click or right-click: Codename Timeline",
                    )
                    .size(10.5)
                    .color(theme::MUTED),
                );
                if widgets::compact_button(
                    ui,
                    "Codename Timeline",
                    widgets::ButtonKind::Secondary,
                    true,
                )
                .on_hover_text(
                    "Show the full release-codename roadmap, including past and upcoming names",
                )
                .clicked()
                {
                    state.codename_modal_open = true;
                }
            })
        };
        if pill.secondary_clicked() || pill.double_clicked() {
            state.codename_modal_open = true;
        } else if pill.clicked() {
            state.cycle_easter_egg(ui.ctx());
        }

        ui.separator();
        let can_edit = !state.building;

        if widgets::compact_button(ui, "New", widgets::ButtonKind::Secondary, can_edit).clicked() {
            state.action_new();
        }
        if widgets::compact_button(ui, "Open", widgets::ButtonKind::Secondary, can_edit).clicked() {
            state.action_open();
        }
        if widgets::compact_button(ui, "Save", widgets::ButtonKind::Secondary, can_edit).clicked() {
            state.action_save(false);
        }
        if widgets::compact_button(ui, "Save As", widgets::ButtonKind::Secondary, can_edit)
            .on_hover_text("Save project as...")
            .clicked()
        {
            state.action_save(true);
        }

        let can_undo = can_edit && !state.undo_stack.is_empty();
        if widgets::compact_button(ui, "Undo", widgets::ButtonKind::Secondary, can_undo)
            .on_hover_text("Undo (Ctrl+Z)")
            .clicked()
        {
            state.action_undo();
        }
        let can_redo = can_edit && !state.redo_stack.is_empty();
        if widgets::compact_button(ui, "Redo", widgets::ButtonKind::Secondary, can_redo)
            .on_hover_text("Redo (Ctrl+Y / Ctrl+Shift+Z)")
            .clicked()
        {
            state.action_redo();
        }

        let recent_menu = state.recent_projects.clone();
        ui.scope(|ui| {
            ui.spacing_mut().button_padding = vec2(7.0, 3.0);
            ui.menu_button(
                RichText::new("Recent").size(11.5).color(theme::TEXT),
                |ui| {
                    let mut chosen = None;
                    let existing: Vec<std::path::PathBuf> = recent_menu
                        .iter()
                        .filter(|path| path.is_file())
                        .cloned()
                        .collect();
                    if existing.is_empty() {
                        ui.weak("No recent projects");
                    }
                    for path in existing {
                        let label = path
                            .file_name()
                            .map(|name| name.to_string_lossy().to_string())
                            .unwrap_or_else(|| path.display().to_string());
                        if ui
                            .button(label)
                            .on_hover_text(path.display().to_string())
                            .clicked()
                        {
                            chosen = Some(path);
                            ui.close();
                        }
                    }
                    if let Some(path) = chosen {
                        state.action_open_recent(path);
                    }
                },
            );
        });

        let all_presets = state.all_presets();
        let builtin_count = crate::presets::builtin_presets().len();
        let mut chosen_preset: Option<crate::presets::ProjectPreset> = None;
        let mut save_preset = false;
        ui.scope(|ui| {
            ui.spacing_mut().button_padding = vec2(7.0, 3.0);
            ui.add_enabled_ui(!state.building, |ui| {
                ui.menu_button(
                    RichText::new("Presets").size(11.5).color(theme::TEXT),
                    |ui| {
                        ui.label(
                            RichText::new("BUILT-IN")
                                .size(10.0)
                                .strong()
                                .color(theme::MUTED),
                        );
                        for preset in all_presets.iter().take(builtin_count) {
                            if ui
                                .button(&preset.name)
                                .on_hover_text(preset.summary())
                                .clicked()
                            {
                                chosen_preset = Some(preset.clone());
                                ui.close();
                            }
                        }
                        ui.separator();
                        ui.label(
                            RichText::new("USER")
                                .size(10.0)
                                .strong()
                                .color(theme::MUTED),
                        );
                        if all_presets.len() <= builtin_count {
                            ui.weak("No user presets yet");
                        }
                        for preset in all_presets.iter().skip(builtin_count) {
                            if ui
                                .button(&preset.name)
                                .on_hover_text(preset.summary())
                                .clicked()
                            {
                                chosen_preset = Some(preset.clone());
                                ui.close();
                            }
                        }
                        ui.separator();
                        if ui
                            .button("Save Current as Preset…")
                            .on_hover_text(
                                "Capture disc size, encoder, Smart Bitrate, menu template/theme and pop-up menu default",
                            )
                            .clicked()
                        {
                            save_preset = true;
                            ui.close();
                        }
                    },
                );
            });
        });
        if let Some(preset) = chosen_preset {
            state.apply_preset(&preset, ui.ctx());
        } else if save_preset {
            state.open_preset_save_modal();
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if state.building {
                ui.spinner();
            }
            let blockers = state.build_blockers();
            widgets::readiness_pill(ui, state.building, &blockers);
            if state.dirty && state.last_autosave.is_some() {
                ui.label(RichText::new("(autosaved)").size(10.5).color(theme::MUTED))
                    .on_hover_text(
                        "Unsaved changes are backed up automatically for crash recovery.",
                    );
            }
            if state.dirty {
                ui.label(RichText::new("•").size(12.0).color(theme::DJ_PON3_CYAN))
                    .on_hover_text("Unsaved changes");
            }
            let (name, tooltip) = match &state.project_path {
                Some(path) => (
                    path.file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| path.display().to_string()),
                    path.display().to_string(),
                ),
                None => ("Untitled.toml".to_string(), "Unsaved project".to_string()),
            };
            ui.label(
                RichText::new(widgets::truncate_chars(&name, 30))
                    .size(12.0)
                    .strong()
                    .color(theme::TEXT),
            )
            .on_hover_text(tooltip);
        });
    });
}
