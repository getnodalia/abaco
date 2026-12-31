// SPDX-License-Identifier: MIT OR Apache-2.0
//! The application: its state, the commands, background work and the frame loop.
//!
//! Nothing here evaluates a formula or touches a file on the window's thread. Edits become
//! [`Request`]s for the engine's worker; the file dialogs run on threads of their own and
//! answer through a channel.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

use abaco_app::blocks::engine::{BlocksEngine, Job as BlocksJob};
use abaco_app::blocks::session::{self as blocks, Session as BlocksSession};
use abaco_app::commands::{Category, Cmd};
use abaco_app::engine::{with_extension, Engine, Notice, Request};
use abaco_app::i18n::{self, tr, trf, Lang};
use abaco_app::notebook::engine::{Job as NbJob, NotebookEngine};
use abaco_app::notebook::session::{self as nb, Session as NbSession};
use abaco_app::script::engine::{Job, ScriptEngine};
use abaco_app::script::session::{self as script, ReadError, Session};
use abaco_app::settings::{Appearance, Settings, SidePanel, Workspace, MAX_ZOOM, MIN_ZOOM};
use abaco_app::workbook::{Msg, Workbook};
use nodalia_theme::engineering::{self as eng, Look};
use nodalia_theme::for_egui::Appearance as NdlAppearance;
use nodalia_theme::{Accent, Mode};

use crate::assistant::{paint_soon, Runtime};
use crate::blocks_ui::BlocksView;
use crate::figure::FigureView;
use crate::panels::{UnitsState, VariablesState};
use crate::tabs::{Parked, Tabs};
use crate::vars_view::VarsView;
use crate::{chrome, ui};
use abaco_app::files::{self, FileKind};
use abaco_app::sample::Example;

/// What waits for the person to decide about unsaved changes.
#[derive(Clone, Debug, PartialEq)]
pub enum Pending {
    NewBlank,
    Example(Example),
    OpenDialog,
    NewScript,
    NewBlocks,
    NewNotebook,
    /// A file that was picked, dropped or named: it opens in the workspace that reads it.
    OpenFile(PathBuf),
    /// Closing the tab with this id.
    CloseTab(u64),
    Quit,
}

/// What covers the document.
#[derive(Clone, Debug, PartialEq)]
pub enum Overlay {
    None,
    Search(String),
    Preferences,
    Shortcuts(String),
    About,
    Confirm(Pending),
}

pub struct Toast {
    pub text: String,
    pub until: f64,
}

/// A file dialog's answer.
enum Dialog {
    Open(Option<PathBuf>),
    SaveAs(Option<PathBuf>),
    /// A script was picked and read (`None`: the dialog was cancelled).
    ScriptOpened(Option<Result<(PathBuf, String), ReadError>>),
    ScriptSaveAs(Option<PathBuf>),
    /// A script was written; `text` is what went to disk.
    ScriptSaved {
        path: PathBuf,
        text: String,
        result: Result<(), String>,
    },
    /// A diagram was picked and read (`None`: the dialog was cancelled).
    BlocksOpened(Option<Result<(PathBuf, blocks::Loaded), String>>),
    BlocksExportAs(Option<PathBuf>),
    /// A Simulink file was written.
    BlocksExported {
        path: PathBuf,
        result: Result<(), String>,
    },
    /// A notebook was picked and read (`None`: the dialog was cancelled).
    NotebookOpened(Option<Result<(PathBuf, abaco_symbolic::notebook::Notebook), String>>),
    NotebookSaveAs(Option<PathBuf>),
    /// A notebook was written; `text` is what went to disk.
    NotebookSaved {
        path: PathBuf,
        text: String,
        result: Result<(), String>,
    },
    /// A picture was saved as SVG (`None`: the dialog was cancelled).
    PictureSaved(Option<(PathBuf, Result<(), String>)>),
    BlocksSaveAs(Option<PathBuf>),
    /// A diagram was written; `text` is what went to disk.
    BlocksSaved {
        path: PathBuf,
        text: String,
        result: Result<(), String>,
    },
}

pub struct App {
    pub settings: Settings,
    pub wb: Workbook,
    engine: Option<Engine>,
    /// The worker thread is gone: edits are not evaluated any more.
    pub engine_lost: bool,
    pub overlay: Overlay,
    /// The update check and the windows that offer and install a new release.
    updates: crate::updates::Updates,
    /// Pictures of the recent files on Home.
    pub thumbs: nodalia_theme::thumbs::Thumbs,
    /// The tabs in the title bar. The one in front lives in the fields below; the others are
    /// parked in the list.
    pub tabs: Tabs,
    /// Home (start cards and recent documents) covers the document.
    pub home: bool,
    pub toasts: Vec<Toast>,
    /// The AI assistant.
    pub ai: Runtime,
    pub units: UnitsState,
    pub variables: VariablesState,
    pub start: crate::home::State,
    /// The script workspace: editor, command window, variables, figures.
    pub script: Session,
    script_engine: Option<ScriptEngine>,
    /// The interpreter's thread is gone: scripts do not run any more.
    pub script_lost: bool,
    pub figure_view: FigureView,
    /// Made when it is first shown.
    pub vars_view: Option<VarsView>,
    /// The block-diagram workspace: the diagram, its selection and its last run.
    pub blocks: BlocksSession,
    blocks_engine: Option<BlocksEngine>,
    /// The simulation thread is gone: diagrams do not run any more.
    pub blocks_lost: bool,
    pub blocks_view: BlocksView,
    /// The notebook workspace: cells and their results.
    pub notebook: NbSession,
    notebook_engine: Option<NotebookEngine>,
    /// The symbolic kernel's thread is gone: cells do not run any more.
    pub notebook_lost: bool,
    tx: Sender<Dialog>,
    rx: Receiver<Dialog>,
    dialog_open: bool,
    /// What to do once the save that was asked for finishes.
    after_save: Option<Pending>,
    quit_ok: bool,
    applied: Option<(Appearance, bool, bool, u16)>,
    decorated: Option<bool>,
    #[cfg(target_os = "linux")]
    menu: Option<crate::linux_menu::GlobalMenu>,
    ctx: egui::Context,
    /// Documents that reach Ábaco from the file manager after it started (Finder, Open With, a
    /// second launch with a file).
    opener: nodalia_open::Opener,
}

pub fn mode_for(dark: bool, high_contrast: bool) -> Mode {
    match (dark, high_contrast) {
        (false, false) => Mode::Light,
        (true, false) => Mode::Dark,
        (false, true) => Mode::LightHc,
        (true, true) => Mode::DarkHc,
    }
}

/// Whether `appearance` means dark on this computer now.
pub fn is_dark(appearance: Appearance, ctx: &egui::Context) -> bool {
    match appearance {
        Appearance::System => ctx.theme() == egui::Theme::Dark,
        Appearance::Light => false,
        Appearance::Dark => true,
    }
}

impl App {
    pub fn new(
        ctx: &egui::Context,
        settings: Settings,
        open: Vec<PathBuf>,
        opener: nodalia_open::Opener,
    ) -> App {
        i18n::set(Lang::from_setting(&settings.language));
        let ctx = ctx.clone();
        let wake = ctx.clone();
        opener.set_wake(move || paint_soon(&wake));
        let mut fonts = eng::font_definitions();
        nodalia_arco::install_emoji(&mut fonts);
        ctx.set_fonts(fonts);
        eng::apply_text_styles(&ctx);
        let decimal = abaco_app::region::follow_system();
        ctx.options_mut(|o| o.decimal_separator = decimal);
        let (tx, rx) = channel();
        let wake = ctx.clone();
        let engine = Engine::spawn(move || paint_soon(&wake)).ok();
        let mut app = App {
            wb: Workbook::new(),
            engine_lost: engine.is_none(),
            engine,
            overlay: Overlay::None,
            updates: crate::updates::Updates::new(),
            thumbs: crate::recent_thumbs::new(),
            tabs: Tabs::new(Workspace::Document),
            home: false,
            toasts: Vec::new(),
            ai: Runtime::new(&ctx),
            units: UnitsState::default(),
            variables: VariablesState::default(),
            start: crate::home::State::new(),
            script: Session::new(),
            script_lost: false,
            script_engine: None,
            figure_view: FigureView::default(),
            vars_view: None,
            blocks: BlocksSession::new(),
            blocks_lost: false,
            blocks_engine: None,
            blocks_view: BlocksView::default(),
            notebook: NbSession::new(),
            notebook_lost: false,
            notebook_engine: None,
            tx,
            rx,
            dialog_open: false,
            after_save: None,
            quit_ok: false,
            applied: None,
            decorated: None,
            #[cfg(target_os = "linux")]
            menu: crate::linux_menu::install(
                &ctx,
                std::env::var_os("WAYLAND_DISPLAY").is_some_and(|d| !d.is_empty()),
            ),
            ctx,
            opener,
            settings,
        };
        let ctx = app.ctx.clone();
        app.apply_appearance(&ctx);
        app.wb.digits = app.settings.significant_digits;
        // The first tab is a document; the other workspaces open as tabs of their own.
        app.settings.workspace = Workspace::Document;
        app.start(open);
        app
    }

    /// The first document: a file named on the command line, the one left open last time, the
    /// sample on the very first launch, else a blank page. A launch that shows Home offers the
    /// sample there instead of opening it behind.
    fn start(&mut self, open: Vec<PathBuf>) {
        let given = open.into_iter().find(|p| p.is_file());
        if let Some(path) = given {
            let document = files::kind_of(&path) == FileKind::Document;
            self.open_file(path);
            if !document {
                self.msg(Msg::NewBlank);
            }
            return;
        }
        let last = self.settings.last_file.clone().filter(|p| p.is_file());
        if let Some(path) = last {
            self.msg(Msg::Open(path));
        } else if !self.settings.sample_shown && !self.settings.start_on_home {
            self.settings.sample_shown = true;
            self.save_settings();
            self.msg(Msg::NewExample(Example::Beam));
        } else {
            self.msg(Msg::NewBlank);
        }
        // Launched on its own, Ábaco opens on Home, to pick a module, unless the person chose to go
        // straight to the document; a file named by the person always does.
        self.home = self.settings.start_on_home;
    }

    pub fn ndl_controls(&self) -> bool {
        chrome::draws_frame(self.settings.native_window_controls)
    }

    pub fn dark(&self, ctx: &egui::Context) -> bool {
        is_dark(self.settings.appearance, ctx)
    }

    /// The colours to draw with, following the system theme when asked to.
    pub fn look(&self, ctx: &egui::Context) -> (Look, Mode) {
        let mode = mode_for(self.dark(ctx), self.settings.high_contrast);
        (Look::new(eng::palette(mode, Accent::Abaco)), mode)
    }

    /// The icon at `points`, drawn at that size so it stays sharp; made once per size.
    pub fn icon(ctx: &egui::Context, points: f32) -> Option<egui::TextureId> {
        nodalia_app_icon::texture(
            ctx,
            &nodalia_app_icon::apps::ABACO,
            nodalia_app_icon::Style::Face,
            points,
        )
        .map(|icon| icon.id())
    }

    fn apply_appearance(&mut self, ctx: &egui::Context) {
        // The sliders fill with the accent itself, not the ink egui's selection stroke carries.
        let dark = ctx.global_style().visuals.dark_mode;
        let palette = eng::palette(mode_for(dark, self.settings.high_contrast), Accent::Abaco);
        nodalia_theme::slider::set_accent(
            ctx,
            nodalia_theme::for_egui::color(palette.accent_default),
        );
        let key = (
            self.settings.appearance,
            self.settings.high_contrast,
            self.settings.reduced_motion,
            self.settings.ui_scale,
        );
        if self.applied == Some(key) {
            return;
        }
        self.applied = Some(key);
        ctx.set_zoom_factor(f32::from(self.settings.ui_scale) / 100.0);
        let appearance = |dark: bool| NdlAppearance {
            mode: mode_for(dark, self.settings.high_contrast),
            accent: Accent::Abaco,
            reduced_motion: self.settings.reduced_motion,
            ..NdlAppearance::default()
        };
        match self.settings.appearance {
            Appearance::System => eng::apply(ctx, &appearance(false), true),
            Appearance::Light => eng::apply(ctx, &appearance(false), false),
            Appearance::Dark => eng::apply(ctx, &appearance(true), false),
        }
    }

    pub fn toast(&mut self, text: impl Into<String>) {
        let now = self.ctx.input(|i| i.time);
        self.toasts.push(Toast {
            text: text.into(),
            until: now + 4.0,
        });
        self.ctx.request_repaint();
    }

    pub fn save_settings(&mut self) {
        if self.settings.save().is_err() {
            self.toast(tr("Could not save the preferences."));
        }
    }

    // --- The engine ---------------------------------------------------------------------------

    fn send(&mut self, requests: Vec<Request>) {
        for request in requests {
            let sent = match self.engine.as_mut() {
                Some(engine) => engine.send(request).is_ok(),
                None => false,
            };
            if !sent && !self.engine_lost {
                self.engine_lost = true;
                self.toast(tr(
                    "The calculation engine stopped. Save your work and restart Ábaco.",
                ));
            }
        }
    }

    /// Applies what the person did and asks the engine for what follows.
    pub fn msg(&mut self, msg: Msg) {
        let requests = self.wb.update(msg);
        self.send(requests);
    }

    pub(crate) fn poll(&mut self) {
        let replies = self.engine.as_mut().map(Engine::poll).unwrap_or_default();
        for reply in replies {
            self.wb.apply(reply);
        }
        for notice in std::mem::take(&mut self.wb.notices) {
            self.notice(notice);
        }
        self.poll_parked();
        self.poll_script();
        self.poll_blocks();
        self.poll_notebook();
        while let Ok(done) = self.rx.try_recv() {
            self.dialog_open = false;
            match done {
                Dialog::Open(Some(path)) => self.guard(Pending::OpenFile(path)),
                Dialog::SaveAs(Some(path)) => self.msg(Msg::Save(Some(with_extension(&path)))),
                Dialog::Open(None) | Dialog::SaveAs(None) | Dialog::ScriptSaveAs(None) => {
                    self.after_save = None;
                }
                Dialog::ScriptOpened(None) => {}
                Dialog::ScriptOpened(Some(Ok((path, text)))) => {
                    if self.tab_for_open(Workspace::Script, Some(&path)) == TabFor::Ready {
                        self.script.open(path, text);
                    }
                }
                Dialog::ScriptOpened(Some(Err(e))) => self.toast(read_error_text(&e)),
                Dialog::ScriptSaveAs(Some(path)) => {
                    self.write_script(script::with_script_extension(&path))
                }
                Dialog::ScriptSaved { path, text, result } => self.script_saved(path, text, result),
                Dialog::BlocksOpened(None) => {}
                Dialog::BlocksOpened(Some(Ok((path, loaded)))) => self.open_blocks(path, loaded),
                Dialog::BlocksExportAs(Some(path)) => {
                    self.export_simulink(blocks::with_simulink_extension(&path))
                }
                Dialog::BlocksExportAs(None) => {}
                Dialog::BlocksExported { path, result } => self.simulink_exported(path, result),
                Dialog::BlocksOpened(Some(Err(message))) => {
                    self.toast(trf("Could not open the diagram: {}", &[&message]));
                }
                Dialog::NotebookOpened(None) | Dialog::NotebookSaveAs(None) => {
                    self.after_save = None;
                }
                Dialog::NotebookOpened(Some(Ok((path, book)))) => self.open_notebook(path, book),
                Dialog::NotebookOpened(Some(Err(message))) => {
                    self.toast(trf("Could not open the notebook: {}", &[&message]));
                }
                Dialog::NotebookSaveAs(Some(path)) => {
                    self.write_notebook(nb::with_extension(&path))
                }
                Dialog::NotebookSaved { path, text, result } => {
                    self.notebook_saved(path, text, result)
                }
                Dialog::PictureSaved(None) => {}
                Dialog::PictureSaved(Some((path, result))) => {
                    let name = path
                        .file_name()
                        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                    match result {
                        Ok(()) => self.toast(trf("Saved {}", &[&name])),
                        Err(m) => self.toast(trf("Could not save {}: {}", &[&name, &m])),
                    }
                }
                Dialog::BlocksSaveAs(Some(path)) => {
                    self.write_blocks(blocks::with_extension(&path))
                }
                Dialog::BlocksSaveAs(None) => self.after_save = None,
                Dialog::BlocksSaved { path, text, result } => self.blocks_saved(path, text, result),
            }
        }
    }

    // --- Scripts ------------------------------------------------------------------------------

    fn poll_script(&mut self) {
        let replies = self
            .script_engine
            .as_mut()
            .map(ScriptEngine::poll)
            .unwrap_or_default();
        if replies.is_empty() {
            return;
        }
        for reply in replies {
            self.script.apply(reply);
        }
        if let Some(job) = self.script.refresh_selection() {
            self.script_send(job);
        }
        if std::mem::take(&mut self.script.figure_appeared) && !self.settings.show_figures_panel {
            self.settings.show_figures_panel = true;
            self.save_settings();
        }
    }

    /// Hands a job to the interpreter; when it is gone, says so and ends the run.
    pub fn script_send(&mut self, job: Job) {
        let sent = match self.script_engine.as_mut() {
            Some(engine) => engine.send(job).is_ok(),
            None => false,
        };
        if !sent {
            self.script.running = false;
            if !self.script_lost {
                self.script_lost = true;
                self.toast(tr(
                    "The script interpreter stopped. Save your work and restart Ábaco.",
                ));
            }
        }
    }

    fn script_saved(&mut self, path: PathBuf, text: String, result: Result<(), String>) {
        let name = path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        match result {
            Ok(()) => {
                // Typing went on while the file was written: what is on disk is older.
                self.script.dirty = self.script.editor != text;
                self.script.path = Some(path);
                self.toast(trf("Saved {}", &[&name]));
                if let Some(next) = self.after_save.take() {
                    self.guard(next);
                }
            }
            Err(message) => {
                self.after_save = None;
                self.toast(trf("Could not save {}: {}", &[&name, &message]));
            }
        }
    }

    fn write_script(&mut self, path: PathBuf) {
        let text = self.script.editor.clone();
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("save-script".into())
            .spawn(move || {
                let result = script::write_script(&path, &text).map_err(|e| e.to_string());
                let _ = tx.send(Dialog::ScriptSaved { path, text, result });
                ctx.request_repaint();
            });
        if spawned.is_err() {
            self.after_save = None;
            self.toast(tr("Could not save the script."));
        }
    }

    fn save_script(&mut self) {
        match self.script.path.clone() {
            Some(path) => self.write_script(path),
            None => self.pick_save_script(),
        }
    }

    fn pick_save_script(&mut self) {
        if self.dialog_open {
            return;
        }
        let title = tr("Save the script");
        let filter = tr("Scripts");
        let start = self
            .script
            .file_name()
            .unwrap_or_else(|| format!("{}.{}", tr("script"), script::EXTENSION));
        self.dialog("save-script-dialog", move || {
            let picked = pollster::block_on(
                rfd::AsyncFileDialog::new()
                    .set_title(title)
                    .set_file_name(start)
                    .add_filter(filter, &[script::EXTENSION])
                    .save_file(),
            )
            .map(|f| f.path().to_path_buf());
            Dialog::ScriptSaveAs(picked)
        });
    }

    // --- Notebooks ----------------------------------------------------------------------------

    fn poll_notebook(&mut self) {
        let replies = self
            .notebook_engine
            .as_mut()
            .map(NotebookEngine::poll)
            .unwrap_or_default();
        for reply in replies {
            if let Some(job) = self.notebook.apply(reply) {
                self.notebook_send(job);
            }
        }
    }

    /// Hands a job to the kernel; when it is gone, says so and ends the run.
    pub fn notebook_send(&mut self, job: NbJob) {
        let sent = match self.notebook_engine.as_mut() {
            Some(engine) => engine.send(job).is_ok(),
            None => false,
        };
        if !sent {
            self.notebook.stop();
            self.notebook.running = false;
            if !self.notebook_lost {
                self.notebook_lost = true;
                self.toast(tr(
                    "The symbolic kernel stopped. Save your work and restart Ábaco.",
                ));
            }
        }
    }

    pub fn notebook_mode(&self) -> bool {
        self.settings.workspace == Workspace::Notebook
    }

    fn open_notebook(&mut self, path: PathBuf, book: abaco_symbolic::notebook::Notebook) {
        if self.tab_for_open(Workspace::Notebook, Some(&path)) == TabFor::Ready {
            self.notebook.open(path, book);
        }
    }

    fn notebook_saved(&mut self, path: PathBuf, text: String, result: Result<(), String>) {
        let name = path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        match result {
            Ok(()) => {
                // Typing went on while the file was written: what is on disk is older.
                let now = nb::file_text(&path, &self.notebook.to_notebook()).ok();
                self.notebook.saved(path);
                self.notebook.dirty = now.as_deref() != Some(text.as_str());
                self.toast(trf("Saved {}", &[&name]));
                if let Some(next) = self.after_save.take() {
                    self.guard(next);
                }
            }
            Err(message) => {
                self.after_save = None;
                self.toast(trf("Could not save {}: {}", &[&name, &message]));
            }
        }
    }

    fn write_notebook(&mut self, path: PathBuf) {
        let text = match nb::file_text(&path, &self.notebook.to_notebook()) {
            Ok(t) => t,
            Err(message) => {
                self.after_save = None;
                self.toast(trf("Could not save the notebook: {}", &[&message]));
                return;
            }
        };
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("save-notebook".into())
            .spawn(move || {
                let result = nb::write_file(&path, &text).map_err(|e| e.to_string());
                let _ = tx.send(Dialog::NotebookSaved { path, text, result });
                ctx.request_repaint();
            });
        if spawned.is_err() {
            self.after_save = None;
            self.toast(tr("Could not save the notebook."));
        }
    }

    fn save_notebook(&mut self) {
        match self.notebook.path.clone() {
            Some(path) => self.write_notebook(path),
            None => self.pick_save_notebook(),
        }
    }

    fn pick_save_notebook(&mut self) {
        if self.dialog_open {
            return;
        }
        let title = tr("Save the notebook");
        let filter = tr("Wolfram Language notebooks and packages");
        let start = self
            .notebook
            .file_name()
            .unwrap_or_else(|| format!("{}.{}", tr("notebook"), nb::EXTENSION));
        self.dialog("save-notebook-dialog", move || {
            let picked = pollster::block_on(
                rfd::AsyncFileDialog::new()
                    .set_title(title)
                    .set_file_name(start)
                    .add_filter(filter, &[nb::EXTENSION, nb::PACKAGE_EXTENSION])
                    .save_file(),
            )
            .map(|f| f.path().to_path_buf());
            Dialog::NotebookSaveAs(picked)
        });
    }

    /// Saves the figure on show in the script panel as an SVG file.
    fn pick_export_figure(&mut self) {
        if self.dialog_open {
            return;
        }
        let current = self.script.figure;
        let svg = self
            .script
            .figures
            .list
            .iter()
            .find(|(n, _)| *n == current)
            .map(|(_, f)| abaco_script::svg::figure_svg(f, 900, 600));
        let Some(svg) = svg else {
            self.toast(tr("There is no figure to save. Try plot(1:10)."));
            return;
        };
        let title = tr("Save the figure");
        let filter = tr("SVG pictures");
        self.dialog("save-figure-dialog", move || {
            let picked = pollster::block_on(
                rfd::AsyncFileDialog::new()
                    .set_title(title)
                    .set_file_name("figure.svg")
                    .add_filter(filter, &["svg"])
                    .save_file(),
            )
            .map(|f| f.path().to_path_buf());
            Dialog::PictureSaved(picked.map(|path| {
                let path = if path.extension().is_some() {
                    path
                } else {
                    path.with_extension("svg")
                };
                let result = nb::write_file(&path, &svg).map_err(|e| e.to_string());
                (path, result)
            }))
        });
    }

    /// Saves the document as a web page that any browser opens and prints.
    fn pick_export_report(&mut self) {
        if self.dialog_open {
            return;
        }
        let name = self
            .wb
            .path
            .as_deref()
            .and_then(|p| p.file_stem())
            .map_or_else(
                || tr("Report").to_owned(),
                |s| s.to_string_lossy().into_owned(),
            );
        let page = abaco_app::report::html(&name, &self.wb.cells);
        let title = tr("Export report");
        let filter = tr("Web pages");
        self.dialog("save-report-dialog", move || {
            let picked = pollster::block_on(
                rfd::AsyncFileDialog::new()
                    .set_title(title)
                    .set_file_name(format!("{name}.html"))
                    .add_filter(filter, &["html"])
                    .save_file(),
            )
            .map(|f| f.path().to_path_buf());
            Dialog::PictureSaved(picked.map(|path| {
                let path = if path.extension().is_some() {
                    path
                } else {
                    path.with_extension("html")
                };
                let result = nb::write_file(&path, &page).map_err(|e| e.to_string());
                (path, result)
            }))
        });
    }

    /// Saves the picture the selected cell shows as an SVG file.
    fn pick_export_picture(&mut self) {
        if self.dialog_open {
            return;
        }
        let svg = self
            .notebook
            .selected
            .and_then(|id| self.notebook.cell(id))
            .and_then(|c| match &c.result {
                nb::CellResult::Value(o) => o.graphics.as_ref(),
                _ => None,
            })
            .map(|g| abaco_symbolic::graphics::to_svg(g, 720.0));
        let Some(svg) = svg else {
            self.toast(tr("The selected cell has no picture."));
            return;
        };
        let title = tr("Save the picture");
        let filter = tr("SVG pictures");
        self.dialog("save-picture-dialog", move || {
            let picked = pollster::block_on(
                rfd::AsyncFileDialog::new()
                    .set_title(title)
                    .set_file_name("picture.svg")
                    .add_filter(filter, &["svg"])
                    .save_file(),
            )
            .map(|f| f.path().to_path_buf());
            Dialog::PictureSaved(picked.map(|path| {
                let path = if path.extension().is_some() {
                    path
                } else {
                    path.with_extension("svg")
                };
                let result = nb::write_file(&path, &svg).map_err(|e| e.to_string());
                (path, result)
            }))
        });
    }

    // --- Block diagrams -----------------------------------------------------------------------

    fn poll_blocks(&mut self) {
        let replies = self
            .blocks_engine
            .as_mut()
            .map(BlocksEngine::poll)
            .unwrap_or_default();
        for reply in replies {
            self.blocks.apply(reply);
        }
    }

    /// Hands a job to the simulator; when it is gone, says so and ends the run.
    pub fn blocks_send(&mut self, job: BlocksJob) {
        let sent = match self.blocks_engine.as_mut() {
            Some(engine) => engine.send(job).is_ok(),
            None => false,
        };
        if !sent {
            self.blocks.running = false;
            if !self.blocks_lost {
                self.blocks_lost = true;
                self.toast(tr(
                    "The simulator stopped. Save your work and restart Ábaco.",
                ));
            }
        }
    }

    fn open_blocks(&mut self, path: PathBuf, loaded: blocks::Loaded) {
        // A converted Simulink model has no Ábaco file yet: saving must not overwrite the original.
        let file = if loaded.imported {
            None
        } else {
            Some(path.clone())
        };
        // Read it before a tab is made for it, so that a file that does not read leaves no
        // empty tab behind.
        let mut diagram = BlocksSession::new();
        match diagram.open(file.clone(), &loaded.text) {
            Ok(()) => {
                if self.tab_for_open(Workspace::Blocks, file.as_deref()) != TabFor::Ready {
                    return;
                }
                self.blocks = diagram;
                if loaded.imported {
                    self.blocks.dirty = true;
                    let name = path
                        .file_name()
                        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                    let message = match loaded.notes.first() {
                        None => trf("Imported {}", &[&name]),
                        Some(first) => trf(
                            "Imported {} with {} notes: {}",
                            &[&name, &loaded.notes.len().to_string(), first],
                        ),
                    };
                    self.toast(message);
                }
                self.blocks_view.fit_next = true;
            }
            Err(message) => self.toast(trf("Could not open the diagram: {}", &[&message])),
        }
    }

    fn blocks_saved(&mut self, path: PathBuf, text: String, result: Result<(), String>) {
        let name = path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        match result {
            Ok(()) => {
                // Editing went on while the file was written: what is on disk is older.
                self.blocks.dirty = self.blocks.text().map_or(true, |now| now != text);
                self.blocks.path = Some(path);
                self.toast(trf("Saved {}", &[&name]));
                if let Some(next) = self.after_save.take() {
                    self.guard(next);
                }
            }
            Err(message) => {
                self.after_save = None;
                self.toast(trf("Could not save {}: {}", &[&name, &message]));
            }
        }
    }

    fn write_blocks(&mut self, path: PathBuf) {
        let text = match self.blocks.text() {
            Ok(text) => text,
            Err(message) => {
                self.after_save = None;
                self.toast(trf("Could not save the diagram: {}", &[&message]));
                return;
            }
        };
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("save-diagram".into())
            .spawn(move || {
                let result = blocks::write_diagram(&path, &text).map_err(|e| e.to_string());
                let _ = tx.send(Dialog::BlocksSaved { path, text, result });
                ctx.request_repaint();
            });
        if spawned.is_err() {
            self.after_save = None;
            self.toast(tr("Could not save the diagram."));
        }
    }

    fn export_simulink(&mut self, path: PathBuf) {
        let text = match self.blocks.text() {
            Ok(text) => text,
            Err(message) => {
                self.toast(trf("Could not export the diagram: {}", &[&message]));
                return;
            }
        };
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("export-simulink".into())
            .spawn(move || {
                let result = blocks::simulink_bytes(&text, &path).and_then(|bytes| {
                    blocks::write_diagram(&path, bytes).map_err(|e| e.to_string())
                });
                let _ = tx.send(Dialog::BlocksExported { path, result });
                ctx.request_repaint();
            });
        if spawned.is_err() {
            self.toast(tr("Could not export the diagram."));
        }
    }

    fn simulink_exported(&mut self, path: PathBuf, result: Result<(), String>) {
        let name = path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        match result {
            Ok(()) => self.toast(trf("Exported {}", &[&name])),
            Err(message) => self.toast(trf("Could not export {}: {}", &[&name, &message])),
        }
    }

    fn pick_export_simulink(&mut self) {
        if self.dialog_open {
            return;
        }
        let title = tr("Export as a Simulink model");
        let filter = tr("Simulink models");
        let start = self.blocks.file_name().map_or_else(
            || format!("{}.slx", tr("diagram")),
            |n| {
                std::path::Path::new(&n)
                    .with_extension("slx")
                    .to_string_lossy()
                    .into_owned()
            },
        );
        self.dialog("export-simulink-dialog", move || {
            let picked = pollster::block_on(
                rfd::AsyncFileDialog::new()
                    .set_title(title)
                    .set_file_name(start)
                    .add_filter(filter, &["slx", "mdl"])
                    .save_file(),
            )
            .map(|f| f.path().to_path_buf());
            Dialog::BlocksExportAs(picked)
        });
    }

    fn save_blocks(&mut self) {
        match self.blocks.path.clone() {
            Some(path) => self.write_blocks(path),
            None => self.pick_save_blocks(),
        }
    }

    fn pick_save_blocks(&mut self) {
        if self.dialog_open {
            return;
        }
        let title = tr("Save the diagram");
        let filter = tr("Block diagrams");
        let start = self
            .blocks
            .file_name()
            .unwrap_or_else(|| format!("{}.{}", tr("diagram"), blocks::EXTENSION));
        self.dialog("save-diagram-dialog", move || {
            let picked = pollster::block_on(
                rfd::AsyncFileDialog::new()
                    .set_title(title)
                    .set_file_name(start)
                    .add_filter(filter, &[blocks::EXTENSION])
                    .save_file(),
            )
            .map(|f| f.path().to_path_buf());
            Dialog::BlocksSaveAs(picked)
        });
    }

    pub fn blocks_mode(&self) -> bool {
        self.settings.workspace == Workspace::Blocks
    }

    /// Runs a dialog on a thread of its own and answers through the channel.
    fn dialog(&mut self, name: &str, job: impl FnOnce() -> Dialog + Send + 'static) {
        self.dialog_open = true;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        let spawned = std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                let _ = tx.send(job());
                ctx.request_repaint();
            });
        if spawned.is_err() {
            self.dialog_open = false;
            self.after_save = None;
            self.toast(tr("Could not open the file dialog."));
        }
    }

    /// Switches between the maths document and the script workspace.
    pub fn set_workspace(&mut self, workspace: Workspace) {
        if self.settings.workspace != workspace {
            self.settings.workspace = workspace;
            self.save_settings();
        }
    }

    pub fn script_mode(&self) -> bool {
        self.settings.workspace == Workspace::Script
    }

    fn notice(&mut self, notice: Notice) {
        let name = |p: &Path| {
            p.file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
        };
        match notice {
            // The tab the file opens in already left Home; the file of the last session, opened by
            // the launch itself, waits behind it.
            Notice::Opened(path) => {
                self.settings.remember(&path);
                crate::home::note(&path);
                self.save_settings();
            }
            Notice::Saved(path) => {
                self.settings.remember(&path);
                crate::home::note(&path);
                self.save_settings();
                self.toast(trf("Saved {}", &[&name(&path)]));
                if let Some(next) = self.after_save.take() {
                    self.guard(next);
                }
            }
            Notice::OpenFailed { path, message } => {
                self.settings.forget(&path);
                self.save_settings();
                self.toast(trf("Could not open {}: {}", &[&name(&path), &message]));
            }
            Notice::SaveFailed { path, message } => {
                self.after_save = None;
                self.toast(trf("Could not save {}: {}", &[&name(&path), &message]));
            }
            Notice::NeedsPath => self.pick_save(),
            Notice::Rejected(message) => self.toast(message),
            Notice::Internal => {
                self.toast(tr(
                    "Something went wrong inside Ábaco. Your document was kept.",
                ));
            }
        }
    }

    // --- Files --------------------------------------------------------------------------------

    /// Opens `path` in the workspace that reads it: a document, a notebook or package, a script,
    /// a block diagram or Simulink model, or the variables of a MAT-file.
    fn open_file(&mut self, path: PathBuf) {
        match files::kind_of(&path) {
            FileKind::Document => self.open_document(path),
            FileKind::Notebook => self.dialog("open-notebook", move || {
                Dialog::NotebookOpened(Some(nb::read_file(&path).map(|book| (path, book))))
            }),
            FileKind::Script => self.dialog("open-script", move || {
                Dialog::ScriptOpened(Some(script::read_script(&path).map(|text| (path, text))))
            }),
            FileKind::Blocks => self.dialog("open-diagram", move || {
                Dialog::BlocksOpened(Some(blocks::read_diagram(&path).map(|text| (path, text))))
            }),
            FileKind::Variables => {
                self.show(Workspace::Script);
                let quoted = path.to_string_lossy().replace('\'', "''");
                if let Some(job) = self.script.run_text(&format!("load('{quoted}')")) {
                    self.script_send(job);
                }
            }
            FileKind::Unsupported => self.toast(trf(
                "Ábaco cannot open this kind of file: {}",
                &[&path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()],
            )),
        }
    }

    /// Files dropped on the window open like ones picked; a hint shows while one is over it.
    /// Opens what the file manager handed over since the last frame, and brings the window
    /// forward. Like a dropped file, it asks about unsaved work first.
    fn open_from_file_manager(&mut self, ctx: &egui::Context) {
        let Some(path) = self.opener.take_files().into_iter().next() else {
            return;
        };
        // Focus alone is ignored while the window is minimized.
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        self.guard(Pending::OpenFile(path));
    }

    fn drop_files(&mut self, ctx: &egui::Context) {
        let (dropped, hovering) = ctx.input(|i| {
            (
                i.raw
                    .dropped_files
                    .iter()
                    .map(|f| f.path().to_path_buf())
                    .filter(|p| !p.as_os_str().is_empty())
                    .collect::<Vec<_>>(),
                !i.raw.hovered_files.is_empty(),
            )
        });
        if hovering {
            let visuals = &ctx.global_style().visuals;
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::unique("drop-hint"),
            ));
            let rect = ctx.content_rect();
            painter.rect_filled(rect, 0.0, visuals.window_fill.gamma_multiply(0.85));
            painter.rect_stroke(
                rect.shrink(12.0),
                12.0,
                egui::Stroke::new(2.0, visuals.selection.bg_fill),
                egui::StrokeKind::Inside,
            );
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                tr("Drop a file to open it"),
                egui::FontId::proportional(20.0),
                visuals.strong_text_color(),
            );
        }
        if let Some(path) = dropped.into_iter().next() {
            self.guard(Pending::OpenFile(path));
        }
    }

    fn pick_open(&mut self) {
        if self.dialog_open {
            return;
        }
        self.dialog_open = true;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        let title = tr("Open a file");
        let filter = tr("Documents, notebooks, scripts and diagrams");
        let spawned = std::thread::Builder::new()
            .name("open-dialog".into())
            .spawn(move || {
                let picked = pollster::block_on(
                    rfd::AsyncFileDialog::new()
                        .set_title(title)
                        .add_filter(filter, files::OPENABLE)
                        .pick_file(),
                )
                .map(|f| f.path().to_path_buf());
                let _ = tx.send(Dialog::Open(picked));
                ctx.request_repaint();
            });
        if spawned.is_err() {
            self.dialog_open = false;
            self.toast(tr("Could not open the file dialog."));
        }
    }

    fn pick_save(&mut self) {
        if self.dialog_open {
            return;
        }
        self.dialog_open = true;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        let title = tr("Save the document");
        let filter = tr("Ábaco documents");
        let start = self
            .wb
            .file_name()
            .unwrap_or_else(|| format!("{}.{}", tr("document"), abaco_app::EXTENSION));
        let spawned = std::thread::Builder::new()
            .name("save-dialog".into())
            .spawn(move || {
                let picked = pollster::block_on(
                    rfd::AsyncFileDialog::new()
                        .set_title(title)
                        .set_file_name(start)
                        .add_filter(filter, &[abaco_app::EXTENSION])
                        .save_file(),
                )
                .map(|f| f.path().to_path_buf());
                let _ = tx.send(Dialog::SaveAs(picked));
                ctx.request_repaint();
            });
        if spawned.is_err() {
            self.dialog_open = false;
            self.after_save = None;
            self.toast(tr("Could not open the file dialog."));
        }
    }

    fn save(&mut self) {
        if self.wb.path.is_some() {
            self.msg(Msg::Save(None));
        } else {
            self.pick_save();
        }
    }

    /// Asks about unsaved changes before `pending` replaces the document.
    pub fn guard(&mut self, pending: Pending) {
        if self.unsaved(&pending) {
            self.overlay = Overlay::Confirm(pending);
        } else {
            self.proceed(pending);
        }
    }

    /// What `pending` would throw away is not saved. Opening and making things go to tabs of
    /// their own, so only closing a tab and quitting can lose work.
    fn unsaved(&self, pending: &Pending) -> bool {
        match pending {
            Pending::CloseTab(id) => self
                .tabs
                .position_of(*id)
                .is_some_and(|i| self.tab_dirty(i)),
            Pending::Quit => self.any_dirty(),
            _ => false,
        }
    }

    /// The tab whose unsaved work `pending` is about (the one in front first when it is quitting).
    fn tab_to_save(&self, pending: &Pending) -> Option<usize> {
        match pending {
            Pending::CloseTab(id) => self.tabs.position_of(*id),
            Pending::Quit => {
                let front = self.tabs.active();
                if self.tab_dirty(front) {
                    Some(front)
                } else {
                    (0..self.tabs.len()).find(|i| self.tab_dirty(*i))
                }
            }
            _ => None,
        }
    }

    /// The name of what is unsaved, for the question about it.
    pub fn unsaved_name(&self, pending: &Pending) -> String {
        let index = self.tab_to_save(pending).unwrap_or(self.tabs.active());
        self.tab_label(index).0
    }

    /// Carries out what [`App::guard`] held back (or let through).
    pub fn proceed(&mut self, pending: Pending) {
        match pending {
            Pending::NewBlank => {
                // Home's "New document" over a page nobody touched uses that page.
                let blank_front = self.home
                    && self.tabs.active_kind() == Workspace::Document
                    && self.active_is_pristine();
                if blank_front {
                    self.home = false;
                    self.set_workspace(Workspace::Document);
                } else if self.open_tab(Workspace::Document) {
                    self.msg(Msg::NewBlank);
                }
            }
            Pending::Example(example) => {
                if self.tab_for_open(Workspace::Document, None) == TabFor::Ready {
                    self.msg(Msg::NewExample(example));
                }
            }
            Pending::OpenDialog => self.pick_open(),
            Pending::NewScript => {
                self.open_blank(Workspace::Script);
            }
            Pending::NewBlocks => {
                if self.open_blank(Workspace::Blocks) {
                    self.blocks_view.fit_next = true;
                }
            }
            Pending::NewNotebook => {
                self.open_blank(Workspace::Notebook);
            }
            Pending::OpenFile(path) => self.open_file(path),
            Pending::CloseTab(id) => self.close_tab(id),
            Pending::Quit => {
                self.quit_ok = true;
                self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    /// "Save" in the unsaved-changes question: save, then carry on.
    pub fn save_then(&mut self, pending: Pending) {
        if let Some(index) = self.tab_to_save(&pending) {
            self.activate(index);
        }
        self.after_save = Some(pending);
        match self.tabs.active_kind() {
            Workspace::Notebook => self.save_notebook(),
            Workspace::Blocks => self.save_blocks(),
            Workspace::Script => self.save_script(),
            Workspace::Document => self.save(),
        }
    }

    // --- Tabs ---------------------------------------------------------------------------------

    /// Takes the session of `kind` out of the live fields (leaving a blank one that nothing
    /// uses while another kind is in front) together with the worker that evaluates it.
    fn take_live(&mut self, kind: Workspace) -> Parked {
        match kind {
            Workspace::Document => Parked::Document {
                wb: Box::new(std::mem::take(&mut self.wb)),
                engine: self.engine.take(),
                lost: std::mem::take(&mut self.engine_lost),
            },
            Workspace::Script => Parked::Script {
                session: Box::new(std::mem::take(&mut self.script)),
                engine: self.script_engine.take(),
                lost: std::mem::take(&mut self.script_lost),
                figure: Box::new(std::mem::take(&mut self.figure_view)),
            },
            Workspace::Blocks => Parked::Blocks {
                session: Box::new(std::mem::replace(&mut self.blocks, BlocksSession::new())),
                engine: self.blocks_engine.take(),
                lost: std::mem::take(&mut self.blocks_lost),
                view: Box::new(std::mem::take(&mut self.blocks_view)),
            },
            Workspace::Notebook => Parked::Notebook {
                session: Box::new(std::mem::replace(&mut self.notebook, NbSession::new())),
                engine: self.notebook_engine.take(),
                lost: std::mem::take(&mut self.notebook_lost),
            },
        }
    }

    /// Puts a tab's session and worker in the live fields.
    fn install(&mut self, parked: Parked) {
        match parked {
            Parked::Document { wb, engine, lost } => {
                self.wb = *wb;
                self.engine = engine;
                self.engine_lost = lost;
            }
            Parked::Script {
                session,
                engine,
                lost,
                figure,
            } => {
                self.script = *session;
                self.script_engine = engine;
                self.script_lost = lost;
                self.figure_view = *figure;
            }
            Parked::Blocks {
                session,
                engine,
                lost,
                view,
            } => {
                self.blocks = *session;
                self.blocks_engine = engine;
                self.blocks_lost = lost;
                self.blocks_view = *view;
            }
            Parked::Notebook {
                session,
                engine,
                lost,
            } => {
                self.notebook = *session;
                self.notebook_engine = engine;
                self.notebook_lost = lost;
            }
        }
    }

    /// A blank session of `kind` with a worker of its own.
    fn fresh(&self, kind: Workspace) -> Parked {
        let ctx = self.ctx.clone();
        let wake = move || paint_soon(&ctx);
        match kind {
            Workspace::Document => {
                let engine = Engine::spawn(wake).ok();
                let mut wb = Workbook::new();
                wb.digits = self.settings.significant_digits;
                Parked::Document {
                    wb: Box::new(wb),
                    lost: engine.is_none(),
                    engine,
                }
            }
            Workspace::Script => {
                let engine = ScriptEngine::spawn(wake).ok();
                Parked::Script {
                    session: Box::default(),
                    lost: engine.is_none(),
                    engine,
                    figure: Box::default(),
                }
            }
            Workspace::Blocks => {
                let engine = BlocksEngine::spawn(wake).ok();
                Parked::Blocks {
                    session: Box::new(BlocksSession::new()),
                    lost: engine.is_none(),
                    engine,
                    view: Box::default(),
                }
            }
            Workspace::Notebook => {
                let engine = NotebookEngine::spawn(wake).ok();
                Parked::Notebook {
                    session: Box::new(NbSession::new()),
                    lost: engine.is_none(),
                    engine,
                }
            }
        }
    }

    /// Parks what the tab in front holds, leaving the live fields blank.
    fn park_active(&mut self) {
        let kind = self.tabs.active_kind();
        let parked = self.take_live(kind);
        let index = self.tabs.active();
        if let Some(tab) = self.tabs.get_mut(index) {
            tab.parked = Some(parked);
        }
    }

    /// Puts the tab at `index` in front.
    pub fn activate(&mut self, index: usize) {
        self.home = false;
        if index != self.tabs.active() {
            let target = self.tabs.get_mut(index).and_then(|t| t.parked.take());
            if let Some(target) = target {
                self.park_active();
                self.install(target);
                self.tabs.set_active(index);
            }
        }
        self.set_workspace(self.tabs.active_kind());
    }

    /// Opens a blank tab of `kind` in front of the others. `false` when there are too many.
    fn open_tab(&mut self, kind: Workspace) -> bool {
        if self.tabs.is_full() {
            self.toast(tr("Too many tabs are open. Close one first."));
            return false;
        }
        self.park_active();
        self.tabs.push(kind);
        let fresh = self.fresh(kind);
        self.install(fresh);
        self.home = false;
        self.set_workspace(kind);
        true
    }

    /// Opens a blank tab of `kind`; from Home with nothing open, in place of the page a launch
    /// starts with, which nobody asked for.
    fn open_blank(&mut self, kind: Workspace) -> bool {
        if self.home && self.nothing_open() {
            self.restart_active(kind);
            return true;
        }
        self.open_tab(kind)
    }

    /// Replaces the tab in front, which nobody has used, by a blank one of `kind`.
    fn restart_active(&mut self, kind: Workspace) {
        let old = self.tabs.active_kind();
        self.take_live(old).discard();
        self.tabs.retarget_active(kind);
        let fresh = self.fresh(kind);
        self.install(fresh);
        self.home = false;
        self.set_workspace(kind);
    }

    /// Brings a workspace of `kind` forward: the tab of that kind used last, else a new one.
    pub fn show(&mut self, kind: Workspace) {
        if self.tabs.active_kind() == kind {
            self.home = false;
            self.set_workspace(kind);
        } else if let Some(index) = self.tabs.latest_of(kind) {
            self.activate(index);
        } else {
            self.open_tab(kind);
        }
    }

    /// Closes the tab with this id. The last tab is replaced by a blank document.
    pub(crate) fn close_tab(&mut self, id: u64) {
        let Some(index) = self.tabs.position_of(id) else {
            return;
        };
        if self.tabs.len() == 1 {
            self.restart_active(Workspace::Document);
            self.msg(Msg::NewBlank);
        } else if index == self.tabs.active() {
            let kind = self.tabs.active_kind();
            self.take_live(kind).discard();
            self.tabs.remove(index);
            let front = self.tabs.active();
            if let Some(next) = self.tabs.get_mut(front).and_then(|t| t.parked.take()) {
                self.install(next);
            }
            self.set_workspace(self.tabs.active_kind());
        } else if let Some(tab) = self.tabs.remove(index) {
            if let Some(parked) = tab.parked {
                parked.discard();
            }
        }
    }

    /// A click on a tab in the title bar. While a file dialog is open the tab in front is what
    /// the dialog is about, so the tabs wait.
    pub fn click_tab(&mut self, index: usize) {
        if !self.dialog_open {
            self.activate(index);
        }
    }

    /// The close button of a tab in the title bar.
    pub fn click_close_tab(&mut self, index: usize) {
        if self.dialog_open {
            return;
        }
        if let Some(id) = self.tabs.get(index).map(|t| t.id) {
            self.guard(Pending::CloseTab(id));
        }
    }

    /// The tab's name and whether it has unsaved changes.
    pub fn tab_label(&self, index: usize) -> (String, bool) {
        if index == self.tabs.active() {
            (self.dirty_title(), self.title_modified())
        } else {
            self.tabs
                .get(index)
                .and_then(|t| t.parked.as_ref())
                .map_or_else(
                    || (tr("Untitled").to_owned(), false),
                    |p| (p.name(), p.dirty()),
                )
        }
    }

    fn tab_dirty(&self, index: usize) -> bool {
        self.tab_label(index).1
    }

    /// Something in some tab is not saved.
    pub fn any_dirty(&self) -> bool {
        (0..self.tabs.len()).any(|i| self.tab_dirty(i))
    }

    fn tab_path(&self, index: usize) -> Option<PathBuf> {
        if index == self.tabs.active() {
            match self.tabs.active_kind() {
                Workspace::Document => self.wb.path.clone(),
                Workspace::Script => self.script.path.clone(),
                Workspace::Blocks => self.blocks.path.clone(),
                Workspace::Notebook => self.notebook.path.clone(),
            }
        } else {
            self.tabs
                .get(index)
                .and_then(|t| t.parked.as_ref())
                .and_then(Parked::path)
        }
    }

    /// The tab in front has no file and nothing in it that is worth keeping.
    /// Whether all there is is the blank page a launch starts with.
    pub fn nothing_open(&self) -> bool {
        self.tabs.len() == 1
            && self.tabs.active_kind() == Workspace::Document
            && self.active_is_pristine()
    }

    fn active_is_pristine(&self) -> bool {
        match self.tabs.active_kind() {
            Workspace::Document => {
                self.wb.path.is_none()
                    && !self.wb.dirty
                    && self.wb.cells.len() <= 1
                    && self.wb.cells.iter().all(|c| c.is_blank())
            }
            Workspace::Script => {
                self.script.path.is_none()
                    && !self.script.dirty
                    && self.script.editor.trim().is_empty()
            }
            Workspace::Blocks => self.blocks.path.is_none() && !self.blocks.dirty,
            Workspace::Notebook => self.notebook.path.is_none() && !self.notebook.dirty,
        }
    }

    /// Makes ready the tab a file of `kind` opens in: the tab that already holds it (which comes
    /// forward and keeps what it has), the one in front when nothing is in it, or a new one.
    fn tab_for_open(&mut self, kind: Workspace, path: Option<&Path>) -> TabFor {
        if let Some(path) = path {
            let held = (0..self.tabs.len()).find(|&i| {
                self.tabs.get(i).is_some_and(|t| t.kind == kind)
                    && self.tab_path(i).is_some_and(|p| same_file(&p, path))
            });
            if let Some(index) = held {
                self.activate(index);
                return TabFor::Existing;
            }
        }
        if self.active_is_pristine() {
            if self.tabs.active_kind() != kind {
                self.restart_active(kind);
            }
            self.home = false;
            self.set_workspace(kind);
            TabFor::Ready
        } else if self.open_tab(kind) {
            TabFor::Ready
        } else {
            TabFor::Full
        }
    }

    /// Makes ready a blank page of `kind` for the assistant: the one in front when nothing is in
    /// it, else a new tab. `false` when there are too many.
    pub(crate) fn open_page(&mut self, kind: Workspace) -> bool {
        let blank = self.tabs.active_kind() == Workspace::Document && self.active_is_pristine();
        if self.tab_for_open(kind, None) != TabFor::Ready {
            return false;
        }
        if kind == Workspace::Document && !blank {
            self.msg(Msg::NewBlank);
        }
        true
    }

    /// The window's egui context.
    pub(crate) fn context(&self) -> &egui::Context {
        &self.ctx
    }

    /// Whether the tab at `index` was opened from a file or saved to one.
    pub(crate) fn has_file(&self, index: usize) -> bool {
        self.tab_path(index).is_some()
    }

    /// Whether what is in front is still being worked out.
    pub(crate) fn busy(&self) -> bool {
        match self.tabs.active_kind() {
            Workspace::Document => self.engine.as_ref().is_some_and(|e| e.in_flight() > 0),
            Workspace::Script => self.script.running,
            Workspace::Blocks => self.blocks.running,
            Workspace::Notebook => self.notebook.running,
        }
    }

    /// Whether the worker of what is in front is gone, so nothing is worked out any more.
    pub(crate) fn lost(&self) -> bool {
        match self.tabs.active_kind() {
            Workspace::Document => self.engine_lost,
            Workspace::Script => self.script_lost,
            Workspace::Blocks => self.blocks_lost,
            Workspace::Notebook => self.notebook_lost,
        }
    }

    /// Opens a maths document in a tab: the one that holds it already, a blank one, or a new one.
    fn open_document(&mut self, path: PathBuf) {
        let pristine = self.tabs.active_kind() == Workspace::Document && self.active_is_pristine();
        if self.tab_for_open(Workspace::Document, Some(&path)) != TabFor::Ready {
            return;
        }
        if !pristine {
            // A file that does not open leaves a blank page, not nothing.
            self.msg(Msg::NewBlank);
        }
        self.msg(Msg::Open(path));
    }

    /// Folds in what the tabs behind the front one were told, so that what they hold is current
    /// when their tab comes forward, when asking whether they are saved and when the assistant
    /// reads them.
    fn poll_parked(&mut self) {
        for tab in self.tabs.iter_mut() {
            match tab.parked.as_mut() {
                Some(Parked::Document {
                    wb,
                    engine: Some(engine),
                    ..
                }) => {
                    for reply in engine.poll() {
                        wb.apply(reply);
                    }
                }
                Some(Parked::Script {
                    session,
                    engine: Some(engine),
                    ..
                }) => {
                    for reply in engine.poll() {
                        session.apply(reply);
                    }
                }
                Some(Parked::Blocks {
                    session,
                    engine: Some(engine),
                    ..
                }) => {
                    for reply in engine.poll() {
                        session.apply(reply);
                    }
                }
                Some(Parked::Notebook {
                    session,
                    engine: Some(engine),
                    lost,
                }) => {
                    for reply in engine.poll() {
                        if let Some(next) = session.apply(reply) {
                            if engine.send(next).is_err() {
                                session.running = false;
                                *lost = true;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    // --- Commands -----------------------------------------------------------------------------

    pub fn run(&mut self, cmd: Cmd) {
        let selected = self.wb.selected;
        let scripting = self.script_mode() && !self.home;
        let diagrams = self.blocks_mode() && !self.home;
        let notebooking = self.notebook_mode() && !self.home;
        let cell = self.notebook.selected;
        match cmd {
            // Undo and Redo are the document's: the other workspaces keep their own text fields' history.
            Cmd::Undo | Cmd::Redo if scripting || diagrams || notebooking => {}
            Cmd::Undo => self.msg(Msg::Undo),
            Cmd::Redo => self.msg(Msg::Redo),
            Cmd::NewBlank if notebooking => self.guard(Pending::NewNotebook),
            Cmd::Save if notebooking => self.save_notebook(),
            Cmd::SaveAs if notebooking => self.pick_save_notebook(),
            Cmd::AddMath if notebooking => {
                if self.notebook.add("Input", cell).is_none() {
                    self.toast(tr("The notebook is full."));
                }
            }
            Cmd::AddText if notebooking => {
                if self.notebook.add("Text", cell).is_none() {
                    self.toast(tr("The notebook is full."));
                }
            }
            Cmd::EvaluateAndAdd if notebooking => {
                if let Some(id) = cell {
                    if let Some(job) = self.notebook.run_cell(id) {
                        self.notebook_send(job);
                    }
                    self.notebook.advance(id);
                }
            }
            Cmd::Duplicate if notebooking => {
                if let Some(id) = cell {
                    self.notebook.duplicate(id);
                }
            }
            Cmd::DeleteCell if notebooking => {
                if let Some(id) = cell {
                    self.notebook.remove(id);
                }
            }
            Cmd::MoveUp if notebooking => {
                if let Some(id) = cell {
                    self.notebook.move_up(id);
                }
            }
            Cmd::MoveDown if notebooking => {
                if let Some(id) = cell {
                    self.notebook.move_down(id);
                }
            }
            Cmd::NewBlank if diagrams => self.guard(Pending::NewBlocks),
            Cmd::Save if diagrams => self.save_blocks(),
            Cmd::SaveAs if diagrams => self.pick_save_blocks(),
            Cmd::NewBlank if scripting => self.guard(Pending::NewScript),
            Cmd::Save if scripting => self.save_script(),
            Cmd::SaveAs if scripting => self.pick_save_script(),
            Cmd::NewBlank => self.guard(Pending::NewBlank),
            Cmd::OpenSample => self.guard(Pending::Example(Example::Beam)),
            Cmd::Open => self.guard(Pending::OpenDialog),
            Cmd::Save => self.save(),
            Cmd::SaveAs => self.pick_save(),
            Cmd::Quit => self.guard(Pending::Quit),
            Cmd::AddMath => {
                self.home = false;
                self.msg(Msg::AddMath { after: selected });
            }
            Cmd::AddText => {
                self.home = false;
                self.msg(Msg::AddText { after: selected });
            }
            // The other workspaces have no formulas to write in.
            Cmd::Insert(what) => {
                self.show(Workspace::Document);
                self.msg(Msg::Insert(what));
            }
            Cmd::ExportReport => self.pick_export_report(),
            Cmd::ShowVariables => self.show_panel(SidePanel::Variables),
            Cmd::ZoomIn => self.zoom_page(self.settings.page_zoom.saturating_add(10)),
            Cmd::ZoomOut => self.zoom_page(self.settings.page_zoom.saturating_sub(10)),
            Cmd::ZoomReset => self.zoom_page(100),
            Cmd::EvaluateAndAdd => {
                self.home = false;
                self.msg(Msg::EvaluateAndAdd);
            }
            Cmd::Duplicate => {
                if let Some(id) = selected {
                    self.msg(Msg::Duplicate(id));
                }
            }
            Cmd::DeleteCell => {
                if let Some(id) = selected {
                    self.msg(Msg::Remove(id));
                }
            }
            Cmd::MoveUp => {
                if let Some(id) = selected {
                    self.msg(Msg::MoveUp(id));
                }
            }
            Cmd::MoveDown => {
                if let Some(id) = selected {
                    self.msg(Msg::MoveDown(id));
                }
            }
            Cmd::ToggleNavigator => {
                self.settings.show_navigator = !self.settings.show_navigator;
                self.save_settings();
            }
            Cmd::ToggleAssistant => self.toggle_assistant(),
            Cmd::ToggleSidePanel => {
                self.settings.show_side_panel = !self.settings.show_side_panel;
                self.save_settings();
            }
            Cmd::ShowUnits => self.show_panel(SidePanel::Units),
            Cmd::ShowDocumentSettings => self.show_panel(SidePanel::Document),
            Cmd::ShowDocument => self.show(Workspace::Document),
            Cmd::ShowScript => self.show(Workspace::Script),
            Cmd::ShowBlocks => self.show(Workspace::Blocks),
            Cmd::ShowNotebook => self.show(Workspace::Notebook),
            Cmd::RunNotebook => {
                self.show(Workspace::Notebook);
                if let Some(job) = self.notebook.run_all() {
                    self.notebook_send(job);
                }
            }
            Cmd::StopNotebook => {
                self.notebook.stop();
                if let Some(engine) = &self.notebook_engine {
                    engine.stop();
                }
            }
            Cmd::ResetNotebook => {
                let job = self.notebook.reset();
                self.notebook_send(job);
            }
            Cmd::ExportPicture => self.pick_export_picture(),
            Cmd::RunBlocks => {
                self.show(Workspace::Blocks);
                if let Some(job) = self.blocks.run() {
                    self.blocks_send(job);
                }
            }
            Cmd::StopBlocks => {
                if let Some(engine) = &self.blocks_engine {
                    engine.stop();
                }
            }
            Cmd::DeleteBlock => self.blocks.delete_selected(),
            Cmd::ExportSimulink => self.pick_export_simulink(),
            Cmd::BlocksExample => {
                if self.tab_for_open(Workspace::Blocks, None) == TabFor::Ready {
                    self.blocks.open_example();
                    self.blocks_view.fit_next = true;
                }
            }
            Cmd::ToggleWorkspacePanel => {
                self.settings.show_workspace_panel = !self.settings.show_workspace_panel;
                self.save_settings();
            }
            Cmd::ToggleFiguresPanel => {
                self.settings.show_figures_panel = !self.settings.show_figures_panel;
                self.save_settings();
            }
            Cmd::RunScript => {
                self.show(Workspace::Script);
                if let Some(job) = self.script.run_editor() {
                    self.script_send(job);
                }
            }
            Cmd::StopScript => {
                if let Some(engine) = &self.script_engine {
                    engine.stop();
                }
            }
            Cmd::ClearWorkspace => self.script_send(Job::ClearVariables),
            Cmd::ClearCommandWindow => self.script.clear_window(),
            Cmd::CloseFigures => self.script_send(Job::CloseFigures),
            Cmd::ExportFigure => self.pick_export_figure(),
            Cmd::CommandSearch => self.overlay = Overlay::Search(String::new()),
            Cmd::Preferences => self.overlay = Overlay::Preferences,
            Cmd::KeyboardShortcuts => self.overlay = Overlay::Shortcuts(String::new()),
            Cmd::CheckForUpdates => self.updates.check_now(),
            Cmd::About => self.overlay = Overlay::About,
        }
    }

    fn zoom_page(&mut self, percent: u16) {
        self.settings.page_zoom = percent.clamp(MIN_ZOOM, MAX_ZOOM);
        self.save_settings();
    }

    fn show_panel(&mut self, panel: SidePanel) {
        self.settings.side_panel = panel;
        self.settings.show_side_panel = true;
        self.save_settings();
    }

    /// Runs the commands whose shortcut was pressed this frame.
    fn shortcuts(&mut self, ctx: &egui::Context) {
        if self.overlay != Overlay::None || self.updates.is_open() {
            return;
        }
        // Most specific first: egui matches a shortcut even when Shift or Alt are also held.
        let mut table: Vec<(Cmd, egui::KeyboardShortcut)> = Cmd::ALL
            .iter()
            .filter(|c| !(self.script_mode() && !self.home && c.category() == Category::Cells))
            .filter(|c| !(self.blocks_mode() && !self.home && c.category() == Category::Cells))
            .filter(|c| !(self.notebook_mode() && !self.home && matches!(c, Cmd::Undo | Cmd::Redo)))
            .filter_map(|c| c.shortcut().map(|s| (*c, s)))
            .collect();
        table.sort_by_key(|(_, s)| {
            std::cmp::Reverse(u8::from(s.modifiers.shift) + u8::from(s.modifiers.alt))
        });
        let mut commands = Vec::new();
        ctx.input_mut(|i| {
            for (cmd, s) in &table {
                if i.consume_shortcut(s) {
                    commands.push(*cmd);
                }
            }
        });
        for cmd in commands {
            self.run(cmd);
        }
    }

    /// The name the title bar shows: the document's, or the script's in the script workspace.
    pub fn dirty_title(&self) -> String {
        if self.notebook_mode() {
            self.notebook
                .file_name()
                .unwrap_or_else(|| tr("Untitled notebook").to_owned())
        } else if self.blocks_mode() {
            self.blocks
                .file_name()
                .unwrap_or_else(|| tr("Untitled diagram").to_owned())
        } else if self.script_mode() {
            self.script
                .file_name()
                .unwrap_or_else(|| tr("Untitled script").to_owned())
        } else {
            self.wb
                .file_name()
                .unwrap_or_else(|| tr("Untitled").to_owned())
        }
    }

    /// The open document or script has changes that are not on disk.
    pub fn title_modified(&self) -> bool {
        if self.notebook_mode() {
            self.notebook.dirty
        } else if self.blocks_mode() {
            self.blocks.dirty
        } else if self.script_mode() {
            self.script.dirty
        } else {
            self.wb.dirty
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.apply_appearance(&ctx);
        crate::style::set(&ctx, &self.settings);
        self.poll();

        let decorated = !self.ndl_controls();
        if self.decorated != Some(decorated) {
            if self.decorated.is_some() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(decorated));
            }
            self.decorated = Some(decorated);
        }

        // Closing the window asks about unsaved work first.
        if ctx.input(|i| i.viewport().close_requested()) && !self.quit_ok && self.any_dirty() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.overlay = Overlay::Confirm(Pending::Quit);
        }

        self.shortcuts(&ctx);
        self.drop_files(&ctx);
        self.open_from_file_manager(&ctx);
        self.assistant_tick(&ctx);
        ui::show(ui, self);
        // An install waits until nothing is unsaved and no dialog is open.
        let safe_to_close =
            !(self.any_dirty() || self.dialog_open || self.overlay != Overlay::None);
        self.updates
            .frame(&ctx, safe_to_close, self.settings.check_updates);

        #[cfg(target_os = "linux")]
        if let Some(menu) = &self.menu {
            for id in menu.take() {
                if let Some(cmd) = Cmd::from_id(&id) {
                    self.run(cmd);
                }
            }
        }

        let now = ctx.input(|i| i.time);
        self.toasts.retain(|t| t.until > now);
        if !self.toasts.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.window_fill.to_normalized_gamma_f32()
    }
}

#[cfg(test)]
pub(crate) mod tab_tests;

/// What making ready a tab for a file came to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum TabFor {
    /// A tab is ready for the file's content.
    Ready,
    /// A tab already holds the file: it came forward and keeps what it has.
    Existing,
    /// There are too many tabs.
    Full,
}

/// Both paths name the same file.
fn same_file(a: &Path, b: &Path) -> bool {
    a == b
        || matches!(
            (std::fs::canonicalize(a), std::fs::canonicalize(b)),
            (Ok(x), Ok(y)) if x == y
        )
}

/// What went wrong reading a script, in words.
fn read_error_text(error: &ReadError) -> String {
    match error {
        ReadError::TooLarge => tr("The file is too large to open as a script.").to_owned(),
        ReadError::NotText => tr("The file is not text.").to_owned(),
        ReadError::Io(message) => trf("Could not open the script: {}", &[message]),
    }
}
