//! In-app "Release Codenames" modal: keeps the Debian-style MLP release
//! roadmap visible as new versions ship.

use eframe::egui::{self, Align, Color32, Layout, RichText, vec2};

use crate::gui::GuiState;
use crate::ui::{theme, widgets};
use crate::version;

pub(crate) fn show(ctx: &egui::Context, state: &mut GuiState) {
    if !state.codename_modal_open {
        return;
    }
    let current_index = version::current_timeline_index();
    let frame = egui::Frame::new()
        .fill(theme::PANEL)
        .stroke(egui::Stroke::new(1.0, theme::HAIRLINE))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::same(18));
    let mut close_clicked = false;
    let modal = egui::Modal::new(egui::Id::unique("codename-timeline-modal"))
        .frame(frame)
        .backdrop_color(Color32::from_black_alpha(180))
        .show(ctx, |ui| {
            ui.set_width(880.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Release Codenames")
                        .size(20.0)
                        .strong()
                        .color(theme::TEXT),
                );
                widgets::pill_button(ui, version::VERSION_DISPLAY, widgets::Tone::Pinkie);
            });
            widgets::hint(
                ui,
                "Debian-style My Little Pony codename roadmap — past names stay listed as new versions ship.",
            );
            ui.add_space(10.0);

            egui::Grid::new("codename-timeline-grid")
                .num_columns(4)
                .spacing(vec2(14.0, 9.0))
                .striped(true)
                .show(ui, |ui| {
                    for header in ["Version", "Codename", "Milestone", "Status"] {
                        ui.label(
                            RichText::new(header.to_ascii_uppercase())
                                .size(10.0)
                                .strong()
                                .color(theme::MUTED),
                        );
                    }
                    ui.end_row();

                    for (index, row) in version::RELEASE_TIMELINE.iter().enumerate() {
                        let is_current = Some(index) == current_index;
                        let main_color = if row.planned {
                            theme::MUTED
                        } else {
                            theme::TEXT
                        };
                        ui.label(
                            RichText::new(row.version)
                                .size(12.5)
                                .strong()
                                .color(if is_current {
                                    theme::PINKIE_PIE_PINK
                                } else {
                                    main_color
                                }),
                        );
                        let codename = if row.codename == "Foundations" {
                            "—".to_string()
                        } else {
                            format!("\"{}\"", row.codename)
                        };
                        ui.label(
                            RichText::new(codename)
                                .size(12.5)
                                .strong()
                                .color(if is_current {
                                    theme::PINKIE_PIE_MAGENTA
                                } else if row.planned {
                                    theme::MUTED
                                } else {
                                    theme::TEXT
                                }),
                        );
                        ui.vertical(|ui| {
                            ui.set_min_width(460.0);
                            ui.set_max_width(460.0);
                            ui.label(
                                RichText::new(row.title)
                                    .size(12.5)
                                    .strong()
                                    .color(main_color),
                            );
                            ui.add_space(1.0);
                            ui.label(
                                RichText::new(row.summary)
                                    .size(10.5)
                                    .color(theme::MUTED),
                            );
                        });
                        if is_current {
                            widgets::badge(ui, "Current", widgets::Tone::Pinkie);
                        } else if row.planned {
                            widgets::badge(ui, "Planned", widgets::Tone::Neutral);
                        } else {
                            widgets::badge(ui, "Shipped", widgets::Tone::Success);
                        }
                        ui.end_row();
                    }
                });

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                widgets::hint(
                    ui,
                    format!(
                        "Current release: LaserLab {} · roadmap finale: 1.0.0 \"{}\"",
                        version::VERSION_DISPLAY,
                        version::ROADMAP_FINAL_CODENAME
                    ),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::compact_button(
                        ui,
                        "Close",
                        widgets::ButtonKind::Secondary,
                        true,
                    )
                    .clicked()
                    {
                        close_clicked = true;
                    }
                });
            });
        });
    if close_clicked || modal.should_close() {
        state.codename_modal_open = false;
    }
}
