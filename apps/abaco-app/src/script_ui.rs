// SPDX-License-Identifier: MIT OR Apache-2.0
//! The script workspace: the variable browser, the editor, the command window and the figures.
//! Like the rest of the window it only draws and collects: what the person asked for goes into
//! [`Out`] and the app carries it out after the frame.

use std::time::Duration;

use abaco_app::commands::Cmd;
use abaco_app::i18n::{tr, trf};
use abaco_app::script::engine::Job;
use abaco_app::script::session::{selection_or_line, Kind, Session, Side};
use egui::text::{CCursor, CCursorRange};
use egui::{pos2, vec2, Align2, FontId, Id, Key, Modifiers, Rect, RichText, Sense, Ui};
use nodalia_theme::engineering::{self as eng, layout, Look};
use nodalia_theme::for_egui::color;

use crate::app::App;
use crate::figure::{self, FigureView};
use crate::style;
use crate::ui::island;
use crate::vars_view::{self, VarsView};
use crate::widgets;

const MIN_CENTER: f32 = 420.0;
const EDITOR_SHARE: f32 = 0.55;
/// The command input with its frame.
const INPUT_HEIGHT: f32 = 44.0;
const VAR_ROW: f32 = 40.0;

/// What the person did this frame.
#[derive(Default)]
pub struct Out {
    pub jobs: Vec<Job>,
    pub cmds: Vec<Cmd>,
}

/// Lays out the three columns of the script workspace inside `body`.
pub fn body(ui: &mut Ui, look: &Look, app: &mut App, body: Rect, out: &mut Out) {
    let gap = layout::GAP;
    let left_w = layout::BROWSER_WIDTH + 40.0;
    let right_w = (body.width() * 0.38).clamp(340.0, 720.0);
    let mut left = app.settings.show_workspace_panel;
    let mut right = app.settings.show_figures_panel;
    let room = |l: bool, r: bool| {
        body.width() - if l { left_w + gap } else { 0.0 } - if r { right_w + gap } else { 0.0 }
    };
    if room(left, right) < MIN_CENTER {
        right = false;
    }
    if room(left, right) < MIN_CENTER {
        left = false;
    }
    let mut x0 = body.left();
    let mut x1 = body.right();
    let App {
        script,
        figure_view,
        vars_view,
        script_lost,
        ..
    } = app;
    if left {
        let r = Rect::from_min_max(body.min, pos2(body.left() + left_w, body.bottom()));
        island(ui, look, r, "workspace", |ui| {
            workspace_panel(ui, look, script, vars_view, out)
        });
        x0 = r.right() + gap;
    }
    if right {
        let r = Rect::from_min_max(pos2(body.right() - right_w, body.top()), body.max);
        island(ui, look, r, "figures", |ui| {
            side_panel(ui, look, script, figure_view, out)
        });
        x1 = r.left() - gap;
    }
    let editor_h = ((body.height() - gap) * EDITOR_SHARE).round();
    let top = Rect::from_min_max(pos2(x0, body.top()), pos2(x1, body.top() + editor_h));
    let bottom = Rect::from_min_max(pos2(x0, top.bottom() + gap), pos2(x1, body.bottom()));
    island(ui, look, top, "script-editor-island", |ui| {
        editor(ui, look, script, out)
    });
    island(ui, look, bottom, "command-window", |ui| {
        command_window(ui, look, script, *script_lost, out)
    });
}

// --- Editor -------------------------------------------------------------------------------------

fn editor(ui: &mut Ui, look: &Look, s: &mut Session, out: &mut Out) {
    let p = &look.palette;
    let mut name = s
        .file_name()
        .unwrap_or_else(|| tr("Untitled script").to_owned());
    if s.dirty {
        name.push_str(" •");
    }
    eng::panel_header(ui, look, &name, |ui| {
        if let Some(line) = s.error_line {
            ui.label(
                RichText::new(trf("Error on line {}", &[&line.to_string()]))
                    .font(eng::body())
                    .color(color(p.status_danger_fg)),
            );
        }
    });
    let id = Id::unique("script-editor");
    let focused = ui.memory(|m| m.has_focus(id));
    // Ctrl+Enter runs the selection, or the line the cursor is on.
    let run_part = focused && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
    if run_part {
        let range = egui::TextEdit::load_state(ui.ctx(), id).and_then(|st| st.cursor.char_range());
        let (a, b) = range.map_or((0, 0), |r| {
            (usize::from(r.primary.index), usize::from(r.secondary.index))
        });
        let text = selection_or_line(&s.editor, a, b);
        if let Some(job) = s.run_text(&text) {
            out.jobs.push(job);
        }
    }
    if s.editor.is_empty() && s.path.is_none() {
        if let Some(code) = widgets::examples(ui, look, &EXAMPLES) {
            code.clone_into(&mut s.editor);
            s.dirty = true;
            if let Some(job) = s.run_editor() {
                out.jobs.push(job);
            }
        }
        ui.add_space(12.0);
    }
    egui::ScrollArea::both()
        .id_salt("script-editor-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let style = style::get(ui.ctx());
            let font = style::code_font(ui.ctx());
            let mut layouter = |ui: &Ui, text: &dyn egui::TextBuffer, wrap: f32| {
                let job = style::script_job(look, text.as_str(), &font, style.coloured_code, wrap);
                ui.fonts_mut(|f| f.layout_job(job))
            };
            let gutter = if style.line_numbers {
                let digits = s.editor.split('\n').count().max(10).ilog10() + 1;
                (digits as f32 * font.size * 0.62 + 18.0).round()
            } else {
                0.0
            };
            let mut area = ui.available_rect_before_wrap();
            let edge = area.left();
            area.min.x += gutter;
            let shown = ui
                .scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
                    egui::TextEdit::multiline(&mut s.editor)
                        .id(id)
                        .font(font.clone())
                        .layouter(&mut layouter)
                        .frame(egui::Frame::NONE)
                        .lock_focus(true)
                        .desired_width(f32::INFINITY)
                        .desired_rows(12)
                        .hint_text(tr(
                            "Write a script here. F5 runs it, Ctrl+Enter runs the selection.",
                        ))
                        .show(ui)
                })
                .inner;
            if style.line_numbers {
                let right = edge + gutter - 10.0;
                line_numbers(ui, look, &shown, right, &font, s.error_line);
            }
            if shown.response.changed() {
                s.dirty = true;
                s.error_line = None;
            }
        });
}

/// The number of each line of the script, against `right`. A line that wraps is numbered once, and
/// the one the last error points at is in the danger colour.
fn line_numbers(
    ui: &Ui,
    look: &Look,
    shown: &egui::text_edit::TextEditOutput,
    right: f32,
    font: &FontId,
    error: Option<usize>,
) {
    let p = &look.palette;
    let clip = ui.clip_rect();
    let mut line = 0;
    let mut starts = true;
    for row in &shown.galley.rows {
        line += usize::from(starts);
        let first = std::mem::replace(&mut starts, row.ends_with_newline);
        let y = shown.galley_pos.y + row.rect().center().y;
        if !first || y < clip.top() - 20.0 || y > clip.bottom() + 20.0 {
            continue;
        }
        let ink = if error == Some(line) {
            p.status_danger_fg
        } else {
            p.text_tertiary
        };
        ui.painter().text(
            pos2(right, y),
            Align2::RIGHT_CENTER,
            line,
            font.clone(),
            color(ink),
        );
    }
}

/// What an empty editor offers to start from.
const EXAMPLES: [&str; 3] = [
    "x = linspace(0, 2*pi, 200); plot(x, sin(x))",
    "A = magic(4), sum(A)",
    "r = roots([1 -5 6])",
];

// --- Command window -----------------------------------------------------------------------------

fn command_window(ui: &mut Ui, look: &Look, s: &mut Session, lost: bool, out: &mut Out) {
    let p = &look.palette;
    eng::panel_header(ui, look, tr("Command window"), |ui| {
        if s.running {
            ui.label(
                RichText::new(tr("Running…"))
                    .font(eng::body())
                    .color(color(p.accent_text)),
            );
        } else if lost {
            ui.label(
                RichText::new(tr("The script interpreter stopped"))
                    .font(eng::body())
                    .color(color(p.status_danger_fg)),
            );
        }
    });
    let log_h = (ui.available_height() - INPUT_HEIGHT - 6.0).max(40.0);
    log(ui, look, s, log_h);
    ui.add_space(6.0);
    input_row(ui, look, s, out);
}

/// The output so far, one display row per line of text, drawn only where it is visible.
fn log(ui: &mut Ui, look: &Look, s: &Session, height: f32) {
    let p = &look.palette;
    let font = style::code_font(ui.ctx());
    let row_h = (font.size * 1.4).round();
    let char_w = font.size * 0.62;
    let rows: Vec<(Kind, &str)> = s
        .lines
        .iter()
        .flat_map(|l| l.text.split('\n').map(move |t| (l.kind, t)))
        .collect();
    let widest = rows
        .iter()
        .map(|(_, t)| t.chars().count())
        .max()
        .unwrap_or(0);
    let width = (widest as f32 * char_w + 16.0).max(ui.available_width());
    ui.spacing_mut().item_spacing.y = 0.0;
    egui::ScrollArea::both()
        .id_salt("command-log")
        .max_height(height)
        .min_scrolled_height(height)
        .auto_shrink([false, false])
        .stick_to_bottom(true)
        .show_rows(ui, row_h, rows.len(), |ui, range| {
            for i in range {
                let Some((kind, text)) = rows.get(i) else {
                    continue;
                };
                let (rect, _) = ui.allocate_exact_size(vec2(width, row_h), Sense::hover());
                let ink = match kind {
                    Kind::Input => p.accent_text,
                    Kind::Output => p.text_primary,
                    Kind::Warning => p.status_warning_fg,
                    Kind::Error => p.status_danger_fg,
                    Kind::Info => p.text_tertiary,
                };
                ui.painter().text(
                    rect.left_center() + vec2(4.0, 0.0),
                    Align2::LEFT_CENTER,
                    text,
                    font.clone(),
                    color(ink),
                );
            }
        });
}

fn input_row(ui: &mut Ui, look: &Look, s: &mut Session, out: &mut Out) {
    let p = &look.palette;
    let id = Id::unique("script-command-input");
    // The arrows browse the history, so they are taken before the field moves its cursor.
    if ui.memory(|m| m.has_focus(id)) {
        let up = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp));
        let down = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown));
        if up || down {
            if up {
                s.history_up();
            } else {
                s.history_down();
            }
            let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            let end = CCursor::new(s.input.chars().count());
            state.cursor.set_char_range(Some(CCursorRange::one(end)));
            state.store(ui.ctx(), id);
        }
    }
    widgets::field(look).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(">>")
                    .font(style::code_font(ui.ctx()))
                    .color(color(p.accent_text)),
            );
            let shown = egui::TextEdit::singleline(&mut s.input)
                .id(id)
                .font(style::code_font(ui.ctx()))
                .frame(egui::Frame::NONE)
                .hint_text(tr("Type a command and press Enter"))
                .align(Align2::LEFT_CENTER)
                .desired_width(f32::INFINITY)
                .show(ui);
            let enter = shown.response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if enter {
                if let Some(job) = s.submit() {
                    out.jobs.push(job);
                }
                shown.response.request_focus();
            }
        });
    });
}

// --- Variables ----------------------------------------------------------------------------------

pub(crate) fn variables(ui: &mut Ui, look: &Look, s: &Session, list_h: f32) -> Option<String> {
    let p = &look.palette;
    let mut picked: Option<String> = None;
    egui::ScrollArea::vertical()
        .id_salt("variables-scroll")
        .max_height(list_h)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if s.vars.is_empty() {
                ui.label(
                    RichText::new(tr("No variables yet."))
                        .font(eng::body())
                        .color(color(p.text_tertiary)),
                );
            }
            for v in s.vars.iter() {
                let (rect, response) = ui.allocate_exact_size(
                    vec2(ui.available_width(), vars_view::ROW),
                    Sense::click(),
                );
                let selected = s.selected_var.as_deref() == Some(v.name.as_str());
                if selected {
                    ui.painter().rect_filled(rect, 7.0, color(p.accent_subtle));
                } else if response.hovered() {
                    ui.painter()
                        .rect_filled(rect, 7.0, color(p.control_bg_hover));
                }
                let clip = ui.painter().with_clip_rect(rect.shrink2(vec2(2.0, 0.0)));
                clip.text(
                    rect.left_top() + vec2(8.0, 5.0),
                    Align2::LEFT_TOP,
                    &v.name,
                    eng::value_font(),
                    color(p.accent_text),
                );
                clip.text(
                    rect.right_top() + vec2(-8.0, 6.0),
                    Align2::RIGHT_TOP,
                    v.class.clone(),
                    eng::label(),
                    color(p.text_tertiary),
                );
                clip.text(
                    rect.left_top() + vec2(8.0, 22.0),
                    Align2::LEFT_TOP,
                    &v.summary,
                    eng::body(),
                    color(p.text_secondary),
                );
                if response.clicked() {
                    picked = Some(v.name.clone());
                }
            }
        });
    picked
}

fn workspace_panel(
    ui: &mut Ui,
    look: &Look,
    s: &mut Session,
    view: &mut Option<VarsView>,
    out: &mut Out,
) {
    let p = &look.palette;
    eng::panel_header(ui, look, tr("Workspace"), |ui| {
        ui.label(
            RichText::new(s.vars.len().to_string())
                .font(eng::value_font())
                .color(color(p.text_tertiary)),
        );
    });
    let list_h = (ui.available_height() * 0.5).max(80.0);
    let picked = if vars_view::chosen() {
        let size = vec2(ui.available_width(), list_h);
        let view = view.get_or_insert_with(|| VarsView::new(ui, look));
        view.show(ui, look, size, &s.vars, s.selected_var.as_deref())
    } else {
        variables(ui, look, s, list_h)
    };
    if let Some(name) = picked {
        out.jobs.push(s.select_var(&name));
    }
    ui.add_space(8.0);
    let selected = s.selected_var.clone();
    eng::panel_header(ui, look, tr("Value"), |ui| {
        if let Some(name) = &selected {
            if widgets::icon_button(ui, look, "delete", tr("Delete the variable"), 28.0, false)
                .clicked()
            {
                out.jobs.push(Job::Remove(name.clone()));
            }
        }
    });
    egui::ScrollArea::both()
        .id_salt("inspector-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if selected.is_none() {
                ui.label(
                    RichText::new(tr("Select a variable to see what it holds."))
                        .font(eng::body())
                        .color(color(p.text_tertiary)),
                );
            } else {
                ui.add(
                    egui::Label::new(
                        RichText::new(&s.inspected)
                            .font(eng::value_font())
                            .color(color(p.text_primary)),
                    )
                    .wrap_mode(egui::TextWrapMode::Extend),
                );
            }
        });
}

// --- Right-hand panel ---------------------------------------------------------------------------

fn side_panel(ui: &mut Ui, look: &Look, s: &mut Session, view: &mut FigureView, out: &mut Out) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (side, label) in [
            (Side::Figures, tr("Figures")),
            (Side::Record, tr("Record")),
            (Side::Formulas, tr("Formulas")),
        ] {
            if eng::ribbon_tab(ui, look, label, s.side == side).clicked() {
                s.side = side;
            }
        }
    });
    ui.add_space(4.0);
    match s.side {
        Side::Figures => figures_panel(ui, look, s, view),
        Side::Record => record_panel(ui, look, s, out),
        Side::Formulas => formulas_panel(ui, look, s),
    }
}

// --- Calculation record -------------------------------------------------------------------------

fn record_panel(ui: &mut Ui, look: &Look, s: &mut Session, out: &mut Out) {
    let p = &look.palette;
    let steps = s.record.steps;
    eng::panel_header(ui, look, tr("Calculation record"), |ui| {
        ui.label(
            RichText::new(steps.to_string())
                .font(eng::value_font())
                .color(color(p.text_tertiary)),
        );
        if steps > 0 {
            if widgets::icon_button(ui, look, "delete", tr("Clear the record"), 28.0, false)
                .clicked()
            {
                out.jobs.push(Job::ClearRecord);
            }
            if widgets::secondary_button(ui, look, tr("Copy")).clicked() {
                ui.ctx().copy_text(s.record.markdown.clone());
            }
        }
    });
    if steps == 0 {
        ui.label(
            RichText::new(tr(
                "Nothing recorded yet. A call such as formula('orbital.vis_viva.speed', mu, r, a) leaves its record here.",
            ))
            .font(eng::body())
            .color(color(p.text_tertiary)),
        );
        return;
    }
    egui::ScrollArea::vertical()
        .id_salt("record-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(&s.record.markdown)
                        .font(eng::value_font())
                        .color(color(p.text_primary)),
                )
                .wrap_mode(egui::TextWrapMode::Wrap),
            );
        });
}

// --- Formula library ----------------------------------------------------------------------------

/// The line that calls `f` with its variable symbols as arguments.
pub fn formula_call(f: &nodalia_knowledge::Formula) -> String {
    let symbols: Vec<&str> = f.inputs.iter().map(|v| v.symbol).collect();
    if symbols.is_empty() {
        format!("formula(\"{}\")", f.id)
    } else {
        format!("formula(\"{}\", {})", f.id, symbols.join(", "))
    }
}

fn formulas_panel(ui: &mut Ui, look: &Look, s: &mut Session) {
    let p = &look.palette;
    let lib = nodalia_knowledge::Library::standard();
    eng::panel_header(ui, look, tr("Formula library"), |ui| {
        ui.label(
            RichText::new(lib.all().len().to_string())
                .font(eng::value_font())
                .color(color(p.text_tertiary)),
        );
    });
    crate::panels::search_field(ui, look, &mut s.formula_query, tr("Search formulas"));
    ui.add_space(4.0);
    let query = s.formula_query.clone();
    let list_h = (ui.available_height() * 0.4).max(90.0);
    egui::ScrollArea::vertical()
        .id_salt("formulas-scroll")
        .max_height(list_h)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for f in lib.all() {
                if !abaco_app::catalog::matches(&query, &[f.id, f.title]) {
                    continue;
                }
                let (rect, response) =
                    ui.allocate_exact_size(vec2(ui.available_width(), VAR_ROW), Sense::click());
                let selected = s.formula_pick.as_deref() == Some(f.id);
                if selected {
                    ui.painter().rect_filled(rect, 7.0, color(p.accent_subtle));
                } else if response.hovered() {
                    ui.painter()
                        .rect_filled(rect, 7.0, color(p.control_bg_hover));
                }
                let clip = ui.painter().with_clip_rect(rect.shrink2(vec2(2.0, 0.0)));
                clip.text(
                    rect.left_top() + vec2(8.0, 5.0),
                    Align2::LEFT_TOP,
                    f.title,
                    eng::body(),
                    color(p.text_primary),
                );
                clip.text(
                    rect.left_top() + vec2(8.0, 22.0),
                    Align2::LEFT_TOP,
                    f.id,
                    eng::label(),
                    color(p.text_tertiary),
                );
                if response.clicked() {
                    s.formula_pick = Some(f.id.to_owned());
                }
            }
        });
    ui.add_space(8.0);
    let pick = s.formula_pick.clone().and_then(|id| lib.get(&id));
    let Some(f) = pick else {
        ui.label(
            RichText::new(tr(
                "Select a formula to see its variables, sources and hypotheses.",
            ))
            .font(eng::body())
            .color(color(p.text_tertiary)),
        );
        return;
    };
    eng::panel_header(ui, look, tr("Details"), |ui| {
        if widgets::secondary_button(ui, look, tr("Insert call")).clicked() {
            s.append_line(&formula_call(f));
        }
    });
    egui::ScrollArea::vertical()
        .id_salt("formula-detail-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| formula_details(ui, look, f));
}

fn formula_details(ui: &mut Ui, look: &Look, f: &nodalia_knowledge::Formula) {
    let p = &look.palette;
    let line = |ui: &mut Ui, text: String, font: egui::FontId, ink: egui::Color32| {
        ui.add(egui::Label::new(RichText::new(text).font(font).color(ink)).wrap());
    };
    line(
        ui,
        format!("{}   [{}]", f.expression, unit_or_one(f.output_unit)),
        eng::value_font(),
        color(p.text_primary),
    );
    ui.add_space(4.0);
    for v in f.inputs {
        let open = if v.exclusive_min { '(' } else { '[' };
        line(
            ui,
            format!(
                "{} ({}) [{}]   {open}{}, {}]",
                v.symbol,
                v.name,
                unit_or_one(v.unit),
                v.min,
                v.max
            ),
            eng::body(),
            color(p.text_secondary),
        );
    }
    ui.add_space(6.0);
    for src in f.sources {
        line(
            ui,
            format!("{}: {}", tr("Sources"), src.citation),
            eng::body(),
            color(p.text_secondary),
        );
    }
    for a in f.assumptions {
        line(
            ui,
            format!("{}: {a}", tr("Assumes")),
            eng::body(),
            color(p.text_tertiary),
        );
    }
    if !f.accuracy.is_empty() {
        line(
            ui,
            format!("{}: {}", tr("Accuracy"), f.accuracy),
            eng::body(),
            color(p.text_tertiary),
        );
    }
}

fn unit_or_one(u: &str) -> &str {
    if u.is_empty() {
        "1"
    } else {
        u
    }
}

// --- Figures ------------------------------------------------------------------------------------

fn figures_panel(ui: &mut Ui, look: &Look, s: &mut Session, view: &mut FigureView) {
    let p = &look.palette;
    eng::panel_header(ui, look, tr("Figures"), |_| {});
    if s.figures.list.is_empty() {
        ui.label(
            RichText::new(tr("No figures yet. Try plot(1:10)."))
                .font(eng::body())
                .color(color(p.text_tertiary)),
        );
        return;
    }
    let numbers: Vec<usize> = s.figures.list.iter().map(|(n, _)| *n).collect();
    if !numbers.contains(&s.figure) {
        s.figure = numbers.first().copied().unwrap_or(0);
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for n in &numbers {
            let label = format!("{} {n}", tr("Figure"));
            if eng::ribbon_tab(ui, look, &label, s.figure == *n).clicked() {
                s.figure = *n;
            }
        }
    });
    ui.add_space(4.0);
    let current = s.figure;
    if let Some((_, fig)) = s.figures.list.iter().find(|(n, _)| *n == current) {
        figure::show(ui, look, fig, view, Id::unique(("figure", current)));
    }
}

// --- Status bar ---------------------------------------------------------------------------------

pub fn status(ui: &mut Ui, look: &Look, app: &App) {
    let p = &look.palette;
    let s = &app.script;
    eng::status_bar(
        ui,
        |ui| {
            eng::status_value(
                ui,
                look,
                &trf("Variables: {}", &[&s.vars.len().to_string()]),
            );
            ui.label(RichText::new("·").color(color(p.text_tertiary)));
            if app.script_lost {
                ui.label(
                    RichText::new(tr("The script interpreter stopped"))
                        .color(color(p.status_danger_fg)),
                );
            } else if s.running {
                ui.label(RichText::new(tr("Running…")).color(color(p.accent_text)));
            } else if let Some(ms) = s.last_millis {
                let time = crate::panels::duration_text(Duration::from_millis(ms));
                ui.label(
                    RichText::new(trf("Last run: {}", &[&time])).color(color(p.text_secondary)),
                );
            } else {
                ui.label(RichText::new(tr("Ready")).color(color(p.text_secondary)));
            }
        },
        |ui| {
            eng::status_value(
                ui,
                look,
                &trf("Figures: {}", &[&s.figures.list.len().to_string()]),
            );
        },
    );
}

#[cfg(test)]
mod example_tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use std::time::{Duration, Instant};

    use abaco_app::script::engine::ScriptEngine;
    use abaco_app::script::session::{Kind, Session};

    use super::EXAMPLES;

    #[test]
    fn every_example_runs_without_an_error() {
        for code in EXAMPLES {
            let mut engine = ScriptEngine::spawn(|| {}).expect("spawn");
            let mut s = Session::new();
            code.clone_into(&mut s.editor);
            let job = s.run_editor().expect("a job");
            engine.send(job).expect("worker is alive");
            let deadline = Instant::now() + Duration::from_secs(30);
            while engine.in_flight() > 0 {
                for reply in engine.poll() {
                    s.apply(reply);
                }
                assert!(Instant::now() < deadline, "no answer to {code}");
                std::thread::sleep(Duration::from_millis(2));
            }
            let errors: Vec<_> = s
                .lines
                .iter()
                .filter(|l| l.kind == Kind::Error)
                .map(|l| &l.text)
                .collect();
            assert!(errors.is_empty(), "{code}: {errors:?}");
        }
    }
}
