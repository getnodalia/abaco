// SPDX-License-Identifier: MIT OR Apache-2.0
//! The notebook workspace: a column of cells, each with its result under it, and the pictures a
//! `Plot` made. Like the rest of the window it only draws and collects: what the person asked
//! for goes into [`Out`] and the app carries it out after the frame.

use std::sync::Arc;
use std::time::Duration;

use abaco_app::commands::Cmd;
use abaco_app::formula::Node;
use abaco_app::i18n::{tr, trf};
use abaco_app::notebook::engine::Job;
use abaco_app::notebook::formula::typeset as typeset_result;
use abaco_app::notebook::session::{CellResult, Session, STYLES};
use abaco_symbolic::graphics::{ticks, ColorBar, GraphicsData, Shape};
use abaco_symbolic::manipulate::ControlKind;
use abaco_symbolic::session::Output;
use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Frame, Id, Key, Layout, Margin,
    Modifiers, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2,
};
use nodalia_theme::engineering::{self as eng, menu, Look};
use nodalia_theme::for_egui::color;

use crate::app::App;
use crate::cells;
use crate::typeset::Pen;
use crate::ui::island;
use crate::widgets::{self, icon_button, secondary_button};

/// The widest a cell grows; wider windows centre the column.
const MAX_WIDTH: f32 = 980.0;
/// Longest result text drawn, in characters.
const MAX_RESULT_CHARS: usize = 20_000;
/// The margin where the numbers of the cells are, as `In[1]` and `Out[1]`.
const GUTTER: f32 = 64.0;
/// The letters of a result set as a formula.
const FORMULA_SIZE: f32 = 18.0;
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
    // Controls that are playing advance with the clock.
    out.jobs.extend(session.play(ui.input(|i| i.stable_dt)));
    if session.playing() {
        ui.ctx().request_repaint();
    }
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
                        column(ui, look, session, width, lost, out);
                    });
                });
            });
    });
}

fn column(ui: &mut Ui, look: &Look, s: &mut Session, width: f32, lost: bool, out: &mut Out) {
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
        let mut shown = None;
        ui.horizontal_top(|ui| {
            ui.add_space(GUTTER);
            ui.vertical(|ui| {
                shown = card(ui, look, s, id, edit_id, selected, width - GUTTER, out);
            });
        });
        let Some(rect) = shown else {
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
        ui.add_space(GUTTER + 2.0);
        for (cmd, label) in [
            (Cmd::AddMath, tr("Add a code cell")),
            (Cmd::AddText, tr("Add a text cell")),
        ] {
            if secondary_button(ui, look, label).clicked() {
                out.cmds.push(cmd);
            }
        }
    });
    if is_blank(s) {
        ui.add_space(16.0);
        ui.horizontal_top(|ui| {
            ui.add_space(GUTTER);
            ui.vertical(|ui| {
                if let Some(code) = widgets::examples(ui, look, &EXAMPLES) {
                    run_example(s, code, out);
                }
            });
        });
    }
    ui.add_space(24.0);
}

/// What an untouched notebook offers to start from.
const EXAMPLES: [&str; 4] = [
    "Integrate[Sin[x]^2, x]",
    "Solve[x^2 - 5 x + 6 == 0, x]",
    "D[Exp[x] Sin[x], x]",
    "Plot[Sin[x], {x, 0, 10}]",
];

/// Whether nothing has been written yet in a notebook that was not opened from a file.
fn is_blank(s: &Session) -> bool {
    s.path.is_none() && matches!(s.cells.as_slice(), [c] if c.is_input() && c.text.is_empty())
}

/// Put `code` in the blank cell and run it.
fn run_example(s: &mut Session, code: &str, out: &mut Out) {
    let Some(id) = s.cells.first().map(|c| c.id) else {
        return;
    };
    if let Some(cell) = s.cell_mut(id) {
        code.clone_into(&mut cell.text);
    }
    s.edited();
    if let Some(job) = s.run_cell(id) {
        out.jobs.push(job);
    }
    s.advance(id);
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
fn cell_font(ctx: &egui::Context, style: &str) -> FontId {
    match style {
        "Input" => crate::style::code_font(ctx),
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
    let edge = color(p.accent_default);
    let frame = Frame::NONE
        .stroke(if selected {
            Stroke::new(1.5, edge)
        } else {
            Stroke::NONE
        })
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(10, 8));
    // The card's own click area is registered before its contents, so the buttons, sliders and
    // text inside sit on top of it and get their clicks; it is the size the card had last frame.
    let area_id = edit_id.with("card");
    let last: Option<Rect> = ui.data(|d| d.get_temp(area_id));
    if let Some(r) = last {
        if ui.interact(r, area_id, Sense::click()).clicked() {
            s.selected = Some(id);
        }
    }
    let shown = frame.show(ui, |ui| {
        ui.set_width(width - 22.0);
        if selected {
            header(ui, look, s, id, out);
        }
        editor(ui, look, s, id, edit_id, out);
        result(ui, look, s, id, out);
    });
    let rect = shown.response.rect;
    ui.data_mut(|d| d.insert_temp(area_id, rect));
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
        widgets::combo(
            ui,
            look,
            ("nb-style", id),
            style_name(&current),
            130.0,
            |ui| {
                for style in STYLES {
                    if ui
                        .selectable_label(current == style, style_name(style))
                        .clicked()
                    {
                        chosen = Some(style);
                    }
                }
            },
        );
        if is_input && number.is_none() {
            ui.label(
                RichText::new(tr("Not run yet"))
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
                let name = cmd.icon().unwrap_or("more-horizontal");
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
    let number = s.cell(id).and_then(|c| c.number);
    let mut edited = false;
    let mut gained = false;
    if let Some(cell) = s.cell_mut(id) {
        let p = &look.palette;
        // Code rests on a field; the words of the page are written on the page.
        let strip = if is_input {
            Frame::NONE
                .fill(color(p.control_bg))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 8))
        } else {
            Frame::NONE.inner_margin(Margin::symmetric(2, 2))
        };
        let shown = strip.show(ui, |ui| {
            // As tall as its lines, and no taller.
            ui.spacing_mut().interact_size.y = 0.0;
            egui::TextEdit::multiline(&mut cell.text)
                .id(edit_id)
                .font(cell_font(ui.ctx(), &style))
                .frame(egui::Frame::NONE)
                .margin(Margin::ZERO)
                .min_size(Vec2::ZERO)
                .desired_width(f32::INFINITY)
                .desired_rows(1)
                .hint_text(RichText::new(hint).color(color(p.text_tertiary)))
                .lock_focus(true)
                .show(ui)
                .response
        });
        edited = shown.inner.changed();
        gained = shown.inner.gained_focus();
        if let (true, Some(n)) = (is_input, number) {
            let label = trf("In[{}]", &[&n.to_string()]);
            in_margin(ui, look, &label, shown.response.rect.top() + 8.0);
        }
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
fn result(ui: &mut Ui, look: &Look, s: &mut Session, id: u64, out: &mut Out) {
    let p = &look.palette;
    let Some(cell) = s.cell(id) else { return };
    let later = s.defined_later(id);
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
            if let Some(name) = later {
                let hint = trf(
                    "{} is only defined in a cell further down. Run that cell first, then this one again.",
                    &[name.as_str()],
                );
                note(ui, &hint, color(p.text_secondary));
            }
        }
        CellResult::Value(output) => {
            ui.add_space(4.0);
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
            if !output.tabs.is_empty() {
                let tabs = output.tabs.clone();
                match output.animation {
                    Some(anim) => animation(ui, look, id, &tabs, anim),
                    None => tab_view(ui, look, id, &tabs),
                }
            } else if output.manip.is_some() {
                // The controls change the cell, so they are drawn once `cell` is let go.
                let (graphics, text) = (output.graphics.clone(), output.text.clone());
                manip_controls(ui, look, s, id, out);
                match graphics {
                    Some(g) => picture(ui, look, &g),
                    None if !text.is_empty() => {
                        let text: String = text.chars().take(MAX_RESULT_CHARS).collect();
                        ui.add(
                            egui::Label::new(
                                RichText::new(text)
                                    .font(eng::value_font())
                                    .color(color(p.text_primary)),
                            )
                            .selectable(true),
                        );
                    }
                    None => {}
                }
            } else if let Some(g) = &output.graphics {
                picture(ui, look, g);
            } else if !output.text.is_empty() {
                let top = ui.cursor().top();
                let rect = value(ui, look, id, output);
                if let Some(n) = cell.number {
                    // Beside the first line of words, or the middle of a formula.
                    let y = (rect.center().y - 8.0).min(top + 24.0);
                    in_margin(ui, look, &format!("Out[{n}]"), y);
                }
            }
        }
    }
}

/// Writes `label` in the margin at the left of the cells, `y` its top.
fn in_margin(ui: &Ui, look: &Look, label: &str, y: f32) {
    // The card's own padding is between its text and the margin.
    let right = ui.max_rect().left() - 20.0;
    ui.painter().text(
        pos2(right, y),
        Align2::RIGHT_TOP,
        label,
        eng::label(),
        color(look.palette.text_tertiary),
    );
}

/// The value of a cell: a formula when it has that notation, and its text when it does not.
/// A right click copies it as text.
fn value(ui: &mut Ui, look: &Look, id: u64, output: &Output) -> Rect {
    let p = &look.palette;
    let resp = ui
        .horizontal(|ui| {
            ui.add_space(12.0);
            match set_as_formula(ui, id, output) {
                Some(node) => {
                    let pen = Pen {
                        size: FORMULA_SIZE * f32::from(crate::style::get(ui.ctx()).formula_size)
                            / 100.0,
                        family: egui::FontFamily::Proportional,
                        ink: color(p.text_primary),
                        unit: color(p.accent_text),
                    };
                    let width = ui.available_width() - 12.0;
                    let rect = cells::formula(ui, &node, &pen, width);
                    ui.interact(rect, Id::unique(("abaco-nb-value", id)), Sense::click())
                }
                None => {
                    let text: String = output.text.chars().take(MAX_RESULT_CHARS).collect();
                    let words = RichText::new(text)
                        .font(eng::value_font())
                        .color(color(p.text_primary));
                    ui.add(egui::Label::new(words).selectable(true))
                }
            }
        })
        .inner;
    menu::popup(egui::Popup::context_menu(&resp), look).show(|ui| {
        ui.set_width(160.0);
        if menu::item(ui, look, &menu::Item::new(tr("Copy"))).clicked() {
            ui.ctx().copy_text(output.text.clone());
            ui.close();
        }
    });
    resp.rect
}

/// The formula of a value, read once while the value stays the same.
fn set_as_formula(ui: &Ui, id: u64, output: &Output) -> Option<Arc<Node>> {
    type Kept = (String, Option<Arc<Node>>);
    let key = Id::unique(("abaco-nb-formula", id));
    if let Some((of, node)) = ui.data(|d| d.get_temp::<Arc<Kept>>(key)).as_deref() {
        if *of == output.text {
            return node.clone();
        }
    }
    let node = typeset_result(&output.text, &output.source).map(Arc::new);
    let kept: Arc<Kept> = Arc::new((output.text.clone(), node.clone()));
    ui.data_mut(|d| d.insert_temp(key, kept));
    node
}

/// A `ListAnimate`: a play button and a frame slider above the frame being shown.
fn animation(
    ui: &mut Ui,
    look: &Look,
    id: u64,
    frames: &[abaco_symbolic::session::Tab],
    anim: abaco_symbolic::session::Animation,
) {
    let p = &look.palette;
    let key = Id::unique(("nb-anim", id));
    let count = frames.len();
    let now = ui.input(|i| i.time);
    // (frame, playing, time of the last step)
    let (mut at, mut playing, mut last) = ui
        .data(|d| d.get_temp::<(usize, bool, f64)>(key))
        .unwrap_or((0, anim.running, now));
    at = at.min(count.saturating_sub(1));
    if playing && count > 1 {
        let due = ((now - last) * anim.rate).floor();
        if due >= 1.0 {
            at = (at + due as usize) % count;
            last += due / anim.rate;
        }
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(1.0 / anim.rate));
    } else {
        last = now;
    }
    Frame::NONE
        .fill(color(p.control_field_bg))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (icon, tip) = if playing {
                    ("stop", tr("Stop"))
                } else {
                    ("run", tr("Play"))
                };
                if icon_button(ui, look, icon, tip, 24.0, playing).clicked() {
                    playing = !playing;
                    last = now;
                }
                ui.spacing_mut().slider_width = (ui.available_width() - 90.0).clamp(120.0, 460.0);
                let mut n = at + 1;
                let moved = ui.add(
                    nodalia_theme::slider::Slider::new(&mut n, 1..=count.max(1))
                        .clamping(egui::SliderClamping::Always),
                );
                if moved.changed() {
                    at = n.saturating_sub(1);
                    // Taking hold of the slider stops the playback.
                    if moved.dragged() || moved.has_focus() {
                        playing = false;
                    }
                }
            });
        });
    ui.data_mut(|d| d.insert_temp(key, (at, playing, last)));
    ui.add_space(6.0);
    let Some(frame) = frames.get(at) else { return };
    match &frame.graphics {
        Some(g) => picture(ui, look, g),
        None => {
            let text: String = frame.text.chars().take(MAX_RESULT_CHARS).collect();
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

/// A `TabView`: a strip of page names with the chosen page under it.
fn tab_view(ui: &mut Ui, look: &Look, id: u64, tabs: &[abaco_symbolic::session::Tab]) {
    let p = &look.palette;
    let key = Id::unique(("nb-tabs", id));
    let chosen = ui
        .data(|d| d.get_temp::<usize>(key))
        .unwrap_or(0)
        .min(tabs.len().saturating_sub(1));
    let mut next = chosen;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (i, tab) in tabs.iter().enumerate() {
            let on = i == chosen;
            let ink = if on {
                color(p.accent_text)
            } else {
                color(p.text_secondary)
            };
            let galley = ui
                .painter()
                .layout_no_wrap(tab.label.clone(), eng::label(), ink);
            let size = vec2(galley.size().x + 24.0, 28.0);
            let (rect, response) = ui.allocate_exact_size(size, Sense::click());
            if on {
                ui.painter().rect_filled(
                    rect,
                    CornerRadius::same(8),
                    color(p.accent_default).gamma_multiply(0.14),
                );
            } else if response.hovered() {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(8), color(p.border_subtle));
            }
            let at = rect.center() - galley.size() / 2.0;
            ui.painter().galley(at, galley, ink);
            if response.clicked() {
                next = i;
            }
        }
    });
    ui.data_mut(|d| d.insert_temp(key, next));
    ui.add_space(4.0);
    let Some(tab) = tabs.get(next) else { return };
    match &tab.graphics {
        Some(g) => picture(ui, look, g),
        None => {
            let text: String = tab.text.chars().take(MAX_RESULT_CHARS).collect();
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
        abaco_app::region::shown(s)
    }
}

/// The controls of a `Manipulate`: a slider (with a play button when it animates) or a menu for
/// each, above the picture. A change asks the kernel for a new frame.
fn manip_controls(ui: &mut Ui, look: &Look, s: &mut Session, id: u64, out: &mut Out) {
    let p = &look.palette;
    let Some(cell) = s.cell(id) else { return };
    let (CellResult::Value(output), Some(state)) = (&cell.result, &cell.manip) else {
        return;
    };
    let Some(view) = &output.manip else { return };
    let controls = view.controls.clone();
    let mut values = state.values.clone();
    let mut playing = state.playing;
    if controls.is_empty() || values.len() != controls.len() {
        return;
    }
    let mut changed = false;
    Frame::NONE
        .fill(color(p.control_field_bg))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            for (i, c) in controls.iter().enumerate() {
                ui.horizontal(|ui| {
                    let label_width = 96.0;
                    if !c.label.is_empty() {
                        ui.add_sized(
                            [label_width, 20.0],
                            egui::Label::new(
                                RichText::new(&c.label)
                                    .font(eng::label())
                                    .color(color(p.text_secondary)),
                            )
                            .truncate(),
                        );
                    }
                    if c.animate {
                        let on = playing == Some(i);
                        let (icon, tip) = if on {
                            ("stop", tr("Stop"))
                        } else {
                            ("run", tr("Play"))
                        };
                        if icon_button(ui, look, icon, tip, 24.0, on).clicked() {
                            playing = if on { None } else { Some(i) };
                            if let (false, Some(v), ControlKind::Range { lo, hi, .. }) =
                                (on, values.get_mut(i), &c.kind)
                            {
                                if *v >= hi - 1e-9 * (hi - lo) {
                                    *v = *lo;
                                    changed = true;
                                }
                            }
                        }
                    }
                    match &c.kind {
                        ControlKind::Range { lo, hi, step } => {
                            ui.spacing_mut().slider_width =
                                (ui.available_width() - 90.0).clamp(120.0, 460.0);
                            let Some(v) = values.get_mut(i) else { return };
                            let mut slider = nodalia_theme::slider::Slider::new(v, *lo..=*hi)
                                .clamping(egui::SliderClamping::Always);
                            if let Some(step) = step {
                                slider = slider.step_by(*step);
                            }
                            if c.integer {
                                slider = slider.integer();
                            }
                            let moved = ui.add(slider);
                            if moved.changed() {
                                changed = true;
                                // Taking hold of a playing slider stops the animation.
                                if playing == Some(i) && (moved.dragged() || moved.has_focus()) {
                                    playing = None;
                                }
                            }
                        }
                        ControlKind::Choice(items) => {
                            let Some(v) = values.get_mut(i) else { return };
                            let mut at = (*v).round().max(0.0) as usize;
                            let shown = items.get(at).map_or("", |c| c.0.as_str()).to_owned();
                            widgets::combo(ui, look, ("nb-manip", id, i), &shown, 130.0, |ui| {
                                for (k, (name, _)) in items.iter().enumerate() {
                                    if ui.selectable_label(at == k, name).clicked() {
                                        at = k;
                                    }
                                }
                            });
                            if at as f64 != *v {
                                *v = at as f64;
                                changed = true;
                            }
                        }
                    }
                });
            }
        });
    ui.add_space(6.0);
    if let Some(m) = s.cell_mut(id).and_then(|c| c.manip.as_mut()) {
        m.values = values;
        m.playing = playing;
    }
    if playing.is_some() {
        // The next frame is the first step of the animation.
        ui.ctx().request_repaint();
    }
    if changed {
        if let Some(job) = s.manip_changed(id) {
            out.jobs.push(job);
        }
    }
}

/// Most rasters kept as textures at once.
const MAX_TEXTURES: usize = 32;

type Textures = std::collections::HashMap<usize, (Arc<Vec<[u8; 3]>>, egui::TextureHandle)>;

/// The texture of a raster, uploaded once. The cells are kept with it, so their address names
/// them as long as the entry lives.
fn raster_texture(
    ctx: &egui::Context,
    w: usize,
    h: usize,
    rgb: &Arc<Vec<[u8; 3]>>,
) -> egui::TextureId {
    let key = Arc::as_ptr(rgb) as usize;
    let id = egui::Id::unique("nb-rasters");
    let found = ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Textures>(id)
            .get(&key)
            .map(|t| t.1.id())
    });
    if let Some(found) = found {
        return found;
    }
    let pixels = rgb
        .iter()
        .map(|c| Color32::from_rgb(c[0], c[1], c[2]))
        .collect();
    let image = egui::ColorImage::new([w, h], pixels);
    // A small grid is shown as cells, a fine one smoothly.
    let options = if w < 64 {
        egui::TextureOptions::NEAREST
    } else {
        egui::TextureOptions::LINEAR
    };
    let handle = ctx.load_texture("nb-raster", image, options);
    let texture = handle.id();
    ctx.data_mut(|d| {
        let all = d.get_temp_mut_or_default::<Textures>(id);
        if all.len() >= MAX_TEXTURES {
            all.clear();
        }
        all.insert(key, (rgb.clone(), handle));
    });
    texture
}

/// The colour scale to the right of the plot.
fn color_scale(painter: &egui::Painter, look: &Look, plot: Rect, bar: &ColorBar) {
    let p = &look.palette;
    let x = plot.right() + 10.0;
    let n = bar.colors.len().max(1);
    let step = plot.height() / n as f32;
    for (i, c) in bar.colors.iter().enumerate() {
        let bottom = plot.bottom() - step * i as f32;
        painter.rect_filled(
            Rect::from_min_max(pos2(x, bottom - step - 0.5), pos2(x + 12.0, bottom)),
            0.0,
            rgb(*c),
        );
    }
    for t in ticks(bar.lo, bar.hi, 5) {
        let y = plot.bottom() - ((t - bar.lo) / (bar.hi - bar.lo)) as f32 * plot.height();
        painter.text(
            pos2(x + 16.0, y),
            Align2::LEFT_CENTER,
            tick_label(t),
            eng::label(),
            color(p.text_secondary),
        );
    }
}

/// A picture label laid out as text; `v_z` has its `z` smaller and lowered.
fn label_galley(painter: &egui::Painter, text: &str, ink: Color32) -> std::sync::Arc<egui::Galley> {
    use egui::text::{LayoutJob, TextFormat};
    let font = eng::label();
    let mut job = LayoutJob::default();
    match abaco_symbolic::graphics::split_subscript(text) {
        Some((base, sub)) => {
            job.append(base, 0.0, TextFormat::simple(font.clone(), ink));
            let mut small = egui::FontId::new(font.size * 0.72, font.family.clone());
            small.size = small.size.max(8.0);
            job.append(
                sub,
                1.0,
                TextFormat {
                    valign: egui::Align::BOTTOM,
                    ..TextFormat::simple(small, ink)
                },
            );
        }
        None => job.append(text, 0.0, TextFormat::simple(font, ink)),
    }
    painter.layout_job(job)
}

/// Draws a `Graphics` value: axes, grid and the shapes, the way the SVG export lays them out.
fn picture(ui: &mut Ui, look: &Look, g: &GraphicsData) {
    let p = &look.palette;
    let top = if g.title.is_empty() { 12.0 } else { 28.0 };
    let aspect = g.aspect.unwrap_or(1.0 / 1.618_034).clamp(0.1, 10.0) as f32;
    // `AspectRatio` is the shape of the plot box, so the margins come on top of it; a tall box is
    // narrowed rather than stretched.
    // A colour scale takes its own margin on the right.
    let scale_w = if g.bar.is_some() { 56.0 } else { 0.0 };
    let mut plot_w = (ui.available_width().min(PICTURE_WIDTH) - 60.0 - scale_w).max(40.0);
    let mut plot_h = plot_w * aspect;
    if plot_h > 440.0 {
        plot_h = 440.0;
        plot_w = plot_h / aspect;
    }
    let plot_h = plot_h.max(80.0);
    // Centred in the card, so a narrow picture does not leave one empty half.
    let size = vec2(plot_w + 60.0 + scale_w, plot_h + top + 34.0);
    let off = ((ui.available_width() - size.x) / 2.0).max(0.0);
    let (slot, _) = ui.allocate_exact_size(vec2(size.x + off, size.y), Sense::hover());
    let outer = Rect::from_min_size(slot.min + vec2(off, 0.0), size);
    let painter = ui.painter_at(outer);
    painter.rect_filled(outer, CornerRadius::same(8), color(p.control_field_bg));
    let plot = Rect::from_min_max(
        pos2(outer.left() + 46.0, outer.top() + top),
        pos2(outer.right() - 14.0 - scale_w, outer.bottom() - 34.0),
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
    if g.axes && g.ticks {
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
    }
    if g.axes {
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
        let galley = label_galley(&painter, &g.x_label, color(p.text_secondary));
        let at = pos2(
            plot.center().x - galley.size().x / 2.0,
            outer.bottom() - 6.0 - galley.size().y,
        );
        painter.galley(at, galley, color(p.text_secondary));
    }
    if !g.y_label.is_empty() {
        // Turned a quarter to the left, centred on the plot, clear of the tick numbers.
        let galley = label_galley(&painter, &g.y_label, color(p.text_secondary));
        let size = galley.size();
        let centre = pos2(outer.left() + 4.0 + size.y / 2.0, plot.center().y);
        let at = pos2(centre.x - size.y / 2.0, centre.y + size.x / 2.0);
        painter.add(
            egui::epaint::TextShape::new(at, galley, color(p.text_secondary))
                .with_angle(-std::f32::consts::FRAC_PI_2),
        );
    }
    let inside = painter.with_clip_rect(plot);
    for item in &g.items {
        // Pure black (the default ink) would vanish on a dark window: use the text colour.
        let mut ink = if item.color.iter().all(|c| *c < 0.04) {
            color(p.text_primary)
        } else {
            rgb(item.color)
        };
        if let Some(o) = item.opacity {
            ink = ink.gamma_multiply(o as f32);
        }
        let weight = (item.thickness as f32 * plot.width()).clamp(1.2, 8.0);
        let stroke = Stroke::new(weight, ink);
        match &item.shape {
            Shape::Image { w, h, rgb, a, b } => {
                let texture = raster_texture(ui.ctx(), *w, *h, rgb);
                // The first row of a raster is the bottom one.
                let uv = Rect::from_min_max(pos2(0.0, 1.0), pos2(1.0, 0.0));
                let rect = Rect::from_min_max(pos2(sx(a.0), sy(b.1)), pos2(sx(b.0), sy(a.1)));
                inside.image(texture, rect, uv, Color32::WHITE);
            }
            Shape::Line(pts) => {
                let pts: Vec<Pos2> = pts.iter().map(at).collect();
                if item.dash {
                    inside.extend(egui::Shape::dashed_line(
                        &pts,
                        stroke,
                        weight * 3.0 + 3.0,
                        weight * 2.0 + 3.0,
                    ));
                } else {
                    inside.add(egui::Shape::line(pts, stroke));
                }
            }
            Shape::Points(pts) => {
                let radius = item.point.map_or((weight * 1.6).max(2.5), |r| {
                    (r as f32 * plot.width()).max(2.0)
                });
                for q in pts {
                    inside.circle_filled(at(q), radius, ink);
                }
            }
            Shape::Polygon(pts) => {
                let pts: Vec<Pos2> = pts.iter().map(at).collect();
                let fill = match item.opacity {
                    Some(_) => ink,
                    None => ink.gamma_multiply(0.5),
                };
                inside.add(egui::Shape::convex_polygon(pts, fill, stroke));
            }
            Shape::Fill { top, base } => {
                // Strips between the curve and the baseline: correct for any curve shape.
                let fill = match item.opacity {
                    Some(_) => ink,
                    None => ink.gamma_multiply(0.5),
                };
                let mut mesh = egui::Mesh::default();
                let floor = sy(*base);
                for pair in top.windows(2) {
                    let (a, b) = (at(&pair[0]), at(&pair[1]));
                    let i = u32::try_from(mesh.vertices.len()).unwrap_or(0);
                    mesh.colored_vertex(a, fill);
                    mesh.colored_vertex(b, fill);
                    mesh.colored_vertex(pos2(b.x, floor), fill);
                    mesh.colored_vertex(pos2(a.x, floor), fill);
                    mesh.add_triangle(i, i + 1, i + 2);
                    mesh.add_triangle(i, i + 2, i + 3);
                }
                inside.add(egui::Shape::mesh(mesh));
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
                let fill = match item.opacity {
                    Some(_) => ink,
                    None => ink.gamma_multiply(0.5),
                };
                inside.rect(r, 0.0, fill, stroke, egui::StrokeKind::Middle);
            }
            Shape::Arrow { from, to, heads } => {
                let (p, q) = (at(from), at(to));
                inside.line_segment([p, q], stroke);
                for (tip, tail, size) in [(q, p, heads.1), (p, q, heads.0)] {
                    let Some(size) = size else { continue };
                    if let Some(h) = abaco_symbolic::graphics::arrow_head(
                        (f64::from(tip.x), f64::from(tip.y)),
                        (f64::from(tail.x), f64::from(tail.y)),
                        size * f64::from(plot.width()),
                    ) {
                        let corner = |v: (f64, f64)| pos2(v.0 as f32, v.1 as f32);
                        inside.add(egui::Shape::convex_polygon(
                            vec![corner(h[0]), corner(h[1]), corner(h[2])],
                            ink,
                            Stroke::NONE,
                        ));
                    }
                }
            }
            Shape::Text { s, at: pos, align } => {
                // The offset says where the point sits in the text: `{0, -1}` is its bottom.
                let anchor = Align2([
                    if align.0 < -0.5 {
                        Align::Min
                    } else if align.0 > 0.5 {
                        Align::Max
                    } else {
                        Align::Center
                    },
                    if align.1 < -0.5 {
                        Align::Max
                    } else if align.1 > 0.5 {
                        Align::Min
                    } else {
                        Align::Center
                    },
                ]);
                inside.text(at(pos), anchor, s, eng::body(), ink);
            }
        }
    }
    if let Some(bar) = &g.bar {
        color_scale(&painter, look, plot, bar);
    }
    if !g.legend.is_empty() {
        legend(&painter, look, plot, g);
    }
}

/// The legend box in the top-right corner of the plot.
fn legend(painter: &egui::Painter, look: &Look, plot: Rect, g: &GraphicsData) {
    let p = &look.palette;
    let row = 18.0;
    let widest = g
        .legend
        .iter()
        .map(|l| painter.layout_no_wrap(l.label.clone(), eng::label(), color(p.text_primary)))
        .map(|galley| galley.size().x)
        .fold(0.0_f32, f32::max);
    let width = (46.0 + widest).min(plot.width() * 0.9);
    let height = row * g.legend.len() as f32 + 8.0;
    let boxr = Rect::from_min_size(
        pos2(plot.right() - width - 8.0, plot.top() + 8.0),
        vec2(width, height),
    );
    painter.rect(
        boxr,
        CornerRadius::same(6),
        color(p.control_field_bg).gamma_multiply(0.92),
        Stroke::new(1.0, color(p.border_default)),
        egui::StrokeKind::Inside,
    );
    for (i, entry) in g.legend.iter().enumerate() {
        let y = boxr.top() + 4.0 + row * (i as f32 + 0.5);
        let ink = if entry.color.iter().all(|c| *c < 0.04) {
            color(p.text_primary)
        } else {
            rgb(entry.color)
        };
        let stroke = Stroke::new(2.4, ink);
        let (a, b) = (pos2(boxr.left() + 8.0, y), pos2(boxr.left() + 26.0, y));
        if entry.dash {
            painter.extend(egui::Shape::dashed_line(&[a, b], stroke, 5.0, 3.0));
        } else {
            painter.line_segment([a, b], stroke);
        }
        painter.text(
            pos2(boxr.left() + 32.0, y),
            Align2::LEFT_CENTER,
            &entry.label,
            eng::label(),
            color(p.text_primary),
        );
    }
}

// --- Status bar ---------------------------------------------------------------------------------

pub fn status(ui: &mut Ui, look: &Look, app: &App) {
    let p = &look.palette;
    let s = &app.notebook;
    eng::status_bar(
        ui,
        |ui| {
            ui.label(
                RichText::new(trf("Cells: {}", &[&s.cells.len().to_string()]))
                    .color(color(p.text_secondary)),
            );
            ui.label(RichText::new("·").color(color(p.text_tertiary)));
            if app.notebook_lost {
                ui.label(
                    RichText::new(tr("The symbolic kernel stopped"))
                        .color(color(p.status_danger_fg)),
                );
            } else if s.running {
                ui.label(RichText::new(tr("Evaluating…")).color(color(p.accent_text)));
            } else if let Some(took) = s.last_run {
                let time = crate::panels::duration_text(took);
                ui.label(
                    RichText::new(trf("Last cell: {}", &[&time])).color(color(p.text_secondary)),
                );
            } else {
                ui.label(RichText::new(tr("Ready")).color(color(p.text_secondary)));
            }
        },
        |ui| {
            ui.label(RichText::new(tr("Wolfram Language")).color(color(p.text_secondary)));
        },
    );
}

#[cfg(test)]
mod example_tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use std::time::{Duration, Instant};

    use abaco_app::notebook::engine::NotebookEngine;

    use super::*;

    #[test]
    fn every_example_fills_the_blank_cell_and_evaluates() {
        for code in EXAMPLES {
            let mut engine = NotebookEngine::spawn(|| {}).expect("spawn");
            let mut s = Session::new();
            assert!(is_blank(&s));
            let id = s.cells[0].id;
            let mut out = Out::default();
            run_example(&mut s, code, &mut out);
            assert!(!is_blank(&s), "the offer goes away once used");
            for job in out.jobs {
                engine.send(job).expect("worker is alive");
            }
            let deadline = Instant::now() + Duration::from_secs(30);
            while engine.in_flight() > 0 {
                for reply in engine.poll() {
                    if let Some(job) = s.apply(reply) {
                        engine.send(job).expect("worker is alive");
                    }
                }
                assert!(Instant::now() < deadline, "no answer to {code}");
                std::thread::sleep(Duration::from_millis(2));
            }
            let result = &s.cell(id).unwrap().result;
            assert!(matches!(result, CellResult::Value(_)), "{code}: {result:?}");
        }
    }
}
