// SPDX-License-Identifier: MIT OR Apache-2.0
//! What the notebook workspace shows and what the person did in it: the cells, their results,
//! which one is selected and what is queued to run. A reducer in the style of
//! [`crate::script::session`]: the window reads it, calls its methods, and sends the [`Job`]s
//! they ask for to the [`crate::notebook::engine::NotebookEngine`].

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use abaco_symbolic::notebook::{CellKind, NbCell, Notebook};
use abaco_symbolic::session::Output;

use super::engine::{Finished, Job, Reply};

/// Most cells a notebook may hold here.
pub const MAX_CELLS: usize = 5_000;
/// Largest notebook file opened, in bytes.
pub const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;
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
}

impl Cell {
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
    /// How long the last cell took, in milliseconds.
    pub last_millis: Option<u64>,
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

    fn insert(&mut self, after: Option<u64>, style: &str, text: &str) -> u64 {
        let id = self.fresh_id();
        let cell = Cell {
            id,
            style: style.to_owned(),
            text: text.to_owned(),
            result: CellResult::None,
            number: None,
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
            Reply::Reset => None,
        }
    }

    fn finished(&mut self, done: Finished) -> Option<Job> {
        if self.running_cell == Some(done.cell) {
            self.running_cell = None;
        }
        self.last_millis = Some(done.millis);
        if done.stopped {
            self.stop();
        }
        if let Some(c) = self.cell_mut(done.cell) {
            c.result = match done.result {
                Ok(Some(o)) => CellResult::Value(Box::new(o)),
                Ok(None) => CellResult::Silent,
                Err(_) if done.stopped => CellResult::Failed("Stopped".to_owned()),
                Err(e) => CellResult::Failed(e),
            };
        }
        self.next_job()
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
        let mut s = Session::default();
        for c in nb.cells {
            if s.cells.len() >= MAX_CELLS {
                break;
            }
            match c.kind() {
                CellKind::Output => {
                    // A result the file carried belongs to the input above it.
                    if let Some(last) = s.cells.last_mut().filter(|l| l.is_input()) {
                        if c.style == "Message" {
                            last.result = CellResult::Failed(c.text.clone());
                        } else if c.style == "Print" {
                            last.result = CellResult::Value(Box::new(Output {
                                printed: c.text.clone(),
                                text: String::new(),
                                source: String::new(),
                                graphics: None,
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
                            }));
                        }
                    }
                }
                _ => {
                    s.insert(None, &c.style, &c.text);
                }
            }
        }
        if s.cells.is_empty() {
            s.insert(None, "Input", "");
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
        for c in &self.cells {
            cells.push(NbCell::new(&c.style, &c.text));
            match &c.result {
                CellResult::Value(o) => {
                    if !o.printed.is_empty() {
                        cells.push(NbCell::new("Print", &o.printed));
                    }
                    if !o.source.is_empty() {
                        cells.push(NbCell::new("Output", &o.source));
                    }
                }
                CellResult::Failed(m) if m != "Stopped" => {
                    cells.push(NbCell::new("Message", m));
                }
                _ => {}
            }
        }
        Notebook { cells }
    }

    /// The notebook was saved to `path`.
    pub fn saved(&mut self, path: PathBuf) {
        self.path = Some(path);
        self.dirty = false;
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
    let text = String::from_utf8(bytes).map_err(|_| "the file is not text".to_owned())?;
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
        })
    }
}

fn is_notebook(path: &Path) -> bool {
    path.extension()
        .is_none_or(|e| e.eq_ignore_ascii_case(EXTENSION))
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
