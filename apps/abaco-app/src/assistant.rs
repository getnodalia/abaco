// SPDX-License-Identifier: MIT OR Apache-2.0
//! The AI assistant: the suite's shared chat (`nodalia-assistant`, from nodalia-design
//! `packages/assistant`) at the right edge, its button in the title bar, its page in Preferences,
//! the person's own agents over MCP, and one set of tools over the open tabs for all of them.
//!
//! Every change is on screen and is one step the person can take back. Nothing here reads or
//! writes a file, and a script the assistant runs cannot either. What takes time runs on the
//! worker of its tab: a call starts it, the window goes on, and the answer waits for it.

mod blocks;
mod cells;
mod history;
mod input;
mod lookup;
mod picture;
mod schema;
mod script;
mod show;
#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::time::{Duration, Instant};

use abaco_app::i18n::{self, tr, trf};
use abaco_app::notebook::engine::Job as NbJob;
use abaco_app::notebook::session::CellResult;
use abaco_app::script::engine::Job;
use abaco_app::settings::Workspace;
use egui::{pos2, Context, Rect, Ui, UiBuilder};
use nodalia_assistant::{Assistant, Host, Lang, ToolOutput, ToolSpec};
use nodalia_theme::engineering::{home_look, layout, preferences::Cx, Look};
use serde_json::{json, Value};

use crate::app::{App, Overlay};
use history::{Content, History};
use input::{add, flag, maybe_count, maybe_text};

/// The program's name for the assistant's settings and for MCP.
const APP: &str = "abaco";
/// The title bar's button, as tall as the bar's own.
const BUTTON: f32 = 30.0;
/// How long a call waits for a worker before it says how it goes: a program outside gives up on a
/// tool that takes two minutes.
const PATIENCE: Duration = Duration::from_secs(90);
/// A call nobody asked about for this long was given up.
const FORGOTTEN: Duration = Duration::from_secs(20);

/// The window's assistant and what it keeps between frames.
pub struct Runtime {
    pub assistant: Option<Assistant>,
    history: History,
    going: Option<Going>,
    shot: Option<picture::Shot>,
    /// Where the work is drawn: the window without its title bar and without the chat.
    content: Rect,
}

impl Runtime {
    /// The assistant with the person's saved choices, reachable by their agents if they allow it.
    pub fn new(ctx: &Context) -> Runtime {
        let waker = ctx.clone();
        let assistant = if cfg!(test) {
            Assistant::with_settings(nodalia_assistant::Settings::default(), Arc::new(|| {}))
        } else {
            Assistant::for_app(APP, Arc::new(move || paint_soon(&waker)))
                .reachable_as(APP, env!("CARGO_PKG_VERSION"))
        };
        Runtime {
            assistant: Some(assistant),
            history: History::default(),
            going: None,
            shot: None,
            content: Rect::NOTHING,
        }
    }

    /// Whether the window offers the chat: the person did not turn it off.
    fn offered(&self) -> bool {
        self.assistant.as_ref().is_some_and(|a| a.settings.enabled)
    }

    /// Whether the chat is on screen.
    fn open(&self) -> bool {
        self.offered() && self.assistant.as_ref().is_some_and(|a| a.open)
    }
}

/// Paints even while the window is hidden, which is when an agent works alone.
pub fn paint_soon(ctx: &Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
    ctx.request_repaint();
}

/// The language the component speaks.
fn lang() -> Lang {
    Lang::from_code(i18n::code())
}

impl App {
    /// Opens or closes the chat, or shows the page that turns it on when it is off.
    pub fn toggle_assistant(&mut self) {
        if !self.ai.offered() {
            self.assistant_preferences();
        } else if let Some(a) = &mut self.ai.assistant {
            a.open = !a.open;
        }
    }

    fn assistant_preferences(&mut self) {
        crate::prefs::go_to(self.context(), "assistant");
        self.overlay = Overlay::Preferences;
    }

    /// Runs `f` with the assistant and its hands on the app. The assistant lives in the app and
    /// its host borrows the app, so it is taken out for the duration.
    fn with_assistant<R>(
        &mut self,
        ctx: &Context,
        f: impl FnOnce(&mut Assistant, &mut dyn Host) -> R,
    ) -> Option<R> {
        let mut assistant = self.ai.assistant.take()?;
        assistant.lang = lang();
        let result = f(&mut assistant, &mut Desk { app: self, ctx });
        self.ai.assistant = Some(assistant);
        Some(result)
    }

    /// Once a frame: runs the model's pending calls, moves its answer along and answers the
    /// person's own agents.
    pub fn assistant_tick(&mut self, ctx: &Context) {
        if self
            .with_assistant(ctx, |a, host| a.poll(host))
            .unwrap_or(false)
        {
            paint_soon(ctx);
        }
    }

    /// The title bar's button, which opens and closes the chat.
    pub fn assistant_button(&mut self, ui: &mut Ui, look: &Look) {
        if !self.ai.offered() {
            return;
        }
        let Some(a) = &mut self.ai.assistant else {
            return;
        };
        a.lang = lang();
        let label = a.lang.t("Assistant");
        nodalia_assistant::ui::button_sized(ui, &home_look(look), a, BUTTON)
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    }

    /// The chat, an island at the right edge beside whatever the window shows. Returns the part
    /// of `full` that is left for it, whose title bar ends at `top`.
    pub fn assistant_panel(&mut self, ui: &mut Ui, look: &Look, full: Rect, top: f32) -> Rect {
        let mut rest = full;
        if self.ai.open() {
            let gap = layout::GAP;
            let room = Rect::from_min_max(
                pos2(full.right() - gap - nodalia_assistant::ui::PANEL_WIDTH, top),
                pos2(full.right() - gap, full.bottom() - gap),
            );
            let ctx = ui.ctx().clone();
            let out = ui
                .scope_builder(UiBuilder::new().max_rect(room).id_salt("assistant"), |ui| {
                    self.with_assistant(&ctx, |a, host| {
                        nodalia_assistant::ui::panel(ui, &home_look(look), a, host)
                    })
                })
                .inner;
            if out.is_some_and(|o| o.open_preferences) {
                self.assistant_preferences();
            }
            rest.set_right(room.left());
        }
        self.ai.content = rest.with_min_y(top);
        rest
    }
}

/// The assistant's page of Preferences.
pub fn preferences(ui: &mut Ui, cx: &Cx, look: &Look, assistant: &mut Option<Assistant>) {
    let words = format!(
        "{} {}",
        tr("AI provider, model and API key"),
        tr("Your own agents over MCP")
    );
    cx.block(ui, &words, |ui| match assistant {
        Some(a) => {
            a.lang = lang();
            nodalia_assistant::ui::preferences_page(ui, &home_look(look), a, abaco_app::NAME);
        }
        None => {
            ui.label(tr("The assistant is not available here."));
        }
    });
}

/// How far a call that needs a worker has got.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// Its tab has to come forward or be opened.
    Start,
    /// It changes the tab when the worker is idle.
    Change,
    /// The worker is on what the call asked for.
    Work,
    /// There is an answer to give.
    Done,
}

/// The call being worked on, between one frame and the next.
struct Going {
    key: String,
    since: Instant,
    asked: Instant,
    stage: Stage,
    failed: Option<String>,
    /// The tab it works on, and the one that was in front when it opened it.
    tab: u64,
    opened: Option<u64>,
    /// Where the command window was when the run started.
    mark: usize,
    /// It ran something.
    ran: bool,
}

impl Going {
    fn new(key: String) -> Going {
        let now = Instant::now();
        Going {
            key,
            since: now,
            asked: now,
            stage: Stage::Start,
            failed: None,
            tab: 0,
            opened: None,
            mark: 0,
            ran: false,
        }
    }

    fn fail(&mut self, why: String) {
        self.failed = Some(why);
        self.stage = Stage::Done;
    }
}

fn key_of(tool: &str, input: &Value) -> String {
    format!("{tool} {input}")
}

/// The kind of tab a tool works on, for the ones that change or run something.
fn kind_of(tool: &str) -> Option<Workspace> {
    Some(match tool {
        "write_document" | "edit_document" => Workspace::Document,
        "write_script" | "edit_script" | "run_script" => Workspace::Script,
        "build_diagram" | "edit_diagram" | "simulate_diagram" => Workspace::Blocks,
        "write_notebook" | "edit_notebook" | "run_notebook" => Workspace::Notebook,
        _ => return None,
    })
}

/// Whether a tool writes a whole new page.
fn writes(tool: &str) -> bool {
    matches!(
        tool,
        "write_document" | "write_script" | "build_diagram" | "write_notebook"
    )
}

/// What a call leaves in its tab, which holds `now`.
fn planned(tool: &str, input: &Value, now: &Content) -> Result<Content, String> {
    let digits = match maybe_count(input, "digits")? {
        Some(d) if !(1..=17).contains(&d) => {
            return Err("\"digits\" goes from 1 to 17".to_owned());
        }
        digits => digits,
    };
    Ok(match (tool, now) {
        ("write_document", Content::Document { digits: was, .. }) => Content::Document {
            cells: cells::document(input)?,
            digits: digits.unwrap_or(*was),
        },
        ("edit_document", Content::Document { cells, digits: was }) => Content::Document {
            cells: if input.get("changes").is_none() && digits.is_some() {
                cells.clone()
            } else {
                cells::edit_document(cells, input)?
            },
            digits: digits.unwrap_or(*was),
        },
        ("write_script", _) => Content::Script(script::written(input)?),
        ("edit_script", Content::Script(code)) => Content::Script(script::edited(code, input)?),
        ("build_diagram", _) => Content::Diagram(Box::new(blocks::built(input)?)),
        ("edit_diagram", Content::Diagram(model)) => {
            Content::Diagram(Box::new(blocks::edited(model, input)?))
        }
        ("write_notebook", _) => Content::Notebook(cells::notebook(input)?),
        ("edit_notebook", Content::Notebook(cells)) => {
            Content::Notebook(cells::edit_notebook(cells, input)?)
        }
        _ => now.clone(),
    })
}

/// The open tabs and the window they are in, as the assistant works on them.
struct Desk<'a> {
    app: &'a mut App,
    ctx: &'a Context,
}

impl Desk<'_> {
    /// Moves a call along. True when there is an answer to give.
    fn progress(&mut self, tool: &str, input: &Value, kind: Workspace) -> bool {
        let key = key_of(tool, input);
        let mut going = match self.app.ai.going.take() {
            Some(g) if g.key == key && g.asked.elapsed() < FORGOTTEN => g,
            _ => Going::new(key),
        };
        going.asked = Instant::now();
        let long = going.since.elapsed() > PATIENCE;
        if going.stage == Stage::Start {
            match self.bring(tool, input, kind) {
                Ok(opened) => {
                    going.opened = opened;
                    going.tab = self.front();
                    going.stage = Stage::Change;
                }
                Err(e) => going.fail(e),
            }
        }
        if matches!(going.stage, Stage::Change | Stage::Work) && self.front() != going.tab {
            // The person went to another tab, or closed this one, while it was working.
            match self.app.tabs.position_of(going.tab) {
                None => going.fail("the person closed the tab".to_owned()),
                Some(index) if going.stage == Stage::Change => self.app.activate(index),
                Some(_) => going.fail(
                    "the person went to another tab: what it gave can be read there with read"
                        .to_owned(),
                ),
            }
        }
        if going.stage == Stage::Change {
            if !self.app.busy() {
                if let Err(e) = self.change(tool, input, &mut going) {
                    going.fail(e);
                }
            } else if long {
                going.fail(
                    "the tab is busy with something else: wait, or ask the person to stop it"
                        .to_owned(),
                );
            }
        }
        if going.stage == Stage::Work && (!self.app.busy() || long) {
            going.stage = Stage::Done;
        }
        let done = going.stage == Stage::Done;
        self.app.ai.going = Some(going);
        done
    }

    fn front(&self) -> u64 {
        self.app
            .tabs
            .get(self.app.tabs.active())
            .map_or(0, |t| t.id)
    }

    /// Puts in front the tab a call works on, opening it when it writes a new page. The tab that
    /// was in front, when it opened one.
    fn bring(&mut self, tool: &str, input: &Value, kind: Workspace) -> Result<Option<u64>, String> {
        let found = show::tab_of(self.app, input, kind);
        let anew = if writes(tool) {
            // What is wrong is said before a tab is opened for it.
            planned(tool, input, &blank(kind))?;
            !flag(input, "replace", false)?
        } else {
            // A piece of code needs no script that was open before.
            tool == "run_script" && found.is_err() && maybe_text(input, "code")?.is_some()
        };
        if !anew {
            self.app.activate(found?);
            return Ok(None);
        }
        let before = self.front();
        if !self.app.open_page(kind) {
            return Err(
                "too many tabs are open: ask the person to close one, or give \"replace\": true"
                    .to_owned(),
            );
        }
        // A blank page that was in front is written on, not opened.
        Ok((self.front() != before).then_some(before))
    }

    /// Does what a call asks for in the tab in front, whose worker is idle.
    fn change(&mut self, tool: &str, input: &Value, going: &mut Going) -> Result<(), String> {
        if self.app.lost() {
            return Err(
                "the engine of this tab stopped: ask the person to restart Ábaco".to_owned(),
            );
        }
        let index = self.app.tabs.active();
        let before = Content::of(self.app, index).ok_or("the tab is empty")?;
        let after = planned(tool, input, &before)?;
        if !after.same(&before) {
            after.clone().put(self.app);
        }
        self.app
            .ai
            .history
            .keep(going.tab, before, after, going.opened);
        going.ran = self.run(tool, input, going)?;
        going.stage = Stage::Work;
        Ok(())
    }

    /// Starts the run that goes with a call. Whether there is one.
    fn run(&mut self, tool: &str, input: &Value, going: &mut Going) -> Result<bool, String> {
        match tool {
            "run_script" | "write_script" | "edit_script" => {
                if tool != "run_script" && !flag(input, "run", true)? {
                    return Ok(false);
                }
                let code = if tool == "run_script" {
                    maybe_text(input, "code")?
                } else {
                    None
                };
                if flag(input, "clear", false)? {
                    self.app.script_send(Job::ClearVariables);
                    self.app.script_send(Job::CloseFigures);
                }
                going.mark = self.app.script.mark();
                let job = self
                    .app
                    .script
                    .run_apart(code)
                    .ok_or("there is nothing to run: the script is empty")?;
                self.app.script_send(job);
            }
            "simulate_diagram" | "build_diagram" | "edit_diagram" => {
                if tool != "simulate_diagram" && !flag(input, "run", true)? {
                    return Ok(false);
                }
                let job = self.app.blocks.run().ok_or("it is already running")?;
                self.app.blocks_send(job);
            }
            "run_notebook" | "write_notebook" | "edit_notebook" => {
                if tool != "run_notebook" && !cells::runs(input)? {
                    return Ok(false);
                }
                self.run_notebook(input, tool == "run_notebook")?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn run_notebook(&mut self, input: &Value, some: bool) -> Result<(), String> {
        if flag(input, "restart", false)? {
            let job: NbJob = self.app.notebook.reset();
            self.app.notebook_send(job);
        }
        let wanted = if some {
            input::numbers(input, "cells")?
        } else {
            Vec::new()
        };
        if wanted.is_empty() {
            if let Some(job) = self.app.notebook.run_all() {
                self.app.notebook_send(job);
            }
            return Ok(());
        }
        let mut ids = Vec::new();
        for n in wanted {
            let id = self
                .app
                .notebook
                .cells
                .iter()
                .enumerate()
                .find(|(i, c)| (*i as f64) + 1.0 == n && c.is_input())
                .map(|(_, c)| c.id)
                .ok_or_else(|| format!("cell {n} is not one that runs"))?;
            ids.push(id);
        }
        for id in ids {
            if let Some(job) = self.app.notebook.run_cell(id) {
                self.app.notebook_send(job);
            }
        }
        Ok(())
    }

    /// What a call gave, once it is done.
    fn answer(&self, input: &Value, kind: Workspace, going: &Going) -> Result<Value, String> {
        let mut out = match kind {
            Workspace::Document => cells::read_document(&self.app.wb, input, true)?,
            Workspace::Script if going.ran => script::ran(&self.app.script, going.mark),
            Workspace::Script => json!({"written": true}),
            Workspace::Blocks if going.ran => blocks::measured(&self.app.blocks, input)
                // The diagram is made whatever it records.
                .or_else(|e| {
                    if input.get("signals").is_some() {
                        Err(e)
                    } else {
                        Ok(json!({"status": "done", "hint": e}))
                    }
                })?,
            Workspace::Blocks => json!({"written": true}),
            Workspace::Notebook => cells::read_notebook(&self.app.notebook, input, true)?,
        };
        add(&mut out, "tab", json!(self.app.tabs.active() + 1));
        if self.app.busy() {
            add(
                &mut out,
                "still_running",
                json!("it has not ended: read it again in a while"),
            );
        }
        Ok(out)
    }
}

/// An empty page of `kind`, to check what a call writes before there is one.
fn blank(kind: Workspace) -> Content {
    match kind {
        Workspace::Document => Content::Document {
            cells: Vec::new(),
            digits: 6,
        },
        Workspace::Script => Content::Script(String::new()),
        Workspace::Blocks => Content::Diagram(Box::new(abaco_blocks::Model::new(""))),
        Workspace::Notebook => Content::Notebook(Vec::new()),
    }
}

impl Host for Desk<'_> {
    fn app_name(&self) -> &str {
        abaco_app::NAME
    }

    fn guide(&self) -> String {
        schema::GUIDE.to_owned()
    }

    fn context(&mut self) -> Result<Value, String> {
        let mut out = json!({"tabs": show::tabs(self.app)});
        if self.app.nothing_open() {
            add(&mut out, "open", json!("nothing yet: write a page"));
        } else {
            add(&mut out, "open", show::read(self.app, &json!({}))?);
        }
        Ok(out)
    }

    fn tools(&self) -> Vec<ToolSpec> {
        schema::tools()
    }

    fn ready(&mut self, tool: &str, input: &Value) -> bool {
        match (tool, kind_of(tool)) {
            ("view", _) => picture::ready(self.app, self.ctx, input),
            (_, Some(kind)) => self.progress(tool, input, kind),
            _ => true,
        }
    }

    fn call(&mut self, tool: &str, input: &Value) -> Result<Value, String> {
        if let Some(kind) = kind_of(tool) {
            let going = self
                .app
                .ai
                .going
                .take()
                .filter(|g| g.stage == Stage::Done && g.key == key_of(tool, input))
                .ok_or("the window did not get to it: try again")?;
            return match &going.failed {
                Some(why) => Err(why.clone()),
                None => self.answer(input, kind, &going),
            };
        }
        match tool {
            "look_up" => lookup::look_up(input),
            "read" => show::read(self.app, input),
            "show_document" => {
                show::show(self.app, input)?;
                Ok(json!({"on_screen": self.app.tab_label(self.app.tabs.active()).0}))
            }
            other => Err(format!("Ábaco has no tool \"{other}\"")),
        }
    }

    fn call_rich(&mut self, tool: &str, input: &Value) -> Result<ToolOutput, String> {
        match tool {
            "view" => {
                let content = self.app.ai.content;
                picture::take(
                    &mut self.app.ai.shot,
                    content,
                    self.ctx.pixels_per_point(),
                    input,
                )
            }
            _ => self.call(tool, input).map(ToolOutput::from),
        }
    }

    fn review(&mut self) -> Option<String> {
        review(self.app)
    }

    fn describe(&self, tool: &str, input: &Value) -> Option<String> {
        let word = |key: &str| input.get(key).and_then(Value::as_str).unwrap_or_default();
        Some(match tool {
            "look_up" if !word("query").is_empty() => trf("Look up {}", &[word("query")]),
            "look_up" => tr("Look up names").to_owned(),
            "read" => tr("Read what is open").to_owned(),
            "write_document" => tr("Write a maths document").to_owned(),
            "edit_document" => tr("Change the maths document").to_owned(),
            "write_script" => tr("Write a script").to_owned(),
            "edit_script" => tr("Change the script").to_owned(),
            "run_script" => tr("Run the script").to_owned(),
            "build_diagram" if !word("name").is_empty() => {
                trf("Build the diagram {}", &[word("name")])
            }
            "build_diagram" => tr("Build a block diagram").to_owned(),
            "edit_diagram" => tr("Change the block diagram").to_owned(),
            "simulate_diagram" => tr("Run the simulation").to_owned(),
            "write_notebook" => tr("Write a notebook").to_owned(),
            "edit_notebook" => tr("Change the notebook").to_owned(),
            "run_notebook" => tr("Evaluate the notebook").to_owned(),
            "show_document" => tr("Show a document").to_owned(),
            "view" => tr("Look at the screen").to_owned(),
            _ => return None,
        })
    }

    fn suggestions(&self, _lang: Lang) -> Vec<String> {
        [
            tr("Work out a simply supported beam with units and check its deflection"),
            tr("Design a PID controller for a motor and simulate its response"),
            tr("Write a script that fits a curve to noisy data and plots it"),
            tr("Solve a damped oscillator exactly and plot it in a notebook"),
        ]
        .map(str::to_owned)
        .to_vec()
    }

    fn undo_depth(&mut self) -> usize {
        self.app.ai.history.depth()
    }

    fn undo(&mut self, steps: usize) -> Result<(), String> {
        let mut history = std::mem::take(&mut self.app.ai.history);
        let done = history.take_back(self.app, steps);
        self.app.ai.history = history;
        if done {
            Ok(())
        } else {
            Err(
                tr("It was changed after the assistant worked on it, so it stays as it is.")
                    .to_owned(),
            )
        }
    }
}

/// What is wrong with what is in front, for the model to look at before it says it is done.
fn review(app: &App) -> Option<String> {
    match app.tabs.active_kind() {
        Workspace::Document => (app.wb.errors > 0).then(|| {
            format!(
                "{} cells of the maths document have errors: read them and correct them",
                app.wb.errors
            )
        }),
        Workspace::Script => app
            .script
            .lines
            .iter()
            .rev()
            .take_while(|l| l.kind != abaco_app::script::session::Kind::Input)
            .find(|l| l.kind == abaco_app::script::session::Kind::Error)
            .filter(|_| app.script.error_line.is_some())
            .map(|l| format!("the script failed: {}", input::head(&l.text, 1_000))),
        Workspace::Blocks => match &app.blocks.status {
            abaco_app::blocks::session::Status::Failed(why) => {
                Some(format!("the simulation failed: {why}"))
            }
            _ => None,
        },
        Workspace::Notebook => {
            let failed: Vec<String> = app
                .notebook
                .cells
                .iter()
                .enumerate()
                .filter_map(|(i, c)| match &c.result {
                    CellResult::Failed(why) => {
                        Some(format!("cell {}: {}", i + 1, input::head(why, 300)))
                    }
                    _ => None,
                })
                .take(12)
                .collect();
            (!failed.is_empty())
                .then(|| format!("cells of the notebook failed: {}", failed.join("; ")))
        }
    }
}
