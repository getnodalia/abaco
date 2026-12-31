// SPDX-License-Identifier: MIT OR Apache-2.0
//! What the notebook workspace shows and what the person did in it: the cells, their results,
//! which one is selected and what is queued to run. A reducer in the style of
//! [`crate::script::session`]: the window reads it, calls its methods, and sends the [`Job`]s
//! they ask for to the [`crate::notebook::engine::NotebookEngine`].

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::i18n::tr;
use abaco_symbolic::manipulate::ControlKind;
use abaco_symbolic::notebook::{CellKind, NbCell, Notebook, RawCell};
use abaco_symbolic::session::Output;

use super::engine::{Finished, Job, Reply};

/// Most cells a notebook may hold here.
pub const MAX_CELLS: usize = 5_000;
/// Largest notebook file opened, in bytes.
pub const MAX_FILE_BYTES: u64 = 128 * 1024 * 1024;
/// The extension of a notebook.
pub const EXTENSION: &str = "nb";
/// The extension of a package.
pub const PACKAGE_EXTENSION: &str = "wl";

/// The styles a cell can have, in the order the style menu lists them.
pub const STYLES: [&str; 5] = ["Input", "Text", "Title", "Section", "Subsection"];

/// What a cell holds after it was run.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum CellResult {
    /// Not run yet (or the cell is prose).
    #[default]
    None,
    /// Waiting for the kernel.
    Queued,
    /// The kernel is working on it.
    Running,
    /// It ran and has a value to show.
    Value(Box<Output>),
    /// It ran and there is nothing to show (`x = 3;`).
    Silent,
    /// It failed, with the message.
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub id: u64,
    /// `Input`, `Text`, `Title`, `Section`, `Subsection`…
    pub style: String,
    pub text: String,
    pub result: CellResult,
    /// The `In[n]` of its last run.
    pub number: Option<usize>,
    /// The controls of the cell's `Manipulate`, when its value is one.
    pub manip: Option<ManipState>,
    /// The cell as the file it came from had it.
    pub raw: Option<RawCell>,
    /// Hidden cells the file had just above this one.
    pub before: Vec<RawCell>,
    /// What the file held under the cell, until its result changes.
    pub kept: Kept,
    /// The picture the file saved for this cell, shown when it cannot be computed again.
    pub saved: Option<Box<abaco_symbolic::graphics::GraphicsData>>,
}

/// The result cells a file carried under an input, and the ones Ábaco would write for that
/// result as it was opened. While the two still agree the file's own cells are written back
/// (graphics, boxes and options intact); once the cell is run again, the new result is written.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kept {
    pub outputs: Vec<RawCell>,
    pub shown: Vec<NbCell>,
}

/// Where the controls of a `Manipulate` are, and what it is waiting for.
#[derive(Clone, Debug, PartialEq)]
pub struct ManipState {
    /// One position per control (the index, for a choice).
    pub values: Vec<f64>,
    /// The control that is playing, if any.
    pub playing: Option<usize>,
    /// A frame was asked for and has not come back.
    pub busy: bool,
    /// The controls moved while a frame was on its way.
    pub stale: bool,
}

impl Cell {
    /// A cell that has not been run. A session gives it its number when it takes it.
    pub fn new(style: &str, text: &str) -> Cell {
        Cell {
            id: 0,
            style: style.to_owned(),
            text: text.to_owned(),
            result: CellResult::None,
            number: None,
            manip: None,
            raw: None,
            before: Vec::new(),
            kept: Kept::default(),
            saved: None,
        }
    }

    pub fn is_input(&self) -> bool {
        NbCell::new(&self.style, "").kind() == CellKind::Input
    }
}

#[derive(Debug, Default)]
pub struct Session {
    pub cells: Vec<Cell>,
    pub selected: Option<u64>,
    /// The file the notebook was opened from or saved to.
    pub path: Option<PathBuf>,
    /// There are changes that are not on disk.
    pub dirty: bool,
    /// The window should put the keyboard focus in this cell's editor.
    pub focus: Option<u64>,
    /// The window should scroll this cell into view.
    pub reveal: Option<u64>,
    /// A cell is being evaluated.
    pub running: bool,
    /// How long the last cell took.
    pub last_run: Option<Duration>,
    /// The notebook's own options, as the file had them.
    pub options: Vec<String>,
    /// Cells the file had that show nowhere, before any cell (and result cells that came first).
    lead: Vec<RawCell>,
    /// Hidden cells the file had after the last cell.
    tail: Vec<RawCell>,
    next_id: u64,
    executions: usize,
    running_cell: Option<u64>,
    queue: VecDeque<u64>,
}

impl Session {
    /// A notebook with one empty input cell.
    pub fn new() -> Session {
        let mut s = Session::default();
        let id = s.insert(None, "Input", "");
        s.selected = Some(id);
        s.focus = Some(id);
        s.dirty = false;
        s
    }

    pub fn file_name(&self) -> Option<String> {
        self.path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
    }

    fn fresh_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    fn position(&self, id: u64) -> Option<usize> {
        self.cells.iter().position(|c| c.id == id)
    }

    pub fn cell(&self, id: u64) -> Option<&Cell> {
        self.cells.iter().find(|c| c.id == id)
    }

    pub fn cell_mut(&mut self, id: u64) -> Option<&mut Cell> {
        self.cells.iter_mut().find(|c| c.id == id)
    }

    /// When cell `id` failed because it names something that only a *later* input cell defines
    /// (`tint` used before its `tint = 5;` further down), the name. The cell's error says the
    /// name has no value; this says why, and what to do about it.
    pub fn defined_later(&self, id: u64) -> Option<String> {
        let at = self.position(id)?;
        let CellResult::Failed(message) = &self.cells.get(at)?.result else {
            return None;
        };
        let later: Vec<String> = self
            .cells
            .iter()
            .skip(at + 1)
            .filter(|c| c.is_input())
            .flat_map(|c| assigned_names(&c.text))
            .collect();
        // Names the cell itself defines are not the problem.
        let own = assigned_names(&self.cells.get(at)?.text);
        words(message)
            .into_iter()
            .find(|w| later.contains(w) && !own.contains(w))
    }

    fn insert(&mut self, after: Option<u64>, style: &str, text: &str) -> u64 {
        let id = self.fresh_id();
        let cell = Cell {
            id,
            ..Cell::new(style, text)
        };
        let at = after
            .and_then(|a| self.position(a))
            .map_or(self.cells.len(), |i| i + 1);
        self.cells.insert(at, cell);
        self.dirty = true;
        id
    }

    /// Adds a cell of `style` after `after` (at the end when it is `None`) and selects it.
    /// Returns `None` when the notebook is full.
    pub fn add(&mut self, style: &str, after: Option<u64>) -> Option<u64> {
        if self.cells.len() >= MAX_CELLS {
            return None;
        }
        let id = self.insert(after, style, "");
        self.selected = Some(id);
        self.focus = Some(id);
        self.reveal = Some(id);
        Some(id)
    }

    /// The text of a cell was edited.
    pub fn edited(&mut self) {
        self.dirty = true;
    }

    pub fn set_style(&mut self, id: u64, style: &str) {
        if let Some(c) = self.cell_mut(id) {
            if c.style != style {
                c.style = style.to_owned();
                if !c.is_input() {
                    c.result = CellResult::None;
                    c.number = None;
                }
                self.dirty = true;
            }
        }
    }

    pub fn remove(&mut self, id: u64) {
        let Some(i) = self.position(id) else { return };
        self.cells.remove(i);
        self.queue.retain(|q| *q != id);
        if self.cells.is_empty() {
            let fresh = self.insert(None, "Input", "");
            self.selected = Some(fresh);
        } else if self.selected == Some(id) {
            let next = self
                .cells
                .get(i)
                .or_else(|| self.cells.last())
                .map(|c| c.id);
            self.selected = next;
        }
        self.dirty = true;
    }

    /// Puts `cells` in place of the notebook's. The ones that were there and say the same keep
    /// what they are now, their results too; the rest have not been run.
    pub fn replace(&mut self, cells: Vec<Cell>) {
        let old = std::mem::take(&mut self.cells);
        self.stop();
        for mut cell in cells.into_iter().take(MAX_CELLS) {
            let kept = old
                .iter()
                .find(|o| o.id == cell.id && o.text == cell.text && o.style == cell.style);
            if let Some(kept) = kept {
                cell = kept.clone();
            } else if cell.id == 0 {
                cell.id = self.fresh_id();
            }
            self.cells.push(cell);
        }
        if self.cells.is_empty() {
            self.insert(None, "Input", "");
        }
        if self.selected.is_none_or(|id| self.cell(id).is_none()) {
            self.selected = self.cells.first().map(|c| c.id);
        }
        self.dirty = true;
    }

    pub fn duplicate(&mut self, id: u64) {
        if self.cells.len() >= MAX_CELLS {
            return;
        }
        let Some(c) = self.cell(id) else { return };
        let (style, text) = (c.style.clone(), c.text.clone());
        let copy = self.insert(Some(id), &style, &text);
        self.selected = Some(copy);
        self.reveal = Some(copy);
    }

    pub fn move_up(&mut self, id: u64) {
        if let Some(i) = self.position(id).filter(|i| *i > 0) {
            self.cells.swap(i, i - 1);
            self.dirty = true;
            self.reveal = Some(id);
        }
    }

    pub fn move_down(&mut self, id: u64) {
        if let Some(i) = self.position(id).filter(|i| i + 1 < self.cells.len()) {
            self.cells.swap(i, i + 1);
            self.dirty = true;
            self.reveal = Some(id);
        }
    }

    /// Selects the cell after `id`, adding an input cell when `id` is the last one.
    pub fn advance(&mut self, id: u64) {
        let Some(i) = self.position(id) else { return };
        match self.cells.get(i + 1).map(|c| c.id) {
            Some(next) => {
                self.selected = Some(next);
                self.focus = Some(next);
                self.reveal = Some(next);
            }
            None => {
                self.add("Input", Some(id));
            }
        }
    }

    // --- Running ------------------------------------------------------------------------------

    /// Runs one input cell (after the ones already waiting). Returns the job to send when the
    /// kernel is idle.
    pub fn run_cell(&mut self, id: u64) -> Option<Job> {
        let waiting = self.queue.contains(&id) || self.running_cell == Some(id);
        let c = self.cell_mut(id)?;
        if !c.is_input() || waiting {
            return None;
        }
        c.result = CellResult::Queued;
        self.queue.push_back(id);
        self.next_job()
    }

    /// Runs every input cell, top to bottom.
    pub fn run_all(&mut self) -> Option<Job> {
        let ids: Vec<u64> = self
            .cells
            .iter()
            .filter(|c| c.is_input())
            .map(|c| c.id)
            .collect();
        let mut first = None;
        for id in ids {
            if let Some(job) = self.run_cell(id) {
                first = Some(job);
            }
        }
        first
    }

    /// The next waiting cell as a job, when the kernel is idle.
    fn next_job(&mut self) -> Option<Job> {
        if self.running_cell.is_some() {
            return None;
        }
        while let Some(id) = self.queue.pop_front() {
            let number = self.executions + 1;
            let Some(c) = self.cell_mut(id) else { continue };
            if !c.is_input() {
                continue;
            }
            c.result = CellResult::Running;
            c.number = Some(number);
            let source = c.text.clone();
            self.executions = number;
            self.running_cell = Some(id);
            self.running = true;
            return Some(Job::Run { cell: id, source });
        }
        self.running = false;
        None
    }

    /// The person stopped the run: what waits is dropped.
    pub fn stop(&mut self) {
        let waiting: Vec<u64> = self.queue.drain(..).collect();
        for id in waiting {
            if let Some(c) = self.cell_mut(id) {
                c.result = CellResult::None;
            }
        }
    }

    /// Folds in an answer; returns the next job when more cells are waiting.
    pub fn apply(&mut self, reply: Reply) -> Option<Job> {
        match reply {
            Reply::Finished(done) => self.finished(*done),
            Reply::Frame { cell, result } => self.frame(cell, result),
            Reply::Reset => None,
        }
    }

    fn finished(&mut self, done: Finished) -> Option<Job> {
        if self.running_cell == Some(done.cell) {
            self.running_cell = None;
        }
        self.last_run = Some(done.took);
        if done.stopped {
            self.stop();
        }
        if let Some(c) = self.cell_mut(done.cell) {
            c.manip = match &done.result {
                Ok(Some(o)) => o.manip.as_ref().map(|m| ManipState {
                    values: m.controls.iter().map(|c| c.init).collect(),
                    playing: None,
                    busy: false,
                    stale: false,
                }),
                _ => None,
            };
            c.result = match done.result {
                Ok(Some(mut o)) => {
                    // A plot that stayed unevaluated (its data is not available) keeps the
                    // picture the file had.
                    if o.graphics.is_none() && is_unevaluated_plot(&o.text) {
                        if let Some(saved) = &c.saved {
                            o.graphics = Some((**saved).clone());
                            o.printed = tr(
                                "Ábaco cannot compute this plot: this is the picture saved in the file.",
                            )
                            .to_owned();
                        }
                    }
                    CellResult::Value(Box::new(o))
                }
                Ok(None) => CellResult::Silent,
                Err(_) if done.stopped => CellResult::Failed("Stopped".to_owned()),
                Err(e) => CellResult::Failed(e),
            };
        }
        self.next_job()
    }

    /// The controls of cell `id` moved: asks for a new frame, or remembers to when the one on its
    /// way arrives (so dragging a slider asks once per frame drawn, not once per pixel).
    pub fn manip_changed(&mut self, id: u64) -> Option<Job> {
        let c = self.cell_mut(id)?;
        let source = match &c.result {
            CellResult::Value(o) => o.source.clone(),
            _ => return None,
        };
        let m = c.manip.as_mut()?;
        if m.busy {
            m.stale = true;
            return None;
        }
        m.busy = true;
        m.stale = false;
        Some(Job::Frame {
            cell: id,
            source,
            values: m.values.clone(),
        })
    }

    fn frame(&mut self, id: u64, result: Result<Box<Output>, String>) -> Option<Job> {
        let c = self.cell_mut(id)?;
        let m = c.manip.as_mut()?;
        m.busy = false;
        match result {
            Ok(frame) => {
                if let CellResult::Value(o) = &mut c.result {
                    o.printed = frame.printed;
                    o.text = frame.text;
                    o.graphics = frame.graphics;
                }
            }
            Err(e) => {
                m.playing = None;
                m.stale = false;
                c.result = CellResult::Failed(e);
                return None;
            }
        }
        if m.stale {
            return self.manip_changed(id);
        }
        None
    }

    /// A control is playing.
    pub fn playing(&self) -> bool {
        self.cells
            .iter()
            .any(|c| c.manip.as_ref().is_some_and(|m| m.playing.is_some()))
    }

    /// Moves the controls that are playing by `dt` seconds; returns the frames to ask for.
    pub fn play(&mut self, dt: f32) -> Vec<Job> {
        let dt = f64::from(dt.clamp(0.0, 0.1));
        let ids: Vec<u64> = self
            .cells
            .iter()
            .filter(|c| {
                c.manip
                    .as_ref()
                    .is_some_and(|m| m.playing.is_some() && !m.busy)
            })
            .map(|c| c.id)
            .collect();
        let mut jobs = Vec::new();
        for id in ids {
            if let Some(c) = self.cell_mut(id) {
                let (Some(m), CellResult::Value(o)) = (c.manip.as_mut(), &c.result) else {
                    continue;
                };
                let Some(ctl) = m.playing.and_then(|i| {
                    o.manip
                        .as_ref()
                        .and_then(|v| v.controls.get(i))
                        .map(|c| (i, c))
                }) else {
                    continue;
                };
                if let ControlKind::Range { lo, hi, step } = &ctl.1.kind {
                    let span = hi - lo;
                    let Some(v) = m.values.get_mut(ctl.0) else {
                        continue;
                    };
                    let mut next = *v + ctl.1.rate * dt;
                    if let Some(step) = step {
                        next = lo + ((next - lo) / step).round() * step;
                        if next <= *v {
                            next = *v + step;
                        }
                    }
                    if next >= hi - 1e-12 * span {
                        // A trigger runs to its end and stops.
                        *v = *hi;
                        m.playing = None;
                    } else {
                        *v = next;
                    }
                }
            }
            if let Some(job) = self.manip_changed(id) {
                jobs.push(job);
            }
        }
        jobs
    }

    /// Forget the results too: they describe definitions that no longer exist.
    pub fn reset(&mut self) -> Job {
        self.stop();
        self.executions = 0;
        for c in &mut self.cells {
            if !matches!(c.result, CellResult::Running) {
                c.result = CellResult::None;
            }
            c.number = None;
        }
        Job::Reset
    }

    // --- Files --------------------------------------------------------------------------------

    /// Replaces the notebook with one that was opened.
    pub fn open(&mut self, path: PathBuf, nb: Notebook) {
        let mut s = Session {
            options: nb.options.clone(),
            ..Session::default()
        };
        let mut hidden: Vec<RawCell> = Vec::new();
        for c in nb.cells {
            if s.cells.len() >= MAX_CELLS {
                break;
            }
            match c.kind() {
                CellKind::Hidden => {
                    hidden.extend(c.raw.clone());
                }
                CellKind::Output => {
                    let raw = c.raw.clone().unwrap_or_else(|| RawCell {
                        style: c.style.clone(),
                        text: c.text.clone(),
                        src: String::new(),
                    });
                    // A result the file carried belongs to the cell above it.
                    let Some(last) = s.cells.last_mut() else {
                        s.lead.push(raw);
                        continue;
                    };
                    if raw.src.is_empty() {
                        // Not from a file: nothing to hand back, only the result to show.
                    } else {
                        last.kept.outputs.push(raw);
                    }
                    if !last.is_input() {
                        continue;
                    }
                    if c.style == "Message" {
                        last.result = CellResult::Failed(c.text.clone());
                    } else if c.style == "Print" {
                        last.result = CellResult::Value(Box::new(Output {
                            printed: c.text.clone(),
                            text: String::new(),
                            source: String::new(),
                            graphics: None,
                            manip: None,
                            tabs: Vec::new(),
                            animation: None,
                        }));
                    } else if let Some(g) = c
                        .picture
                        .as_deref()
                        .and_then(abaco_symbolic::graphics::graphics_data)
                    {
                        last.saved = Some(Box::new(g.clone()));
                        last.result = CellResult::Value(Box::new(Output {
                            printed: String::new(),
                            text: "-Graphics-".to_owned(),
                            source: String::new(),
                            graphics: Some(g),
                            manip: None,
                            tabs: Vec::new(),
                            animation: None,
                        }));
                    } else if c.text.starts_with("-Graphics") && c.text.len() > 40 {
                        // Boxes of a picture that cannot be read: say so, not their code.
                        last.result = CellResult::Value(Box::new(Output {
                            printed: tr(
                                "A picture saved in the file that Ábaco cannot draw. Run the cell to draw it again.",
                            )
                            .to_owned(),
                            text: String::new(),
                            source: String::new(),
                            graphics: None,
                            manip: None,
                            tabs: Vec::new(),
                            animation: None,
                        }));
                    } else if let Ok(e) = abaco_symbolic::parse::parse(&c.text) {
                        let printed = match &last.result {
                            CellResult::Value(o) => o.printed.clone(),
                            _ => String::new(),
                        };
                        last.result = CellResult::Value(Box::new(Output {
                            printed,
                            text: e.display(),
                            source: c.text.clone(),
                            graphics: abaco_symbolic::graphics::graphics_data(&e),
                            manip: None,
                            tabs: abaco_symbolic::session::tabs_of(&e),
                            animation: abaco_symbolic::session::animation_of(&e),
                        }));
                    }
                }
                _ => {
                    let raw = c.raw.clone();
                    let id = s.insert(None, &c.style, &c.text);
                    if let Some(cell) = s.cell_mut(id) {
                        cell.raw = raw;
                        cell.before = std::mem::take(&mut hidden);
                    }
                }
            }
        }
        s.tail = hidden;
        if s.cells.is_empty() {
            s.insert(None, "Input", "");
        }
        for c in &mut s.cells {
            c.kept.shown = result_cells(&c.result);
        }
        s.next_id = s.cells.len() as u64 + 1;
        s.selected = s.cells.first().map(|c| c.id);
        s.path = Some(path);
        s.dirty = false;
        *self = s;
    }

    /// The notebook as a file stores it: each input followed by its result.
    pub fn to_notebook(&self) -> Notebook {
        let mut cells = Vec::with_capacity(self.cells.len());
        for raw in &self.lead {
            cells.push(NbCell::new(&raw.style, &raw.text).with_raw(raw.clone()));
        }
        for c in &self.cells {
            for raw in &c.before {
                cells.push(NbCell::new(&raw.style, &raw.text).with_raw(raw.clone()));
            }
            let mut cell = NbCell::new(&c.style, &c.text);
            cell.raw = c.raw.clone();
            cells.push(cell);
            let now = result_cells(&c.result);
            if now == c.kept.shown && !c.kept.outputs.is_empty() {
                // The result is the one the file had: hand the file's own cells back.
                for raw in &c.kept.outputs {
                    cells.push(NbCell::new(&raw.style, &raw.text).with_raw(raw.clone()));
                }
            } else {
                cells.extend(now);
            }
        }
        for raw in &self.tail {
            cells.push(NbCell::new(&raw.style, &raw.text).with_raw(raw.clone()));
        }
        Notebook {
            cells,
            options: self.options.clone(),
        }
    }

    /// The notebook was saved to `path`.
    pub fn saved(&mut self, path: PathBuf) {
        self.path = Some(path);
        self.dirty = false;
    }
}

/// Whether a result's text is a plot call that was left as written.
fn is_unevaluated_plot(text: &str) -> bool {
    [
        "ReliefPlot[",
        "ListPlot3D[",
        "ListContourPlot[",
        "ListDensityPlot[",
        "GeoGraphics[",
        "GeoImage[",
    ]
    .iter()
    .any(|head| text.starts_with(head))
}

/// The result cells that follow an input in a file: what it printed, its value, or its error.
fn result_cells(result: &CellResult) -> Vec<NbCell> {
    let mut out = Vec::new();
    match result {
        CellResult::Value(o) => {
            if !o.printed.is_empty() {
                out.push(NbCell::new("Print", &o.printed));
            }
            if !o.source.is_empty() {
                out.push(NbCell::new("Output", &o.source));
            }
        }
        CellResult::Failed(m) if m != "Stopped" => out.push(NbCell::new("Message", m)),
        _ => {}
    }
    out
}

/// The identifiers of `text`, in order (`[A-Za-z$][A-Za-z0-9$]*`).
fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in text.chars().chain(std::iter::once(' ')) {
        let ok = if cur.is_empty() {
            ch.is_ascii_alphabetic() || ch == '$'
        } else {
            ch.is_ascii_alphanumeric() || ch == '$'
        };
        if ok {
            cur.push(ch);
        } else {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            // A digit run starts no identifier, but must not leak into the next one.
            if ch.is_ascii_digit() {
                continue;
            }
        }
    }
    out
}

/// The names a piece of Wolfram code assigns with `=` or `:=` (not `==`, `=!=`, `===`).
fn assigned_names(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let starts = (c.is_ascii_alphabetic() || c == '$')
            && (i == 0 || !(chars[i - 1].is_ascii_alphanumeric() || chars[i - 1] == '$'));
        if !starts {
            i += 1;
            continue;
        }
        let mut j = i;
        while chars
            .get(j)
            .is_some_and(|c| c.is_ascii_alphanumeric() || *c == '$')
        {
            j += 1;
        }
        let name: String = chars[i..j].iter().collect();
        let mut k = j;
        while chars.get(k).is_some_and(|c| c.is_whitespace()) {
            k += 1;
        }
        let rest = (chars.get(k), chars.get(k + 1));
        let assigns = match rest {
            (Some('='), next) => !matches!(next, Some('=') | Some('!')),
            (Some(':'), Some('=')) => true,
            _ => false,
        };
        if assigns && !out.contains(&name) {
            out.push(name);
        }
        i = j;
    }
    out
}

/// The text of a file: UTF-8 (a byte order mark is dropped), or else Latin-1, which is what
/// notebooks and packages saved by older programs used for accented letters. Binary data is
/// refused.
fn decode_text(bytes: Vec<u8>) -> Result<String, String> {
    let bytes = match bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        Some(rest) => rest.to_vec(),
        None => bytes,
    };
    match String::from_utf8(bytes) {
        Ok(text) => Ok(text),
        Err(e) => {
            let bytes = e.into_bytes();
            if bytes.contains(&0) {
                return Err("the file is not text".to_owned());
            }
            Ok(bytes.iter().map(|&b| b as char).collect())
        }
    }
}

/// Reads a notebook (`.nb`) or a package (`.wl`, `.m`), refusing files that are too large or
/// not text. The error is a sentence in English.
pub fn read_file(path: &Path) -> Result<Notebook, String> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err("the file is too large".to_owned());
    }
    let text = decode_text(bytes)?;
    if is_notebook(path) {
        abaco_symbolic::notebook::read_notebook(&text).map_err(|e| e.to_string())
    } else {
        let statements =
            abaco_symbolic::notebook::read_package(&text).map_err(|e| e.to_string())?;
        Ok(Notebook {
            cells: statements
                .iter()
                .map(|e| NbCell::new("Input", &e.input_form()))
                .collect(),
            options: Vec::new(),
        })
    }
}

pub fn is_notebook(path: &Path) -> bool {
    // A `.cdf` is a notebook in the same language, made to be read.
    path.extension()
        .is_none_or(|e| e.eq_ignore_ascii_case(EXTENSION) || e.eq_ignore_ascii_case("cdf"))
}

/// The text a file stores: a notebook for `.nb`, a package of the input cells for anything
/// else.
pub fn file_text(path: &Path, nb: &Notebook) -> Result<String, String> {
    if is_notebook(path) {
        return Ok(abaco_symbolic::notebook::write_notebook(nb));
    }
    let name: String = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect();
    let name = if name.is_empty() {
        "Notebook".to_owned()
    } else {
        name
    };
    let sources: Vec<&str> = nb
        .cells
        .iter()
        .filter(|c| c.kind() == CellKind::Input)
        .map(|c| c.text.as_str())
        .collect();
    abaco_symbolic::notebook::write_package(&name, &sources).map_err(|e| e.to_string())
}

/// Writes `text` to `path` through a temporary file so a failure leaves the old one.
pub fn write_file(path: &Path, text: &str) -> std::io::Result<()> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "notebook.nb".to_owned());
    let tmp = path.with_file_name(format!(".{name}.tmp"));
    let result = std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// `path` with the notebook extension when it has none.
pub fn with_extension(path: &Path) -> PathBuf {
    if path.extension().is_some() {
        path.to_path_buf()
    } else {
        path.with_extension(EXTENSION)
    }
}
