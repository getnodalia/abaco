// SPDX-License-Identifier: MIT OR Apache-2.0
//! The document as a page: a title, numbered sections, the values a person chose in a row, and
//! formulas as they are written on paper with their results at the right. The selected cell shows
//! what was typed under its formula, with the units, the digits and the rest beside it.

use std::cell::RefCell;
use std::ops::Range;

use abaco_app::commands::Cmd;
use abaco_app::engine::{ErrorView, Outcome, Shown};
use abaco_app::formula::{self, Node};
use abaco_app::highlight::tokens;
use abaco_app::i18n::{tr, trf};
use abaco_app::reading::{self, capital, parts, value_node, Data, Line, Part};
use abaco_app::settings::ResultPlace;
use abaco_app::workbook::{CellState, Kind, Msg, Workbook};
use abaco_doc::CellId;
use egui::text::{LayoutJob, TextFormat};
use egui::{
    pos2, vec2, Align, Color32, CornerRadius, FontFamily, FontId, Id, Layout, Margin, Rect,
    Response, RichText, Sense, Shape, Stroke, Ui, UiBuilder,
};
use nodalia_theme::engineering::{self as eng, menu, Look};
use nodalia_theme::for_egui::color;

use crate::typeset::{self, Laid, Pen};
use crate::widgets::icon;
use crate::{plot, style};

/// The widest a page of formulas gets, at 100 %.
const PAGE: f32 = 860.0;
/// The room at the left of the page, where the formulas are numbered.
const MARGIN: f32 = 56.0;
/// Under this width the margins are narrow and formulas have no number.
const NARROW: f32 = 620.0;
/// Between the values of a row.
const COLUMN: f32 = 44.0;

/// What everything on the page is drawn with.
struct Sheet<'a> {
    look: &'a Look,
    /// 1 at 100 %.
    zoom: f32,
    digits: usize,
    /// Whether the margin has room for the numbers of the formulas.
    numbered: bool,
    /// Over and under a formula.
    air: f32,
    /// What to select in the cell being edited, and where its cursor was left.
    pick: RefCell<Option<(CellId, Range<usize>)>>,
    caret: RefCell<Option<(CellId, Range<usize>)>>,
}

impl Sheet<'_> {
    fn ink(&self) -> Color32 {
        color(self.look.palette.text_primary)
    }

    fn faint(&self) -> Color32 {
        color(self.look.palette.text_tertiary)
    }

    fn font(&self, size: f32) -> FontId {
        FontId::new(size * self.zoom, FontFamily::Proportional)
    }

    fn strong(&self, size: f32) -> FontId {
        FontId::new(size * self.zoom, FontFamily::Name(eng::SEMIBOLD.into()))
    }

    fn formula(&self, ui: &Ui) -> Pen {
        let size = 18.0 * self.zoom * f32::from(style::get(ui.ctx()).formula_size) / 100.0;
        Pen {
            size,
            family: FontFamily::Proportional,
            ink: self.ink(),
            unit: self.ink(),
        }
    }

    fn result(&self, ui: &Ui) -> Pen {
        let pen = self.formula(ui);
        Pen {
            size: pen.size * 0.96,
            family: FontFamily::Name(eng::SEMIBOLD.into()),
            unit: color(self.look.palette.accent_text),
            ..pen
        }
    }
}

/// Draws the page, at `zoom` percent.
pub fn show(ui: &mut Ui, wb: &mut Workbook, look: &Look, zoom: u16, msgs: &mut Vec<Msg>) {
    let zoom = f32::from(zoom.clamp(50, 200)) / 100.0;
    let full = ui.available_width();
    let numbered = full > NARROW;
    let margin = if numbered { MARGIN * zoom } else { 24.0 };
    let width = (full - margin * 2.0).min(PAGE * zoom).max(200.0);
    let left = ui.cursor().left() + margin + ((full - margin * 2.0 - width) / 2.0).max(0.0);
    let sheet = Sheet {
        look,
        zoom,
        digits: wb.digits,
        numbered,
        air: style::get(ui.ctx()).cell_spacing.points() * zoom,
        pick: RefCell::new(wb.pick.take()),
        caret: RefCell::new(None),
    };
    let top = ui.cursor().top() + 26.0 * zoom;
    let column = Rect::from_min_size(pos2(left, top), vec2(width, f32::INFINITY));
    let used = ui
        .scope_builder(UiBuilder::new().max_rect(column).id_salt("page"), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            page(ui, &sheet, wb, msgs);
            ui.min_rect().bottom()
        })
        .inner;
    if let Some(caret) = sheet.caret.take() {
        wb.caret = Some(caret);
    }
    // The cell may only be on the page in the next frame.
    wb.pick = sheet
        .pick
        .take()
        .filter(|(id, _)| wb.position(*id).is_some());
    ui.advance_cursor_after_rect(Rect::from_min_max(
        pos2(ui.min_rect().left(), top),
        pos2(ui.min_rect().left() + 1.0, used + 40.0 * zoom),
    ));
}

fn page(ui: &mut Ui, sheet: &Sheet, wb: &mut Workbook, msgs: &mut Vec<Msg>) {
    let selected = wb.selected;
    if let Some(id) = wb.focus.take() {
        ui.memory_mut(|m| m.request_focus(edit_id(id)));
        wb.selected = Some(id);
    }
    let mut placed: Vec<(CellId, Rect)> = Vec::with_capacity(wb.cells.len());
    let mut chapter = 0;
    let mut equation = 0;
    let mut intro = true;
    let mut at = 0;
    while at < wb.cells.len() {
        let run = wb.cells.iter().skip(at).take_while(|c| is_input(c)).count();
        if run > 0 {
            if let Some(cells) = wb.cells.get_mut(at..at + run) {
                inputs(ui, sheet, cells, selected, msgs, &mut placed);
            }
            at += run;
            continue;
        }
        let Some(cell) = wb.cells.get_mut(at) else {
            break;
        };
        let on = selected == Some(cell.id);
        let rect = match cell.kind {
            Kind::Math => math(ui, sheet, cell, on, &mut equation, msgs),
            Kind::Text => prose(ui, sheet, cell, on, &mut chapter, &mut intro, msgs),
        };
        placed.push((cell.id, rect));
        at += 1;
    }
    if let Some(id) = wb.reveal.take() {
        if let Some((_, rect)) = placed.iter().find(|(c, _)| *c == id) {
            ui.scroll_to_rect(rect.expand(24.0), None);
        }
    }
    ui.add_space(14.0 * sheet.zoom);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (cmd, name) in [
            (Cmd::AddMath, tr("Calculation")),
            (Cmd::AddText, tr("Text")),
        ] {
            let text = format!("+ {name}");
            if chip(ui, sheet.look, &text, false)
                .on_hover_text(cmd.translated())
                .clicked()
            {
                msgs.push(match cmd {
                    Cmd::AddText => Msg::AddText { after: None },
                    _ => Msg::AddMath { after: None },
                });
            }
        }
    });
}

fn edit_id(id: CellId) -> Id {
    Id::unique(("abaco-cell", id.0))
}

fn is_input(cell: &CellState) -> bool {
    cell.kind == Kind::Math
        && matches!(cell.outcome, Outcome::Ok { .. } | Outcome::Pending)
        && cell.reading.as_ref().is_some_and(|r| r.is_input())
}

// --- The values a person chose --------------------------------------------------------------------

/// A row of values: what each is, over the name and the number, and its slider beside it.
fn inputs(
    ui: &mut Ui,
    sheet: &Sheet,
    cells: &mut [CellState],
    selected: Option<CellId>,
    msgs: &mut Vec<Msg>,
    placed: &mut Vec<(CellId, Rect)>,
) {
    let z = sheet.zoom;
    let pen = sheet.formula(ui);
    let caption = sheet.font(12.5);
    let (left, right) = (ui.max_rect().left(), ui.max_rect().right());
    let mut x = left;
    let mut y = ui.cursor().top() + 4.0 * z;
    let height = 22.0 * z + pen.size * 1.5;
    let mut bottom = y;
    let mut edits: Vec<(CellId, String)> = Vec::new();
    for cell in cells.iter() {
        let Some(reading) = &cell.reading else {
            continue;
        };
        let on = selected == Some(cell.id);
        let mut whole = Rect::NOTHING;
        for (i, line) in reading.lines.iter().enumerate() {
            let Some(input) = &line.input else {
                continue;
            };
            let laid = typeset::layout(ui.painter(), &line.formula, &pen);
            let words = ui.painter().layout(
                capital(&line.note),
                caption.clone(),
                sheet.faint(),
                (180.0 * z).max(laid.width),
            );
            let bar = input.slider.map_or(0.0, |_| 146.0 * z);
            let width = words.size().x.max(laid.width + bar);
            if x > left && x + width > right {
                x = left;
                y = bottom + 14.0 * z;
            }
            let extra = (words.size().y - 18.0 * z).max(0.0);
            let rect = Rect::from_min_size(pos2(x, y), vec2(width, height + extra));
            let area = rect.expand2(vec2(10.0, 5.0) * z);
            // The slider is over the value, so the value takes its clicks first.
            let resp = ui.interact(
                area,
                ui.scope_id().with(("input", cell.id.0, i)),
                Sense::click(),
            );
            band(ui, sheet, area, on, resp.hovered());
            ui.painter().galley(rect.min, words, sheet.faint());
            let base = rect.bottom() - pen.size * 0.45;
            laid.paint(ui.painter(), pos2(x, base));
            describe(&resp, &line.formula, on);
            if let Some(range) = input.slider {
                let track = Rect::from_min_size(
                    pos2(x + laid.width + 22.0 * z, base - pen.size * 0.35 - 10.0),
                    vec2(124.0 * z, 20.0),
                );
                let id = ui.scope_id().with(("slider", cell.id.0, i));
                let name = line.name.as_deref().unwrap_or("");
                if let Some(v) = slider(ui, sheet.look, track, id, name, input.number, range) {
                    let step = (range.1 - range.0) / 100.0;
                    let text = reading::literal(v, &input.unit, step);
                    if cell.buffer == reading.source {
                        if let Some(new) = reading::splice(&reading.source, &input.at, &text) {
                            edits.push((cell.id, new));
                        }
                    }
                }
            }
            if resp.clicked() {
                pick(ui, cell.id, on, msgs);
            }
            whole = whole.union(area);
            bottom = bottom.max(rect.bottom());
            x += width + COLUMN * z;
        }
        placed.push((cell.id, whole));
    }
    for (id, new) in edits {
        if let Some(cell) = cells.iter_mut().find(|c| c.id == id) {
            if cell.buffer != new {
                cell.buffer = new;
                msgs.push(Msg::Edited(id));
            }
        }
    }
    ui.advance_cursor_after_rect(Rect::from_min_max(
        pos2(left, y),
        pos2(right, bottom + 6.0 * z),
    ));
    if let Some(cell) = cells.iter_mut().find(|c| selected == Some(c.id)) {
        ui.add_space(6.0 * z);
        workbench(ui, sheet, cell, msgs);
    }
    ui.add_space(12.0 * z);
    let y = ui.cursor().top();
    ui.painter().hline(
        left..=right,
        y,
        Stroke::new(1.0, color(sheet.look.palette.border_subtle)),
    );
    ui.add_space(8.0 * z);
}

/// A slider. Returns the number it was moved to.
fn slider(
    ui: &mut Ui,
    look: &Look,
    rect: Rect,
    id: Id,
    name: &str,
    value: f64,
    (from, to): (f64, f64),
) -> Option<f64> {
    let p = &look.palette;
    let resp = ui.interact(rect, id, Sense::click_and_drag());
    let step = (to - from) / 100.0;
    let mut moved = None;
    let (x0, x1) = (rect.left() + 8.0, rect.right() - 8.0);
    if let Some(at) = resp.interact_pointer_pos() {
        let t = f64::from(((at.x - x0) / (x1 - x0)).clamp(0.0, 1.0));
        moved = Some(from + ((to - from) * t / step).round() * step);
    }
    if resp.has_focus() {
        let by = ui.input(|i| {
            f64::from(i8::from(i.key_pressed(egui::Key::ArrowRight)))
                - f64::from(i8::from(i.key_pressed(egui::Key::ArrowLeft)))
        });
        if by != 0.0 {
            moved = Some((value + by * step).clamp(from, to));
        }
    }
    let t = ((moved.unwrap_or(value) - from) / (to - from)).clamp(0.0, 1.0) as f32;
    let y = rect.center().y;
    let x = x0 + (x1 - x0) * t;
    let painter = ui.painter();
    let track = |a: f32, b: f32| Rect::from_min_max(pos2(a, y - 2.0), pos2(b, y + 2.0));
    painter.rect_filled(track(x0, x1), 2.0, color(p.border_default));
    painter.rect_filled(track(x0, x), 2.0, color(p.accent_default));
    let radius = if resp.hovered() || resp.dragged() || resp.has_focus() {
        8.0
    } else {
        7.0
    };
    painter.circle(
        pos2(x, y),
        radius,
        color(p.surface_raised),
        Stroke::new(2.0, color(p.accent_default)),
    );
    resp.widget_info(|| egui::WidgetInfo::slider(true, value, name));
    moved.filter(|v| (v - value).abs() > step * 1e-6)
}

// --- Formulas -------------------------------------------------------------------------------------

/// A maths cell: its formulas, what a `plot` or a `table` gives, and its errors.
fn math(
    ui: &mut Ui,
    sheet: &Sheet,
    cell: &mut CellState,
    on: bool,
    equation: &mut usize,
    msgs: &mut Vec<Msg>,
) -> Rect {
    let z = sheet.zoom;
    let behind = ui.painter().add(Shape::Noop);
    let top = ui.cursor().top();
    let failed = matches!(cell.outcome, Outcome::Err { .. });
    let reading = cell
        .reading
        .as_deref()
        .filter(|r| !(failed && r.source != cell.buffer) && !cell.is_blank());
    match reading {
        Some(reading) => {
            for line in &reading.lines {
                if reading.data.is_some() && line.value.as_ref().is_some_and(|v| v.grid.is_some()) {
                    continue;
                }
                if let Some(holds) = line.holds {
                    check(ui, sheet, line, holds);
                    continue;
                }
                *equation += 1;
                formula_line(ui, sheet, line, *equation, failed);
            }
            if let Some(data) = &reading.data {
                let note = reading.lines.last().map_or("", |l| l.note.as_str());
                figure(ui, sheet, data, note);
            }
        }
        None if on => {}
        None if cell.is_blank() => {
            ui.add_space(8.0 * z);
            ui.label(
                RichText::new(tr("Empty calculation"))
                    .font(sheet.font(14.0))
                    .color(sheet.faint()),
            );
            ui.add_space(8.0 * z);
        }
        None => {
            let font = style::formula_font(ui.ctx());
            let job = highlight_job(sheet.look, &cell.buffer, &font, None, ui.available_width());
            ui.add_space(8.0 * z);
            ui.label(job);
            ui.add_space(4.0 * z);
        }
    }
    if let Outcome::Ok { warnings, .. } | Outcome::Err { warnings, .. } = &cell.outcome {
        for warning in warnings {
            notice_line(ui, sheet, "info", warning, false);
        }
    }
    if on {
        ui.add_space(4.0 * z);
        workbench(ui, sheet, cell, msgs);
        ui.add_space(8.0 * z);
    } else if let Outcome::Err { error, .. } = &cell.outcome {
        notice_line(ui, sheet, "warning", &error.message, true);
        ui.add_space(6.0 * z);
    }
    finish(ui, sheet, cell, behind, top, on, msgs)
}

/// The band behind a cell and the click that selects it.
fn finish(
    ui: &mut Ui,
    sheet: &Sheet,
    cell: &CellState,
    behind: egui::layers::ShapeIdx,
    top: f32,
    on: bool,
    msgs: &mut Vec<Msg>,
) -> Rect {
    let z = sheet.zoom;
    let column = ui.max_rect();
    let rect = Rect::from_min_max(
        pos2(column.left(), top),
        pos2(column.right(), ui.cursor().top()),
    );
    let area = rect.expand2(vec2(14.0 * z, 0.0));
    let mut hovered = false;
    if !on {
        let resp = ui.interact(
            area,
            ui.scope_id().with(("cell", cell.id.0)),
            Sense::click(),
        );
        hovered = resp.hovered();
        if resp.clicked() {
            pick(ui, cell.id, on, msgs);
        }
        let label = cell.title();
        resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::ListItem, true, false, label.clone())
        });
    }
    if let Some(fill) = band_fill(sheet, on, hovered) {
        ui.painter()
            .set(behind, Shape::rect_filled(area, 10.0 * z, fill));
    }
    rect
}

fn band_fill(sheet: &Sheet, on: bool, hovered: bool) -> Option<Color32> {
    let p = &sheet.look.palette;
    if on {
        Some(color(p.accent_subtle))
    } else if hovered {
        Some(color(p.control_bg_hover).gamma_multiply(0.5))
    } else {
        None
    }
}

fn band(ui: &Ui, sheet: &Sheet, area: Rect, on: bool, hovered: bool) {
    if let Some(fill) = band_fill(sheet, on, hovered) {
        ui.painter().rect_filled(area, 10.0 * sheet.zoom, fill);
    }
}

fn describe(resp: &Response, node: &Node, on: bool) {
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, on, node.plain()));
}

fn pick(ui: &Ui, id: CellId, on: bool, msgs: &mut Vec<Msg>) {
    if !on {
        msgs.push(Msg::Select(id));
    }
    // The editor takes the keyboard on the next frame.
    ui.memory_mut(|m| m.request_focus(edit_id(id)));
}

/// A formula with its number in the margin, what it is, and its result at the right.
fn formula_line(ui: &mut Ui, sheet: &Sheet, line: &Line, number: usize, failed: bool) {
    let z = sheet.zoom;
    let width = ui.available_width();
    let left = ui.max_rect().left();
    let painter = ui.painter().clone();
    let value = line
        .value
        .as_ref()
        .filter(|_| !line.literal && !failed)
        .map(|v| typeset::fit(&painter, &value_node(v), &sheet.result(ui), width * 0.6));
    let below = style::get(ui.ctx()).result_place == ResultPlace::Below;
    let beside = !below && value.as_ref().is_none_or(|v| v.width < width * 0.45);
    let taken = value
        .as_ref()
        .filter(|_| beside)
        .map_or(0.0, |v| v.width + 24.0 * z);
    let laid = typeset::fit(&painter, &line.formula, &sheet.formula(ui), width - taken);
    let words = (!line.note.is_empty()).then(|| {
        let mut job = LayoutJob::simple(
            line.note.clone(),
            sheet.font(13.0),
            color(sheet.look.palette.text_secondary),
            width,
        );
        job.wrap.max_rows = 4;
        painter.layout_job(job)
    });
    let after = left + laid.width + 28.0 * z;
    let inline = words.as_ref().is_some_and(|w| {
        after + w.size().x + 16.0 * z <= left + width - taken && w.rows.len() == 1
    });
    let pad = sheet.air.max(4.0 * z);
    let right = value.as_ref().filter(|_| beside);
    let up = laid.up.max(right.map_or(0.0, |v| v.up));
    let down = laid.down.max(right.map_or(0.0, |v| v.down));
    let mut height = up + down + pad * 2.0;
    let top = ui.cursor().top();
    let base = top + pad + up;
    laid.paint(&painter, pos2(left, base));
    if sheet.numbered {
        let galley = painter.layout_no_wrap(number.to_string(), sheet.font(12.0), sheet.faint());
        let at = pos2(left - 42.0 * z, base - 4.0 * z - galley.size().y / 2.0);
        painter.galley(at, galley, sheet.faint());
    }
    if let Some(w) = words {
        let at = if inline {
            pos2(after, base - 4.0 * z - w.size().y / 2.0)
        } else {
            let y = top + height - pad * 0.5;
            height += w.size().y;
            pos2(left, y)
        };
        painter.galley(at, w, sheet.ink());
    }
    if let Some(v) = value {
        if beside {
            v.paint(&painter, pos2(left + width - v.width, base));
        } else {
            let y = top + height + v.up;
            height += v.height() + pad;
            let mark = painter.layout_no_wrap("=".into(), sheet.font(17.0), sheet.faint());
            let x = left + mark.size().x + 8.0 * z;
            painter.galley(pos2(left, y - 14.0 * z), mark, sheet.faint());
            v.paint(&painter, pos2(x, y));
        }
    }
    if let Some(text) = line.value.as_ref().and_then(cut_text) {
        let galley = painter.layout_no_wrap(text, sheet.font(11.5), sheet.faint());
        let at = pos2(left + width - galley.size().x, top + height - pad * 0.5);
        height += galley.size().y;
        painter.galley(at, galley, sheet.faint());
    }
    ui.allocate_exact_size(vec2(width, height), Sense::hover());
}

/// A condition: a mark that says whether it holds, and what it is about.
fn check(ui: &mut Ui, sheet: &Sheet, line: &Line, holds: bool) {
    let z = sheet.zoom;
    let p = &sheet.look.palette;
    let width = ui.available_width();
    let painter = ui.painter().clone();
    let small = Pen {
        size: sheet.formula(ui).size * 0.82,
        ink: color(p.text_secondary),
        unit: color(p.text_secondary),
        ..sheet.formula(ui)
    };
    let laid = typeset::fit(&painter, &line.formula, &small, width * 0.5);
    let ink = color(if holds {
        p.status_success_fg
    } else {
        p.status_danger_fg
    });
    let side = 24.0 * z;
    let room = width - side - 12.0 * z - laid.width - 24.0 * z;
    let text = if line.note.is_empty() {
        tr(if holds { "Holds" } else { "Does not hold" }).to_owned()
    } else {
        capital(&line.note)
    };
    let words = painter.layout(text, sheet.font(14.5), sheet.ink(), room.max(80.0));
    let height = words.size().y.max(laid.height()).max(side) + sheet.air.max(4.0 * z) * 2.0;
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let mark = Rect::from_center_size(
        pos2(rect.left() + side / 2.0, rect.center().y),
        vec2(side, side),
    );
    painter.circle_filled(mark.center(), side / 2.0, ink);
    let name = if holds { "check" } else { "close" };
    if let Some(glyph) = nodalia_theme::icons::get(name) {
        nodalia_theme::icons::paint(
            &painter,
            mark.shrink(5.5 * z),
            glyph,
            nodalia_theme::icons::Style::bold(color(p.surface_panel)),
        );
    }
    let y = rect.center().y - words.size().y / 2.0;
    painter.galley(pos2(mark.right() + 12.0 * z, y), words, sheet.ink());
    let at = Rect::from_min_max(pos2(rect.right() - laid.width, rect.top()), rect.max);
    laid.paint_in(&painter, at);
}

/// What a value too big to be drawn whole says under it.
fn cut_text(shown: &Shown) -> Option<String> {
    let grid = shown.grid.as_ref()?;
    (grid.shown_rows < grid.rows || grid.shown_cols < grid.cols).then(|| {
        trf(
            "{}, showing the first {} × {}",
            &[
                &format!("{} × {}", grid.rows, grid.cols),
                &grid.shown_rows.to_string(),
                &grid.shown_cols.to_string(),
            ],
        )
    })
}

/// The chart or the table of a cell.
fn figure(ui: &mut Ui, sheet: &Sheet, data: &Data, note: &str) {
    let z = sheet.zoom;
    ui.add_space(6.0 * z);
    let room = plot::Room {
        look: sheet.look,
        zoom: z,
        note,
    };
    if data.chart {
        plot::chart(ui, &room, data);
    } else {
        plot::table(ui, &room, data);
    }
    ui.add_space(8.0 * z);
}

/// One line with an icon: an error, or a warning of a cell that still has a value.
fn notice_line(ui: &mut Ui, sheet: &Sheet, name: &str, text: &str, danger: bool) {
    let p = &sheet.look.palette;
    let ink = color(if danger {
        p.status_danger_fg
    } else {
        p.status_warning_fg
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        icon(ui, name, 14.0 * sheet.zoom, ink);
        ui.add(
            egui::Label::new(RichText::new(text).font(sheet.font(13.0)).color(ink))
                .wrap()
                .selectable(false),
        );
    });
}

fn error_box(ui: &mut Ui, sheet: &Sheet, error: &ErrorView) {
    let ink = color(sheet.look.palette.status_danger_fg);
    ui.horizontal_wrapped(|ui| {
        icon(ui, "warning", 14.0, ink);
        if let Some((line, column)) = error.position {
            ui.label(
                RichText::new(trf(
                    "Line {}, column {}",
                    &[&line.to_string(), &column.to_string()],
                ))
                .font(eng::label())
                .color(ink),
            );
        }
        ui.label(RichText::new(&error.message).font(eng::body()).color(ink));
    });
}

// --- The selected cell ----------------------------------------------------------------------------

/// What was typed in the selected cell, to edit it, and the island with what can be done to it.
fn workbench(ui: &mut Ui, sheet: &Sheet, cell: &mut CellState, msgs: &mut Vec<Msg>) {
    let look = sheet.look;
    let p = &look.palette;
    let id = cell.id;
    let math = cell.kind == Kind::Math;
    // The island is as wide as it was in the last frame.
    let key = Id::unique("abaco-cell-tools");
    let tools = ui.data(|d| d.get_temp::<f32>(key)).unwrap_or(300.0);
    let full = ui.available_width();
    let beside = math && full - tools > 260.0;
    let width = if beside { full - tools - 10.0 } else { full };
    let span = match &cell.outcome {
        Outcome::Err { error, .. } => error.span,
        _ => None,
    };
    let font = if math {
        style::formula_font(ui.ctx())
    } else {
        sheet.font(14.0)
    };
    let mut changed = false;
    let edit = |ui: &mut Ui, cell: &mut CellState, changed: &mut bool| {
        egui::Frame::NONE
            .fill(color(p.surface_panel))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(10, 7))
            .show(ui, |ui| {
                ui.set_width(width - 20.0);
                let mut layouter = |ui: &Ui, text: &dyn egui::TextBuffer, wrap: f32| {
                    let job = if math {
                        highlight_job(look, text.as_str(), &font, span, wrap)
                    } else {
                        LayoutJob::simple(
                            text.as_str().to_owned(),
                            font.clone(),
                            color(p.text_primary),
                            wrap,
                        )
                    };
                    ui.fonts_mut(|f| f.layout_job(job))
                };
                let hint = if math {
                    tr("Type a formula, for example 9.81 m/s^2 * 80 kg")
                } else {
                    tr("Write a note. Start a line with # for a heading.")
                };
                select(ui, sheet, id, &cell.buffer);
                let shown = egui::TextEdit::multiline(&mut cell.buffer)
                    .id(edit_id(id))
                    .font(font.clone())
                    .frame(egui::Frame::NONE)
                    .desired_rows(1)
                    .desired_width(f32::INFINITY)
                    .hint_text(hint)
                    .layouter(&mut layouter)
                    .show(ui);
                *changed = shown.response.changed();
                if let Some(range) = shown.cursor_range {
                    let ends = [range.primary, range.secondary]
                        .map(|c| byte_at(&cell.buffer, usize::from(c.index)));
                    let at = ends[0].min(ends[1])..ends[0].max(ends[1]);
                    sheet.caret.replace(Some((id, at)));
                }
            });
    };
    if beside {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            edit(ui, cell, &mut changed);
            tools_island(ui, sheet, cell, key, msgs);
        });
    } else {
        edit(ui, cell, &mut changed);
        ui.add_space(6.0);
        ui.with_layout(Layout::top_down(Align::Max), |ui| {
            tools_island(ui, sheet, cell, key, msgs);
        });
    }
    if let Outcome::Err { error, .. } = &cell.outcome {
        ui.add_space(6.0);
        error_box(ui, sheet, error);
    }
    if changed {
        msgs.push(Msg::Edited(id));
    }
}

/// Where the character `index` of `text` starts, in bytes.
fn byte_at(text: &str, index: usize) -> usize {
    text.char_indices()
        .nth(index)
        .map_or(text.len(), |(b, _)| b)
}

/// Selects in the cell what the toolbar just wrote for a person to type over.
fn select(ui: &Ui, sheet: &Sheet, id: CellId, text: &str) {
    let mut pick = sheet.pick.borrow_mut();
    let Some((_, range)) = pick.take_if(|(at, _)| *at == id) else {
        return;
    };
    let place = |byte: usize| {
        let count = text.get(..byte).unwrap_or(text).chars().count();
        egui::text::CCursor::new(count)
    };
    let mut state = egui::TextEdit::load_state(ui.ctx(), edit_id(id)).unwrap_or_default();
    state
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::two(
            place(range.start),
            place(range.end),
        )));
    state.store(ui.ctx(), edit_id(id));
    ui.memory_mut(|m| m.request_focus(edit_id(id)));
}

/// The units and digits of a result, copying it, and what is done to the cell.
fn tools_island(ui: &mut Ui, sheet: &Sheet, cell: &mut CellState, key: Id, msgs: &mut Vec<Msg>) {
    let look = sheet.look;
    let p = &look.palette;
    let out = egui::Frame::NONE
        .fill(color(p.surface_raised))
        .stroke(Stroke::new(1.0, color(p.border_subtle)))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                island_row(ui, sheet, cell, msgs);
            });
        });
    let width = out.response.rect.width();
    if ui.data(|d| d.get_temp::<f32>(key)) != Some(width) {
        ui.data_mut(|d| d.insert_temp(key, width));
        ui.ctx().request_repaint();
    }
}

fn island_row(ui: &mut Ui, sheet: &Sheet, cell: &mut CellState, msgs: &mut Vec<Msg>) {
    let look = sheet.look;
    let id = cell.id;
    let fresh = cell
        .reading
        .as_deref()
        .filter(|r| r.source == cell.buffer && r.data.is_none())
        .and_then(|r| r.lines.last())
        .filter(|l| l.value.is_some())
        .cloned();
    let mut rewritten: Option<String> = None;
    if let Some(line) = &fresh {
        let current = match (
            &line.input,
            line.value.as_ref().and_then(|v| v.parts.as_ref()),
        ) {
            (Some(input), _) => input.unit.clone(),
            (None, Some((_, unit))) => unit.clone(),
            _ => String::new(),
        };
        if !line.units.is_empty() && !current.is_empty() {
            let mut asked = None;
            unit_chips(ui, look, &line.units, &current, &mut asked);
            if let Some(unit) = asked {
                rewritten = match &line.input {
                    Some(input) => reading::convert(input, unit)
                        .and_then(|text| reading::splice(&cell.buffer, &input.at, &text)),
                    None => reading::splice(&cell.buffer, &line.unit_at, &format!(" -> {unit}")),
                };
            }
            rule(ui, look);
        }
        if line.input.is_none() {
            let text = trf("{} digits", &[&sheet.digits.to_string()]);
            let resp = chip(ui, look, &text, false);
            menu::popup(egui::Popup::menu(&resp), look).show(|ui| {
                ui.set_width(150.0);
                for n in [3, 4, 5, 6, 8, 10, 12] {
                    let label = trf("{} digits", &[&n.to_string()]);
                    let item = menu::Item::new(&label).checked(n == sheet.digits);
                    if menu::item(ui, look, &item).clicked() {
                        msgs.push(Msg::SetDigits(n));
                        ui.close();
                    }
                }
            });
        }
        if chip(ui, look, tr("Copy"), false).clicked() {
            if let Some(value) = &line.value {
                let text = abaco_app::region::shown(&value.text);
                ui.ctx().copy_text(text);
            }
        }
    }
    let resp = crate::widgets::icon_button(ui, look, "more-horizontal", tr("More"), 26.0, false);
    menu::popup(egui::Popup::menu(&resp), look).show(|ui| {
        ui.set_width(220.0);
        if let Some(input) = fresh.as_ref().and_then(|l| l.input.as_ref()) {
            let item = menu::Item::new(tr("Slider"))
                .icon("math-slider")
                .checked(input.slider.is_some());
            if menu::item(ui, look, &item).clicked() {
                rewritten = reading::toggle_slider(&cell.buffer, input);
                ui.close();
            }
            menu::separator(ui, look);
        }
        for (cmd, msg) in [
            (Cmd::MoveUp, Msg::MoveUp(id)),
            (Cmd::MoveDown, Msg::MoveDown(id)),
            (Cmd::Duplicate, Msg::Duplicate(id)),
            (Cmd::DeleteCell, Msg::Remove(id)),
        ] {
            let shortcut = cmd.shortcut_label(cfg!(target_os = "macos"));
            let mut item = menu::Item::new(cmd.translated()).gutter();
            if let Some(name) = cmd.icon() {
                item = item.icon(name);
            }
            if let Some(s) = &shortcut {
                item = item.shortcut(s);
            }
            if menu::item(ui, look, &item).clicked() {
                msgs.push(msg);
                ui.close();
            }
        }
    });
    if let Some(new) = rewritten.filter(|new| *new != cell.buffer) {
        cell.buffer = new;
        msgs.push(Msg::Edited(id));
    }
}

/// The unit in use, the first two others, and the rest in a menu.
fn unit_chips(
    ui: &mut Ui,
    look: &Look,
    units: &[&'static str],
    current: &str,
    asked: &mut Option<&'static str>,
) {
    let resp = chip(ui, look, &formula::unit_text(current), true);
    let others: Vec<&'static str> = units.iter().copied().filter(|u| *u != current).collect();
    if others.len() > 2 {
        menu::popup(egui::Popup::menu(&resp), look).show(|ui| {
            ui.set_width(120.0);
            for unit in units {
                let label = formula::unit_text(unit);
                let item = menu::Item::new(&label).checked(*unit == current);
                if menu::item(ui, look, &item).clicked() {
                    *asked = Some(unit);
                    ui.close();
                }
            }
        });
    }
    for unit in others.iter().take(2) {
        if chip(ui, look, &formula::unit_text(unit), false).clicked() {
            *asked = Some(unit);
        }
    }
}

fn rule(ui: &mut Ui, look: &Look) {
    let (rect, _) = ui.allocate_exact_size(vec2(9.0, 26.0), Sense::hover());
    ui.painter().vline(
        rect.center().x,
        rect.y_range().shrink(5.0),
        Stroke::new(1.0, color(look.palette.border_default)),
    );
}

/// A small text button without a frame.
pub fn chip(ui: &mut Ui, look: &Look, text: &str, on: bool) -> Response {
    let p = &look.palette;
    let font = if on {
        FontId::new(12.5, FontFamily::Name(eng::SEMIBOLD.into()))
    } else {
        eng::body()
    };
    let ink = color(if on { p.text_primary } else { p.text_secondary });
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, ink);
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 18.0, 26.0), Sense::click());
    let fill = if on {
        color(p.accent_subtle)
    } else if resp.hovered() || resp.has_focus() {
        color(p.control_bg_hover)
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 7.0, fill);
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, ink);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    resp
}

// --- Text -----------------------------------------------------------------------------------------

/// A text cell. Before the first section its words are the introduction of the document.
#[allow(clippy::too_many_arguments)]
fn prose(
    ui: &mut Ui,
    sheet: &Sheet,
    cell: &mut CellState,
    on: bool,
    chapter: &mut usize,
    intro: &mut bool,
    msgs: &mut Vec<Msg>,
) -> Rect {
    let z = sheet.zoom;
    let p = &sheet.look.palette;
    let behind = ui.painter().add(Shape::Noop);
    let top = ui.cursor().top();
    let width = ui.available_width();
    let text = if cell.shown.is_empty() {
        &cell.buffer
    } else {
        &cell.shown
    };
    let label = |ui: &mut Ui, job: LayoutJob| {
        ui.add(egui::Label::new(job).selectable(false));
    };
    let list = parts(text);
    if list.is_empty() && !on {
        ui.add_space(6.0 * z);
        ui.label(
            RichText::new(tr("Empty text"))
                .font(sheet.font(14.0))
                .color(sheet.faint()),
        );
    }
    for (i, part) in list.iter().enumerate() {
        match part {
            Part::Title(t) => {
                let font = FontId::new(27.0 * z, FontFamily::Name(eng::BOLD.into()));
                label(
                    ui,
                    LayoutJob::simple((*t).to_owned(), font, sheet.ink(), width),
                );
                ui.add_space(6.0 * z);
            }
            Part::Heading(t) => {
                *chapter += 1;
                *intro = false;
                ui.add_space(if i == 0 { 14.0 } else { 18.0 } * z);
                let mut job = LayoutJob::default();
                job.wrap.max_width = width;
                let accent = color(p.accent_text);
                let font = sheet.strong(16.0);
                job.append(
                    &chapter.to_string(),
                    0.0,
                    TextFormat::simple(font.clone(), accent),
                );
                job.append(t, 12.0 * z, TextFormat::simple(font, sheet.ink()));
                label(ui, job);
                ui.add_space(8.0 * z);
            }
            Part::Bullet(t) => {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0 * z;
                    ui.label(
                        RichText::new("•")
                            .font(sheet.font(14.0))
                            .color(color(p.accent_text)),
                    );
                    let job = marked(sheet, t, sheet.ink(), ui.available_width());
                    label(ui, job);
                });
                ui.add_space(4.0 * z);
            }
            Part::Paragraph(t) => {
                let ink = if *intro {
                    color(p.text_secondary)
                } else {
                    sheet.ink()
                };
                // Lines longer than this are hard to follow.
                label(ui, marked(sheet, t, ink, width.min(680.0 * z)));
                ui.add_space(8.0 * z);
            }
        }
    }
    if on {
        ui.add_space(4.0 * z);
        workbench(ui, sheet, cell, msgs);
        ui.add_space(8.0 * z);
    }
    finish(ui, sheet, cell, behind, top, on, msgs)
}

/// Words with `code` and **strong** parts.
fn marked(sheet: &Sheet, text: &str, ink: Color32, wrap: f32) -> LayoutJob {
    let p = &sheet.look.palette;
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap;
    for (i, part) in text.split('`').enumerate() {
        if i % 2 == 1 {
            let mono = FontId::monospace(13.0 * sheet.zoom);
            job.append(part, 0.0, TextFormat::simple(mono, color(p.accent_text)));
            continue;
        }
        for (k, words) in part.split("**").enumerate() {
            let (font, ink) = if k % 2 == 1 {
                (sheet.strong(14.0), sheet.ink())
            } else {
                (sheet.font(14.0), ink)
            };
            job.append(
                words,
                0.0,
                TextFormat {
                    line_height: Some(21.0 * sheet.zoom),
                    ..TextFormat::simple(font, ink)
                },
            );
        }
    }
    job
}

/// A formula alone, for the panels: at most `width` wide.
pub fn formula(ui: &mut Ui, node: &Node, pen: &Pen, width: f32) -> Rect {
    let laid: Laid = typeset::fit(ui.painter(), node, pen, width);
    let (rect, resp) = ui.allocate_exact_size(vec2(laid.width, laid.height()), Sense::hover());
    laid.paint_in(ui.painter(), rect);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, node.plain()));
    rect
}

/// `text` as a layout job: tokens coloured, and the part the error points at underlined.
pub fn highlight_job(
    look: &Look,
    text: &str,
    font: &egui::FontId,
    span: Option<(usize, usize)>,
    wrap: f32,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap;
    let cuts: Vec<usize> = span
        .into_iter()
        .flat_map(|(a, b)| [a, b])
        .filter(|c| *c <= text.len() && text.is_char_boundary(*c))
        .collect();
    let (from, to) = span.unwrap_or((0, 0));
    let danger = Stroke::new(1.5, color(look.palette.status_danger_fg));
    for (range, token) in tokens(text) {
        let mut pieces: Vec<Range<usize>> = Vec::new();
        let mut start = range.start;
        let mut inner: Vec<usize> = cuts
            .iter()
            .copied()
            .filter(|c| *c > range.start && *c < range.end)
            .collect();
        inner.sort_unstable();
        for cut in inner {
            pieces.push(start..cut);
            start = cut;
        }
        pieces.push(start..range.end);
        for piece in pieces {
            let Some(slice) = text.get(piece.clone()) else {
                continue;
            };
            let bad = span.is_some() && piece.start >= from && piece.end <= to.max(from + 1);
            job.append(
                slice,
                0.0,
                TextFormat {
                    font_id: font.clone(),
                    color: style::token_ink(look, token),
                    underline: if bad { danger } else { Stroke::NONE },
                    ..Default::default()
                },
            );
        }
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;
    use nodalia_theme::{Accent, Mode};

    fn look() -> Look {
        Look::new(Mode::Light.palette_with(Accent::Abaco))
    }

    #[test]
    fn the_highlighted_job_holds_the_text_exactly() {
        for text in [
            "",
            "L = 2.5 m  # length",
            "x = [1, 2; 3, 4]\ny = 5 km -> mi",
            "é = 3 µm",
        ] {
            let job = highlight_job(&look(), text, &eng::value_font(), None, 400.0);
            assert_eq!(job.text, text);
        }
    }

    #[test]
    fn only_the_span_an_error_points_at_is_underlined() {
        let text = "a = 1 m + 2 s";
        let job = highlight_job(&look(), text, &eng::value_font(), Some((6, 13)), 400.0);
        assert_eq!(job.text, text);
        let underlined: String = job
            .sections
            .iter()
            .filter(|s| s.format.underline != Stroke::NONE)
            .map(|s| &job.text[s.byte_range.start.0..s.byte_range.end.0])
            .collect();
        assert_eq!(underlined, "m + 2 s");
    }

    #[test]
    fn a_span_that_is_not_on_a_char_boundary_is_ignored() {
        // A stale span from before an edit may cut a character in two.
        let text = "é = 1";
        let job = highlight_job(&look(), text, &eng::value_font(), Some((1, 3)), 400.0);
        assert_eq!(job.text, text);
    }

    #[test]
    fn a_text_has_a_title_sections_points_and_paragraphs() {
        assert_eq!(
            parts("# Beam\nSteel,\nfixed.\n\nLoaded.\n## Data\n- one\n#no"),
            [
                Part::Title("Beam"),
                Part::Paragraph("Steel,\nfixed.".into()),
                Part::Paragraph("Loaded.".into()),
                Part::Heading("Data"),
                Part::Bullet("one"),
                Part::Paragraph("#no".into()),
            ]
        );
    }

    #[test]
    fn strong_and_code_marks_are_not_shown() {
        let sheet = Sheet {
            look: &look(),
            zoom: 1.0,
            digits: 6,
            numbered: true,
            air: 8.0,
            pick: RefCell::new(None),
            caret: RefCell::new(None),
        };
        let job = marked(
            &sheet,
            "it works at **70.3 MPa**, see `n`",
            Color32::BLACK,
            400.0,
        );
        assert_eq!(job.text, "it works at 70.3 MPa, see n");
    }
}
