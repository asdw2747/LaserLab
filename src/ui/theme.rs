//! LaserLab's cobalt-and-slate studio theme.
//!
//! Colors and spacing live here so the whole workstation UI shares one
//! palette. The accent names are also a small nod to the release-codename
//! roadmap: `TWILIGHT_COBALT` is the primary action color for 0.3.0
//! ("Twilight"), `TRIXIE_COBALT` is its hover/highlight partner on the road to
//! 1.0.0 ("Trixie"), `DJ_PON3_CYAN` is the cool secondary highlight, and
//! `PINKIE_PIE_PINK` / `PINKIE_PIE_MAGENTA` are the party pink accents for
//! 0.6.0 ("Pinkie Pie"), and `APPLEJACK_AMBER` / `APPLEJACK_GOLD` are the warm
//! apple-orchard accents for 0.7.0–0.7.1 ("Applejack") version pill and timeline badge.

use eframe::egui::{
    self, Color32, CornerRadius, FontFamily, FontId, Margin, Stroke, TextStyle, vec2,
};

/// Primary cobalt used for primary actions, active tabs and selected items.
pub const TWILIGHT_COBALT: Color32 = Color32::from_rgb(0x25, 0x63, 0xEB);
/// Brighter cobalt used for hover and highlight states.
pub const TRIXIE_COBALT: Color32 = Color32::from_rgb(0x3B, 0x82, 0xF6);
/// Cool cyan highlight for subtle accents, pills and the version badge.
pub const DJ_PON3_CYAN: Color32 = Color32::from_rgb(0x22, 0xD3, 0xEE);
/// Party magenta-pink accent for the 0.6.0 "Pinkie Pie" version pill and timeline.
pub const PINKIE_PIE_PINK: Color32 = Color32::from_rgb(0xF4, 0x72, 0xB6);
/// Deeper pink highlight for Pinkie Pie borders, hover states and the timeline badge.
pub const PINKIE_PIE_MAGENTA: Color32 = Color32::from_rgb(0xEC, 0x48, 0x99);
/// Warm apple-orchard amber for the 0.7.0 "Applejack" version pill and timeline.
pub const APPLEJACK_AMBER: Color32 = Color32::from_rgb(0xF5, 0x9E, 0x0B);
/// Golden highlight for Applejack borders, hover states and the timeline badge.
pub const APPLEJACK_GOLD: Color32 = Color32::from_rgb(0xFB, 0xBF, 0x24);

/// Application canvas behind the center stage.
pub const CANVAS: Color32 = Color32::from_rgb(0x10, 0x13, 0x1A);
/// Elevated panels, cards and the workstation chrome.
pub const PANEL: Color32 = Color32::from_rgb(0x17, 0x1C, 0x26);
/// Alias used for card surfaces sitting on the canvas/panels.
pub const CARD: Color32 = PANEL;
/// Resting fill for interactive widgets such as buttons and inputs.
pub const WIDGET: Color32 = Color32::from_rgb(0x1E, 0x25, 0x33);
/// Hover fill for interactive widgets.
pub const WIDGET_HOVER: Color32 = Color32::from_rgb(0x27, 0x30, 0x42);
/// Pressed/active cobalt fill for selected controls.
pub const WIDGET_ACTIVE: Color32 = Color32::from_rgb(0x1D, 0x4E, 0xD8);
/// Selected row/tab background.
pub const SELECTION_BG: Color32 = Color32::from_rgb(0x1B, 0x35, 0x6B);
/// Subtle 1px hairline divider/stroke.
pub const HAIRLINE: Color32 = Color32::from_rgb(0x2A, 0x33, 0x44);
/// Primary text color.
pub const TEXT: Color32 = Color32::from_rgb(0xF1, 0xF5, 0xF9);
/// Muted hint/secondary text color.
pub const MUTED: Color32 = Color32::from_rgb(0x94, 0xA3, 0xB8);
/// Success tone for ready badges and positive status.
pub const SUCCESS: Color32 = Color32::from_rgb(0x34, 0xD3, 0x99);
/// Warning tone for capacity/low-bitrate messages.
pub const WARNING: Color32 = Color32::from_rgb(0xFB, 0xBF, 0x24);
/// Danger tone for blockers and validation errors.
pub const DANGER: Color32 = Color32::from_rgb(0xF8, 0x71, 0x71);
/// Deep bezel fill surrounding the live preview.
pub const MONITOR: Color32 = Color32::from_rgb(0x08, 0x0B, 0x11);
/// Slightly lighter inset surface for timeline/track cards.
pub const INSET: Color32 = Color32::from_rgb(0x13, 0x18, 0x22);

/// Consistent corner radius for cards, buttons and inputs.
pub const RADIUS: u8 = 6;
/// Standard card inner padding.
pub const CARD_PADDING: i8 = 12;
/// Standard panel inner padding.
pub const PANEL_PADDING: i8 = 10;

pub fn corner() -> CornerRadius {
    CornerRadius::same(RADIUS)
}

pub fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, HAIRLINE))
        .corner_radius(corner())
        .inner_margin(Margin::same(CARD_PADDING))
}

pub fn inset_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(INSET)
        .stroke(Stroke::new(1.0, HAIRLINE))
        .corner_radius(corner())
        .inner_margin(Margin::same(8))
}

pub fn panel_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(PANEL)
        .inner_margin(Margin::same(PANEL_PADDING))
}

pub fn toolbar_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(PANEL)
        .inner_margin(Margin::symmetric(12, 7))
}

pub fn dock_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(PANEL)
        .inner_margin(Margin::symmetric(12, 8))
}

pub fn center_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(CANVAS)
        .inner_margin(Margin::same(10))
}

/// Install the LaserLab cobalt-and-slate visuals and spacing globally.
pub fn install(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    let mut style = (*ctx.global_style()).clone();

    let mut visuals = egui::Visuals::dark();
    visuals.dark_mode = true;
    visuals.override_text_color = Some(TEXT);
    visuals.weak_text_color = Some(MUTED);
    visuals.weak_text_alpha = 1.0;
    visuals.panel_fill = PANEL;
    visuals.window_fill = PANEL;
    visuals.window_stroke = Stroke::new(1.0, HAIRLINE);
    visuals.window_corner_radius = corner();
    visuals.menu_corner_radius = corner();
    visuals.extreme_bg_color = CANVAS;
    visuals.faint_bg_color = PANEL;
    visuals.hyperlink_color = TRIXIE_COBALT;
    visuals.warn_fg_color = WARNING;
    visuals.error_fg_color = DANGER;
    visuals.selection.bg_fill = TWILIGHT_COBALT;
    visuals.selection.stroke = Stroke::new(1.0, TEXT);

    let widget = |bg_fill: Color32, weak_bg_fill: Color32, stroke: Stroke, fg: Color32| {
        egui::style::WidgetVisuals {
            bg_fill,
            weak_bg_fill,
            bg_stroke: stroke,
            corner_radius: corner(),
            fg_stroke: Stroke::new(1.0, fg),
            expansion: 0.0,
        }
    };
    visuals.widgets.noninteractive = widget(PANEL, PANEL, Stroke::new(1.0, HAIRLINE), TEXT);
    visuals.widgets.inactive = widget(WIDGET, WIDGET, Stroke::new(1.0, HAIRLINE), TEXT);
    visuals.widgets.hovered = widget(
        WIDGET_HOVER,
        WIDGET_HOVER,
        Stroke::new(1.0, TRIXIE_COBALT),
        TEXT,
    );
    visuals.widgets.active = widget(
        TWILIGHT_COBALT,
        TWILIGHT_COBALT,
        Stroke::new(1.0, TRIXIE_COBALT),
        Color32::WHITE,
    );
    visuals.widgets.open = widget(
        WIDGET_HOVER,
        WIDGET_HOVER,
        Stroke::new(1.0, TWILIGHT_COBALT),
        TEXT,
    );
    style.visuals = visuals;

    style.spacing.item_spacing = vec2(8.0, 6.0);
    style.spacing.button_padding = vec2(10.0, 5.0);
    style.spacing.window_margin = Margin::same(PANEL_PADDING);
    style.spacing.menu_margin = Margin::same(6);
    style.spacing.interact_size = vec2(36.0, 26.0);
    style.spacing.combo_width = 130.0;
    style.spacing.indent = 14.0;

    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(18.0, FontFamily::Proportional),
    );
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(13.0, FontFamily::Proportional));
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(13.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(11.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(11.5, FontFamily::Monospace),
    );

    ctx.set_global_style(style);
}

/// Blend `fg` over `bg` at `alpha` (0..=1), returning an opaque color.
pub fn blend(bg: Color32, fg: Color32, alpha: f32) -> Color32 {
    let alpha = alpha.clamp(0.0, 1.0);
    let mix = |a: u8, b: u8| -> u8 { (a as f32 * (1.0 - alpha) + b as f32 * alpha).round() as u8 };
    Color32::from_rgb(
        mix(bg.r(), fg.r()),
        mix(bg.g(), fg.g()),
        mix(bg.b(), fg.b()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_matches_the_studio_spec() {
        assert_eq!(TWILIGHT_COBALT, Color32::from_rgb(0x25, 0x63, 0xEB));
        assert_eq!(TRIXIE_COBALT, Color32::from_rgb(0x3B, 0x82, 0xF6));
        assert_eq!(DJ_PON3_CYAN, Color32::from_rgb(0x22, 0xD3, 0xEE));
        assert_eq!(PINKIE_PIE_PINK, Color32::from_rgb(0xF4, 0x72, 0xB6));
        assert_eq!(PINKIE_PIE_MAGENTA, Color32::from_rgb(0xEC, 0x48, 0x99));
        assert_eq!(APPLEJACK_AMBER, Color32::from_rgb(0xF5, 0x9E, 0x0B));
        assert_eq!(APPLEJACK_GOLD, Color32::from_rgb(0xFB, 0xBF, 0x24));
        assert_eq!(CANVAS, Color32::from_rgb(0x10, 0x13, 0x1A));
        assert_eq!(PANEL, Color32::from_rgb(0x17, 0x1C, 0x26));
        assert_eq!(WIDGET, Color32::from_rgb(0x1E, 0x25, 0x33));
        assert_eq!(WIDGET_HOVER, Color32::from_rgb(0x27, 0x30, 0x42));
        assert_eq!(HAIRLINE, Color32::from_rgb(0x2A, 0x33, 0x44));
        assert_eq!(TEXT, Color32::from_rgb(0xF1, 0xF5, 0xF9));
        assert_eq!(MUTED, Color32::from_rgb(0x94, 0xA3, 0xB8));
    }

    #[test]
    fn blend_interpolates_between_colors() {
        assert_eq!(blend(PANEL, TWILIGHT_COBALT, 0.0), PANEL);
        assert_eq!(blend(PANEL, TWILIGHT_COBALT, 1.0), TWILIGHT_COBALT);
    }
}
