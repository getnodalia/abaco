// SPDX-License-Identifier: MIT OR Apache-2.0
//! The panels around the document: the outline, the variables with the selected calculation worked
//! out, the units and constants with their converter, the document's settings and the status bar.

use std::time::Duration;

use abaco_app::catalog::{self, ConstantRow, UnitRow};
use abaco_app::commands::Cmd;
use abaco_app::engine::Outcome;
use abaco_app::formula::{self, Node};
use abaco_app::i18n::{tr, translate, trf};
use abaco_app::reading::{self, Part};
use abaco_app::sample::Example;
use abaco_app::settings::{Settings, SidePanel};
use abaco_app::workbook::{Kind, Msg, Workbook};
use abaco_doc::CellId;
use egui::{vec2, RichText, Ui};
use nodalia_theme::engineering::{self as eng, layout, Look};
use nodalia_theme::for_egui::color;

use crate::app::Pending;
use crate::typeset::{self, Pen};

/// What the units panel remembers between frames.
pub struct UnitsState {
    pub search: String,
    pub convert_from: String,
    pub convert_to: String,
    units: Vec<UnitRow>,
    categories: Vec<String>,
    constants: Option<(usize, Vec<ConstantRow>)>,
}

impl Default for UnitsState {
    fn default() -> UnitsState {
        UnitsState {
            search: String::new(),
            convert_from: "5 km".to_owned(),
            convert_to: String::new(),
            units: catalog::units(),
            categories: catalog::categories(),
            constants: None,
        }
    }
}

// --- Outline ------------------------------------------------------------------------------------

/// A line of the outline.
#[derive(Debug, PartialEq)]
struct Entry {
    cell: CellId,
    /// The place of its cell in the document.
    at: usize,
    level: usize,
    label: String,
    failed: bool,
}

/// The title and the sections of the document. One that has none is listed by its cells.
fn entries(wb: &Workbook) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut chapter = 0;
    for (at, cell) in wb.cells.iter().enumerate() {
        if cell.kind != Kind::Text {
            continue;
        }
        for part in reading::parts(&cell.buffer) {
            let (level, label) = match part {
                Part::Title(t) => (0, t.to_owned()),
                Part::Heading(t) => {
                    chapter += 1;
                    (1, format!("{chapter}  {t}"))
                }
                _ => continue,
            };
            out.push(Entry {
                cell: cell.id,
                at,
                level,
                label: label.replace(['`', '*'], ""),
                failed: false,
            });
        }
    }
    if chapter > 0 {
        return out;
    }
    wb.cells
        .iter()
        .enumerate()
        .map(|(at, cell)| {
            let title = cell.title();
            Entry {
                cell: cell.id,
                at,
                level: 1,
                label: if title.is_empty() {
                    tr("Empty cell").to_owned()
                } else {
                    title
                },
                failed: matches!(cell.outcome, Outcome::Err { .. }),
            }
        })
        .collect()
}

/// The sections of the document, straight on the window: a click goes to one.
pub fn outline(ui: &mut Ui, look: &Look, wb: &mut Workbook, msgs: &mut Vec<Msg>) {
    const ROW: f32 = 30.0;
    let p = look.palette;
    let list = entries(wb);
    let place = wb.selected.and_then(|id| wb.position(id));
    // The section the selected cell is in.
    let current = place.and_then(|at| list.iter().rposition(|e| e.at <= at));
    let mut picked = None;
    egui::ScrollArea::vertical()
        .id_salt("outline-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(14.0);
            for (i, entry) in list.iter().enumerate() {
                let (rect, resp) =
                    ui.allocate_exact_size(vec2(ui.available_width(), ROW), egui::Sense::click());
                let on = current == Some(i);
                resp.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::TreeItem, true, on, &entry.label)
                });
                let painter = ui.painter();
                let line = rect.left() + 6.0;
                painter.vline(
                    line,
                    rect.y_range(),
                    egui::Stroke::new(1.0, color(p.border_default)),
                );
                if on {
                    let bar = egui::Rect::from_center_size(
                        egui::pos2(line, rect.center().y),
                        vec2(3.0, 18.0),
                    );
                    painter.rect_filled(bar, 1.5, color(p.accent_default));
                }
                let ink = color(if entry.failed {
                    p.status_danger_fg
                } else if on || entry.level == 0 {
                    p.text_primary
                } else if resp.hovered() || resp.has_focus() {
                    p.accent_text
                } else {
                    p.text_secondary
                });
                let family = if on || entry.level == 0 {
                    eng::SEMIBOLD
                } else {
                    eng::MEDIUM
                };
                let mut job = egui::text::LayoutJob::simple_singleline(
                    entry.label.clone(),
                    egui::FontId::new(13.0, egui::FontFamily::Name(family.into())),
                    ink,
                );
                let x = line + 14.0 + entry.level as f32 * 6.0;
                job.wrap = egui::text::TextWrapping::truncate_at_width(rect.right() - x);
                let words = painter.layout_job(job);
                painter.galley(
                    egui::pos2(x, rect.center().y - words.size().y / 2.0),
                    words,
                    ink,
                );
                if resp.clicked() {
                    picked = Some(entry.cell);
                }
            }
        });
    if let Some(id) = picked {
        wb.reveal = Some(id);
        msgs.push(Msg::Select(id));
    }
}

// --- Side panel ---------------------------------------------------------------------------------

/// What the side panel keeps between frames.
#[derive(Default)]
pub struct VariablesState {
    /// `Some` while the search is open.
    search: Option<String>,
}

/// The islands at the right of the page. True when the panel shown changed.
#[allow(clippy::too_many_arguments)]
pub fn side(
    ui: &mut Ui,
    look: &Look,
    rect: egui::Rect,
    settings: &mut Settings,
    units: &mut UnitsState,
    variables: &mut VariablesState,
    wb: &mut Workbook,
    msgs: &mut Vec<Msg>,
) -> bool {
    let mut closed = false;
    let digits = settings.significant_digits;
    match settings.side_panel {
        SidePanel::Variables => {
            let rows = variable_rows(wb);
            let search = if variables.search.is_some() {
                40.0
            } else {
                0.0
            };
            // As tall as what it lists, up to a little over half.
            let wants = layout::PANEL_HEADER + 26.0 + search + rows.len().max(2) as f32 * VAR_ROW;
            let share = wants.min(rect.height() * 0.55);
            let (top, rest) = rect.split_top_bottom_at_y(rect.top() + share);
            crate::ui::island(ui, look, top, "variables", |ui| {
                variables_panel(ui, look, variables, &rows, wb, msgs);
            });
            let below = rest.with_min_y(rest.top() + layout::GAP);
            crate::ui::island(ui, look, below, "steps", |ui| steps_panel(ui, look, wb));
        }
        SidePanel::Units => crate::ui::island(ui, look, rect, "units", |ui| {
            closed = closable(ui, look, tr("Units and constants"));
            units_panel(ui, look, digits, units, wb, msgs);
        }),
        SidePanel::Document => crate::ui::island(ui, look, rect, "settings", |ui| {
            closed = closable(ui, look, tr("Document settings"));
            document_panel(ui, look, wb, msgs);
        }),
    }
    if closed {
        settings.side_panel = SidePanel::Variables;
    }
    closed
}

/// A heading with a button that goes back to the variables.
fn closable(ui: &mut Ui, look: &Look, title: &str) -> bool {
    let mut closed = false;
    eng::panel_header(ui, look, title, |ui| {
        closed = crate::widgets::icon_button(ui, look, "close", tr("Close"), 26.0, false).clicked();
    });
    ui.add_space(4.0);
    closed
}

const VAR_ROW: f32 = 30.0;

/// Something the document gives a value to.
struct Variable {
    cell: CellId,
    name: String,
    note: String,
    value: String,
}

fn variable_rows(wb: &Workbook) -> Vec<Variable> {
    let mut out = Vec::new();
    for cell in &wb.cells {
        let Some(reading) = &cell.reading else {
            continue;
        };
        if matches!(cell.outcome, Outcome::Err { .. }) {
            continue;
        }
        for line in &reading.lines {
            let (Some(name), Some(value)) = (&line.name, &line.value) else {
                continue;
            };
            let value = match (&value.grid, &value.parts) {
                (Some(g), _) => format!("{} × {}", g.rows, g.cols),
                (None, Some((n, unit))) => format!(
                    "{} {}",
                    abaco_app::region::shown(n).replace('-', "−"),
                    formula::unit_text(unit)
                ),
                (None, None) => abaco_app::region::shown(&value.text),
            };
            out.push(Variable {
                cell: cell.id,
                name: name.clone(),
                note: reading::capital(&line.note),
                value,
            });
        }
    }
    out
}

fn variables_panel(
    ui: &mut Ui,
    look: &Look,
    st: &mut VariablesState,
    rows: &[Variable],
    wb: &mut Workbook,
    msgs: &mut Vec<Msg>,
) {
    let p = look.palette;
    let mut opened = false;
    eng::panel_header(ui, look, tr("Variables"), |ui| {
        let on = st.search.is_some();
        let icon = if on { "close" } else { "search" };
        let label = if on {
            tr("Close")
        } else {
            tr("Search variables")
        };
        if crate::widgets::icon_button(ui, look, icon, label, 26.0, false).clicked() {
            st.search = if on { None } else { Some(String::new()) };
            opened = !on;
        }
    });
    if let Some(text) = &mut st.search {
        let resp = search_field(ui, look, text, tr("Search variables"));
        if opened {
            resp.request_focus();
        }
        ui.add_space(6.0);
    }
    let needle = st.search.as_deref().unwrap_or("").trim().to_lowercase();
    let shown: Vec<&Variable> = rows
        .iter()
        .filter(|v| {
            needle.is_empty()
                || v.name.to_lowercase().contains(&needle)
                || v.note.to_lowercase().contains(&needle)
        })
        .collect();
    if shown.is_empty() {
        let text = if rows.is_empty() {
            tr("Give a value a name, as in L = 2 m, and it is listed here.")
        } else {
            tr("Nothing matches.")
        };
        quiet(ui, look, text);
        return;
    }
    egui::ScrollArea::vertical()
        .id_salt("variables-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for v in shown {
                let on = wb.selected == Some(v.cell);
                let (rect, resp) = ui
                    .allocate_exact_size(vec2(ui.available_width(), VAR_ROW), egui::Sense::click());
                let said = format!("{} = {}", v.name, v.value);
                resp.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::ListItem, true, on, &said)
                });
                if on || resp.hovered() {
                    let fill = if on {
                        p.accent_subtle
                    } else {
                        p.control_bg_hover
                    };
                    ui.painter()
                        .rect_filled(rect, layout::ROW_RADIUS, color(fill));
                }
                variable_row(ui, look, rect.shrink2(vec2(8.0, 0.0)), v);
                let resp = if v.note.is_empty() {
                    resp
                } else {
                    resp.on_hover_text(&v.note)
                };
                if resp.clicked() {
                    wb.reveal = Some(v.cell);
                    msgs.push(Msg::Select(v.cell));
                }
            }
        });
}

/// The name, what it is and its value at the right. The words give way first.
fn variable_row(ui: &Ui, look: &Look, rect: egui::Rect, v: &Variable) {
    let p = &look.palette;
    let painter = ui.painter();
    let cut = |text: &str, font: egui::FontId, ink: egui::Color32, room: f32| {
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(0.0));
        painter.layout_job(job)
    };
    let mid = rect.center().y;
    let pen = Pen {
        size: 15.0,
        family: egui::FontFamily::Proportional,
        ink: color(p.text_primary),
        unit: color(p.text_primary),
    };
    let name = typeset::fit(painter, &formula::name(&v.name), &pen, rect.width() * 0.4);
    name.paint(painter, egui::pos2(rect.left(), mid + 5.0));
    let ink = color(p.text_primary);
    let value = cut(&v.value, eng::value_font(), ink, rect.width() * 0.55);
    let x = rect.right() - value.size().x;
    painter.galley(egui::pos2(x, mid - value.size().y / 2.0), value, ink);
    let from = rect.left() + (name.width + 12.0).max(46.0);
    if x - from > 40.0 {
        let ink = color(p.text_tertiary);
        let words = cut(&v.note, eng::label(), ink, x - from - 12.0);
        painter.galley(egui::pos2(from, mid - words.size().y / 2.0), words, ink);
    }
}

pub(crate) fn quiet(ui: &mut Ui, look: &Look, text: &str) {
    egui::Frame::NONE
        .inner_margin(egui::Margin {
            left: 4,
            top: 2,
            ..egui::Margin::ZERO
        })
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(text)
                        .font(eng::body())
                        .color(color(look.palette.text_secondary)),
                )
                .selectable(false)
                .wrap(),
            );
        });
}

/// The selected calculation, from its formula to its result.
fn steps_panel(ui: &mut Ui, look: &Look, wb: &Workbook) {
    let p = &look.palette;
    let steps = wb
        .selected
        .and_then(|id| wb.cell(id))
        .filter(|c| !matches!(c.outcome, Outcome::Err { .. }))
        .and_then(|c| c.reading.as_deref())
        .and_then(|r| r.steps.as_ref());
    eng::panel_header(ui, look, tr("Step by step"), |ui| {
        if let Some(name) = steps.and_then(|s| s.name.as_deref()) {
            let pen = Pen {
                size: 15.0,
                family: egui::FontFamily::Proportional,
                ink: color(p.accent_text),
                unit: color(p.accent_text),
            };
            ui.add_space(4.0);
            crate::cells::formula(ui, &formula::name(name), &pen, 120.0);
        }
    });
    let Some(steps) = steps else {
        quiet(
            ui,
            look,
            tr("Select a calculation to see how its result comes out."),
        );
        return;
    };
    egui::ScrollArea::vertical()
        .id_salt("steps-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let width = ui.available_width() - 10.0;
            let pen = |ink, family: egui::FontFamily, size| Pen {
                size,
                family,
                ink,
                unit: ink,
            };
            let ink = color(p.text_primary);
            let plain = pen(ink, egui::FontFamily::Proportional, 16.0);
            let line = |ui: &mut Ui, node: &Node, pen: &Pen| {
                ui.horizontal(|ui| {
                    ui.add_space(4.0);
                    crate::cells::formula(ui, node, pen, width);
                });
            };
            let words = |ui: &mut Ui, text: &str| {
                ui.horizontal_wrapped(|ui| {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(text)
                            .font(eng::caption())
                            .color(color(p.text_tertiary)),
                    );
                });
            };
            let equals = |node: &Node| {
                Node::Row(vec![
                    Node::Text(formula::Style::Op, "=".into()),
                    Node::Space(0.25),
                    node.clone(),
                ])
            };
            ui.spacing_mut().item_spacing.y = 6.0;
            if !steps.note.is_empty() {
                words(ui, &reading::capital(&steps.note));
            }
            line(ui, &steps.formula, &plain);
            if let Some(node) = &steps.substituted {
                ui.add_space(4.0);
                words(ui, tr("Everything in SI units"));
                line(ui, &equals(node), &plain);
            }
            let strong = pen(
                color(p.accent_text),
                egui::FontFamily::Name(eng::SEMIBOLD.into()),
                16.0,
            );
            match &steps.result {
                Some(result) => {
                    line(ui, &equals(&steps.si), &plain);
                    line(ui, &equals(result), &strong);
                }
                None => line(ui, &equals(&steps.si), &strong),
            }
            ui.add_space(6.0);
        });
}

pub(crate) fn search_field(
    ui: &mut Ui,
    look: &Look,
    text: &mut String,
    hint: &str,
) -> egui::Response {
    let field = crate::widgets::field(look).show(ui, |ui| {
        ui.add(
            egui::TextEdit::singleline(text)
                .frame(egui::Frame::NONE)
                .font(eng::body())
                .hint_text(hint)
                .align(egui::Align2::LEFT_CENTER)
                .desired_width(f32::INFINITY),
        )
    });
    field.inner
}

fn units_panel(
    ui: &mut Ui,
    look: &Look,
    digits: usize,
    st: &mut UnitsState,
    wb: &Workbook,
    msgs: &mut Vec<Msg>,
) {
    let p = &look.palette;
    egui::ScrollArea::vertical()
        .id_salt("units-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            eng::panel_header(ui, look, tr("Convert"), |_| {});
            search_field(
                ui,
                look,
                &mut st.convert_from,
                tr("A quantity, for example 5 km"),
            );
            ui.add_space(4.0);
            search_field(ui, look, &mut st.convert_to, tr("To a unit (optional)"));
            ui.add_space(6.0);
            conversion(ui, look, st, digits);

            ui.add_space(10.0);
            eng::panel_header(ui, look, tr("Constants"), |_| {});
            if st.constants.as_ref().map(|c| c.0) != Some(digits) {
                st.constants = Some((digits, catalog::constants_table(digits)));
            }
            let can_insert = wb.selected.is_some();
            if let Some((_, rows)) = &st.constants {
                for row in rows {
                    let r = ui
                        .horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(row.name)
                                    .font(eng::value_font())
                                    .color(color(p.accent_text)),
                            );
                            ui.label(
                                RichText::new(translate(row.description))
                                    .font(eng::body())
                                    .color(color(p.text_secondary)),
                            );
                        })
                        .response
                        .interact(egui::Sense::click());
                    ui.label(
                        RichText::new(&row.value)
                            .font(eng::value_font())
                            .color(color(p.text_primary)),
                    );
                    ui.add_space(3.0);
                    if r.on_hover_text(tr("Click to insert in the selected cell"))
                        .clicked()
                        && can_insert
                    {
                        msgs.push(Msg::InsertIntoSelected(row.name.to_owned()));
                    }
                }
            }

            ui.add_space(10.0);
            eng::panel_header(ui, look, tr("Units"), |_| {});
            search_field(ui, look, &mut st.search, tr("Search units"));
            ui.add_space(4.0);
            let searching = !st.search.trim().is_empty();
            for category in &st.categories {
                let rows: Vec<&UnitRow> = st
                    .units
                    .iter()
                    .filter(|u| &u.category == category)
                    .filter(|u| {
                        !searching
                            || catalog::matches(
                                &st.search,
                                &[u.symbol, u.name, translate(u.name), category],
                            )
                    })
                    .collect();
                if rows.is_empty() {
                    continue;
                }
                egui::CollapsingHeader::new(
                    RichText::new(translate(category))
                        .font(eng::label())
                        .color(color(p.text_primary)),
                )
                .id_salt(("units", category))
                .open(searching.then_some(true))
                .show(ui, |ui| {
                    for u in rows {
                        let r = ui
                            .horizontal(|ui| {
                                ui.add_sized(
                                    vec2(56.0, 18.0),
                                    egui::Label::new(
                                        RichText::new(u.symbol)
                                            .font(eng::value_font())
                                            .color(color(p.accent_text)),
                                    ),
                                );
                                ui.label(
                                    RichText::new(translate(u.name))
                                        .font(eng::body())
                                        .color(color(p.text_secondary)),
                                );
                            })
                            .response
                            .interact(egui::Sense::click());
                        if r.on_hover_text(tr("Click to insert in the selected cell"))
                            .clicked()
                            && can_insert
                        {
                            msgs.push(Msg::InsertIntoSelected(u.symbol.to_owned()));
                        }
                    }
                });
            }
        });
}

fn conversion(ui: &mut Ui, look: &Look, st: &UnitsState, digits: usize) {
    let p = &look.palette;
    let from = st.convert_from.trim();
    if from.is_empty() {
        return;
    }
    let to = st.convert_to.trim();
    let outcome: Result<Vec<(String, String)>, String> = if to.is_empty() {
        catalog::convert_all(from, digits)
            .map(|rows| rows.into_iter().map(|(u, v)| (u.to_owned(), v)).collect())
    } else {
        catalog::convert(from, to, digits).map(|v| vec![(to.to_owned(), v)])
    };
    match outcome {
        Err(message) if message.is_empty() => {}
        Err(message) => {
            ui.label(
                RichText::new(message)
                    .font(eng::body())
                    .color(color(p.status_danger_fg)),
            );
        }
        Ok(rows) => {
            egui::Grid::new("conversions")
                .num_columns(2)
                .spacing(vec2(12.0, 3.0))
                .show(ui, |ui| {
                    for (unit, value) in rows.iter().take(12) {
                        ui.label(
                            RichText::new(unit)
                                .font(eng::value_font())
                                .color(color(p.accent_text)),
                        );
                        ui.label(
                            RichText::new(value)
                                .font(eng::value_font())
                                .color(color(p.text_primary)),
                        );
                        ui.end_row();
                    }
                });
            if rows.len() > 12 {
                ui.label(
                    RichText::new(trf(
                        "and {} more. Name a unit above to see one.",
                        &[&(rows.len() - 12).to_string()],
                    ))
                    .font(eng::caption())
                    .color(color(p.text_tertiary)),
                );
            }
        }
    }
}

fn document_panel(ui: &mut Ui, look: &Look, wb: &Workbook, msgs: &mut Vec<Msg>) {
    let p = &look.palette;
    eng::panel_header(ui, look, tr("Evaluation"), |_| {});
    eng::properties(ui, "document", |ui| {
        eng::property(ui, look, tr("Significant digits"), |ui| {
            let mut digits = wb.digits;
            if ui
                .add(egui::DragValue::new(&mut digits).range(1..=17).speed(0.1))
                .changed()
            {
                msgs.push(Msg::SetDigits(digits));
            }
        });
        eng::property(ui, look, tr("Order"), |ui| {
            let mut strict = wb.strict_order;
            if ui
                .checkbox(&mut strict, tr("A cell sees only the cells above it"))
                .changed()
            {
                msgs.push(Msg::SetStrictOrder(strict));
            }
        });
    });
    ui.add_space(10.0);
    eng::panel_header(ui, look, tr("Document"), |_| {});
    let (maths, texts) = wb.counts();
    eng::properties(ui, "document-info", |ui| {
        eng::property(ui, look, tr("File"), |ui| {
            let text = wb.path.as_deref().map_or_else(
                || tr("Not saved yet").to_owned(),
                |p| p.display().to_string(),
            );
            ui.add(
                egui::Label::new(
                    RichText::new(text)
                        .font(eng::body())
                        .color(color(p.text_primary)),
                )
                .wrap(),
            );
        });
        eng::property(ui, look, tr("Maths cells"), |ui| {
            eng::value(ui, look, &maths.to_string())
        });
        eng::property(ui, look, tr("Text cells"), |ui| {
            eng::value(ui, look, &texts.to_string())
        });
        eng::property(ui, look, tr("With errors"), |ui| {
            eng::value(ui, look, &wb.errors.to_string())
        });
        eng::property(ui, look, tr("Last evaluation"), |ui| {
            eng::value(ui, look, &duration_text(wb.elapsed))
        });
    });
}

pub fn duration_text(d: Duration) -> String {
    let micros = d.as_micros();
    if micros < 1000 {
        format!("{micros} µs")
    } else if micros < 1_000_000 {
        abaco_app::region::shown(&format!("{:.1} ms", micros as f64 / 1000.0))
    } else {
        abaco_app::region::shown(&format!("{:.2} s", d.as_secs_f64()))
    }
}

// --- Status bar ---------------------------------------------------------------------------------

pub fn status(
    ui: &mut Ui,
    look: &Look,
    wb: &Workbook,
    settings: &Settings,
    lost: bool,
    cmds: &mut Vec<Cmd>,
) {
    let p = &look.palette;
    eng::status_bar(
        ui,
        |ui| {
            if lost {
                ui.label(
                    RichText::new(tr("The calculation engine stopped"))
                        .color(color(p.status_danger_fg)),
                );
                return;
            }
            let time = duration_text(wb.elapsed);
            ui.label(
                RichText::new(evaluated_text(wb.evaluated, &time)).color(color(p.text_secondary)),
            );
            if wb.errors > 0 {
                ui.label(
                    RichText::new(trf("{} with errors", &[&wb.errors.to_string()]))
                        .color(color(p.status_danger_fg)),
                );
            } else {
                ui.label(RichText::new(tr("No errors")).color(color(p.text_secondary)));
            }
        },
        |ui| {
            crate::frame::zoom(ui, look, settings.page_zoom, cmds);
            ui.add_space(6.0);
            let digits = trf("{} significant digits", &[&wb.digits.to_string()]);
            let resp = ui.add(
                egui::Label::new(RichText::new(digits).color(color(p.text_secondary)))
                    .selectable(false)
                    .sense(egui::Sense::click()),
            );
            if resp
                .on_hover_text(Cmd::ShowDocumentSettings.translated())
                .clicked()
            {
                cmds.push(Cmd::ShowDocumentSettings);
            }
        },
    );
}

// --- Home ---------------------------------------------------------------------------------------

/// What Home asked for.
#[derive(Clone, Debug, PartialEq)]
pub enum HomeAction {
    New,
    Example(Example),
    Open,
    Recent(std::path::PathBuf),
    NewScript,
    NewBlocks,
    NewNotebook,
    /// Run a command that starts in another module (the blocks example).
    Show(Cmd),
    /// Leave Home for the work that was open.
    Back,
    /// A file of another app could not be opened: why.
    Failed(String),
}

/// What a Home action means for the app.
pub fn pending_of(action: HomeAction) -> Pending {
    match action {
        HomeAction::New => Pending::NewBlank,
        HomeAction::Example(example) => Pending::Example(example),
        HomeAction::Open => Pending::OpenDialog,
        HomeAction::Recent(path) => Pending::OpenFile(path),
        HomeAction::NewScript => Pending::NewScript,
        HomeAction::NewBlocks => Pending::NewBlocks,
        HomeAction::NewNotebook => Pending::NewNotebook,
        HomeAction::Show(_) | HomeAction::Back | HomeAction::Failed(_) => Pending::NewBlank,
    }
}

/// Singular and plural forms are separate strings: Spanish has no template that fits both.
fn evaluated_text(n: usize, time: &str) -> String {
    if n == 1 {
        trf("Evaluated {} cell in {}", &["1", time])
    } else {
        trf("Evaluated {} cells in {}", &[&n.to_string(), time])
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;
    use abaco_app::engine::{Backend, CellSpec, Request};

    fn doc(cells: &[(bool, &str)]) -> Workbook {
        let cells = cells
            .iter()
            .map(|(maths, s)| {
                if *maths {
                    CellSpec::Math((*s).to_owned())
                } else {
                    CellSpec::Text((*s).to_owned())
                }
            })
            .collect();
        let mut wb = Workbook::new();
        wb.apply(Backend::new().handle(vec![Request::New { cells, digits: 5 }]));
        wb
    }

    #[test]
    fn the_outline_is_the_title_and_the_numbered_sections() {
        let wb = doc(&[
            (false, "# Beam\nWords."),
            (true, "L = 2 m"),
            (false, "## Data"),
            (false, "## Result"),
        ]);
        let list = entries(&wb);
        let labels: Vec<(usize, &str)> = list.iter().map(|e| (e.level, e.label.as_str())).collect();
        assert_eq!(labels, [(0, "Beam"), (1, "1  Data"), (1, "2  Result")]);
    }

    #[test]
    fn a_document_with_no_sections_is_listed_by_its_cells() {
        let wb = doc(&[(true, "L = 2 m"), (true, "1 +")]);
        let list = entries(&wb);
        assert_eq!(list.len(), 2);
        assert!(list[1].failed);
    }

    #[test]
    fn the_variables_have_their_words_and_their_values() {
        abaco_app::i18n::set(abaco_app::i18n::Lang::En);
        let wb = doc(&[
            (true, "L = 2 m  # the length"),
            (true, "R = [1, 2; 3, 4]"),
            (true, "f(x) = x^2"),
            (true, "3 + 4"),
        ]);
        let rows: Vec<(String, String, String)> = variable_rows(&wb)
            .into_iter()
            .map(|v| (v.name, v.note, v.value))
            .collect();
        assert_eq!(rows.len(), 2, "{rows:?}");
        assert_eq!(rows[0].1, "The length");
        assert_eq!(rows[0].2, "2 m");
        assert_eq!(rows[1].2, "2 × 2");
    }
}
