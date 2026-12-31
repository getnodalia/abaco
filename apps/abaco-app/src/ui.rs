// SPDX-License-Identifier: MIT OR Apache-2.0
//! The window: title bar, mode and toolbar islands, outline, page, side islands and status. Everything here
//! only draws and collects what the person did; the app carries it out after the frame, so no
//! widget holds a borrow of the state it changes.

use abaco_app::blocks::engine::Job as BlocksJob;
use abaco_app::commands::Cmd;
use abaco_app::i18n::{tr, trf};
use abaco_app::notebook::engine::Job as NbJob;
use abaco_app::script::engine::Job;
use abaco_app::settings::SidePanel;
use abaco_app::snippets::Snippet;
use abaco_app::workbook::{Kind as CellKind, Msg};
use egui::{pos2, vec2, Id, Rect, Sense, Ui, UiBuilder};
use nodalia_theme::engineering::{
    self as eng, layout, menu, Document, Look, TitleAction, TitleBar, TitleLabels,
};
use nodalia_theme::for_egui::color;
use nodalia_theme::Mode;

use crate::app::App;
use crate::frame::{self, Item, Mood, Tool};
use crate::panels::HomeAction;
use crate::{blocks_ui, cells, chrome, notebook_ui, overlays, panels, script_ui};

const MIN_CENTER: f32 = 420.0;
/// The outline at the left of the page.
const OUTLINE: f32 = 200.0;
/// The islands at the right of the page.
const SIDE: f32 = 332.0;

fn file_menu_id() -> Id {
    Id::unique("abaco-file-menu")
}

fn app_menu_id() -> Id {
    Id::unique("abaco-app-menu")
}

pub fn show(ui: &mut Ui, app: &mut App) {
    let ctx = ui.ctx().clone();
    let (look, mode) = app.look(&ctx);
    let ndl = app.ndl_controls();
    let full = ui.max_rect();
    ui.painter()
        .rect_filled(full, 0.0, color(look.palette.surface_window));

    let mut cmds: Vec<Cmd> = Vec::new();
    let mut msgs: Vec<Msg> = Vec::new();
    let mut jobs: Vec<Job> = Vec::new();
    let mut block_jobs: Vec<BlocksJob> = Vec::new();
    let mut nb_jobs: Vec<NbJob> = Vec::new();
    let scripting = app.script_mode();
    let diagrams = app.blocks_mode();
    let notebooking = app.notebook_mode();
    let gap = layout::GAP;

    let title = Rect::from_min_size(full.min, vec2(full.width(), layout::TITLE_BAR));
    title_bar(ui, title, app, &look, mode, ndl, &mut cmds);

    // The chat is beside whatever the window shows, Home included.
    let window = full;
    let full = app.assistant_panel(ui, &look, window, title.bottom());

    // Home has no ribbon and no status bar: it only picks a module and a file.
    if app.home {
        let area = Rect::from_min_max(pos2(full.left(), title.bottom()), full.max);
        home_screen(ui, &look, app, area);
        overlays::show(&ctx, app, &look);
        toasts(ui, app, &look);
        if ndl {
            chrome::resize_edges(ui, window);
        }
        for cmd in cmds {
            app.run(cmd);
        }
        return;
    }

    let row = Rect::from_min_max(
        pos2(full.left() + gap, title.bottom()),
        pos2(full.right() - gap, title.bottom() + frame::TOP),
    );
    let mut asked = frame::Asked::default();
    ui.scope_builder(UiBuilder::new().max_rect(row).id_salt("top-row"), |ui| {
        toolbar(ui, &look, app, row, &mut asked)
    });
    cmds.append(&mut asked.cmds);
    if let Some(letter) = asked.letter {
        msgs.push(Msg::InsertIntoSelected(letter.to_owned()));
    }

    let status = Rect::from_min_max(
        pos2(full.left() + gap, full.bottom() - gap - layout::STATUS_BAR),
        pos2(full.right() - gap, full.bottom() - gap),
    );
    let body = Rect::from_min_max(
        pos2(full.left() + gap, row.bottom() + gap),
        pos2(full.right() - gap, status.top() - gap),
    );

    if notebooking {
        let mut out = notebook_ui::Out::default();
        notebook_ui::body(ui, &look, app, body, &mut out);
        nb_jobs.append(&mut out.jobs);
        cmds.append(&mut out.cmds);
    } else if diagrams {
        let mut out = blocks_ui::Out::default();
        blocks_ui::body(ui, &look, app, body, &mut out);
        block_jobs.append(&mut out.jobs);
        cmds.append(&mut out.cmds);
        for text in out.toasts {
            app.toast(text);
        }
    } else if scripting {
        let mut out = script_ui::Out::default();
        script_ui::body(ui, &look, app, body, &mut out);
        jobs.append(&mut out.jobs);
        cmds.append(&mut out.cmds);
    } else {
        document_body(ui, &look, app, body, &mut msgs);
    }

    frame::status(ui, &look, status, |ui| {
        if notebooking {
            notebook_ui::status(ui, &look, app);
        } else if diagrams {
            blocks_ui::status(ui, &look, app);
        } else if scripting {
            script_ui::status(ui, &look, app);
        } else {
            panels::status(
                ui,
                &look,
                &app.wb,
                &app.settings,
                app.engine_lost,
                &mut cmds,
            );
        }
    });

    overlays::show(&ctx, app, &look);
    toasts(ui, app, &look);
    if ndl {
        chrome::resize_edges(ui, window);
    }
    for msg in msgs {
        app.msg(msg);
    }
    for job in jobs {
        app.script_send(job);
    }
    for job in block_jobs {
        app.blocks_send(job);
    }
    for job in nb_jobs {
        app.notebook_send(job);
    }
    for cmd in cmds {
        app.run(cmd);
    }
}

/// Home over all of `area`: the module picker and the start page of each module.
fn home_screen(ui: &mut Ui, look: &Look, app: &mut App, area: Rect) {
    let rows = app.settings.recent_rows;
    let back = !app.nothing_open();
    let asked = ui
        .scope_builder(UiBuilder::new().max_rect(area).id_salt("home"), |ui| {
            let App {
                start,
                settings,
                thumbs,
                ..
            } = &mut *app;
            crate::home::home(ui, look, start, settings, thumbs, back)
        })
        .inner;
    if rows != app.settings.recent_rows {
        app.save_settings();
    }
    match asked {
        Some(HomeAction::Show(cmd)) => app.run(cmd),
        Some(HomeAction::Back) => app.home = false,
        Some(HomeAction::Failed(why)) => app.toast(why),
        // The file dialog leaves Home when a file opens, not when it is cancelled.
        Some(action) => app.guard(panels::pending_of(action)),
        None => {}
    }
}

/// The outline, the document and the side panel.
fn document_body(ui: &mut Ui, look: &Look, app: &mut App, body: Rect, msgs: &mut Vec<Msg>) {
    let gap = layout::GAP;
    // Side panels give way before the document does.
    let mut left = app.settings.show_navigator;
    let mut right = app.settings.show_side_panel;
    let room = |l: bool, r: bool| {
        body.width() - if l { OUTLINE + gap } else { 0.0 } - if r { SIDE + gap } else { 0.0 }
    };
    if room(left, right) < MIN_CENTER {
        right = false;
    }
    if room(left, right) < MIN_CENTER {
        left = false;
    }
    let mut x0 = body.left();
    let mut x1 = body.right();
    if left {
        let r = Rect::from_min_max(body.min, pos2(body.left() + OUTLINE, body.bottom()));
        ui.scope_builder(UiBuilder::new().max_rect(r).id_salt("outline"), |ui| {
            ui.shrink_clip_rect(r);
            panels::outline(ui, look, &mut app.wb, msgs);
        });
        x0 = r.right() + gap;
    }
    if right {
        let r = Rect::from_min_max(pos2(body.right() - SIDE, body.top()), body.max);
        let App {
            settings,
            units,
            variables,
            wb,
            ..
        } = app;
        if panels::side(ui, look, r, settings, units, variables, wb, msgs) {
            app.save_settings();
        }
        x1 = r.left() - gap;
    }
    let center = Rect::from_min_max(pos2(x0, body.top()), pos2(x1, body.bottom()));
    island(ui, look, center, "document", |ui| {
        egui::ScrollArea::vertical()
            .id_salt("document-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(4.0);
                cells::show(ui, &mut app.wb, look, app.settings.page_zoom, msgs);
            });
    });
}

/// A rounded panel surface filling `rect` exactly: what does not fit is cut off at its edge, so
/// the panel never grows over the gap to its neighbours.
pub fn island(ui: &mut Ui, look: &Look, rect: Rect, id: &str, add: impl FnOnce(&mut Ui)) {
    let frame = eng::island(look);
    ui.painter()
        .rect_filled(rect, frame.corner_radius, frame.fill);
    let inner = rect - frame.inner_margin;
    ui.scope_builder(UiBuilder::new().max_rect(inner).id_salt(id), |ui| {
        ui.shrink_clip_rect(rect);
        add(ui);
    });
}

/// The mode island and the tools of the workspace in front.
fn toolbar(ui: &mut Ui, look: &Look, app: &App, rect: Rect, asked: &mut frame::Asked) {
    let named = |cmd, label| Item::Tool(Tool::named(cmd, label));
    let icon = |cmd| Item::Tool(Tool::new(cmd));
    let s = &app.settings;
    let running = |on: bool| {
        if on {
            (Mood::Busy, tr("Running…").to_owned())
        } else {
            (Mood::Quiet, tr("Ready").to_owned())
        }
    };
    let (current, items, state, primary) = if app.notebook_mode() {
        let on = app.notebook.running;
        let cell = app.notebook.selected.is_some();
        let with_cell = |cmd| Item::Tool(Tool::new(cmd).enabled(cell));
        let items = vec![
            named(Cmd::AddMath, tr("Code")),
            named(Cmd::AddText, tr("Text")),
            Item::Tool(Tool::named(Cmd::EvaluateAndAdd, tr("Run cell")).enabled(cell)),
            Item::Rule,
            with_cell(Cmd::Duplicate),
            with_cell(Cmd::MoveUp),
            with_cell(Cmd::MoveDown),
            with_cell(Cmd::DeleteCell),
            Item::Rule,
            Item::Tool(Tool::new(Cmd::ResetNotebook).enabled(!on)),
            icon(Cmd::ExportPicture),
        ];
        let run = if on {
            (Cmd::StopNotebook, tr("Stop"))
        } else {
            (Cmd::RunNotebook, tr("Evaluate"))
        };
        (3, items, running(on), run)
    } else if app.blocks_mode() {
        let on = app.blocks.running;
        let selected = app.blocks.selected.is_some() || app.blocks.selected_line.is_some();
        let items = vec![
            Item::Tool(
                Tool::named(Cmd::ToggleWorkspacePanel, tr("Library")).on(s.show_workspace_panel),
            ),
            Item::Tool(Tool::named(Cmd::ToggleFiguresPanel, tr("Plots")).on(s.show_figures_panel)),
            Item::Rule,
            Item::Tool(Tool::new(Cmd::DeleteBlock).enabled(selected)),
            icon(Cmd::BlocksExample),
            icon(Cmd::ExportSimulink),
        ];
        let run = if on {
            (Cmd::StopBlocks, tr("Stop"))
        } else {
            (Cmd::RunBlocks, tr("Simulate"))
        };
        (2, items, running(on), run)
    } else if app.script_mode() {
        let on = app.script.running;
        let figure = !app.script.figures.list.is_empty();
        let items = vec![
            Item::Tool(
                Tool::named(Cmd::ToggleWorkspacePanel, tr("Variables")).on(s.show_workspace_panel),
            ),
            Item::Tool(
                Tool::named(Cmd::ToggleFiguresPanel, tr("Figures")).on(s.show_figures_panel),
            ),
            Item::Rule,
            icon(Cmd::ClearWorkspace),
            icon(Cmd::ClearCommandWindow),
            Item::Tool(Tool::new(Cmd::CloseFigures).enabled(figure)),
            Item::Rule,
            Item::Tool(Tool::new(Cmd::ExportFigure).enabled(figure)),
        ];
        let run = if on {
            (Cmd::StopScript, tr("Stop"))
        } else {
            (Cmd::RunScript, tr("Run"))
        };
        (1, items, running(on), run)
    } else {
        let export = (Cmd::ExportReport, tr("Export report"));
        (0, document_tools(app), document_state(app), export)
    };
    let bar = frame::Bar {
        items: &items,
        state: Some(state),
        primary: Some(primary),
    };
    frame::top(ui, look, rect, current, &bar, asked);
}

/// What a document is made of, the pieces of a formula, and the units.
fn document_tools(app: &App) -> Vec<Item> {
    let cell = app.wb.selected.and_then(|id| app.wb.cell(id));
    let maths = cell.is_some_and(|c| c.kind == CellKind::Math);
    let reading = cell.filter(|_| maths).and_then(|c| c.reading.as_deref());
    let chart = reading.and_then(|r| r.data.as_ref()).map(|d| d.chart);
    let slider = reading.is_some_and(|r| {
        r.lines
            .iter()
            .any(|l| l.input.as_ref().is_some_and(|i| i.slider.is_some()))
    });
    let named = |cmd, label, on| Item::Tool(Tool::named(cmd, label).on(on));
    let mut items = vec![
        named(
            Cmd::AddMath,
            tr("Calculation"),
            maths && chart.is_none() && !slider,
        ),
        named(
            Cmd::AddText,
            tr("Text"),
            cell.is_some_and(|c| c.kind == CellKind::Text),
        ),
        named(Cmd::Insert(Snippet::Plot), tr("Chart"), chart == Some(true)),
        named(
            Cmd::Insert(Snippet::Table),
            tr("Table"),
            chart == Some(false),
        ),
        named(Cmd::Insert(Snippet::Slider), tr("Slider"), slider),
        Item::Rule,
    ];
    for piece in [
        Snippet::Fraction,
        Snippet::Power,
        Snippet::Root,
        Snippet::Matrix,
        Snippet::Integral,
        Snippet::Derivative,
        Snippet::Sum,
        Snippet::Limit,
        Snippet::Compare,
    ] {
        items.push(Item::Tool(Tool::new(Cmd::Insert(piece))));
    }
    items.push(Item::Greek { enabled: maths });
    items.push(Item::Rule);
    items.push(Item::Tool(Tool::new(Cmd::ShowUnits).on(
        app.settings.show_side_panel && app.settings.side_panel == SidePanel::Units,
    )));
    items.push(Item::Tool(Tool::named(
        Cmd::Insert(Snippet::Solve),
        tr("Solve"),
    )));
    items
}

fn document_state(app: &App) -> (Mood, String) {
    if app.engine_lost {
        (Mood::Bad, tr("Stopped").to_owned())
    } else if app.wb.errors > 0 {
        let n = app.wb.errors.to_string();
        (Mood::Bad, trf("{} with errors", &[&n]))
    } else if app.wb.busy {
        (Mood::Busy, tr("Evaluating…").to_owned())
    } else {
        (Mood::Good, tr("Up to date").to_owned())
    }
}

fn title_bar(
    ui: &mut Ui,
    bar: Rect,
    app: &mut App,
    look: &Look,
    mode: Mode,
    ndl: bool,
    cmds: &mut Vec<Cmd>,
) {
    let ctx = ui.ctx().clone();
    let controls_left = ndl && chrome::side() == nodalia_theme::titlebar::Side::Left;
    let controls_width = if ndl && !controls_left {
        chrome::CONTROLS_WIDTH
    } else {
        0.0
    };
    let leading_width = if controls_left {
        chrome::CONTROLS_WIDTH
    } else {
        chrome::leading_inset()
    };
    // Home over a page nobody touched has nothing open: no tab, and nothing to save.
    let shown = if app.home && app.nothing_open() {
        0
    } else {
        app.tabs.len()
    };
    let labels: Vec<(String, bool)> = (0..shown).map(|i| app.tab_label(i)).collect();
    let documents: Vec<Document> = labels
        .iter()
        .map(|(name, modified)| Document {
            name,
            modified: *modified,
        })
        .collect();
    let icon = App::icon(&ctx, 24.0);
    let documenting = !app.script_mode() && !app.blocks_mode() && !app.notebook_mode();
    let title = TitleBar {
        app: abaco_app::NAME,
        icon,
        documents: &documents,
        active: if app.home {
            None
        } else {
            Some(app.tabs.active())
        },
        labels: TitleLabels {
            home: tr("Home"),
            file: tr("File"),
            save: tr("Save"),
            undo: tr("Undo"),
            redo: tr("Redo"),
            new_document: tr("New document"),
            close_document: tr("Close"),
            search: tr("Search commands"),
            menu: tr("Main menu"),
        },
        quick_access: if app.home {
            &[]
        } else if documenting {
            &[TitleAction::Save, TitleAction::Undo, TitleAction::Redo]
        } else {
            &[TitleAction::Save]
        },
        controls_width,
        leading_width,
    };
    let out = ui
        .scope_builder(UiBuilder::new().max_rect(bar), |ui| {
            eng::title_bar_trailing(
                ui,
                look,
                &title,
                |ui, rect| {
                    if chrome::drags_window(ndl) {
                        chrome::drag_area(ui, rect.with_max_x(rect.right() - controls_width))
                    } else {
                        ui.interact(rect, ui.scope_id().with("abaco_title"), Sense::hover())
                    }
                },
                |ui| app.assistant_button(ui, look),
            )
        })
        .inner;
    if ndl {
        chrome::controls(
            ui,
            if controls_left || chrome::WINDOWS_CAPTION {
                bar
            } else {
                out.controls
            },
            &look.palette,
            mode,
        );
    }
    let anchor = |x: f32| pos2(x, bar.bottom() - 4.0);
    let at = |ui: &Ui, fallback: f32| ui.ctx().pointer_interact_pos().map_or(fallback, |p| p.x);
    match out.action {
        Some(TitleAction::Home) => app.home = true,
        Some(TitleAction::File) => {
            let x = at(ui, bar.left()) - 20.0;
            ui.data_mut(|d| d.insert_temp(file_menu_id().with("at"), anchor(x)));
            egui::Popup::toggle_id(&ctx, file_menu_id());
        }
        Some(TitleAction::Menu) => {
            let x = at(ui, bar.right());
            ui.data_mut(|d| d.insert_temp(app_menu_id().with("at"), anchor(x)));
            egui::Popup::toggle_id(&ctx, app_menu_id());
        }
        Some(TitleAction::Save) => cmds.push(Cmd::Save),
        // A new tab of the kind in front; closing one asks first when it has unsaved changes.
        Some(TitleAction::NewDocument) => cmds.push(Cmd::NewBlank),
        Some(TitleAction::CloseDocument(index)) => app.click_close_tab(index),
        Some(TitleAction::Document(index)) => app.click_tab(index),
        Some(TitleAction::Search) => cmds.push(Cmd::CommandSearch),
        Some(TitleAction::Undo) => cmds.push(Cmd::Undo),
        Some(TitleAction::Redo) => cmds.push(Cmd::Redo),
        None => {}
    }
    title_menus(
        ui,
        look,
        Kind {
            scripting: app.script_mode(),
            diagrams: app.blocks_mode(),
            notebook: app.notebook_mode(),
        },
        cmds,
    );
}

/// The File menu and the hamburger menu, opened from the title bar.
/// Which workspace the File menu words itself for.
#[derive(Clone, Copy)]
struct Kind {
    scripting: bool,
    diagrams: bool,
    notebook: bool,
}

fn title_menus(ui: &mut Ui, look: &Look, kind: Kind, cmds: &mut Vec<Cmd>) {
    let Kind {
        scripting,
        diagrams,
        notebook,
    } = kind;
    let ctx = ui.ctx().clone();
    let at = |id: Id| {
        ctx.data(|d| d.get_temp::<egui::Pos2>(id.with("at")))
            .unwrap_or_default()
    };
    let popup = |id: Id| {
        menu::popup(
            egui::Popup::new(id, ctx.clone(), at(id), ui.layer_id())
                .kind(egui::PopupKind::Menu)
                .open_memory(None),
            look,
        )
    };
    let mac = cfg!(target_os = "macos");
    let item = |ui: &mut Ui, cmd: Cmd, cmds: &mut Vec<Cmd>| {
        let shortcut = cmd.shortcut_label(mac);
        let label = match (scripting, cmd) {
            _ if notebook && cmd == Cmd::NewBlank => tr("New notebook"),
            _ if notebook && cmd == Cmd::Open => tr("Open a notebook…"),
            _ if notebook && cmd == Cmd::Save => tr("Save the notebook"),
            _ if notebook && cmd == Cmd::SaveAs => tr("Save the notebook as…"),
            _ if diagrams && cmd == Cmd::NewBlank => tr("New diagram"),
            _ if diagrams && cmd == Cmd::Open => tr("Open a diagram…"),
            _ if diagrams && cmd == Cmd::Save => tr("Save the diagram"),
            _ if diagrams && cmd == Cmd::SaveAs => tr("Save the diagram as…"),
            (true, Cmd::NewBlank) => tr("New script"),
            (true, Cmd::Open) => tr("Open a script…"),
            (true, Cmd::Save) => tr("Save the script"),
            (true, Cmd::SaveAs) => tr("Save the script as…"),
            _ => cmd.translated(),
        };
        let mut row = menu::Item::new(label).gutter();
        if let Some(icon) = cmd.icon() {
            row = row.icon(icon);
        }
        if let Some(s) = &shortcut {
            row = row.shortcut(s);
        }
        if menu::item(ui, look, &row).clicked() {
            cmds.push(cmd);
            ui.close();
        }
    };
    popup(file_menu_id()).show(|ui| {
        ui.set_min_width(menu::metric::MIN_WIDTH + 40.0);
        for cmd in [Cmd::NewBlank, Cmd::OpenSample, Cmd::Open] {
            item(ui, cmd, cmds);
        }
        menu::separator(ui, look);
        for cmd in [Cmd::Save, Cmd::SaveAs] {
            item(ui, cmd, cmds);
        }
        if !(scripting || diagrams || notebook) {
            item(ui, Cmd::ExportReport, cmds);
        }
        menu::separator(ui, look);
        item(ui, Cmd::Quit, cmds);
    });
    popup(app_menu_id()).show(|ui| {
        ui.set_min_width(menu::metric::MIN_WIDTH);
        for cmd in [
            Cmd::Preferences,
            Cmd::KeyboardShortcuts,
            Cmd::CheckForUpdates,
            Cmd::About,
        ] {
            item(ui, cmd, cmds);
        }
    });
}

fn toasts(ui: &mut Ui, app: &App, look: &Look) {
    let p = &look.palette;
    let full = ui.max_rect();
    let mut y = full.bottom() - layout::STATUS_BAR - layout::GAP - 12.0;
    for toast in app.toasts.iter().rev() {
        let galley = ui.painter().layout(
            toast.text.clone(),
            eng::body(),
            color(p.text_primary),
            380.0,
        );
        let size = galley.size() + vec2(28.0, 18.0);
        let rect = Rect::from_min_size(pos2(full.right() - size.x - 16.0, y - size.y), size);
        let painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            Id::unique(("abaco-toast", toast.text.len())),
        ));
        painter.rect_filled(rect, eng::layout::ISLAND_RADIUS, color(p.surface_overlay));
        painter.galley(rect.min + vec2(14.0, 9.0), galley, color(p.text_primary));
        y = rect.top() - 8.0;
    }
}

#[cfg(test)]
mod island_tests {
    use super::*;
    use eframe::egui;
    use nodalia_theme::{Accent, Mode};

    #[test]
    fn a_panel_keeps_its_place_when_its_content_does_not_fit() {
        let ctx = egui::Context::default();
        let look = Look::new(eng::palette(Mode::Light, Accent::Abaco));
        let place = Rect::from_min_size(pos2(20.0, 20.0), vec2(120.0, 80.0));
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            island(ui, &look, place, "crowded", |ui| {
                ui.allocate_space(vec2(400.0, 300.0));
                ui.painter()
                    .rect_filled(ui.min_rect(), 0.0, egui::Color32::RED);
            });
        });
        out.textures_delta.clear();
        let fill = eng::island(&look).fill;
        let panel = out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.fill == fill => Some(r.rect),
            _ => None,
        });
        assert_eq!(panel, Some(place), "the panel grew with its content");
        let content = out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.fill == egui::Color32::RED => Some(s.clip_rect),
            _ => None,
        });
        assert!(
            content.is_some_and(|clip| place.contains_rect(clip)),
            "the content is drawn over the gap: {content:?}"
        );
    }
}
