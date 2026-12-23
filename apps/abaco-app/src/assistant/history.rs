// SPDX-License-Identifier: MIT OR Apache-2.0
//! What the assistant changed, to take it back: one step per call, whatever the call did, and
//! only while nobody has worked on it since.

use std::collections::HashMap;

use abaco_app::engine::CellSpec;
use abaco_app::notebook::session::{Cell, CellResult};
use abaco_app::settings::Workspace;
use abaco_app::workbook::Msg;
use abaco_blocks::Model;

use crate::app::App;
use crate::tabs::Parked;

/// The steps kept to take back.
const HISTORY: usize = 200;

/// What a tab holds, without its results.
#[derive(Clone)]
pub(super) enum Content {
    Document { cells: Vec<CellSpec>, digits: usize },
    Script(String),
    Diagram(Box<Model>),
    Notebook(Vec<Cell>),
}

impl Content {
    fn notebook(cells: &[Cell]) -> Content {
        Content::Notebook(
            cells
                .iter()
                .map(|c| Cell {
                    result: CellResult::None,
                    manip: None,
                    ..c.clone()
                })
                .collect(),
        )
    }

    /// What the tab at `index` holds.
    pub(super) fn of(app: &App, index: usize) -> Option<Content> {
        let tab = app.tabs.get(index)?;
        if index != app.tabs.active() {
            return Some(match tab.parked.as_ref()? {
                Parked::Document { wb, .. } => Content::Document {
                    cells: wb.specs(),
                    digits: wb.digits,
                },
                Parked::Script { session, .. } => Content::Script(session.editor.clone()),
                Parked::Blocks { session, .. } => Content::Diagram(Box::new(session.model.clone())),
                Parked::Notebook { session, .. } => Content::notebook(&session.cells),
            });
        }
        Some(match tab.kind {
            Workspace::Document => Content::Document {
                cells: app.wb.specs(),
                digits: app.wb.digits,
            },
            Workspace::Script => Content::Script(app.script.editor.clone()),
            Workspace::Blocks => Content::Diagram(Box::new(app.blocks.model.clone())),
            Workspace::Notebook => Content::notebook(&app.notebook.cells),
        })
    }

    /// Whether the person would call them the same.
    pub(super) fn same(&self, other: &Content) -> bool {
        match (self, other) {
            (
                Content::Document {
                    cells: a,
                    digits: d,
                },
                Content::Document {
                    cells: b,
                    digits: e,
                },
            ) => a == b && d == e,
            (Content::Script(a), Content::Script(b)) => a == b,
            (Content::Diagram(a), Content::Diagram(b)) => a == b,
            (Content::Notebook(a), Content::Notebook(b)) => {
                a.len() == b.len()
                    && a.iter()
                        .zip(b)
                        .all(|(a, b)| a.style == b.style && a.text == b.text)
            }
            _ => false,
        }
    }

    /// Puts it in the tab in front, which is of its kind.
    pub(super) fn put(self, app: &mut App) {
        match self {
            Content::Document { cells, digits } => {
                app.msg(Msg::Replace(cells));
                if app.wb.digits != digits {
                    app.msg(Msg::SetDigits(digits));
                }
            }
            Content::Script(code) => {
                app.script.editor = code;
                app.script.error_line = None;
                app.script.dirty = true;
            }
            Content::Diagram(model) => {
                app.blocks.model = *model;
                app.blocks.selected = None;
                app.blocks.selected_line = None;
                app.blocks.dirty = true;
                app.blocks_view.fit_next = true;
            }
            Content::Notebook(cells) => app.notebook.replace(cells),
        }
    }
}

/// One change.
pub(super) struct Step {
    tab: u64,
    before: Content,
    after: Content,
    /// The call opened the tab, which came after this one.
    opened: Option<u64>,
}

/// The changes, newest last.
#[derive(Default)]
pub(super) struct History {
    steps: Vec<Step>,
    /// The ones that fell off the start.
    dropped: usize,
}

impl History {
    pub(super) fn depth(&self) -> usize {
        self.dropped + self.steps.len()
    }

    /// Keeps a change of the tab `tab`, unless there was none.
    pub(super) fn keep(&mut self, tab: u64, before: Content, after: Content, opened: Option<u64>) {
        if opened.is_none() && before.same(&after) {
            return;
        }
        self.steps.push(Step {
            tab,
            before,
            after,
            opened,
        });
        if self.steps.len() > HISTORY {
            self.steps.remove(0);
            self.dropped += 1;
        }
    }

    /// Takes back the last `count` steps, all of them or none: false when one of them was worked
    /// on since.
    pub(super) fn take_back(&mut self, app: &mut App, count: usize) -> bool {
        let from = self.steps.len().saturating_sub(count);
        let Some(steps) = self.steps.get(from..) else {
            return true;
        };
        // What each tab holds as the steps are walked back.
        let mut now: HashMap<u64, Content> = HashMap::new();
        let mut closed: Vec<(u64, u64)> = Vec::new();
        for step in steps.iter().rev() {
            // The person closed it: there is nothing left of the step.
            let Some(index) = app.tabs.position_of(step.tab) else {
                continue;
            };
            let holds = match now.remove(&step.tab) {
                Some(content) => Some(content),
                None => Content::of(app, index),
            };
            if !holds.is_some_and(|c| c.same(&step.after)) {
                return false;
            }
            if let Some(previous) = step.opened {
                if app.has_file(index) {
                    return false;
                }
                closed.push((step.tab, previous));
            }
            now.insert(step.tab, step.before.clone());
        }
        for (tab, content) in now {
            if closed.iter().any(|(t, _)| *t == tab) {
                continue;
            }
            if let Some(index) = app.tabs.position_of(tab) {
                app.activate(index);
                content.put(app);
            }
        }
        for (tab, previous) in closed {
            app.close_tab(tab);
            if let Some(index) = app.tabs.position_of(previous) {
                app.activate(index);
            }
        }
        self.steps.truncate(from);
        true
    }
}
