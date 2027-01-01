//! Shared studio widgets: cards, buttons, segmented controls, pills/badges,
//! capacity bars, and small typed field helpers.

use eframe::egui::{self, Color32, CornerRadius, Margin, Response, RichText, Stroke, Vec2, vec2};

use crate::audio::{AudioAction, ResolvedAudioPlan};
use crate::bitrate::{BitrateStatus, SmartBitrateEstimate};
use crate::hdmv::{
    CODING_AC3, CODING_DTS, CODING_DTSHD, CODING_DTSHD_MA, CODING_EAC3, CODING_LPCM, CODING_TRUEHD,
};
use crate::project::{
    AudioCodec, AudioMode, AudioTrackConfig, Eac3CompatMode, SubtitleTrackConfig,
};
use crate::ui::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Accent,
    Cyan,
    Success,
    Warning,
    Danger,
    Violet,
    Pinkie,
    Applejack,
}

impl Tone {
    /// (foreground/text, background, border)
    pub fn colors(self) -> (Color32, Color32, Color32) {
        match self {
            Tone::Neutral => (theme::MUTED, theme::WIDGET, theme::HAIRLINE),
            Tone::Accent => (
                Color32::from_rgb(0xBF, 0xDB, 0xFE),
                Color32::from_rgb(0x1D, 0x30, 0x5C),
                theme::TWILIGHT_COBALT,
            ),
            Tone::Cyan => (
                theme::DJ_PON3_CYAN,
                Color32::from_rgb(0x0C, 0x34, 0x40),
                Color32::from_rgb(0x0E, 0x74, 0x90),
            ),
            Tone::Success => (
                Color32::from_rgb(0x6E, 0xE7, 0xB7),
                Color32::from_rgb(0x10, 0x37, 0x2C),
                Color32::from_rgb(0x14, 0x53, 0x42),
            ),
            Tone::Warning => (
                Color32::from_rgb(0xFD, 0xE0, 0x8A),
                Color32::from_rgb(0x40, 0x2E, 0x0C),
                Color32::from_rgb(0x78, 0x53, 0x14),
            ),
            Tone::Danger => (
                Color32::from_rgb(0xFC, 0xA5, 0xA5),
                Color32::from_rgb(0x42, 0x1A, 0x1F),
                Color32::from_rgb(0x7F, 0x1D, 0x1D),
            ),
            Tone::Violet => (
                Color32::from_rgb(0xD8, 0xB4, 0xFE),
                Color32::from_rgb(0x30, 0x20, 0x48),
                Color32::from_rgb(0x6D, 0x28, 0xD9),
            ),
            Tone::Pinkie => (
                theme::PINKIE_PIE_PINK,
                Color32::from_rgb(0x4A, 0x14, 0x30),
                theme::PINKIE_PIE_MAGENTA,
            ),
            Tone::Applejack => (
                theme::APPLEJACK_GOLD,
                Color32::from_rgb(0x3D, 0x2A, 0x0A),
                theme::APPLEJACK_AMBER,
            ),
        }
    }

    pub fn fg(self) -> Color32 {
        self.colors().0
    }

    /// Accent used for hover highlights on pills of this tone.
    pub fn hover_accent(self) -> Color32 {
        match self {
            Tone::Pinkie => theme::PINKIE_PIE_PINK,
            Tone::Applejack => theme::APPLEJACK_GOLD,
            _ => theme::DJ_PON3_CYAN,
        }
    }
}

/// A subtle card/section frame using the shared palette.
pub fn card<R>(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    theme::card_frame().show(ui, add_contents).inner
}

/// A titled card with an uppercase muted micro-heading.
pub fn section<R>(
    ui: &mut egui::Ui,
    title: &str,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    card(ui, |ui| {
        ui.label(
            RichText::new(title.to_ascii_uppercase())
                .size(10.5)
                .strong()
                .color(theme::MUTED),
        );
        ui.add_space(5.0);
        add_contents(ui)
    })
}

pub fn field_label(ui: &mut egui::Ui, label: &str) {
    ui.label(RichText::new(label).size(11.0).color(theme::MUTED));
}

/// Small section label used inside inspector cards.
pub fn group_label(ui: &mut egui::Ui, label: &str) {
    ui.add_space(2.0);
    ui.label(RichText::new(label).size(11.0).strong().color(theme::MUTED));
}

pub fn muted(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.label(RichText::new(text.into()).size(11.0).color(theme::MUTED));
}

pub fn hint(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.label(RichText::new(text.into()).size(10.5).color(theme::MUTED));
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

fn set_widget_visual(
    visual: &mut egui::style::WidgetVisuals,
    fill: Color32,
    stroke: Stroke,
    fg: Color32,
) {
    visual.bg_fill = fill;
    visual.weak_bg_fill = fill;
    visual.bg_stroke = stroke;
    visual.fg_stroke = Stroke::new(1.0, fg);
    visual.corner_radius = theme::corner();
    visual.expansion = 0.0;
}

fn button_impl(
    ui: &mut egui::Ui,
    label: &str,
    kind: ButtonKind,
    enabled: bool,
    min_size: Vec2,
    font_size: f32,
    padding: Vec2,
) -> Response {
    let text_color = if !enabled {
        theme::MUTED
    } else {
        match kind {
            ButtonKind::Primary => Color32::WHITE,
            ButtonKind::Secondary | ButtonKind::Ghost => theme::TEXT,
            ButtonKind::Danger => Color32::from_rgb(0xFE, 0xCA, 0xCA),
        }
    };
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = padding;
        let style = ui.style_mut();
        let w = &mut style.visuals.widgets;
        if !enabled {
            let disabled = egui::style::WidgetVisuals {
                bg_fill: theme::WIDGET,
                weak_bg_fill: theme::WIDGET,
                bg_stroke: Stroke::new(1.0, theme::HAIRLINE),
                corner_radius: theme::corner(),
                fg_stroke: Stroke::new(1.0, theme::MUTED),
                expansion: 0.0,
            };
            w.noninteractive = disabled;
            w.inactive = disabled;
            w.hovered = disabled;
            w.active = disabled;
            w.open = disabled;
        } else {
            match kind {
                ButtonKind::Primary => {
                    set_widget_visual(
                        &mut w.inactive,
                        theme::TWILIGHT_COBALT,
                        Stroke::new(1.0, theme::TWILIGHT_COBALT),
                        Color32::WHITE,
                    );
                    set_widget_visual(
                        &mut w.hovered,
                        theme::TRIXIE_COBALT,
                        Stroke::new(1.0, theme::DJ_PON3_CYAN),
                        Color32::WHITE,
                    );
                    set_widget_visual(
                        &mut w.active,
                        theme::WIDGET_ACTIVE,
                        Stroke::new(1.0, theme::TWILIGHT_COBALT),
                        Color32::WHITE,
                    );
                    set_widget_visual(
                        &mut w.open,
                        theme::TRIXIE_COBALT,
                        Stroke::new(1.0, theme::TRIXIE_COBALT),
                        Color32::WHITE,
                    );
                }
                ButtonKind::Secondary => {
                    set_widget_visual(
                        &mut w.inactive,
                        theme::WIDGET,
                        Stroke::new(1.0, theme::HAIRLINE),
                        theme::TEXT,
                    );
                    set_widget_visual(
                        &mut w.hovered,
                        theme::WIDGET_HOVER,
                        Stroke::new(1.0, theme::TRIXIE_COBALT),
                        theme::TEXT,
                    );
                    set_widget_visual(
                        &mut w.active,
                        theme::WIDGET_ACTIVE,
                        Stroke::new(1.0, theme::TWILIGHT_COBALT),
                        Color32::WHITE,
                    );
                    set_widget_visual(
                        &mut w.open,
                        theme::WIDGET_HOVER,
                        Stroke::new(1.0, theme::TWILIGHT_COBALT),
                        theme::TEXT,
                    );
                }
                ButtonKind::Ghost => {
                    let transparent = Color32::from_rgba_unmultiplied(0, 0, 0, 0);
                    set_widget_visual(&mut w.inactive, transparent, Stroke::NONE, theme::MUTED);
                    set_widget_visual(
                        &mut w.hovered,
                        theme::WIDGET_HOVER,
                        Stroke::new(1.0, theme::HAIRLINE),
                        theme::TEXT,
                    );
                    set_widget_visual(
                        &mut w.active,
                        theme::WIDGET_ACTIVE,
                        Stroke::new(1.0, theme::TWILIGHT_COBALT),
                        Color32::WHITE,
                    );
                    set_widget_visual(
                        &mut w.open,
                        theme::WIDGET_HOVER,
                        Stroke::new(1.0, theme::HAIRLINE),
                        theme::TEXT,
                    );
                }
                ButtonKind::Danger => {
                    set_widget_visual(
                        &mut w.inactive,
                        Color32::from_rgb(0x3A, 0x1D, 0x22),
                        Stroke::new(1.0, theme::DANGER),
                        Color32::from_rgb(0xFE, 0xCA, 0xCA),
                    );
                    set_widget_visual(
                        &mut w.hovered,
                        Color32::from_rgb(0x55, 0x22, 0x2A),
                        Stroke::new(1.0, theme::DANGER),
                        Color32::WHITE,
                    );
                    set_widget_visual(
                        &mut w.active,
                        Color32::from_rgb(0x7F, 0x1D, 0x1D),
                        Stroke::new(1.0, theme::DANGER),
                        Color32::WHITE,
                    );
                    set_widget_visual(
                        &mut w.open,
                        Color32::from_rgb(0x55, 0x22, 0x2A),
                        Stroke::new(1.0, theme::DANGER),
                        Color32::WHITE,
                    );
                }
            }
        }
        ui.add_enabled(
            enabled,
            egui::Button::new(RichText::new(label).size(font_size).color(text_color))
                .min_size(min_size),
        )
    })
    .inner
}

pub fn button(ui: &mut egui::Ui, label: &str, kind: ButtonKind, enabled: bool) -> Response {
    button_impl(
        ui,
        label,
        kind,
        enabled,
        vec2(0.0, 28.0),
        13.0,
        vec2(10.0, 5.0),
    )
}

pub fn compact_button(ui: &mut egui::Ui, label: &str, kind: ButtonKind, enabled: bool) -> Response {
    button_impl(
        ui,
        label,
        kind,
        enabled,
        vec2(0.0, 23.0),
        11.5,
        vec2(7.0, 3.0),
    )
}

/// Dense toolbar button for the Scenes & Timeline header row.
pub fn compact_toolbar_button(
    ui: &mut egui::Ui,
    label: &str,
    kind: ButtonKind,
    enabled: bool,
) -> Response {
    button_impl(
        ui,
        label,
        kind,
        enabled,
        vec2(0.0, 22.0),
        11.0,
        vec2(5.0, 2.0),
    )
}

pub fn mini_button(ui: &mut egui::Ui, label: &str, kind: ButtonKind, enabled: bool) -> Response {
    button_impl(
        ui,
        label,
        kind,
        enabled,
        vec2(22.0, 20.0),
        10.5,
        vec2(4.0, 2.0),
    )
}

pub fn button_full(ui: &mut egui::Ui, label: &str, kind: ButtonKind, enabled: bool) -> Response {
    let width = ui.available_width();
    button_fixed(ui, label, kind, enabled, width)
}

pub fn button_fixed(
    ui: &mut egui::Ui,
    label: &str,
    kind: ButtonKind,
    enabled: bool,
    width: f32,
) -> Response {
    button_impl(
        ui,
        label,
        kind,
        enabled,
        vec2(width, 28.0),
        12.5,
        vec2(8.0, 5.0),
    )
}

/// Tab-style toggle button used for inspector and preview navigation.
pub fn tab_button(
    ui: &mut egui::Ui,
    label: &str,
    selected: bool,
    enabled: bool,
    min_size: Vec2,
) -> Response {
    let text_color = if selected {
        Color32::WHITE
    } else {
        theme::TEXT
    };
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = vec2(7.0, 5.0);
        let w = &mut ui.style_mut().visuals.widgets;
        if !enabled {
            set_widget_visual(
                &mut w.inactive,
                theme::WIDGET,
                Stroke::new(1.0, theme::HAIRLINE),
                theme::MUTED,
            );
            w.hovered = w.inactive;
            w.active = w.inactive;
            w.open = w.inactive;
        } else if selected {
            set_widget_visual(
                &mut w.inactive,
                theme::TWILIGHT_COBALT,
                Stroke::new(1.0, theme::TRIXIE_COBALT),
                Color32::WHITE,
            );
            set_widget_visual(
                &mut w.hovered,
                theme::TRIXIE_COBALT,
                Stroke::new(1.0, theme::DJ_PON3_CYAN),
                Color32::WHITE,
            );
            set_widget_visual(
                &mut w.active,
                theme::WIDGET_ACTIVE,
                Stroke::new(1.0, theme::TWILIGHT_COBALT),
                Color32::WHITE,
            );
            w.open = w.hovered;
        } else {
            set_widget_visual(
                &mut w.inactive,
                theme::WIDGET,
                Stroke::new(1.0, theme::HAIRLINE),
                theme::TEXT,
            );
            set_widget_visual(
                &mut w.hovered,
                theme::WIDGET_HOVER,
                Stroke::new(1.0, theme::TRIXIE_COBALT),
                theme::TEXT,
            );
            set_widget_visual(
                &mut w.active,
                theme::WIDGET_ACTIVE,
                Stroke::new(1.0, theme::TWILIGHT_COBALT),
                Color32::WHITE,
            );
            w.open = w.hovered;
        }
        ui.add_enabled(
            enabled,
            egui::Button::new(RichText::new(label).size(12.0).color(if enabled {
                text_color
            } else {
                theme::MUTED
            }))
            .min_size(min_size),
        )
    })
    .inner
}

/// Segmented control inside a subtle well. Returns the newly clicked value.
pub fn segmented<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    options: &[(T, &str)],
    selected: T,
) -> Option<T> {
    let mut clicked = None;
    egui::Frame::new()
        .fill(theme::WIDGET)
        .stroke(Stroke::new(1.0, theme::HAIRLINE))
        .corner_radius(theme::corner())
        .inner_margin(Margin::same(2))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
            ui.horizontal(|ui| {
                for (value, label) in options {
                    let min_width = ui.fonts_mut(|f| {
                        f.layout_no_wrap(
                            (*label).to_string(),
                            egui::FontId::proportional(12.0),
                            theme::TEXT,
                        )
                        .size()
                        .x
                    }) + 16.0;
                    if tab_button(ui, label, *value == selected, true, vec2(min_width, 24.0))
                        .clicked()
                    {
                        clicked = Some(*value);
                    }
                }
            });
        });
    clicked
}

/// Small non-interactive status badge / pill.
///
/// The `→` glyph is painted as a tiny vector arrow because egui's default UI
/// font does not include it, keeping labels such as `SRT → PGS` crisp.
pub fn badge(ui: &mut egui::Ui, text: &str, tone: Tone) -> Response {
    let (fg, bg, stroke) = tone.colors();
    let font = egui::FontId::proportional(10.0);
    let pad = 6.0;
    let height = 18.0;
    let arrow = "→";
    if let Some((left, right)) = text.split_once(arrow) {
        let left = left.trim_end();
        let right = right.trim_start();
        let left_galley = ui
            .painter()
            .layout_no_wrap(left.to_string(), font.clone(), fg);
        let right_galley = ui.painter().layout_no_wrap(right.to_string(), font, fg);
        let arrow_w = 11.0;
        let gap = 3.5;
        let size = vec2(
            pad * 2.0 + left_galley.size().x + arrow_w + gap * 2.0 + right_galley.size().x,
            height,
        );
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
        if ui.is_rect_visible(rect) {
            let painter = ui.painter();
            painter.rect(
                rect,
                CornerRadius::same(9),
                bg,
                Stroke::new(1.0, stroke),
                egui::StrokeKind::Inside,
            );
            let y = rect.center().y;
            let x0 = rect.left() + pad;
            painter.galley(
                egui::pos2(x0, y - left_galley.size().y * 0.5),
                left_galley.clone(),
                fg,
            );
            let arrow_start = x0 + left_galley.size().x + gap;
            let arrow_end = arrow_start + arrow_w;
            let stroke = Stroke::new(1.25, fg);
            painter.line_segment(
                [egui::pos2(arrow_start, y), egui::pos2(arrow_end, y)],
                stroke,
            );
            painter.line_segment(
                [
                    egui::pos2(arrow_end - 3.5, y - 3.0),
                    egui::pos2(arrow_end, y),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    egui::pos2(arrow_end - 3.5, y + 3.0),
                    egui::pos2(arrow_end, y),
                ],
                stroke,
            );
            painter.galley(
                egui::pos2(arrow_end + gap, y - right_galley.size().y * 0.5),
                right_galley,
                fg,
            );
        }
        return response;
    }
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, fg);
    let size = vec2(galley.size().x + pad * 2.0, height);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same(9),
            bg,
            Stroke::new(1.0, stroke),
            egui::StrokeKind::Inside,
        );
        let pos = egui::pos2(rect.left() + pad, rect.center().y - galley.size().y * 0.5);
        painter.galley(pos, galley, fg);
    }
    response
}

/// Clickable pill used for the version badge.
pub fn pill_button(ui: &mut egui::Ui, text: &str, tone: Tone) -> Response {
    let (fg, bg, stroke) = tone.colors();
    let font = egui::FontId::proportional(11.0);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, fg);
    let pad = 8.0;
    let height = 22.0;
    let size = vec2(galley.size().x + pad * 2.0, height);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let hovered = response.hovered();
    let hover_accent = tone.hover_accent();
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let fill = if hovered {
            theme::blend(bg, hover_accent, 0.16)
        } else {
            bg
        };
        let border = if hovered { hover_accent } else { stroke };
        painter.rect(
            rect,
            CornerRadius::same(11),
            fill,
            Stroke::new(1.0, border),
            egui::StrokeKind::Inside,
        );
        let pos = egui::pos2(rect.left() + pad, rect.center().y - galley.size().y * 0.5);
        painter.galley(pos, galley, fg);
    }
    if hovered {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Build readiness pill: `Ready`, `Blocked · N`, or `Building…`.
pub fn readiness_pill(ui: &mut egui::Ui, building: bool, blockers: &[String]) -> Response {
    let (text, tone) = if building {
        ("Building…".to_string(), Tone::Accent)
    } else if blockers.is_empty() {
        ("Ready".to_string(), Tone::Success)
    } else {
        (format!("Blocked · {}", blockers.len()), Tone::Danger)
    };
    let response = badge(ui, &text, tone);
    let tooltip = if building {
        "A build is in progress.".to_string()
    } else if blockers.is_empty() {
        "All project checks passed — ready to build.".to_string()
    } else {
        let mut lines = vec!["Build blocked:".to_string()];
        lines.extend(blockers.iter().map(|b| format!("• {b}")));
        lines.join("\n")
    };
    response.on_hover_text(tooltip)
}

pub fn capacity_bar(ui: &mut egui::Ui, fraction: Option<f32>, tone: Tone) -> Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 6.0), egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::same(3), theme::WIDGET);
        if let Some(fraction) = fraction {
            let fraction = fraction.clamp(0.0, 1.0);
            if fraction > 0.0 {
                let fill = egui::Rect::from_min_size(
                    rect.min,
                    vec2((rect.width() * fraction).max(3.0), rect.height()),
                );
                painter.rect_filled(fill, CornerRadius::same(3), tone.fg());
            }
        }
    }
    response
}

/// Ratio of estimated ISO bytes to usable disc capacity, clamped for display.
pub fn capacity_fraction(estimate: &SmartBitrateEstimate) -> Option<f32> {
    estimate
        .usable_bytes
        .filter(|usable| *usable > 0)
        .map(|usable| (estimate.estimated_iso_bytes as f64 / usable as f64) as f32)
}

pub fn capacity_tone(estimate: &SmartBitrateEstimate, smart_active: bool) -> Tone {
    let fraction = capacity_fraction(estimate).unwrap_or(0.0);
    if estimate.status == BitrateStatus::Overflow {
        Tone::Danger
    } else if !estimate.fits
        || !estimate.mux_fits
        || (smart_active && estimate.status == BitrateStatus::LowBitrate)
        || fraction >= 0.94
    {
        Tone::Warning
    } else {
        Tone::Accent
    }
}

pub fn bitrate_status(estimate: &SmartBitrateEstimate, smart_active: bool) -> (&'static str, Tone) {
    if smart_active {
        match estimate.status {
            BitrateStatus::Ok => ("Calculated", Tone::Accent),
            BitrateStatus::Capped => ("Capped", Tone::Warning),
            BitrateStatus::LowBitrate => ("Low bitrate", Tone::Warning),
            BitrateStatus::Overflow => ("Overflow", Tone::Danger),
            BitrateStatus::Custom => ("Manual", Tone::Neutral),
        }
    } else if estimate.usable_bytes.is_some() {
        ("Manual", Tone::Neutral)
    } else {
        ("No capacity limit", Tone::Neutral)
    }
}

pub fn format_iso_size(estimate: &SmartBitrateEstimate) -> String {
    match estimate.usable_bytes {
        Some(usable) => format!(
            "~{:.2} GB / {:.1} GiB",
            estimate.estimated_iso_bytes as f64 / 1_000_000_000.0,
            usable as f64 / crate::bitrate::GIB as f64
        ),
        None => format!(
            "~{:.2} GB",
            estimate.estimated_iso_bytes as f64 / 1_000_000_000.0
        ),
    }
}

/// Full Smart Bitrate / manual bitrate details used by the Encode & Output tab.
pub fn bitrate_details(
    ui: &mut egui::Ui,
    estimate: Option<&SmartBitrateEstimate>,
    error: Option<&str>,
    smart_active: bool,
) {
    if let Some(estimate) = estimate {
        let status = bitrate_status(estimate, smart_active);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!(
                    "{:.1} Mbps",
                    estimate.video_bitrate as f64 / 1_000_000.0
                ))
                .size(18.0)
                .strong()
                .color(theme::TEXT),
            );
            badge(ui, status.0, status.1);
        });
        ui.label(
            RichText::new(format!("Estimated ISO {}", format_iso_size(estimate)))
                .size(11.5)
                .color(theme::MUTED),
        );
        capacity_bar(
            ui,
            capacity_fraction(estimate),
            capacity_tone(estimate, smart_active),
        );
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!(
                    "{} title(s) · {:.1} min · peak audio {:.2} Mbps",
                    estimate.audio_track_count,
                    estimate.total_duration / 60.0,
                    estimate.peak_audio_bps as f64 / 1_000_000.0
                ))
                .size(10.5)
                .color(theme::MUTED),
            );
        });
        for warning in &estimate.warnings {
            let color = if estimate.status == BitrateStatus::Overflow {
                theme::DANGER
            } else {
                theme::WARNING
            };
            ui.label(
                RichText::new(format!("• {warning}"))
                    .size(11.0)
                    .color(color),
            );
        }
    } else if let Some(err) = error {
        ui.label(
            RichText::new(format!("Bitrate estimate unavailable: {err}"))
                .size(11.5)
                .color(theme::WARNING),
        );
    } else {
        hint(ui, "Select source media to calculate a bitrate estimate.");
    }
}

pub fn path_row(
    ui: &mut egui::Ui,
    path: &mut std::path::PathBuf,
    button_label: &str,
    kind: PickerKind,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        let button_w = 78.0;
        let field_w = (ui.available_width() - button_w - 6.0).max(70.0);
        let mut text = path.to_string_lossy().to_string();
        if ui
            .add(
                egui::TextEdit::singleline(&mut text)
                    .desired_width(field_w)
                    .text_color(theme::TEXT)
                    .font(egui::TextStyle::Body),
            )
            .on_hover_text(if text.is_empty() {
                "No file selected".to_string()
            } else {
                text.clone()
            })
            .changed()
        {
            *path = std::path::PathBuf::from(text);
            changed = true;
        }
        if button_impl(
            ui,
            button_label,
            ButtonKind::Secondary,
            true,
            vec2(button_w, 26.0),
            11.5,
            vec2(6.0, 3.0),
        )
        .clicked()
        {
            if let Some(picked) = pick_path(kind) {
                *path = picked;
                changed = true;
            }
        }
    });
    changed
}

pub fn labeled_path_row(
    ui: &mut egui::Ui,
    label: &str,
    path: &mut std::path::PathBuf,
    button_label: &str,
    kind: PickerKind,
) -> bool {
    field_label(ui, label);
    path_row(ui, path, button_label, kind)
}

pub fn labeled_optional_path_row(
    ui: &mut egui::Ui,
    label: &str,
    path: &mut Option<std::path::PathBuf>,
    button_label: &str,
    kind: PickerKind,
) -> bool {
    field_label(ui, label);
    let mut working = path.clone().unwrap_or_default();
    let changed = path_row(ui, &mut working, button_label, kind);
    if changed {
        *path = if working.as_os_str().is_empty() {
            None
        } else {
            Some(working)
        };
    }
    changed
}

pub fn text_edit_full(ui: &mut egui::Ui, value: &mut String) -> Response {
    let width = ui.available_width();
    ui.add(
        egui::TextEdit::singleline(value)
            .desired_width(width)
            .text_color(theme::TEXT),
    )
}

pub fn multiline_edit(ui: &mut egui::Ui, value: &mut String, rows: usize) -> Response {
    let width = ui.available_width();
    ui.add(
        egui::TextEdit::multiline(value)
            .desired_width(width)
            .desired_rows(rows)
            .text_color(theme::TEXT),
    )
}

/// Optional color override row with checkbox, swatch and hex readout.
pub fn optional_color_row(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut Option<[u8; 3]>,
    default: [u8; 3],
) -> bool {
    let mut changed = false;
    let mut enabled = value.is_some();
    let mut rgb = value.unwrap_or(default);
    ui.horizontal(|ui| {
        if ui
            .checkbox(
                &mut enabled,
                RichText::new(label).size(12.0).color(theme::TEXT),
            )
            .changed()
        {
            *value = enabled.then_some(rgb);
            changed = true;
        }
        ui.add_enabled_ui(enabled, |ui| {
            if ui.color_edit_button_srgb(&mut rgb).changed() {
                *value = Some(rgb);
                changed = true;
            }
            if enabled {
                ui.label(
                    RichText::new(format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]))
                        .size(10.5)
                        .color(theme::MUTED),
                );
            }
        });
    });
    changed
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerKind {
    Video,
    Background,
    Music,
}

fn pick_path(kind: PickerKind) -> Option<std::path::PathBuf> {
    match kind {
        PickerKind::Video => rfd::FileDialog::new()
            .add_filter(
                "Video",
                &["mp4", "mkv", "mov", "m4v", "ts", "m2ts", "avi", "webm"],
            )
            .pick_file(),
        PickerKind::Background => rfd::FileDialog::new()
            .add_filter("Images", &["png", "jpg", "jpeg"])
            .pick_file(),
        PickerKind::Music => rfd::FileDialog::new()
            .add_filter("Audio", &["ac3", "mp3", "wav", "flac", "aac", "m4a", "ogg"])
            .pick_file(),
    }
}

pub fn coding_label(coding: u8) -> &'static str {
    match coding {
        CODING_AC3 => "AC-3",
        CODING_EAC3 => "E-AC-3",
        CODING_DTS => "DTS",
        CODING_DTSHD => "DTS-HD HR",
        CODING_DTSHD_MA => "DTS-HD MA",
        CODING_TRUEHD => "TrueHD",
        CODING_LPCM => "LPCM",
        _ => "Audio",
    }
}

pub fn channel_layout(channels: u32) -> &'static str {
    match channels {
        1 => "1.0",
        2 => "2.0",
        4 => "4.0",
        5 => "5.0",
        6 => "5.1",
        7 => "6.1",
        8 => "7.1",
        _ => "",
    }
}

/// Canonical audio badge such as `COPY · DTS-HD MA`, `COPY · AC-3 5.1`,
/// `ENCODE · AC-3`, or the expanded dual-fallback label, derived from the
/// resolved audio plan when available.
pub fn audio_badge(
    track: &AudioTrackConfig,
    resolved: Option<&ResolvedAudioPlan>,
) -> (String, Tone) {
    if let Some(plan) = resolved {
        if plan.streams.len() > 1 {
            let action = match track.mode {
                AudioMode::Auto => "AUTO",
                AudioMode::Copy => "COPY",
                AudioMode::Encode => "ENCODE",
            };
            let labels: Vec<String> = plan
                .streams
                .iter()
                .map(|stream| stream.stream_label())
                .collect();
            return (format!("{action} · {}", labels.join(" + ")), Tone::Cyan);
        }
        if let Some(stream) = plan.streams.first() {
            let action = match stream.action {
                AudioAction::Copy => "COPY",
                AudioAction::Encode { .. } => "ENCODE",
            };
            let format = coding_label(stream.coding);
            let layout = channel_layout(stream.channels);
            let with_layout = matches!(stream.coding, CODING_AC3 | CODING_EAC3)
                && stream.channels > 2
                && !layout.is_empty();
            let mut label = if with_layout {
                format!("{action} · {format} {layout}")
            } else {
                format!("{action} · {format}")
            };
            if stream.is_compat_ac3() {
                label.push_str(" (Compat)");
            }
            let tone = if stream.coreless_eac3_policy == Some(Eac3CompatMode::KeepEac3Only) {
                Tone::Warning
            } else {
                match stream.action {
                    AudioAction::Copy => Tone::Cyan,
                    AudioAction::Encode { .. } => Tone::Accent,
                }
            };
            return (label, tone);
        }
    }
    let action = match track.mode {
        AudioMode::Auto => "AUTO",
        AudioMode::Copy => "COPY",
        AudioMode::Encode => "ENCODE",
    };
    let codec = match track.codec {
        AudioCodec::Auto => "AUTO",
        AudioCodec::Ac3 => "AC-3",
        AudioCodec::Eac3 => "E-AC-3",
        AudioCodec::Dts => "DTS",
        AudioCodec::Lpcm => "LPCM",
    };
    (format!("{action} · {codec}"), Tone::Warning)
}

/// Canonical subtitle badge: `SRT → PGS` for authored SRT, `PGS · .sup` for
/// imported PGS streams.
pub fn subtitle_badge(track: &SubtitleTrackConfig) -> (&'static str, Tone) {
    if track.is_srt() {
        ("SRT → PGS", Tone::Cyan)
    } else {
        ("PGS · .sup", Tone::Violet)
    }
}

pub fn title_case(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// Truncate a string for compact rows, adding an ellipsis when shortened.
pub fn truncate_chars(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        return s.to_string();
    }
    let take = max_chars.saturating_sub(1);
    let mut out: String = s.chars().take(take).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::{EncodeCodec, ResolvedAudio};

    fn resolved_stream(
        copy: bool,
        coding: u8,
        channels: u32,
        policy: Option<Eac3CompatMode>,
    ) -> ResolvedAudio {
        ResolvedAudio {
            source: Some(0),
            source_codec: Some("dts".to_string()),
            language: *b"eng",
            action: if copy {
                AudioAction::Copy
            } else {
                AudioAction::Encode {
                    codec: EncodeCodec::Ac3,
                    bitrate: Some(448_000),
                }
            },
            coding,
            channels,
            sample_rate: 48_000,
            bit_depth: None,
            coreless_eac3_policy: policy,
            warning: None,
            description: String::new(),
        }
    }

    fn resolved(copy: bool, coding: u8, channels: u32) -> ResolvedAudioPlan {
        let stream = resolved_stream(copy, coding, channels, None);
        ResolvedAudioPlan {
            description: stream.description.clone(),
            warning: stream.warning.clone(),
            streams: vec![stream],
        }
    }

    #[test]
    fn audio_badges_are_canonical() {
        let track = AudioTrackConfig::new(0, "eng", None);
        assert_eq!(
            audio_badge(&track, Some(&resolved(true, CODING_DTSHD_MA, 6))),
            ("COPY · DTS-HD MA".to_string(), Tone::Cyan)
        );
        assert_eq!(
            audio_badge(&track, Some(&resolved(true, CODING_AC3, 6))),
            ("COPY · AC-3 5.1".to_string(), Tone::Cyan)
        );
        assert_eq!(
            audio_badge(&track, Some(&resolved(false, CODING_AC3, 2))),
            ("ENCODE · AC-3".to_string(), Tone::Accent)
        );
    }

    #[test]
    fn audio_badges_show_coreless_eac3_policies() {
        let track = AudioTrackConfig::new(0, "eng", None);
        let dual = ResolvedAudioPlan {
            description: String::new(),
            warning: None,
            streams: vec![
                resolved_stream(false, CODING_AC3, 6, Some(Eac3CompatMode::DualAc3Fallback)),
                resolved_stream(true, CODING_EAC3, 6, Some(Eac3CompatMode::DualAc3Fallback)),
            ],
        };
        assert_eq!(
            audio_badge(&track, Some(&dual)),
            (
                "AUTO · AC-3 5.1 (Compat) + E-AC-3 5.1".to_string(),
                Tone::Cyan
            )
        );

        let keep = ResolvedAudioPlan {
            description: String::new(),
            warning: Some("strict players may output silence".to_string()),
            streams: vec![resolved_stream(
                true,
                CODING_EAC3,
                6,
                Some(Eac3CompatMode::KeepEac3Only),
            )],
        };
        assert_eq!(
            audio_badge(&track, Some(&keep)),
            ("COPY · E-AC-3 5.1".to_string(), Tone::Warning)
        );

        let transcode = ResolvedAudioPlan {
            description: String::new(),
            warning: None,
            streams: vec![resolved_stream(
                false,
                CODING_AC3,
                6,
                Some(Eac3CompatMode::TranscodeAc3),
            )],
        };
        assert_eq!(
            audio_badge(&track, Some(&transcode)),
            ("ENCODE · AC-3 5.1 (Compat)".to_string(), Tone::Accent)
        );
    }

    #[test]
    fn subtitle_badges_distinguish_srt_and_pgs() {
        let srt = SubtitleTrackConfig::new("captions.srt", "eng");
        let sup = SubtitleTrackConfig::new("captions.sup", "eng");
        assert_eq!(subtitle_badge(&srt), ("SRT → PGS", Tone::Cyan));
        assert_eq!(subtitle_badge(&sup), ("PGS · .sup", Tone::Violet));
    }

    #[test]
    fn truncation_respects_character_limit() {
        assert_eq!(truncate_chars("short", 10), "short");
        assert_eq!(truncate_chars("a very long title", 8), "a very …");
        assert_eq!(truncate_chars("a very long title", 8).chars().count(), 8);
    }
}
