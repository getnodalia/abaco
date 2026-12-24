// SPDX-License-Identifier: MIT OR Apache-2.0
//! The window: title bar, ribbon, outline, document, side panel and status bar. Everything here
//! only draws and collects what the person did; the app carries it out after the frame, so no
//! widget holds a borrow of the state it changes.

use abaco_app::blocks::engine::Job as BlocksJob;
use abaco_app::commands::Cmd;
use abaco_app::i18n::tr;
use abaco_app::notebook::engine::Job as NbJob;
use abaco_app::script::engine::Job;
use abaco_app::workbook::Msg;
use egui::{pos2, vec2, Id, Rect, Sense, Ui, UiBuilder};
use nodalia_theme::engineering::{
    self as eng, layout, menu, Document, Look, TitleAction, TitleBar, TitleLabels,
};
use nodalia_theme::for_egui::color;
use nodalia_theme::Mode;

use crate::app::App;
use crate::panels::HomeAction;
use crate::{blocks_ui, cells, chrome, notebook_ui, overlays, panels, script_ui};

const RIBBON_H: f32 = 84.0 + layout::RIBBON_TABS + 4.0;
const MIN_CENTER: f32 = 420.0;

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

    let ribbon = Rect::from_min_max(
        pos2(full.left() + gap, title.bottom()),
        pos2(full.right() - gap, title.bottom() + RIBBON_H),
    );
    island(ui, &look, ribbon, "ribbon", |ui| {
        let open = if app.notebook_mode() {
            Some(3)
        } else if app.blocks_mode() {
            Some(2)
        } else if app.script_mode() {
            Some(1)
        } else {
            Some(0)
        };
        let tabs = [
            Cmd::ShowDocument,
            Cmd::ShowScript,
            Cmd::ShowBlocks,
            Cmd::ShowNotebook,
        ];
        let names: Vec<&str> = tabs.iter().map(|c| short_label(*c)).collect();
        if let Some(i) = eng::ribbon_tabs(ui, &look, &names, open, |_| {}) {
            if let Some(cmd) = tabs.get(i) {
                cmds.push(*cmd);
            }
        }
        if app.notebook_mode() {
            notebook_ribbon(ui, &look, app, &mut cmds)
        } else if app.blocks_mode() {
            blocks_ribbon(ui, &look, app, &mut cmds)
        } else if app.script_mode() {
            script_ribbon(ui, &look, app, &mut cmds)
        } else {
            ribbon_tools(ui, &look, app, &mut cmds)
        }
    });

    let status = Rect::from_min_max(
        pos2(full.left() + gap, full.bottom() - layout::STATUS_BAR),
        pos2(full.right() - gap, full.bottom()),
    );
    let body = Rect::from_min_max(
        pos2(full.left() + gap, ribbon.bottom() + gap),
        pos2(full.right() - gap, status.top()),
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

    ui.scope_builder(UiBuilder::new().max_rect(status), |ui| {
        if notebooking {
            notebook_ui::status(ui, &look, app);
        } else if diagrams {
            blocks_ui::status(ui, &look, app);
        } else if scripting {
            script_ui::status(ui, &look, app);
        } else {
            panels::status(ui, &look, &app.wb, &app.settings, app.engine_lost);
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
    let icon = App::icon(ui.ctx(), 52.0);
    let back = !app.nothing_open();
    let asked = ui
        .scope_builder(UiBuilder::new().max_rect(area).id_salt("home"), |ui| {
            crate::home::home(ui, look, icon, &app.settings, &mut app.thumbs, back)
        })
        .inner;
    match asked {
        Some(HomeAction::Show(cmd)) => app.run(cmd),
        Some(HomeAction::Back) => app.home = false,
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
        body.width()
            - if l { layout::BROWSER_WIDTH + gap } else { 0.0 }
            - if r {
                layout::PROPERTIES_WIDTH + gap
            } else {
                0.0
            }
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
        let r = Rect::from_min_max(
            body.min,
            pos2(body.left() + layout::BROWSER_WIDTH, body.bottom()),
        );
        island(ui, look, r, "outline", |ui| {
            panels::outline(ui, look, &mut app.wb, msgs)
        });
        x0 = r.right() + gap;
    }
    if right {
        let r = Rect::from_min_max(
            pos2(body.right() - layout::PROPERTIES_WIDTH, body.top()),
            body.max,
        );
        let mut changed = false;
        island(ui, look, r, "side", |ui| {
            let App {
                settings,
                units,
                wb,
                ..
            } = app;
            changed = panels::side_panel(ui, look, settings, units, wb, msgs);
        });
        if changed {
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
                cells::show(ui, &mut app.wb, look, msgs);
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

fn ribbon_tools(ui: &mut Ui, look: &Look, app: &App, cmds: &mut Vec<Cmd>) {
    let selected = app.wb.selected.is_some();
    let (can_undo, can_redo) = (app.wb.can_undo(), app.wb.can_redo());
    let tool = |ui: &mut Ui, cmd: Cmd, enabled: bool, cmds: &mut Vec<Cmd>, active: bool| {
        let name = cmd.icon().unwrap_or("more");
        let text = short_label(cmd);
        let response = ui
            .add_enabled_ui(enabled, |ui| eng::ribbon_tool(ui, look, name, text, active))
            .inner;
        let hint = match cmd.shortcut_label(cfg!(target_os = "macos")) {
            Some(s) => format!("{}  {s}", cmd.translated()),
            None => cmd.translated().to_owned(),
        };
        if response.on_hover_text(hint).clicked() && enabled {
            cmds.push(cmd);
        }
    };
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        eng::ribbon_group(ui, look, tr("Document"), |ui| {
            for cmd in [Cmd::NewBlank, Cmd::Open, Cmd::Save, Cmd::OpenSample] {
                tool(ui, cmd, true, cmds, false);
            }
        });
        eng::ribbon_group(ui, look, tr("Edit"), |ui| {
            tool(ui, Cmd::Undo, can_undo, cmds, false);
            tool(ui, Cmd::Redo, can_redo, cmds, false);
        });
        eng::ribbon_group(ui, look, tr("Cells"), |ui| {
            tool(ui, Cmd::AddMath, true, cmds, false);
            tool(ui, Cmd::AddText, true, cmds, false);
            tool(ui, Cmd::Duplicate, selected, cmds, false);
            tool(ui, Cmd::DeleteCell, selected, cmds, false);
            tool(ui, Cmd::MoveUp, selected, cmds, false);
            tool(ui, Cmd::MoveDown, selected, cmds, false);
        });
        eng::ribbon_group(ui, look, tr("View"), |ui| {
            tool(
                ui,
                Cmd::ToggleNavigator,
                true,
                cmds,
                app.settings.show_navigator,
            );
            tool(
                ui,
                Cmd::ShowUnits,
                true,
                cmds,
                app.settings.show_side_panel
                    && app.settings.side_panel == abaco_app::settings::SidePanel::Units,
            );
            tool(
                ui,
                Cmd::ShowDocumentSettings,
                true,
                cmds,
                app.settings.show_side_panel
                    && app.settings.side_panel == abaco_app::settings::SidePanel::Document,
            );
        });
    });
}

/// The ribbon of the script workspace.
fn script_ribbon(ui: &mut Ui, look: &Look, app: &App, cmds: &mut Vec<Cmd>) {
    let tool = |ui: &mut Ui, cmd: Cmd, enabled: bool, cmds: &mut Vec<Cmd>, active: bool| {
        let name = cmd.icon().unwrap_or("more");
        let response = ui
            .add_enabled_ui(enabled, |ui| {
                eng::ribbon_tool(ui, look, name, short_label(cmd), active)
            })
            .inner;
        let hint = match cmd.shortcut_label(cfg!(target_os = "macos")) {
            Some(s) => format!("{}  {s}", cmd.translated()),
            None => cmd.translated().to_owned(),
        };
        if response.on_hover_text(hint).clicked() && enabled {
            cmds.push(cmd);
        }
    };
    let running = app.script.running;
    let has_figure = !app.script.figures.list.is_empty();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        eng::ribbon_group(ui, look, tr("Script"), |ui| {
            for cmd in [Cmd::NewBlank, Cmd::Open, Cmd::Save] {
                tool(ui, cmd, true, cmds, false);
            }
            tool(ui, Cmd::RunScript, !running, cmds, false);
            tool(ui, Cmd::StopScript, running, cmds, false);
        });
        eng::ribbon_group(ui, look, tr("Clear"), |ui| {
            tool(ui, Cmd::ClearWorkspace, true, cmds, false);
            tool(ui, Cmd::ClearCommandWindow, true, cmds, false);
            tool(ui, Cmd::CloseFigures, true, cmds, false);
        });
        eng::ribbon_group(ui, look, tr("Figure"), |ui| {
            tool(ui, Cmd::ExportFigure, has_figure, cmds, false);
        });
        eng::ribbon_group(ui, look, tr("View"), |ui| {
            tool(
                ui,
                Cmd::ToggleWorkspacePanel,
                true,
                cmds,
                app.settings.show_workspace_panel,
            );
            tool(
                ui,
                Cmd::ToggleFiguresPanel,
                true,
                cmds,
                app.settings.show_figures_panel,
            );
        });
    });
}

/// The ribbon of the block-diagram workspace.
fn blocks_ribbon(ui: &mut Ui, look: &Look, app: &App, cmds: &mut Vec<Cmd>) {
    let tool = |ui: &mut Ui, cmd: Cmd, enabled: bool, cmds: &mut Vec<Cmd>, active: bool| {
        let name = cmd.icon().unwrap_or("more");
        let response = ui
            .add_enabled_ui(enabled, |ui| {
                eng::ribbon_tool(ui, look, name, short_label(cmd), active)
            })
            .inner;
        let hint = match cmd.shortcut_label(cfg!(target_os = "macos")) {
            Some(s) => format!("{}  {s}", cmd.translated()),
            None => cmd.translated().to_owned(),
        };
        if response.on_hover_text(hint).clicked() && enabled {
            cmds.push(cmd);
        }
    };
    let running = app.blocks.running;
    let selected = app.blocks.selected.is_some() || app.blocks.selected_line.is_some();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        eng::ribbon_group(ui, look, tr("Diagram"), |ui| {
            for cmd in [
                Cmd::NewBlank,
                Cmd::Open,
                Cmd::Save,
                Cmd::ExportSimulink,
                Cmd::BlocksExample,
            ] {
                tool(ui, cmd, true, cmds, false);
            }
        });
        eng::ribbon_group(ui, look, tr("Simulation"), |ui| {
            tool(ui, Cmd::RunBlocks, !running, cmds, false);
            tool(ui, Cmd::StopBlocks, running, cmds, false);
        });
        eng::ribbon_group(ui, look, tr("Edit"), |ui| {
            tool(ui, Cmd::DeleteBlock, selected, cmds, false);
        });
        eng::ribbon_group(ui, look, tr("View"), |ui| {
            tool(
                ui,
                Cmd::ToggleWorkspacePanel,
                true,
                cmds,
                app.settings.show_workspace_panel,
            );
            tool(
                ui,
                Cmd::ToggleFiguresPanel,
                true,
                cmds,
                app.settings.show_figures_panel,
            );
        });
    });
}

/// The ribbon of the Wolfram Language notebook workspace.
fn notebook_ribbon(ui: &mut Ui, look: &Look, app: &App, cmds: &mut Vec<Cmd>) {
    let tool = |ui: &mut Ui, cmd: Cmd, enabled: bool, cmds: &mut Vec<Cmd>, active: bool| {
        let name = cmd.icon().unwrap_or("more");
        let label = if cmd == Cmd::AddMath {
            tr("Code")
        } else {
            short_label(cmd)
        };
        let response = ui
            .add_enabled_ui(enabled, |ui| {
                eng::ribbon_tool(ui, look, name, label, active)
            })
            .inner;
        let hint = match cmd.shortcut_label(cfg!(target_os = "macos")) {
            Some(s) => format!("{}  {s}", cmd.translated()),
            None => cmd.translated().to_owned(),
        };
        if response.on_hover_text(hint).clicked() && enabled {
            cmds.push(cmd);
        }
    };
    let running = app.notebook.running;
    let has_cell = app.notebook.selected.is_some();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        eng::ribbon_group(ui, look, tr("Notebook"), |ui| {
            for cmd in [Cmd::NewBlank, Cmd::Open, Cmd::Save] {
                tool(ui, cmd, true, cmds, false);
            }
            tool(ui, Cmd::ExportPicture, true, cmds, false);
        });
        eng::ribbon_group(ui, look, tr("Evaluate"), |ui| {
            tool(ui, Cmd::EvaluateAndAdd, has_cell, cmds, false);
            tool(ui, Cmd::RunNotebook, !running, cmds, false);
            tool(ui, Cmd::StopNotebook, running, cmds, false);
            tool(ui, Cmd::ResetNotebook, !running, cmds, false);
        });
        eng::ribbon_group(ui, look, tr("Cells"), |ui| {
            tool(ui, Cmd::AddMath, true, cmds, false);
            tool(ui, Cmd::AddText, true, cmds, false);
            tool(ui, Cmd::Duplicate, has_cell, cmds, false);
            tool(ui, Cmd::DeleteCell, has_cell, cmds, false);
            tool(ui, Cmd::MoveUp, has_cell, cmds, false);
            tool(ui, Cmd::MoveDown, has_cell, cmds, false);
        });
    });
}

/// A command's label as it fits under a ribbon icon.
fn short_label(cmd: Cmd) -> &'static str {
    match cmd {
        Cmd::NewBlank => tr("New"),
        Cmd::Open => tr("Open"),
        Cmd::Save => tr("Save"),
        Cmd::OpenSample => tr("Example"),
        Cmd::Undo => tr("Undo"),
        Cmd::Redo => tr("Redo"),
        Cmd::AddMath => tr("Maths"),
        Cmd::AddText => tr("Text"),
        Cmd::Duplicate => tr("Duplicate"),
        Cmd::DeleteCell => tr("Delete"),
        Cmd::MoveUp => tr("Up"),
        Cmd::MoveDown => tr("Down"),
        Cmd::ToggleNavigator => tr("Outline"),
        Cmd::ShowUnits => tr("Units"),
        Cmd::ShowDocumentSettings => tr("Settings"),
        Cmd::ShowDocument => tr("Document"),
        Cmd::ShowScript => tr("Script"),
        Cmd::ShowBlocks => tr("Blocks"),
        Cmd::ShowNotebook => tr("Notebook"),
        Cmd::RunNotebook => tr("Evaluate"),
        Cmd::StopNotebook => tr("Stop"),
        Cmd::ResetNotebook => tr("Reset"),
        Cmd::ExportPicture => tr("Picture"),
        Cmd::EvaluateAndAdd => tr("Run cell"),
        Cmd::RunBlocks => tr("Run"),
        Cmd::StopBlocks => tr("Stop"),
        Cmd::DeleteBlock => tr("Delete"),
        Cmd::BlocksExample => tr("Example"),
        Cmd::ExportSimulink => tr("Simulink"),
        Cmd::RunScript => tr("Run"),
        Cmd::StopScript => tr("Stop"),
        Cmd::ClearWorkspace => tr("Variables"),
        Cmd::ClearCommandWindow => tr("Window"),
        Cmd::CloseFigures => tr("Close all"),
        Cmd::ExportFigure => tr("SVG"),
        Cmd::ToggleWorkspacePanel => tr("Workspace"),
        Cmd::ToggleFiguresPanel => tr("Figures"),
        other => other.translated(),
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
    let mut y = full.bottom() - layout::STATUS_BAR - 12.0;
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
