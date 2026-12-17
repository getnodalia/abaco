// SPDX-License-Identifier: MIT OR Apache-2.0
//! The tabs in the title bar: one per open document, script, diagram or notebook.
//!
//! Only the tab in front keeps its session in the app's live fields. A tab behind it is
//! *parked*: its session and the worker thread that evaluates it wait in a [`Parked`], so what
//! it was computing finishes in its own thread and is folded in when the tab comes forward
//! again. Nothing is shared between tabs, which is what keeps one tab's edits and results from
//! ever landing in another.

use abaco_app::blocks::engine::BlocksEngine;
use abaco_app::blocks::session::Session as BlocksSession;
use abaco_app::engine::Engine;
use abaco_app::i18n::tr;
use abaco_app::notebook::engine::NotebookEngine;
use abaco_app::notebook::session::Session as NbSession;
use abaco_app::script::engine::ScriptEngine;
use abaco_app::script::session::Session as ScriptSession;
use abaco_app::settings::Workspace;
use abaco_app::workbook::Workbook;
use std::path::PathBuf;

use crate::blocks_ui::BlocksView;
use crate::figure::FigureView;

/// How many tabs can be open at once: each one owns a worker thread.
pub const MAX_TABS: usize = 16;

/// A tab's content while it is not the one in front.
pub enum Parked {
    Document {
        wb: Box<Workbook>,
        engine: Option<Engine>,
        lost: bool,
    },
    Script {
        session: Box<ScriptSession>,
        engine: Option<ScriptEngine>,
        lost: bool,
        figure: Box<FigureView>,
    },
    Blocks {
        session: Box<BlocksSession>,
        engine: Option<BlocksEngine>,
        lost: bool,
        view: Box<BlocksView>,
    },
    Notebook {
        session: Box<NbSession>,
        engine: Option<NotebookEngine>,
        lost: bool,
    },
}

impl Parked {
    pub fn kind(&self) -> Workspace {
        match self {
            Parked::Document { .. } => Workspace::Document,
            Parked::Script { .. } => Workspace::Script,
            Parked::Blocks { .. } => Workspace::Blocks,
            Parked::Notebook { .. } => Workspace::Notebook,
        }
    }

    /// What the title bar calls the tab: its file's name, or what it is when it has none.
    pub fn name(&self) -> String {
        let named = match self {
            Parked::Document { wb, .. } => wb.file_name(),
            Parked::Script { session, .. } => session.file_name(),
            Parked::Blocks { session, .. } => session.file_name(),
            Parked::Notebook { session, .. } => session.file_name(),
        };
        named.unwrap_or_else(|| untitled(self.kind()))
    }

    /// The file the tab holds, if it has one.
    pub fn path(&self) -> Option<PathBuf> {
        match self {
            Parked::Document { wb, .. } => wb.path.clone(),
            Parked::Script { session, .. } => session.path.clone(),
            Parked::Blocks { session, .. } => session.path.clone(),
            Parked::Notebook { session, .. } => session.path.clone(),
        }
    }

    /// The tab has changes that are not on disk.
    pub fn dirty(&self) -> bool {
        match self {
            Parked::Document { wb, .. } => wb.dirty,
            Parked::Script { session, .. } => session.dirty,
            Parked::Blocks { session, .. } => session.dirty,
            Parked::Notebook { session, .. } => session.dirty,
        }
    }

    /// Lets go of the tab: what its worker is running is asked to stop, and the worker ends with
    /// the thread's channel.
    pub fn discard(self) {
        match self {
            Parked::Document { .. } => {}
            Parked::Script { engine, .. } => {
                if let Some(engine) = engine {
                    engine.stop();
                }
            }
            Parked::Blocks { engine, .. } => {
                if let Some(engine) = engine {
                    engine.stop();
                }
            }
            Parked::Notebook { engine, .. } => {
                if let Some(engine) = engine {
                    engine.stop();
                }
            }
        }
    }
}

/// What a tab of `kind` is called before it has a file.
pub fn untitled(kind: Workspace) -> String {
    match kind {
        Workspace::Document => tr("Untitled"),
        Workspace::Script => tr("Untitled script"),
        Workspace::Blocks => tr("Untitled diagram"),
        Workspace::Notebook => tr("Untitled notebook"),
    }
    .to_owned()
}

/// One tab. The one in front has no `parked` content: it is in the app's live fields.
pub struct Tab {
    /// Never reused, so a question about a tab ("save it before closing?") still means the
    /// same tab after the others moved.
    pub id: u64,
    pub kind: Workspace,
    pub parked: Option<Parked>,
    /// When it was last in front, so a workspace asked for by kind comes back to the tab the
    /// person used last.
    used: u64,
}

/// The tabs, in the order they are shown.
pub struct Tabs {
    list: Vec<Tab>,
    active: usize,
    next_id: u64,
    clock: u64,
}

impl Tabs {
    /// One tab of `kind`, in front.
    pub fn new(kind: Workspace) -> Tabs {
        Tabs {
            list: vec![Tab {
                id: 1,
                kind,
                parked: None,
                used: 0,
            }],
            active: 0,
            next_id: 2,
            clock: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn is_full(&self) -> bool {
        self.list.len() >= MAX_TABS
    }

    pub fn active(&self) -> usize {
        self.active
    }

    pub fn active_kind(&self) -> Workspace {
        self.list
            .get(self.active)
            .map_or(Workspace::Document, |t| t.kind)
    }

    pub fn get(&self, index: usize) -> Option<&Tab> {
        self.list.get(index)
    }

    pub fn get_mut(&mut self, index: usize) -> Option<&mut Tab> {
        self.list.get_mut(index)
    }

    #[cfg(test)]
    pub fn iter(&self) -> impl Iterator<Item = &Tab> {
        self.list.iter()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Tab> {
        self.list.iter_mut()
    }

    pub fn position_of(&self, id: u64) -> Option<usize> {
        self.list.iter().position(|t| t.id == id)
    }

    /// The tab of `kind` that was in front most recently.
    pub fn latest_of(&self, kind: Workspace) -> Option<usize> {
        self.list
            .iter()
            .enumerate()
            .filter(|(_, t)| t.kind == kind)
            .max_by_key(|(_, t)| t.used)
            .map(|(i, _)| i)
    }

    /// Puts the tab at `index` in front.
    pub fn set_active(&mut self, index: usize) {
        if index < self.list.len() {
            self.active = index;
            self.clock += 1;
            if let Some(tab) = self.list.get_mut(index) {
                tab.used = self.clock;
            }
        }
    }

    /// Adds a tab of `kind` at the end and puts it in front. Returns `false` when the limit is
    /// reached.
    pub fn push(&mut self, kind: Workspace) -> bool {
        if self.is_full() {
            return false;
        }
        let id = self.next_id;
        self.next_id += 1;
        self.list.push(Tab {
            id,
            kind,
            parked: None,
            used: 0,
        });
        self.set_active(self.list.len() - 1);
        true
    }

    /// Takes the tab at `index` out. When it was in front, the tab that took its place (the one
    /// on its right, else on its left) comes forward. `None` for the last tab: it stays.
    pub fn remove(&mut self, index: usize) -> Option<Tab> {
        if self.list.len() <= 1 || index >= self.list.len() {
            return None;
        }
        let was_active = index == self.active;
        let tab = self.list.remove(index);
        if was_active {
            let next = index.min(self.list.len() - 1);
            self.set_active(next);
        } else if index < self.active {
            self.active -= 1;
        }
        Some(tab)
    }

    /// Sets the kind of the tab in front (the blank tab that opens a file of another kind).
    pub fn retarget_active(&mut self, kind: Workspace) {
        if let Some(tab) = self.list.get_mut(self.active) {
            tab.kind = kind;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(tabs: &Tabs) -> Vec<Workspace> {
        tabs.iter().map(|t| t.kind).collect()
    }

    #[test]
    fn a_new_tab_goes_last_and_comes_forward() {
        let mut tabs = Tabs::new(Workspace::Document);
        assert!(tabs.push(Workspace::Script));
        assert!(tabs.push(Workspace::Document));
        assert_eq!(tabs.len(), 3);
        assert_eq!(tabs.active(), 2);
        assert_eq!(
            kinds(&tabs),
            [Workspace::Document, Workspace::Script, Workspace::Document]
        );
    }

    #[test]
    fn the_limit_is_kept() {
        let mut tabs = Tabs::new(Workspace::Document);
        for _ in 1..MAX_TABS {
            assert!(tabs.push(Workspace::Document));
        }
        assert!(tabs.is_full());
        assert!(!tabs.push(Workspace::Document));
        assert_eq!(tabs.len(), MAX_TABS);
    }

    #[test]
    fn ids_are_never_reused() {
        let mut tabs = Tabs::new(Workspace::Document);
        tabs.push(Workspace::Document);
        let second = tabs.get(1).map(|t| t.id);
        tabs.remove(1);
        tabs.push(Workspace::Document);
        assert_ne!(tabs.get(1).map(|t| t.id), second);
    }

    #[test]
    fn closing_the_front_tab_brings_its_right_neighbour_else_its_left() {
        let mut tabs = Tabs::new(Workspace::Document);
        tabs.push(Workspace::Script);
        tabs.push(Workspace::Blocks);
        tabs.set_active(1);
        tabs.remove(1);
        assert_eq!(tabs.active_kind(), Workspace::Blocks);
        assert_eq!(tabs.active(), 1);
        tabs.remove(1);
        assert_eq!(tabs.active_kind(), Workspace::Document);
        assert_eq!(tabs.active(), 0);
    }

    #[test]
    fn closing_a_tab_behind_keeps_the_front_one_in_front() {
        let mut tabs = Tabs::new(Workspace::Document);
        tabs.push(Workspace::Script);
        tabs.push(Workspace::Blocks);
        assert_eq!(tabs.active_kind(), Workspace::Blocks);
        tabs.remove(0);
        assert_eq!(tabs.active_kind(), Workspace::Blocks);
        assert_eq!(tabs.active(), 1);
        assert!(tabs.remove(0).is_some());
        assert_eq!(tabs.len(), 1);
    }

    #[test]
    fn the_last_tab_cannot_be_removed() {
        let mut tabs = Tabs::new(Workspace::Notebook);
        assert!(tabs.remove(0).is_none());
        assert_eq!(tabs.len(), 1);
    }

    #[test]
    fn a_workspace_asked_by_kind_goes_to_the_tab_used_last() {
        let mut tabs = Tabs::new(Workspace::Document);
        tabs.push(Workspace::Script);
        tabs.push(Workspace::Script);
        tabs.push(Workspace::Document);
        tabs.set_active(1);
        tabs.set_active(3);
        assert_eq!(tabs.latest_of(Workspace::Script), Some(1));
        tabs.set_active(2);
        tabs.set_active(0);
        assert_eq!(tabs.latest_of(Workspace::Script), Some(2));
        assert_eq!(tabs.latest_of(Workspace::Blocks), None);
    }
}
