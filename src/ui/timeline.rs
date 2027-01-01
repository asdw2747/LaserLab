//! Scenes & Timeline deck: draggable timeline scrubber, chapter controls and
//! a horizontal strip of cached scene thumbnail cards.

use std::collections::HashSet;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Margin, RichText, Sense, Stroke, vec2,
};

use crate::gui::GuiState;
use crate::project::{ClipKind, TitleConfig};
use crate::scenes::{self, MAX_SCENES};
use crate::ui::preview::SceneThumbCache;
use crate::ui::{theme, widgets};
use crate::util;

/// Vertical space reserved for the timeline deck when fitting the preview.
pub(crate) const MIN_HEIGHT: f32 = 330.0;

pub(crate) fn show(ui: &mut egui::Ui, state: &mut GuiState) {
    let changed = {
        let GuiState {
            project,
            media_infos,
            selected_title,
            selected_scene,
            pending_scene_import,
            dragging_scene,
            scene_thumbs,
            ..
        } = state;
        let idx = (*selected_title).min(project.titles.len().saturating_sub(1));
        *selected_title = idx;
        let media_info = media_infos.get(idx).and_then(|info| info.as_ref());
        let duration = media_info.map(|info| info.duration);
        let embedded_chapters = media_info
            .map(|info| info.chapters.clone())
            .unwrap_or_default();
        let Some(title) = project.titles.get_mut(idx) else {
            return;
        };
        if title.kind == ClipKind::SpecialFeature {
            special_feature_deck(ui, state);
            return;
        }
        scene_editor(
            ui,
            title,
            duration,
            &embedded_chapters,
            selected_scene,
            pending_scene_import,
            dragging_scene,
            scene_thumbs,
        )
    };
    if changed {
        state.notify_title_edited(ui.ctx(), false);
    }
}

fn special_feature_deck(ui: &mut egui::Ui, state: &GuiState) {
    let idx = state.selected();
    let runtime = state
        .media_infos
        .get(idx)
        .and_then(|info| info.as_ref())
        .map(|info| util::fmt_time(info.duration));
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Special Feature Clip")
                .size(13.5)
                .strong()
                .color(theme::TEXT),
        );
        widgets::badge(ui, "Bonus", widgets::Tone::Violet);
        if let Some(runtime) = runtime {
            widgets::badge(ui, &runtime, widgets::Tone::Neutral);
        }
    });
    ui.add_space(4.0);
    let width = ui.available_width().max(220.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 96.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(theme::RADIUS), theme::INSET);
    painter.rect_stroke(
        rect,
        CornerRadius::same(theme::RADIUS),
        Stroke::new(1.0, theme::HAIRLINE),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.center() - vec2(0.0, 12.0),
        Align2::CENTER_CENTER,
        "Bonus clips play directly from the Special Features menu",
        FontId::proportional(12.0),
        theme::TEXT,
    );
    painter.text(
        rect.center() + vec2(0.0, 10.0),
        Align2::CENTER_CENTER,
        "Scene markers and chapter submenus are authored only for main features/episodes.",
        FontId::proportional(10.5),
        theme::MUTED,
    );
}

fn timeline_bounds(rect: egui::Rect) -> (f32, f32) {
    (rect.left() + 16.0, rect.right() - 16.0)
}

fn timeline_x(rect: egui::Rect, time: f64, duration: f64) -> f32 {
    let (left, right) = timeline_bounds(rect);
    let frac = (time / duration).clamp(0.0, 1.0) as f32;
    left + frac * (right - left)
}

fn timeline_time(rect: egui::Rect, x: f32, duration: f64) -> f64 {
    let (left, right) = timeline_bounds(rect);
    let frac = ((x - left) / (right - left).max(1.0)).clamp(0.0, 1.0);
    frac as f64 * duration
}

fn nearest_scene_marker(
    chapters: &[f64],
    duration: f64,
    rect: egui::Rect,
    x: f32,
) -> Option<usize> {
    let count = chapters.len().saturating_sub(1);
    if count == 0 {
        return None;
    }
    let mut best: Option<(f32, usize)> = None;
    for (k, time) in chapters.iter().skip(1).enumerate() {
        if !time.is_finite() {
            continue;
        }
        let axis = timeline_x(rect, *time, duration);
        let dist = (axis - x).abs();
        if best.is_none_or(|(d, _)| dist < d) {
            best = Some((dist, k));
        }
    }
    let threshold = (rect.width() * 0.04).clamp(12.0, 28.0);
    best.filter(|(dist, _)| *dist <= threshold).map(|(_, k)| k)
}

#[allow(clippy::too_many_arguments)]
fn scene_editor(
    ui: &mut egui::Ui,
    title: &mut TitleConfig,
    duration: Option<f64>,
    embedded_chapters: &[crate::media::EmbeddedChapter],
    selected_scene: &mut usize,
    pending_import: &mut bool,
    dragging_scene: &mut Option<usize>,
    thumbs: &mut Option<SceneThumbCache>,
) -> bool {
    let mut changed = false;
    let ctx = ui.ctx().clone();
    if thumbs.is_none() {
        *thumbs = Some(SceneThumbCache::new(ctx.clone()));
    }
    let cache = thumbs.as_mut().expect("thumbnail cache");
    title.sync_scene_titles();

    let scene_count = title.chapters.len().saturating_sub(1);
    if *selected_scene >= scene_count {
        *selected_scene = scene_count.saturating_sub(1);
    }
    if scene_count == 0 {
        *selected_scene = 0;
        *dragging_scene = None;
    }

    let known_duration = duration.filter(|d| d.is_finite() && *d > 0.0);
    let current_scenes = scene_count;
    let add_time = scenes::add_scene_time(&title.chapters, duration);
    let can_add = current_scenes < MAX_SCENES && (duration.is_none() || add_time.is_some());
    let auto_chapters = known_duration.and_then(scenes::auto_chapters);
    let needs_sort = title.chapters.windows(2).any(|pair| pair[1] < pair[0]);

    let mut add_clicked = false;
    let mut auto_clicked = false;
    let mut sort_clicked = false;
    let mut import_clicked = false;

    ui.horizontal(|ui| {
        let heading = ui
            .label(
                RichText::new("Scenes & Timeline")
                    .size(13.5)
                    .strong()
                    .color(theme::TEXT),
            )
            .on_hover_text(
                "Drag timeline markers or edit the scene cards. Scene numbers follow timeline order; the start marker is fixed at 0:00. Alt+Left/Right nudges the selected scene by 1s (Shift = 0.1s).",
            );
        let _ = heading;
        if scene_count > 0 {
            widgets::badge(
                ui,
                &format!("{scene_count} scene{}", if scene_count == 1 { "" } else { "s" }),
                widgets::Tone::Neutral,
            );
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            // Keep a small right inset so the rightmost button never clips its
            // focus stroke against the center-panel border.
            ui.allocate_space(vec2(2.0, 0.0));
            let sort_resp = widgets::compact_toolbar_button(
                ui,
                "Sort",
                widgets::ButtonKind::Secondary,
                needs_sort,
            );
            if needs_sort {
                if sort_resp.clicked() {
                    sort_clicked = true;
                }
            } else {
                sort_resp.on_disabled_hover_text("Scene times are already in order");
            }
            let auto_resp = widgets::compact_toolbar_button(
                ui,
                "Auto Chapters",
                widgets::ButtonKind::Secondary,
                auto_chapters.is_some(),
            );
            if auto_chapters.is_some() {
                if auto_resp.clicked() {
                    auto_clicked = true;
                }
            } else {
                auto_resp.on_disabled_hover_text("Choose a video to auto-generate chapter points");
            }
            let add_resp = widgets::compact_toolbar_button(
                ui,
                "+ Add Scene",
                widgets::ButtonKind::Secondary,
                can_add,
            );
            if can_add {
                if add_resp.clicked() {
                    add_clicked = true;
                }
            } else {
                add_resp.on_disabled_hover_text(if current_scenes >= MAX_SCENES {
                    "This title already has the maximum of 99 scenes"
                } else {
                    "Choose a video before adding scenes"
                });
            }
            if !embedded_chapters.is_empty() {
                let label = format!("Import Chapters ({})", embedded_chapters.len());
                let can_import = known_duration.is_some();
                let import_resp = widgets::compact_toolbar_button(
                    ui,
                    &label,
                    widgets::ButtonKind::Secondary,
                    can_import,
                );
                if can_import {
                    if import_resp
                        .on_hover_text("Import embedded source chapter markers and titles")
                        .clicked()
                    {
                        import_clicked = true;
                    }
                } else {
                    import_resp.on_disabled_hover_text("Choose a video before importing chapters");
                }
            }
        });
    });
    if *pending_import {
        if let Some(dur) = known_duration {
            let imported = scenes::import_embedded_chapters(embedded_chapters, dur);
            let imported_scenes = imported.0.len().saturating_sub(1);
            let mut decision = 0u8;
            theme::inset_frame().show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "Import {} embedded chapter(s) as {} scene(s)?",
                            embedded_chapters.len(),
                            imported_scenes
                        ))
                        .size(11.0)
                        .color(theme::TEXT),
                    );
                    if scene_count > 0 {
                        if widgets::mini_button(ui, "Replace", widgets::ButtonKind::Secondary, true)
                            .clicked()
                        {
                            decision = 1;
                        }
                        if widgets::mini_button(ui, "Merge", widgets::ButtonKind::Secondary, true)
                            .clicked()
                        {
                            decision = 2;
                        }
                    } else if widgets::mini_button(
                        ui,
                        "Import",
                        widgets::ButtonKind::Secondary,
                        true,
                    )
                    .clicked()
                    {
                        decision = 1;
                    }
                    if widgets::mini_button(ui, "Cancel", widgets::ButtonKind::Ghost, true)
                        .clicked()
                    {
                        decision = 3;
                    }
                });
            });
            if decision != 0 {
                match decision {
                    1 => {
                        title.chapters = imported.0;
                        title.scene_titles = imported.1;
                        *selected_scene = 0;
                        *dragging_scene = None;
                        changed = true;
                    }
                    2 => {
                        let (chapters, titles) = scenes::merge_embedded_chapters(
                            &title.chapters,
                            &title.scene_titles,
                            embedded_chapters,
                            dur,
                        );
                        title.chapters = chapters;
                        title.scene_titles = titles;
                        *selected_scene = 0;
                        *dragging_scene = None;
                        changed = true;
                    }
                    _ => {}
                }
                *pending_import = false;
            }
        } else {
            *pending_import = false;
        }
    } else if import_clicked {
        if let Some(dur) = known_duration {
            if scene_count == 0 {
                let (chapters, titles) = scenes::import_embedded_chapters(embedded_chapters, dur);
                title.chapters = chapters;
                title.scene_titles = titles;
                *selected_scene = 0;
                *dragging_scene = None;
                changed = true;
            } else {
                *pending_import = true;
            }
        }
    }
    ui.add_space(4.0);

    let mut invalid: HashSet<usize> = HashSet::new();
    if let Some(dur) = known_duration {
        let pre_issues = scenes::validate_scene_times(&title.chapters, Some(dur));
        invalid = pre_issues.iter().filter_map(|issue| issue.scene).collect();
        let height = 58.0;
        let width = ui.available_width().max(220.0);
        let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());
        if response.drag_started() || response.clicked() {
            if let Some(pos) = response.interact_pointer_pos() {
                if let Some(k) = nearest_scene_marker(&title.chapters, dur, rect, pos.x) {
                    *selected_scene = k;
                    if response.drag_started() {
                        *dragging_scene = Some(k);
                    }
                }
            }
        }
        if response.dragged() {
            if let Some(k) = *dragging_scene {
                if let Some(pos) = response.interact_pointer_pos() {
                    let raw = timeline_time(rect, pos.x, dur);
                    let clamped = scenes::clamp_scene_time(&title.chapters, k, raw, dur);
                    let rounded = (clamped * 100.0).round() / 100.0;
                    let new_time = scenes::clamp_scene_time(&title.chapters, k, rounded, dur);
                    if let Some(slot) = title.chapters.get_mut(k + 1) {
                        if (*slot - new_time).abs() > 1e-9 {
                            *slot = new_time;
                            *selected_scene = k;
                            changed = true;
                        }
                    }
                }
            }
        }
        if response.drag_stopped() {
            *dragging_scene = None;
        }

        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, CornerRadius::same(theme::RADIUS), theme::INSET);
        painter.rect_stroke(
            rect,
            CornerRadius::same(theme::RADIUS),
            Stroke::new(1.0, theme::HAIRLINE),
            egui::StrokeKind::Inside,
        );
        let (left, right) = timeline_bounds(rect);
        let track_y = rect.top() + 29.0;
        painter.line_segment(
            [egui::pos2(left, track_y), egui::pos2(right, track_y)],
            Stroke::new(3.0, theme::WIDGET),
        );
        if let Some(selected_time) = title
            .chapters
            .get(*selected_scene + 1)
            .copied()
            .filter(|t| t.is_finite())
        {
            let x = timeline_x(rect, selected_time.max(0.0), dur);
            painter.line_segment(
                [egui::pos2(left, track_y), egui::pos2(x, track_y)],
                Stroke::new(3.0, theme::TWILIGHT_COBALT),
            );
        }
        painter.line_segment(
            [
                egui::pos2(left, track_y - 8.0),
                egui::pos2(left, track_y + 8.0),
            ],
            Stroke::new(2.0, theme::MUTED),
        );
        painter.circle_filled(egui::pos2(left, track_y), 3.2, theme::MUTED);
        painter.text(
            egui::pos2(left, rect.bottom() - 6.0),
            Align2::LEFT_BOTTOM,
            "0:00",
            FontId::proportional(10.5),
            theme::MUTED,
        );
        painter.text(
            egui::pos2(right, rect.bottom() - 6.0),
            Align2::RIGHT_BOTTOM,
            util::fmt_time(dur),
            FontId::proportional(10.5),
            theme::MUTED,
        );
        if scene_count == 0 {
            painter.text(
                egui::pos2(rect.center().x, track_y),
                Align2::CENTER_CENTER,
                "No scene markers — use + Add Scene",
                FontId::proportional(11.5),
                theme::MUTED,
            );
        } else {
            for (k, time) in title.chapters.iter().skip(1).enumerate() {
                if !time.is_finite() {
                    continue;
                }
                let x = timeline_x(rect, *time, dur);
                let selected = *selected_scene == k;
                let dragging = *dragging_scene == Some(k);
                let bad = invalid.contains(&k);
                let color = if bad {
                    theme::DANGER
                } else if selected || dragging {
                    theme::TRIXIE_COBALT
                } else {
                    theme::TEXT
                };
                let radius = if selected || dragging { 5.5 } else { 4.0 };
                painter.line_segment(
                    [egui::pos2(x, track_y - 8.0), egui::pos2(x, track_y + 8.0)],
                    Stroke::new(2.0, color),
                );
                if selected || dragging {
                    painter.circle_filled(
                        egui::pos2(x, track_y),
                        radius + 2.5,
                        theme::WIDGET_HOVER,
                    );
                }
                painter.circle_filled(egui::pos2(x, track_y), radius, color);
                painter.text(
                    egui::pos2(x, track_y - 20.0),
                    Align2::CENTER_CENTER,
                    format!("{}", k + 1),
                    FontId::proportional(10.5),
                    color,
                );
            }
        }
    } else {
        let width = ui.available_width().max(220.0);
        let (rect, _) = ui.allocate_exact_size(vec2(width, 58.0), Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, CornerRadius::same(theme::RADIUS), theme::INSET);
        painter.rect_stroke(
            rect,
            CornerRadius::same(theme::RADIUS),
            Stroke::new(1.0, theme::HAIRLINE),
            egui::StrokeKind::Inside,
        );
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Choose a video to see the scene timeline.",
            FontId::proportional(11.5),
            theme::MUTED,
        );
    }
    ui.add_space(4.0);

    let mut remove_scene: Option<usize> = None;
    let video = title.video.clone();
    if scene_count > 0 {
        egui::ScrollArea::horizontal()
            .id_salt(("scene-strip", video.clone()))
            .max_height(190.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    for k in 0..scene_count {
                        let time = title.chapters[k + 1];
                        let selected = *selected_scene == k;
                        let issue = invalid.contains(&k);
                        let border = if issue {
                            Stroke::new(2.0, theme::DANGER)
                        } else if selected {
                            Stroke::new(2.0, theme::TWILIGHT_COBALT)
                        } else {
                            Stroke::new(1.0, theme::HAIRLINE)
                        };
                        let card_w = 244.0;
                        let inner_w = card_w - 12.0;
                        let frame = egui::Frame::new()
                            .fill(if selected {
                                theme::SELECTION_BG
                            } else {
                                theme::INSET
                            })
                            .stroke(border)
                            .corner_radius(theme::corner())
                            .inner_margin(Margin::same(6));
                        let card = frame.show(ui, |ui| {
                            ui.set_width(inner_w);
                            let (thumb_rect, thumb_resp) =
                                ui.allocate_exact_size(vec2(inner_w, 84.0), Sense::click());
                            let texture = cache.texture(&ctx, &video, time.max(0.0));
                            let painter = ui.painter_at(thumb_rect);
                            if let Some(texture) = texture {
                                painter.image(
                                    texture.id(),
                                    thumb_rect,
                                    egui::Rect::from_min_max(
                                        egui::pos2(0.0, 0.0),
                                        egui::pos2(1.0, 1.0),
                                    ),
                                    Color32::WHITE,
                                );
                            } else {
                                painter.rect_filled(
                                    thumb_rect,
                                    CornerRadius::same(4),
                                    theme::CANVAS,
                                );
                                let msg = if !video.is_file() {
                                    "No video"
                                } else if !time.is_finite() {
                                    "Invalid time"
                                } else if cache.failed(&video, time) {
                                    "No preview"
                                } else {
                                    "Loading preview…"
                                };
                                painter.text(
                                    thumb_rect.center(),
                                    Align2::CENTER_CENTER,
                                    msg,
                                    FontId::proportional(10.5),
                                    theme::MUTED,
                                );
                            }
                            // Overlay: scene label (top-left) and formatted time (bottom-right).
                            let chip_fill = Color32::from_black_alpha(190);
                            let scene_label = format!("Scene {}", k + 1);
                            let label_rect = egui::Rect::from_min_size(
                                thumb_rect.left_top() + vec2(4.0, 4.0),
                                vec2(52.0, 15.0),
                            );
                            painter.rect_filled(label_rect, CornerRadius::same(4), chip_fill);
                            painter.text(
                                label_rect.center(),
                                Align2::CENTER_CENTER,
                                scene_label,
                                FontId::proportional(9.5),
                                if issue { theme::DANGER } else { theme::TEXT },
                            );
                            let time_label = util::fmt_time(time.max(0.0));
                            let time_rect = egui::Rect::from_min_size(
                                thumb_rect.right_bottom() - vec2(40.0, 19.0),
                                vec2(36.0, 15.0),
                            );
                            painter.rect_filled(time_rect, CornerRadius::same(4), chip_fill);
                            painter.text(
                                time_rect.center(),
                                Align2::CENTER_CENTER,
                                time_label,
                                FontId::proportional(9.5),
                                theme::DJ_PON3_CYAN,
                            );
                            if thumb_resp.clicked() {
                                *selected_scene = k;
                            }
                            ui.add_space(4.0);
                            let mut value = title.chapters[k + 1];
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                let drag = ui
                                    .add_sized(
                                        [92.0, 22.0],
                                        egui::DragValue::new(&mut value)
                                            .speed(0.05)
                                            .range(0.0..=86_400.0)
                                            .max_decimals(2)
                                            .suffix(" s"),
                                    )
                                    .on_hover_text(format!(
                                        "Scene time in seconds ({}). Drag or type to edit.",
                                        util::fmt_time(value.max(0.0))
                                    ));
                                if drag.changed() {
                                    title.chapters[k + 1] = value;
                                    *selected_scene = k;
                                    changed = true;
                                }
                                let minus = widgets::mini_button(
                                    ui,
                                    "-1s",
                                    widgets::ButtonKind::Secondary,
                                    known_duration.is_some(),
                                );
                                if known_duration.is_some() {
                                    if minus
                                        .on_hover_text("Shift scene 1 second earlier")
                                        .clicked()
                                    {
                                        if let Some(dur) = known_duration {
                                            if scenes::shift_scene_time(
                                                &mut title.chapters,
                                                k,
                                                -1.0,
                                                dur,
                                            ) {
                                                *selected_scene = k;
                                                changed = true;
                                            }
                                        }
                                    }
                                } else {
                                    minus.on_disabled_hover_text("Choose a video first");
                                }
                                let plus = widgets::mini_button(
                                    ui,
                                    "+1s",
                                    widgets::ButtonKind::Secondary,
                                    known_duration.is_some(),
                                );
                                if known_duration.is_some() {
                                    if plus.on_hover_text("Shift scene 1 second later").clicked() {
                                        if let Some(dur) = known_duration {
                                            if scenes::shift_scene_time(
                                                &mut title.chapters,
                                                k,
                                                1.0,
                                                dur,
                                            ) {
                                                *selected_scene = k;
                                                changed = true;
                                            }
                                        }
                                    }
                                } else {
                                    plus.on_disabled_hover_text("Choose a video first");
                                }
                                if widgets::mini_button(ui, "×", widgets::ButtonKind::Ghost, true)
                                    .on_hover_text("Remove this scene")
                                    .clicked()
                                {
                                    remove_scene = Some(k);
                                }
                            });
                            ui.add_space(2.0);
                            let mut scene_title = title
                                .scene_titles
                                .get(k + 1)
                                .cloned()
                                .unwrap_or_default();
                            let title_resp = ui.add_sized(
                                [inner_w, 24.0],
                                egui::TextEdit::singleline(&mut scene_title)
                                    .hint_text(format!("Scene {}", k + 1))
                                    .desired_width(inner_w)
                                    .font(egui::TextStyle::Small),
                            );
                            if title_resp
                                .on_hover_text("Scene title shown on the Scenes menu button (blank uses Scene N)")
                                .changed()
                            {
                                if title.scene_titles.len() < title.chapters.len() {
                                    title.scene_titles.resize(title.chapters.len(), String::new());
                                }
                                if let Some(slot) = title.scene_titles.get_mut(k + 1) {
                                    *slot = scene_title;
                                }
                                *selected_scene = k;
                                changed = true;
                            }
                        });
                        let card_response = card.response.interact(Sense::click());
                        if card_response.clicked() && *selected_scene != k {
                            *selected_scene = k;
                        }
                    }
                });
            });
    } else {
        let width = ui.available_width().max(220.0);
        let (rect, _) = ui.allocate_exact_size(vec2(width, 76.0), Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, CornerRadius::same(theme::RADIUS), theme::INSET);
        painter.rect_stroke(
            rect,
            CornerRadius::same(theme::RADIUS),
            Stroke::new(1.0, theme::HAIRLINE),
            egui::StrokeKind::Inside,
        );
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "No scenes yet — use + Add Scene to create a Scenes button and chapter jump.",
            FontId::proportional(11.5),
            theme::MUTED,
        );
    }

    if let Some(k) = remove_scene {
        if k + 1 < title.chapters.len() {
            title.chapters.remove(k + 1);
            if k + 1 < title.scene_titles.len() {
                title.scene_titles.remove(k + 1);
            }
            changed = true;
            let remaining = title.chapters.len().saturating_sub(1);
            if *selected_scene >= remaining {
                *selected_scene = remaining.saturating_sub(1);
            }
        }
    }
    if add_clicked {
        if let Some(time) = scenes::add_scene_time(&title.chapters, duration) {
            title.chapters.push(time);
            title
                .scene_titles
                .resize(title.chapters.len(), String::new());
            title.sort_scenes();
            let index = title
                .chapters
                .iter()
                .position(|chapter| (*chapter - time).abs() < 1e-9)
                .unwrap_or_else(|| title.chapters.len().saturating_sub(1));
            *selected_scene = index.saturating_sub(1);
            changed = true;
        }
    }
    if auto_clicked {
        if let Some(chapters) = known_duration.and_then(scenes::auto_chapters) {
            title.scene_titles = vec![String::new(); chapters.len()];
            title.chapters = chapters;
            *selected_scene = 0;
            *dragging_scene = None;
            changed = true;
        }
    }
    if sort_clicked {
        title.sort_scenes();
        changed = true;
    }

    let remaining_issues = scenes::validate_scene_times(&title.chapters, duration);
    if !remaining_issues.is_empty() {
        let first = &remaining_issues[0].message;
        let summary = if remaining_issues.len() > 1 {
            format!("{first} (+{} more)", remaining_issues.len() - 1)
        } else {
            first.clone()
        };
        let tooltip = remaining_issues
            .iter()
            .map(|issue| issue.message.clone())
            .collect::<Vec<_>>()
            .join("\n");
        ui.label(RichText::new(summary).size(10.5).color(theme::DANGER))
            .on_hover_text(tooltip);
    }

    changed
}
