//! Bottom action & log dock: primary/secondary build actions, output folder,
//! inline progress and status, a collapsible build log drawer, and the subtle
//! status-bar studio quote when the toolbar version pill is clicked.

use eframe::egui::{self, Align, Layout, RichText};

use crate::gui::GuiState;
use crate::ui::{theme, widgets};

pub(crate) fn show_panel(root: &mut egui::Ui, state: &mut GuiState) {
    egui::Panel::bottom("action-dock")
        .resizable(false)
        .frame(theme::dock_frame())
        .show(root, |ui| show(ui, state));
}

fn show(ui: &mut egui::Ui, state: &mut GuiState) {
    let blockers = state.build_blockers();
    let building = state.building;
    let can_build = !building && blockers.is_empty();
    let blocked_hover = if building {
        "A build is already in progress.".to_string()
    } else if blockers.is_empty() {
        "All project checks passed — ready to build.".to_string()
    } else {
        blockers
            .iter()
            .map(|reason| format!("• {reason}"))
            .collect::<Vec<_>>()
            .join("\n")
    };

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let iso = widgets::button(
            ui,
            "Build BDMV + ISO",
            widgets::ButtonKind::Primary,
            can_build,
        );
        if iso.clicked() {
            state.start_build(true);
        }
        let iso = if !can_build {
            iso.on_disabled_hover_text(&blocked_hover)
        } else {
            iso.on_hover_text("Encode/cache all titles and write BDMV plus a UDF 2.50 ISO")
        };
        let _ = iso;

        let bdmv = widgets::button(ui, "Build BDMV", widgets::ButtonKind::Secondary, can_build);
        if bdmv.clicked() {
            state.start_build(false);
        }
        let bdmv = if !can_build {
            bdmv.on_disabled_hover_text(&blocked_hover)
        } else {
            bdmv.on_hover_text("Write the BDMV folder without an ISO")
        };
        let _ = bdmv;

        if building {
            if widgets::button(ui, "Cancel Build", widgets::ButtonKind::Danger, true)
                .on_hover_text("Stop the current build; the previous output is preserved")
                .clicked()
            {
                if let Some(cancel) = &state.cancel {
                    cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                state.status = "Cancelling build...".to_string();
                state.log.push(state.status.clone());
            }
        }
        let completed = state.last_build.clone();
        let can_open = completed.is_some();
        let open_button = widgets::button(
            ui,
            "Open Output Folder",
            widgets::ButtonKind::Secondary,
            can_open,
        )
        .on_hover_text(if let Some(completed) = &completed {
            if let Some(iso) = &completed.iso {
                format!("Open the folder containing {}", iso.display())
            } else {
                format!("Open build output folder {}", completed.output.display())
            }
        } else {
            "Available after a build finishes".to_string()
        });
        if open_button.clicked() {
            if let Some(completed) = &completed {
                if let Err(err) = open_build_folder(completed) {
                    state.status = format!("Could not open output folder: {err}");
                    state.log.push(state.status.clone());
                }
            }
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let log_label = format!(
                "Build Log ({}) {}",
                state.log.len(),
                if state.log_open { "-" } else { "+" }
            );
            if widgets::compact_button(ui, &log_label, widgets::ButtonKind::Ghost, true)
                .on_hover_text(if state.log_open {
                    "Collapse the build log"
                } else {
                    "Expand the build log"
                })
                .clicked()
            {
                state.log_open = !state.log_open;
            }
        });
    });

    ui.add_space(4.0);

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if building || state.progress > 0.0 {
            let bar_width = (ui.available_width() * 0.34).clamp(110.0, 240.0);
            ui.add(
                egui::ProgressBar::new(state.progress)
                    .desired_width(bar_width)
                    .fill(theme::TWILIGHT_COBALT)
                    .animate(building),
            );
            ui.label(
                RichText::new(format!(
                    "{:.0}%  {}",
                    state.progress * 100.0,
                    if state.progress_label.is_empty() {
                        &state.status
                    } else {
                        &state.progress_label
                    }
                ))
                .size(11.0)
                .color(theme::TEXT),
            );
        } else if !blockers.is_empty() && state.status.trim() == "Ready" {
            if let Some(first) = blockers.first() {
                let text = format!("Blocked — {first}");
                ui.label(
                    RichText::new(widgets::truncate_chars(&text, 72))
                        .size(11.5)
                        .color(theme::WARNING),
                )
                .on_hover_text(&blocked_hover);
            }
        } else {
            ui.label(RichText::new(&state.status).size(11.5).color(theme::TEXT));
        }
        if !building && !blockers.is_empty() {
            let hover = blocked_hover.clone();
            widgets::badge(
                ui,
                &format!(
                    "{} blocker{}",
                    blockers.len(),
                    if blockers.len() == 1 { "" } else { "s" }
                ),
                widgets::Tone::Danger,
            )
            .on_hover_text(&hover);
            if let Some(first) = blockers.first() {
                ui.label(
                    RichText::new(widgets::truncate_chars(first, 56))
                        .size(10.5)
                        .color(theme::WARNING),
                )
                .on_hover_text(&hover);
            }
        }
        if let Some(quote) = state.easter_egg_visible_quote() {
            let quote_text = format_quote(quote);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(quote_text)
                            .size(10.5)
                            .color(theme::DJ_PON3_CYAN),
                    )
                    .wrap(),
                )
                .on_hover_text(
                    "Click the version pill in the toolbar to cycle a tiny studio quote.",
                );
            });
        }
    });

    if state.log_open {
        ui.add_space(4.0);
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt("build-log")
            .max_height(132.0)
            .auto_shrink([false, true])
            .stick_to_bottom(true)
            .show(ui, |ui| {
                if state.log.is_empty() {
                    widgets::hint(ui, "No build log output yet.");
                } else {
                    for line in &state.log {
                        ui.label(
                            RichText::new(line)
                                .monospace()
                                .size(11.0)
                                .color(theme::MUTED),
                        );
                    }
                }
            });
    }
}

fn open_build_folder(completed: &crate::gui::CompletedBuild) -> std::io::Result<()> {
    if let Some(iso) = &completed.iso {
        #[cfg(target_os = "windows")]
        {
            return std::process::Command::new("explorer")
                .arg(format!("/select,{}", iso.display()))
                .spawn()
                .map(|_| ());
        }
        #[cfg(target_os = "macos")]
        {
            return std::process::Command::new("open")
                .arg("-R")
                .arg(iso)
                .spawn()
                .map(|_| ());
        }
        #[cfg(target_os = "linux")]
        {
            let _ = iso;
            return std::process::Command::new("xdg-open")
                .arg(completed.open_target())
                .spawn()
                .map(|_| ());
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            let _ = iso;
            return Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "opening folders is not supported on this platform",
            ));
        }
    }
    open_folder(&completed.output)
}

fn open_folder(path: &std::path::Path) -> std::io::Result<()> {
    if !path.is_dir() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("folder does not exist: {}", path.display()),
        ));
    }
    #[cfg(target_os = "linux")]
    let command = "xdg-open";
    #[cfg(target_os = "macos")]
    let command = "open";
    #[cfg(target_os = "windows")]
    let command = "explorer";
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    return Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "opening folders is not supported on this platform",
    ));
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        std::process::Command::new(command)
            .arg(path)
            .spawn()
            .map(|_| ())
    }
}

fn format_quote(quote: &str) -> String {
    format!("“{quote}”")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completed_build_open_target_prefers_the_iso_folder() {
        let completed = crate::gui::CompletedBuild {
            output: std::path::PathBuf::from("/builds/Show/Disc_1"),
            iso: Some(std::path::PathBuf::from("/builds/Show/Disc_1.iso")),
        };
        assert_eq!(
            completed.open_target(),
            std::path::PathBuf::from("/builds/Show")
        );
        let bdmv_only = crate::gui::CompletedBuild {
            output: std::path::PathBuf::from("/builds/Show/Disc_1"),
            iso: None,
        };
        assert_eq!(
            bdmv_only.open_target(),
            std::path::PathBuf::from("/builds/Show/Disc_1")
        );
    }

    #[test]
    fn easter_egg_quote_text_preserves_full_quote() {
        for quote in crate::version::EASTER_EGG_QUOTES {
            let text = format_quote(quote);
            assert_eq!(text, format!("“{quote}”"));
            assert!(text.starts_with('“') && text.ends_with('”'));
            assert!(text.contains(quote));
        }
    }
}
