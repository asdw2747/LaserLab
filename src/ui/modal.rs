//! In-app modals: the Release Codenames roadmap, preset naming dialog, and
//! the multi-disc TV season split summary.

use eframe::egui::{self, Align, Color32, Layout, RichText, vec2};

use crate::gui::{GuiState, SplitModalState};
use crate::ui::{theme, widgets};
use crate::version;

pub(crate) fn show(ctx: &egui::Context, state: &mut GuiState) {
    codename_modal(ctx, state);
    preset_save_modal(ctx, state);
    split_modal(ctx, state);
}

fn codename_modal(ctx: &egui::Context, state: &mut GuiState) {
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
                widgets::pill_button(ui, version::VERSION_DISPLAY, widgets::Tone::Applejack);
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
                                    theme::APPLEJACK_AMBER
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
                                    theme::APPLEJACK_GOLD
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
                            widgets::badge(ui, "Current", widgets::Tone::Applejack);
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

fn preset_save_modal(ctx: &egui::Context, state: &mut GuiState) {
    let Some(snapshot) = state.preset_save_modal.clone() else {
        return;
    };
    let mut name = snapshot.name.clone();
    let mut save_clicked = false;
    let mut cancel_clicked = false;
    let error = snapshot.error.clone();
    let frame = egui::Frame::new()
        .fill(theme::PANEL)
        .stroke(egui::Stroke::new(1.0, theme::HAIRLINE))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::same(18));
    let modal = egui::Modal::new(egui::Id::unique("preset-save-modal"))
        .frame(frame)
        .backdrop_color(Color32::from_black_alpha(180))
        .show(ctx, |ui| {
            ui.set_width(460.0);
            ui.label(
                RichText::new("Save Project Preset")
                    .size(18.0)
                    .strong()
                    .color(theme::TEXT),
            );
            widgets::hint(
                ui,
                "Captures disc size (BD-25/BD-50), encoder, Smart Bitrate, menu template/theme, and the pop-up menu default. Titles and media paths stay out of the preset.",
            );
            ui.add_space(8.0);
            widgets::field_label(ui, "Preset name");
            let edit = ui.add(
                egui::TextEdit::singleline(&mut name)
                    .desired_width(ui.available_width())
                    .hint_text("e.g. Anime Season BD-50")
                    .text_color(theme::TEXT),
            );
            if edit.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                save_clicked = true;
            }
            if let Some(error) = &error {
                ui.add_space(4.0);
                ui.label(RichText::new(error).size(11.0).color(theme::WARNING));
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if widgets::compact_button(
                    ui,
                    if snapshot.allow_overwrite {
                        "Overwrite Preset"
                    } else {
                        "Save Preset"
                    },
                    widgets::ButtonKind::Primary,
                    !name.trim().is_empty(),
                )
                .clicked()
                {
                    save_clicked = true;
                }
                if widgets::compact_button(
                    ui,
                    "Cancel",
                    widgets::ButtonKind::Secondary,
                    true,
                )
                .clicked()
                {
                    cancel_clicked = true;
                }
            });
        });
    if let Some(modal_state) = state.preset_save_modal.as_mut() {
        modal_state.name = name;
    }
    if save_clicked {
        state.confirm_preset_save_modal();
    } else if cancel_clicked || modal.should_close() {
        state.preset_save_modal = None;
    }
}

fn split_modal(ctx: &egui::Context, state: &mut GuiState) {
    let Some(snapshot) = state.split_modal.clone() else {
        return;
    };
    let mut close_clicked = false;
    let frame = egui::Frame::new()
        .fill(theme::PANEL)
        .stroke(egui::Stroke::new(1.0, theme::HAIRLINE))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::same(18));
    let modal = egui::Modal::new(egui::Id::unique("split-season-modal"))
        .frame(frame)
        .backdrop_color(Color32::from_black_alpha(180))
        .show(ctx, |ui| {
            ui.set_width(920.0);
            match &snapshot {
                SplitModalState::Complete { plan, files } => {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "Season Split Complete — {} Discs",
                                plan.discs.len()
                            ))
                            .size(19.0)
                            .strong()
                            .color(theme::TEXT),
                        );
                        widgets::badge(ui, "Applejack", widgets::Tone::Applejack);
                    });
                    widgets::hint(
                        ui,
                        format!(
                            "Every disc stays at or above the {:.1} Mbps quality floor. The source project is unchanged; build each generated disc project separately.",
                            plan.floor_bps as f64 / 1_000_000.0
                        ),
                    );
                    ui.add_space(10.0);
                    egui::ScrollArea::vertical()
                        .id_salt("split-summary-list")
                        .max_height(520.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for file in files {
                                let disc = plan
                                    .discs
                                    .iter()
                                    .find(|disc| disc.disc_number == file.disc_number);
                                let mut labels = Vec::new();
                                let mut has_feature = false;
                                for (index, title) in file.project.titles.iter().enumerate() {
                                    if title.kind == crate::project::ClipKind::Feature {
                                        has_feature = true;
                                        labels.push(format!(
                                            "E{} · {}",
                                            title.display_episode_number(index),
                                            title.display_episode_title(index)
                                        ));
                                    } else {
                                        labels.push(format!("Bonus · {}", title.name));
                                    }
                                }
                                theme::inset_frame().show(ui, |ui| {
                                    ui.set_width((ui.available_width() - 2.0).max(300.0));
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                                        ui.label(
                                            RichText::new(format!("Disc {}", file.disc_number))
                                                .size(13.0)
                                                .strong()
                                                .color(theme::APPLEJACK_GOLD),
                                        );
                                        if let Some(disc) = disc {
                                            widgets::badge(
                                                ui,
                                                &crate::util::fmt_time(disc.duration),
                                                widgets::Tone::Neutral,
                                            );
                                            widgets::badge(
                                                ui,
                                                &format!(
                                                    "{:.1} Mbps Smart Bitrate",
                                                    disc.smart.video_bitrate as f64 / 1_000_000.0
                                                ),
                                                widgets::Tone::Success,
                                            );
                                            let budget = disc.smart.usable_bytes.map(|usable| {
                                                format!(
                                                    "{:.1} GB / {:.1} GiB usable",
                                                    disc.smart.estimated_iso_bytes as f64
                                                        / 1_000_000_000.0,
                                                    usable as f64 / crate::bitrate::GIB as f64
                                                )
                                            });
                                            widgets::badge(
                                                ui,
                                                &budget.unwrap_or_else(|| {
                                                    format!(
                                                        "{:.1} GB estimated ISO",
                                                        disc.smart.estimated_iso_bytes as f64
                                                            / 1_000_000_000.0
                                                    )
                                                }),
                                                widgets::Tone::Neutral,
                                            );
                                        }
                                    });
                                    ui.add_space(4.0);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(format!(
                                                "{}: {}",
                                                if has_feature {
                                                    "Episodes"
                                                } else {
                                                    "Clips"
                                                },
                                                labels.join("  ·  ")
                                            ))
                                            .size(11.0)
                                            .color(theme::TEXT),
                                        )
                                        .wrap(),
                                    );
                                    ui.add_space(4.0);
                                    for (kind, value) in [
                                        ("Project", file.project_path.display().to_string()),
                                        ("Output", file.output.display().to_string()),
                                        (
                                            "ISO",
                                            crate::iso::iso_path(&file.output)
                                                .display()
                                                .to_string(),
                                        ),
                                    ] {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 6.0;
                                            ui.label(
                                                RichText::new(format!("{kind}:"))
                                                    .size(10.0)
                                                    .strong()
                                                    .color(theme::MUTED),
                                            );
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(value)
                                                        .size(10.0)
                                                        .color(theme::MUTED)
                                                        .monospace(),
                                                )
                                                .wrap(),
                                            );
                                        });
                                    }
                                });
                                ui.add_space(6.0);
                            }
                        });
                    ui.add_space(6.0);
                    ui.separator();
                    widgets::hint(
                        ui,
                        format!(
                            "Project files were written next to the source project. Each disc project has smart_bitrate = true, total_discs = {}, and an isolated Disc_N output folder.",
                            plan.discs.len()
                        ),
                    );
                }
                SplitModalState::NoSplit { plan } => {
                    ui.label(
                        RichText::new("No Split Needed")
                            .size(19.0)
                            .strong()
                            .color(theme::TEXT),
                    );
                    ui.add_space(6.0);
                    let disc = plan.discs.first();
                    let bitrate = disc
                        .map(|disc| disc.smart.video_bitrate as f64 / 1_000_000.0)
                        .unwrap_or(0.0);
                    let runtime = disc.map(|disc| disc.duration).unwrap_or(0.0);
                    widgets::hint(
                        ui,
                        format!(
                            "All {} episodes fit on one {} at {:.1} Mbps (above the {:.1} Mbps quality floor), with an estimated runtime of {}. No split project files were written.",
                            plan.total_episodes(),
                            plan.disc_size.label(),
                            bitrate,
                            plan.floor_bps as f64 / 1_000_000.0,
                            crate::util::fmt_time(runtime)
                        ),
                    );
                }
                SplitModalState::Error { message } => {
                    ui.label(
                        RichText::new("Season Split Could Not Be Created")
                            .size(19.0)
                            .strong()
                            .color(theme::TEXT),
                    );
                    ui.add_space(8.0);
                    ui.label(RichText::new(message).size(12.0).color(theme::WARNING));
                }
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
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
        state.split_modal = None;
    }
}
