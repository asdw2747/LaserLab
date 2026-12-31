//! LaserLab v0.6.0 "Pinkie Pie" studio workstation UI.
//!
//! Presentation is split into focused modules while the backend modules remain
//! untouched: toolbar, disc/title navigator, live preview monitor, scenes &
//! timeline deck, tabbed inspector, and the bottom action/log dock.

pub mod dock;
pub mod inspector;
pub mod modal;
pub mod preview;
pub mod sidebar;
pub mod theme;
pub mod timeline;
pub mod toolbar;
pub mod widgets;

use crate::gui::GuiState;

/// Render the complete three-pane workstation plus top toolbar, bottom dock
/// and central preview/timeline stage.
pub(crate) fn show(root: &mut eframe::egui::Ui, state: &mut GuiState) {
    toolbar::show_panel(root, state);
    dock::show_panel(root, state);
    sidebar::show_panel(root, state);
    inspector::show_panel(root, state);
    let ctx = root.ctx().clone();
    eframe::egui::CentralPanel::default()
        .frame(theme::center_frame())
        .show(root, |ui| {
            preview::show(ui, state);
            timeline::show(ui, state);
        });
    modal::show(&ctx, state);
}
