// SPDX-License-Identifier: MIT OR Apache-2.0
//! Small pieces drawn with the NDL palette: icons, icon buttons and the text buttons of dialogs.

use egui::{vec2, Color32, CornerRadius, Response, Sense, Stroke, Ui};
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
    if let Some(i) = icons::get(name) {
        let inset = (rect.width() * 0.24).round();
        // A disabled button is all in its faint ink.
        let accent = if enabled {
            color(p.accent_default)
        } else {
            ink
        };
        icons::suite::paint_color_tool(ui.painter(), rect.shrink(inset), i, ink, accent);
    }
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
    ui.add(
        egui::Button::new(
            egui::RichText::new(text)
                .font(nodalia_theme::engineering::label())
                .color(ink),
        )
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(8))
        .min_size(vec2(88.0, 32.0)),
    )
}

/// The frame of a text field: the engineering suite's.
pub use nodalia_theme::engineering::field;

/// A row of example snippets an empty workspace offers; returns the one clicked.
pub fn examples(ui: &mut Ui, look: &Look, snippets: &[&'static str]) -> Option<&'static str> {
    let mut picked = None;
    ui.label(
        egui::RichText::new(abaco_app::i18n::tr("Try an example"))
            .font(nodalia_theme::engineering::label())
            .color(color(look.palette.text_tertiary)),
    );
    ui.horizontal_wrapped(|ui| {
        for &snippet in snippets {
            if secondary_button(ui, look, snippet).clicked() {
                picked = Some(snippet);
            }
        }
    });
    picked
}
