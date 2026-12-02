// SPDX-License-Identifier: MIT OR Apache-2.0
//! The notebook workspace: a column of cells, each with its result under it, and the pictures a
//! `Plot` made. Like the rest of the window it only draws and collects: what the person asked
//! for goes into [`Out`] and the app carries it out after the frame.

use std::time::Duration;

use abaco_app::commands::Cmd;
use abaco_app::i18n::{tr, trf};
use abaco_app::notebook::engine::Job;
use abaco_app::notebook::session::{Cell, CellResult, Session, STYLES};
use abaco_symbolic::graphics::{ticks, GraphicsData, Shape};
use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Frame, Id, Key, Layout, Margin,
    Modifiers, Pos2, Rect, RichText, Sense, Stroke, Ui,
};
use nodalia_theme::engineering::{self as eng, Look};
use nodalia_theme::for_egui::color;

use crate::app::App;
use crate::ui::island;
use crate::widgets::{icon_button, secondary_button};

/// The widest a cell grows; wider windows centre the column.
const MAX_WIDTH: f32 = 980.0;
/// Longest result text drawn, in characters.
const MAX_RESULT_CHARS: usize = 20_000;
/// The room a picture asks for.
const PICTURE_WIDTH: f32 = 640.0;

/// What the person did this frame.
#[derive(Default)]
pub struct Out {
    pub jobs: Vec<Job>,
    pub cmds: Vec<Cmd>,
}

/// The cells, filling `body`.
pub fn body(ui: &mut Ui, look: &Look, app: &mut App, body: Rect, out: &mut Out) {
    let lost = app.notebook_lost;
    let session = &mut app.notebook;
    island(ui, look, body, "notebook", |ui| {
        egui::ScrollArea::vertical()
            .id_salt("notebook-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let width = ui.available_width().min(MAX_WIDTH);
                let side = ((ui.available_width() - width) / 2.0).max(0.0);
                ui.horizontal_top(|ui| {
                    ui.add_space(side);
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        ui.add_space(4.0);
                        cells(ui, look, session, width, lost, out);
                    });
                });
            });
    });
}

fn cells(ui: &mut Ui, look: &Look, s: &mut Session, width: f32, lost: bool, out: &mut Out) {
    if lost {
        ui.label(
            RichText::new(tr("The symbolic kernel stopped"))
                .font(eng::body())
                .color(color(look.palette.status_danger_fg)),
        );
    }
    let focus = s.focus;
    let reveal = s.reveal;
    let mut focused = false;
    let mut revealed = false;
    let ids: Vec<u64> = s.cells.iter().map(|c| c.id).collect();
    for id in ids {
        let selected = s.selected == Some(id);
        let edit_id = Id::unique(("abaco-nb-cell", id));
        if focus == Some(id) {
            ui.memory_mut(|m| m.request_focus(edit_id));
            focused = true;
        }
        let Some(rect) = card(ui, look, s, id, edit_id, selected, width, out) else {
            continue;
        };
        if reveal == Some(id) {
            ui.scroll_to_rect(rect, None);
            revealed = true;
        }
        ui.add_space(8.0);
    }
    if focused {
        s.focus = None;
    }
    if revealed {
        s.reveal = None;
    }
    ui.horizontal(|ui| {
        ui.add_space(2.0);
        for (cmd, label) in [
            (Cmd::AddMath, tr("Add a code cell")),
            (Cmd::AddText, tr("Add a text cell")),
        ] {
            if secondary_button(ui, look, label).clicked() {
                out.cmds.push(cmd);
            }
        }
    });
    ui.add_space(24.0);
}

fn style_name(style: &str) -> &'static str {
    match style {
        "Input" => tr("Code"),
        "Text" => tr("Text"),
        "Title" => tr("Title"),
        "Section" => tr("Section"),
        "Subsection" => tr("Subsection"),
        _ => tr("Text"),
    }
}

/// The font a cell's text is typed in.
fn cell_font(style: &str) -> FontId {
    match style {
        "Input" => eng::value_font(),
        "Title" => FontId::proportional(26.0),
        "Section" => FontId::proportional(20.0),
        "Subsection" => FontId::proportional(16.0),
        _ => eng::body(),
    }
}

#[allow(clippy::too_many_arguments)]
fn card(
    ui: &mut Ui,
    look: &Look,
    s: &mut Session,
    id: u64,
    edit_id: Id,
    selected: bool,
    width: f32,
    out: &mut Out,
) -> Option<Rect> {
    let p = &look.palette;
    let is_input = s.cell(id)?.is_input();
    let edge = if selected {
        color(p.accent_default)
    } else {
        color(p.border_subtle)
    };
    let fill = if is_input {
        color(p.surface_raised)
    } else {
        Color32::TRANSPARENT
    };
    let frame = Frame::NONE
        .fill(fill)
        .stroke(Stroke::new(
            if selected { 1.5 } else { 1.0 },
            if is_input || selected {
                edge
            } else {
                Color32::TRANSPARENT
            },
        ))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(10, 8));
    let shown = frame.show(ui, |ui| {
        ui.set_width(width - 22.0);
        if selected {
            header(ui, look, s, id, out);
        }
        editor(ui, look, s, id, edit_id, out);
        if let Some(cell) = s.cell(id) {
            result(ui, look, cell);
        }
    });
    let rect = shown.response.rect;
    if ui
        .interact(rect, edit_id.with("card"), Sense::click())
        .clicked()
    {
        s.selected = Some(id);
    }
    Some(rect)
}

/// The row above the selected cell: its style and what can be done with it.
fn header(ui: &mut Ui, look: &Look, s: &mut Session, id: u64, out: &mut Out) {
    let p = &look.palette;
    let Some(cell) = s.cell(id) else { return };
    let current = cell.style.clone();
    let number = cell.number;
    let is_input = cell.is_input();
    let mut chosen: Option<&'static str> = None;
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt(("nb-style", id))
            .selected_text(style_name(&current))
            .width(130.0)
            .show_ui(ui, |ui| {
                for style in STYLES {
                    if ui
                        .selectable_label(current == style, style_name(style))
                        .clicked()
                    {
                        chosen = Some(style);
                    }
                }
            });
        if is_input {
            let label = match number {
                Some(n) => trf("In[{}]", &[&n.to_string()]),
                None => tr("Not run yet").to_owned(),
            };
            ui.label(
                RichText::new(label)
                    .font(eng::label())
                    .color(color(p.text_tertiary)),
            );
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for (cmd, show) in [
                (Cmd::DeleteCell, true),
                (Cmd::Duplicate, true),
                (Cmd::MoveDown, true),
                (Cmd::MoveUp, true),
                (Cmd::EvaluateAndAdd, is_input),
            ] {
                if !show {
                    continue;
                }
                let name = cmd.icon().unwrap_or("more");
                let label = if cmd == Cmd::EvaluateAndAdd {
                    tr("Run the cell")
                } else {
                    cmd.translated()
                };
                if icon_button(ui, look, name, label, 26.0, false).clicked() {
                    out.cmds.push(cmd);
                }
            }
        });
    });
    if let Some(style) = chosen {
        s.set_style(id, style);
    }
}

fn editor(ui: &mut Ui, look: &Look, s: &mut Session, id: u64, edit_id: Id, out: &mut Out) {
    let Some(cell) = s.cell(id) else { return };
    let (style, is_input) = (cell.style.clone(), cell.is_input());
    let focused = ui.memory(|m| m.has_focus(edit_id));
    // Shift+Enter runs the cell and moves on, as in a notebook; it must be taken before the
    // field turns it into a new line.
    let run = is_input && focused && ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::Enter));
    let hint = if is_input {
        tr("Type an expression and press Shift+Enter, for example Integrate[Sin[x]^2, x]")
    } else {
        tr("Write here")
    };
    let mut edited = false;
    let mut gained = false;
    if let Some(cell) = s.cell_mut(id) {
        let shown = egui::TextEdit::multiline(&mut cell.text)
            .id(edit_id)
            .font(cell_font(&style))
            .frame(egui::Frame::NONE)
            .desired_width(f32::INFINITY)
            .desired_rows(1)
            .hint_text(RichText::new(hint).color(color(look.palette.text_tertiary)))
            .lock_focus(true)
            .show(ui);
        edited = shown.response.changed();
        gained = shown.response.gained_focus();
    }
    if edited {
        s.edited();
    }
    if gained {
        s.selected = Some(id);
    }
    if run {
        if let Some(job) = s.run_cell(id) {
            out.jobs.push(job);
        }
        s.advance(id);
    }
}

/// What a cell produced, under its input.
fn result(ui: &mut Ui, look: &Look, cell: &Cell) {
    let p = &look.palette;
    let note = |ui: &mut Ui, text: &str, ink: Color32| {
        ui.add_space(4.0);
        ui.label(RichText::new(text).font(eng::body()).color(ink));
    };
    match &cell.result {
        CellResult::None | CellResult::Silent => {}
        CellResult::Queued => note(ui, tr("Waiting…"), color(p.text_tertiary)),
        CellResult::Running => note(ui, tr("Evaluating…"), color(p.accent_text)),
        CellResult::Failed(message) => {
            let text = if message == "Stopped" {
                tr("Stopped")
            } else {
                message.as_str()
            };
            note(ui, text, color(p.status_danger_fg));
        }
        CellResult::Value(output) => {
            ui.add_space(6.0);
            let line = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 1.0));
            ui.painter().rect_filled(line, 0.0, color(p.border_subtle));
            ui.add_space(6.0);
            if !output.printed.is_empty() {
                let text: String = output.printed.chars().take(MAX_RESULT_CHARS).collect();
                ui.add(
                    egui::Label::new(
                        RichText::new(text)
                            .font(eng::value_font())
                            .color(color(p.text_secondary)),
                    )
                    .selectable(true),
                );
            }
            if let Some(g) = &output.graphics {
                picture(ui, look, g);
            } else if !output.text.is_empty() {
                let text: String = output.text.chars().take(MAX_RESULT_CHARS).collect();
                ui.add(
                    egui::Label::new(
                        RichText::new(text)
                            .font(eng::value_font())
                            .color(color(p.text_primary)),
                    )
                    .selectable(true),
                );
            }
        }
    }
}

// --- Pictures -----------------------------------------------------------------------------------

fn rgb(c: [f64; 3]) -> Color32 {
    let v = |x: f64| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgb(v(c[0]), v(c[1]), v(c[2]))
}

fn tick_label(v: f64) -> String {
    let s = format!("{v:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" {
        "0".to_owned()
    } else {
        s.to_owned()
    }
}

/// Draws a `Graphics` value: axes, grid and the shapes, the way the SVG export lays them out.
fn picture(ui: &mut Ui, look: &Look, g: &GraphicsData) {
    let p = &look.palette;
    let width = ui.available_width().min(PICTURE_WIDTH);
    let aspect = g.aspect.unwrap_or(1.0 / 1.618_034).clamp(0.1, 10.0) as f32;
    let height = (width * aspect).clamp(120.0, 520.0);
    let (outer, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let painter = ui.painter_at(outer);
    painter.rect_filled(outer, CornerRadius::same(8), color(p.control_field_bg));
    let top = if g.title.is_empty() { 12.0 } else { 28.0 };
    let plot = Rect::from_min_max(
        pos2(outer.left() + 46.0, outer.top() + top),
        pos2(outer.right() - 14.0, outer.bottom() - 34.0),
    );
    if plot.width() < 20.0 || plot.height() < 20.0 {
        return;
    }
    let (x0, x1) = g.x_range;
    let (y0, y1) = g.y_range;
    if !(x1 > x0 && y1 > y0 && x0.is_finite() && x1.is_finite() && y0.is_finite() && y1.is_finite())
    {
        return;
    }
    let sx = |x: f64| plot.left() + ((x - x0) / (x1 - x0)) as f32 * plot.width();
    let sy = |y: f64| plot.bottom() - ((y - y0) / (y1 - y0)) as f32 * plot.height();
    let at = |q: &(f64, f64)| pos2(sx(q.0), sy(q.1));
    let grid = Stroke::new(1.0, color(p.border_subtle));
    if g.axes {
        for t in ticks(x0, x1, 6) {
            let x = sx(t);
            painter.line_segment([pos2(x, plot.top()), pos2(x, plot.bottom())], grid);
            painter.text(
                pos2(x, plot.bottom() + 4.0),
                Align2::CENTER_TOP,
                tick_label(t),
                eng::label(),
                color(p.text_secondary),
            );
        }
        for t in ticks(y0, y1, 5) {
            let y = sy(t);
            painter.line_segment([pos2(plot.left(), y), pos2(plot.right(), y)], grid);
            painter.text(
                pos2(plot.left() - 5.0, y),
                Align2::RIGHT_CENTER,
                tick_label(t),
                eng::label(),
                color(p.text_secondary),
            );
        }
        painter.rect_stroke(
            plot,
            0.0,
            Stroke::new(1.0, color(p.border_default)),
            egui::StrokeKind::Inside,
        );
        let axis = Stroke::new(1.2, color(p.text_tertiary));
        if x0 < 0.0 && x1 > 0.0 {
            let x = sx(0.0);
            painter.line_segment([pos2(x, plot.top()), pos2(x, plot.bottom())], axis);
        }
        if y0 < 0.0 && y1 > 0.0 {
            let y = sy(0.0);
            painter.line_segment([pos2(plot.left(), y), pos2(plot.right(), y)], axis);
        }
    }
    if !g.title.is_empty() {
        painter.text(
            pos2(outer.center().x, outer.top() + 14.0),
            Align2::CENTER_CENTER,
            &g.title,
            eng::body(),
            color(p.text_primary),
        );
    }
    if !g.x_label.is_empty() {
        painter.text(
            pos2(plot.center().x, outer.bottom() - 4.0),
            Align2::CENTER_BOTTOM,
            &g.x_label,
            eng::label(),
            color(p.text_secondary),
        );
    }
    if !g.y_label.is_empty() {
        painter.text(
            pos2(outer.left() + 12.0, plot.center().y),
            Align2::CENTER_CENTER,
            &g.y_label,
            eng::label(),
            color(p.text_secondary),
        );
    }
    let inside = painter.with_clip_rect(plot);
    for item in &g.items {
        let ink = rgb(item.color);
        let weight = (item.thickness as f32 * plot.width()).clamp(1.2, 8.0);
        let stroke = Stroke::new(weight, ink);
        match &item.shape {
            Shape::Line(pts) => {
                let pts: Vec<Pos2> = pts.iter().map(at).collect();
                inside.add(egui::Shape::line(pts, stroke));
            }
            Shape::Points(pts) => {
                for q in pts {
                    inside.circle_filled(at(q), (weight * 1.6).max(2.5), ink);
                }
            }
            Shape::Polygon(pts) => {
                let pts: Vec<Pos2> = pts.iter().map(at).collect();
                inside.add(egui::Shape::convex_polygon(
                    pts,
                    ink.gamma_multiply(0.5),
                    stroke,
                ));
            }
            Shape::Face(pts) => {
                // A mesh, not an outlined polygon: an edge-on face of a surface would make the
                // outline's anti-aliasing throw spikes across the picture.
                let mut mesh = egui::Mesh::default();
                for q in pts {
                    mesh.colored_vertex(at(q), ink);
                }
                let n = u32::try_from(pts.len()).unwrap_or(0);
                for i in 1..n.saturating_sub(1) {
                    mesh.add_triangle(0, i, i + 1);
                }
                inside.add(egui::Shape::mesh(mesh));
            }
            Shape::Circle { c, r, filled } => {
                let radius = vec2(
                    (r / (x1 - x0)) as f32 * plot.width(),
                    (r / (y1 - y0)) as f32 * plot.height(),
                );
                let fill = if *filled { ink } else { Color32::TRANSPARENT };
                inside.add(egui::epaint::EllipseShape {
                    center: at(c),
                    radius,
                    fill,
                    stroke,
                    angle: 0.0,
                });
            }
            Shape::Rect { a, b } => {
                let r = Rect::from_two_pos(at(a), at(b));
                inside.rect(
                    r,
                    0.0,
                    ink.gamma_multiply(0.5),
                    stroke,
                    egui::StrokeKind::Middle,
                );
            }
            Shape::Text { s, at: pos } => {
                inside.text(at(pos), Align2::CENTER_CENTER, s, eng::body(), ink);
            }
        }
    }
}

// --- Status bar ---------------------------------------------------------------------------------

pub fn status(ui: &mut Ui, look: &Look, app: &App) {
    let p = &look.palette;
    let s = &app.notebook;
    eng::status_bar(
        ui,
        |ui| {
            eng::status_value(ui, look, &trf("Cells: {}", &[&s.cells.len().to_string()]));
            ui.label(RichText::new("·").color(color(p.text_tertiary)));
            if app.notebook_lost {
                ui.label(
                    RichText::new(tr("The symbolic kernel stopped"))
                        .color(color(p.status_danger_fg)),
                );
            } else if s.running {
                ui.label(RichText::new(tr("Evaluating…")).color(color(p.accent_text)));
            } else if let Some(ms) = s.last_millis {
                let time = crate::panels::duration_text(Duration::from_millis(ms));
                ui.label(
                    RichText::new(trf("Last cell: {}", &[&time])).color(color(p.text_secondary)),
                );
            } else {
                ui.label(RichText::new(tr("Ready")).color(color(p.text_secondary)));
            }
        },
        |ui| {
            eng::status_value(ui, look, tr("Wolfram Language"));
        },
    );
}
