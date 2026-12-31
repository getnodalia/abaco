// SPDX-License-Identifier: MIT OR Apache-2.0
//! Small pieces drawn with the NDL palette: icons, icon buttons and the text buttons of dialogs.

use egui::{vec2, Color32, CornerRadius, Rect, Response, Sense, Stroke, Ui};
use nodalia_theme::engineering::Look;
use nodalia_theme::for_egui::color;
use nodalia_theme::icons;

/// The creator suite's look for the same palette: About and dialog headings are drawn by it.
pub fn creator(look: &Look) -> nodalia_theme::creator::Look {
    use nodalia_theme::engineering::{BOLD, MEDIUM, SEMIBOLD};
    let _ = BOLD;
    nodalia_theme::creator::Look::new(look.palette)
        .strong_family(egui::FontFamily::Name(SEMIBOLD.into()))
        .medium_family(egui::FontFamily::Name(MEDIUM.into()))
}

/// Paints the icon called `name`: a mark of maths or a block of a diagram as the drafting tools are
/// drawn, and anything else as the system's icon with its node in `accent`.
pub fn paint_icon(
    painter: &egui::Painter,
    look: &Look,
    rect: Rect,
    name: &str,
    ink: Color32,
    accent: Color32,
) {
    let own = name.starts_with("math-") || name.starts_with("signal-");
    if own && nodalia_theme::engineering::paint_drafting(painter, rect.expand(1.0), look, name) {
        return;
    }
    if let Some(i) = icons::get(name) {
        icons::suite::paint_color_tool(painter, rect, i, ink, accent);
    } else if let Some(drawing) = icons::suite::get(name) {
        icons::suite::paint_color_drawing(painter, rect, drawing, ink, accent);
    }
}

/// Whether [`paint_icon`] draws something for `name`.
#[cfg(test)]
pub fn has_icon(name: &str) -> bool {
    icons::drafting::get(name).is_some()
        || icons::get(name).is_some()
        || icons::suite::get(name).is_some()
}

/// Paint an NDL icon in a square of `size` points: its suite drawing with the node in the accent,
/// like the title bar's.
pub fn icon(ui: &mut Ui, name: &str, size: f32, ink: Color32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    if let Some(i) = icons::get(name) {
        let accent = ui.visuals().selection.stroke.color;
        icons::suite::paint_tool(ui.painter(), rect, i, ink, accent);
    }
    response
}

/// A borderless icon button with an accessible label and a tooltip.
pub fn icon_button(
    ui: &mut Ui,
    look: &Look,
    name: &str,
    label: &str,
    size: f32,
    active: bool,
) -> Response {
    let p = &look.palette;
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let enabled = ui.is_enabled();
    let fill = if active {
        color(p.accent_subtle)
    } else if response.hovered() && enabled {
        color(p.control_bg_hover)
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(1.0),
            CornerRadius::same(8),
            Stroke::new(2.0, color(p.border_focus)),
            egui::StrokeKind::Outside,
        );
    }
    let ink = if !enabled {
        color(p.text_disabled)
    } else if active {
        color(p.accent_text)
    } else {
        color(p.text_secondary)
    };
    let inset = (rect.width() * 0.24).round();
    // A disabled button is all in its faint ink.
    let accent = if enabled {
        color(p.accent_default)
    } else {
        ink
    };
    let mut painter = ui.painter().clone();
    if !enabled && name.starts_with("math-") {
        painter.multiply_opacity(0.45);
    }
    paint_icon(&painter, look, rect.shrink(inset), name, ink, accent);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    response.on_hover_text(label)
}

/// A filled button in the accent (the answer a dialog expects).
pub fn primary_button(ui: &mut Ui, look: &Look, text: &str) -> Response {
    nodalia_theme::creator::primary_button(ui, &creator(look), text, true)
}

/// A quiet button: a fill a shade off its panel and no outline.
pub fn secondary_button(ui: &mut Ui, look: &Look, text: &str) -> Response {
    let ink = color(look.palette.text_primary);
    let label = egui::RichText::new(text)
        .font(nodalia_theme::engineering::label())
        .color(ink);
    ui.scope(|ui| {
        // At rest a shade off the page, as the fields are.
        ui.visuals_mut().widgets.inactive.weak_bg_fill = color(look.palette.control_bg);
        ui.add(
            egui::Button::new(label)
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(8))
                .min_size(vec2(88.0, 32.0)),
        )
    })
    .inner
}

/// The frame around a text field of one line, as tall as the buttons beside it: the field inside
/// already is as tall as a control.
pub fn field(look: &Look) -> egui::Frame {
    nodalia_theme::engineering::field(look).inner_margin(egui::Margin::symmetric(8, 1))
}

/// A drop-down that looks like the fields around it.
pub fn combo<R>(
    ui: &mut Ui,
    look: &Look,
    id: impl std::hash::Hash + std::fmt::Debug,
    chosen: &str,
    width: f32,
    add: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<Option<R>> {
    let p = look.palette;
    ui.scope(|ui| {
        let quiet = nodalia_theme::engineering::field(look).fill;
        let w = &mut ui.visuals_mut().widgets;
        for (state, fill) in [
            (&mut w.inactive, quiet),
            (&mut w.hovered, color(p.control_bg_hover)),
            (&mut w.active, color(p.control_bg_pressed)),
            (&mut w.open, color(p.control_bg_hover)),
        ] {
            state.weak_bg_fill = fill;
            state.bg_fill = fill;
            state.bg_stroke = Stroke::NONE;
            state.corner_radius = CornerRadius::same(8);
            state.expansion = 0.0;
        }
        egui::ComboBox::from_id_salt(id)
            .selected_text(chosen)
            .width(width)
            .truncate()
            .icon(move |ui, rect, _, _| {
                if let Some(i) = icons::get("chevron-down") {
                    let at = Rect::from_center_size(rect.center(), vec2(14.0, 14.0));
                    icons::paint(
                        ui.painter(),
                        at,
                        i,
                        icons::Style::bold(color(p.text_secondary)),
                    );
                }
            })
            .show_ui(ui, add)
    })
    .inner
}

/// A row of example snippets an empty workspace offers; returns the one clicked.
pub fn examples(ui: &mut Ui, look: &Look, snippets: &[&'static str]) -> Option<&'static str> {
    let mut picked = None;
    crate::panels::quiet(ui, look, abaco_app::i18n::tr("Try an example"));
    ui.horizontal_wrapped(|ui| {
        for &snippet in snippets {
            if secondary_button(ui, look, snippet).clicked() {
                picked = Some(snippet);
            }
        }
    });
    picked
}
