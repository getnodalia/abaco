// SPDX-License-Identifier: MIT OR Apache-2.0
//! Home: what Ábaco shows on launch. A first page picks the module (document, script, blocks,
//! notebook), because each one is a different kind of file; each module then has a start page of
//! its own with what is new, open or recent for that kind only. It is the Engineering suite's
//! Home, as Circuito, Forja and Vortia draw it: a navigation island and the page beside it.

use std::path::{Path, PathBuf};

use abaco_app::commands::Cmd;
use abaco_app::files::{self, FileKind};
use abaco_app::i18n::{tr, trf};
use abaco_app::settings::Settings;
use egui::{Id, Ui};
use nodalia_theme::engineering::{self as eng, Look, RecentDocument, StartCard};
use nodalia_theme::office::{self, Entry, Nav};
use nodalia_theme::thumbs::Thumbs;

use crate::panels::HomeAction;

/// The ids of the navigation rows that are not a module.
const HOME: &str = "home";
const OPEN: &str = "open";
const OPTIONS: &str = "options";

/// The modules, in the order Home lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Module {
    Document,
    Script,
    Blocks,
    Notebook,
}

const MODULES: [Module; 4] = [
    Module::Document,
    Module::Script,
    Module::Blocks,
    Module::Notebook,
];

impl Module {
    fn icon(self) -> &'static str {
        match self {
            Module::Document => "math-document",
            Module::Script => "math-script",
            Module::Blocks => "math-blocks",
            Module::Notebook => "math-notebook",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Module::Document => tr("Document"),
            Module::Script => tr("Script"),
            Module::Blocks => tr("Blocks"),
            Module::Notebook => tr("Notebook"),
        }
    }

    fn about(self) -> &'static str {
        match self {
            Module::Document => tr("Cells with units that recalculate as you write."),
            Module::Script => {
                tr("Matrices, plots and a command window. Reads and writes .m files.")
            }
            Module::Blocks => {
                tr("Draw a block diagram and simulate it. Reads and writes Simulink files.")
            }
            Module::Notebook => tr("Symbolic maths: algebra, calculus and interactive plots."),
        }
    }

    /// What the module is for in the few words a card holds.
    fn detail(self) -> &'static str {
        match self {
            Module::Document => tr("Cells with units"),
            Module::Script => tr("Matrices and plots"),
            Module::Blocks => tr("Block diagrams"),
            Module::Notebook => tr("Symbolic maths"),
        }
    }

    /// The id of the module's navigation row.
    fn id(self) -> &'static str {
        match self {
            Module::Document => "document",
            Module::Script => "script",
            Module::Blocks => "blocks",
            Module::Notebook => "notebook",
        }
    }

    /// What a module's page offers to start with: icon, name, detail, action.
    fn starts(self) -> Vec<(&'static str, &'static str, &'static str, HomeAction)> {
        let open = (
            "open",
            tr("Open…"),
            tr("From your computer"),
            HomeAction::Open,
        );
        match self {
            Module::Document => vec![
                (
                    "new",
                    tr("New document"),
                    tr("A blank page"),
                    HomeAction::New,
                ),
                (
                    "book",
                    tr("Open the example"),
                    tr("Beam, circuit, function"),
                    HomeAction::Sample,
                ),
                open,
            ],
            Module::Script => vec![
                (
                    "new",
                    tr("New script"),
                    tr("An empty editor"),
                    HomeAction::NewScript,
                ),
                open,
            ],
            Module::Blocks => vec![
                (
                    "new",
                    tr("New diagram"),
                    tr("An empty canvas"),
                    HomeAction::NewBlocks,
                ),
                (
                    "book",
                    tr("Open the example"),
                    tr("A model ready to run"),
                    HomeAction::Show(Cmd::BlocksExample),
                ),
                open,
            ],
            Module::Notebook => vec![
                (
                    "new",
                    tr("New notebook"),
                    tr("Symbolic maths"),
                    HomeAction::NewNotebook,
                ),
                open,
            ],
        }
    }
}

fn page_id() -> Id {
    Id::unique("abaco-home-page")
}

/// What Home shows: the module picker (`None`) or the page of one module.
fn page(ui: &Ui) -> Option<Module> {
    ui.ctx().data(|d| d.get_temp(page_id()))
}

fn turn_to(ui: &Ui, page: Option<Module>) {
    ui.ctx().data_mut(|d| match page {
        Some(module) => {
            d.insert_temp(page_id(), module);
        }
        None => d.remove::<Module>(page_id()),
    });
}

/// Draws Home over all of `ui`. `back` is whether there is work open to go back to.
pub fn home(
    ui: &mut Ui,
    look: &Look,
    icon: Option<egui::TextureId>,
    settings: &Settings,
    thumbs: &mut Thumbs,
    back: bool,
) -> Option<HomeAction> {
    let page = page(ui);
    let kinds = recent_kinds(ui, &settings.recent);
    let home = eng::home_look(look);
    let mut top = vec![Entry::item(HOME, tr("Home"), "home"), Entry::Separator];
    top.extend(
        MODULES
            .iter()
            .map(|m| Entry::item(m.id(), m.name(), m.icon())),
    );
    let nav = Nav {
        back: if back { tr("Back") } else { "" },
        top,
        bottom: vec![
            Entry::item(OPEN, tr("Open…"), "folder"),
            Entry::item(OPTIONS, tr("Preferences"), "settings"),
        ],
        selected: Some(page.map_or(HOME, Module::id)),
    };
    let mut action = None;
    let picked = office::file_view(ui, &home, &nav, |ui| {
        let (heading, caption) = match page {
            None => (
                abaco_app::NAME,
                trf("Version {}", &[env!("CARGO_PKG_VERSION")]),
            ),
            Some(m) => (m.name(), m.about().to_owned()),
        };
        eng::home_header(ui, look, icon, heading, &caption);
        match page {
            None => office::section(ui, &home, tr("Modules"), |ui| {
                let cards = MODULES.map(|m| StartCard {
                    icon: m.icon(),
                    name: m.name(),
                    detail: m.detail(),
                });
                if let Some(m) = eng::start_cards(ui, look, &cards).and_then(|i| MODULES.get(i)) {
                    turn_to(ui, Some(*m));
                }
            }),
            Some(module) => office::section(ui, &home, tr("Start"), |ui| {
                let starts = module.starts();
                let cards: Vec<StartCard> = starts
                    .iter()
                    .map(|(icon, name, detail, _)| StartCard { icon, name, detail })
                    .collect();
                action = eng::start_cards(ui, look, &cards)
                    .and_then(|i| starts.into_iter().nth(i))
                    .map(|s| s.3);
            }),
        }
        office::section(ui, &home, tr("Recent"), |ui| {
            if let Some(path) = recent(ui, look, settings, thumbs, &kinds, page) {
                action = Some(path);
            }
        });
    });
    match picked.as_deref() {
        Some(office::BACK) => Some(HomeAction::Back),
        Some(HOME) => {
            turn_to(ui, None);
            None
        }
        Some(OPEN) => Some(HomeAction::Open),
        Some(OPTIONS) => Some(HomeAction::Show(Cmd::Preferences)),
        Some(id) => {
            turn_to(ui, MODULES.iter().find(|m| m.id() == id).copied());
            None
        }
        None => action,
    }
}

/// The kind of each recent file, read again only when the list changes.
fn recent_kinds(ui: &Ui, recent: &[PathBuf]) -> Vec<FileKind> {
    let id = Id::unique("abaco-home-kinds");
    let cached: Option<(Vec<PathBuf>, Vec<FileKind>)> = ui.ctx().data(|d| d.get_temp(id));
    if let Some((paths, kinds)) = cached {
        if paths == recent {
            return kinds;
        }
    }
    let kinds: Vec<FileKind> = recent.iter().map(|p| files::kind_of(p)).collect();
    ui.ctx()
        .data_mut(|d| d.insert_temp(id, (recent.to_vec(), kinds.clone())));
    kinds
}

fn module_of(kind: FileKind) -> Module {
    match kind {
        FileKind::Script | FileKind::Variables => Module::Script,
        FileKind::Blocks => Module::Blocks,
        FileKind::Notebook => Module::Notebook,
        FileKind::Document | FileKind::Unsupported => Module::Document,
    }
}

/// Recent files, newest first; on a module page only that module's. Returns the one clicked.
fn recent(
    ui: &mut Ui,
    look: &Look,
    settings: &Settings,
    thumbs: &mut Thumbs,
    kinds: &[FileKind],
    only: Option<Module>,
) -> Option<HomeAction> {
    let rows: Vec<(&PathBuf, Module)> = settings
        .recent
        .iter()
        .zip(kinds)
        .map(|(path, kind)| (path, module_of(*kind)))
        .filter(|(_, m)| only.is_none_or(|o| o == *m))
        .collect();
    let names: Vec<String> = rows
        .iter()
        .map(|(path, _)| {
            path.file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
        })
        .collect();
    let folders: Vec<String> = rows.iter().map(|(path, _)| parent_text(path)).collect();
    thumbs.set_enabled(settings.recent_thumbnails);
    let list: Vec<RecentDocument> = rows
        .iter()
        .zip(&names)
        .zip(&folders)
        .map(|(((path, module), name), folder)| RecentDocument {
            name,
            folder,
            when: "",
            icon: module.icon(),
            thumbnail: path
                .to_str()
                .and_then(|p| thumbs.get(ui.ctx(), p))
                .map(|(texture, _)| texture),
        })
        .collect();
    eng::recent_documents(ui, look, &list, tr("Files you open or save appear here."))
        .and_then(|i| rows.get(i))
        .map(|(path, _)| HomeAction::Recent((*path).clone()))
}

fn parent_text(path: &Path) -> String {
    path.parent()
        .map_or_else(String::new, |p| p.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_module_starts_with_a_new_file_and_a_way_to_open() {
        for module in MODULES {
            let starts = module.starts();
            assert!(starts.len() >= 2, "{}", module.name());
            assert!(
                starts.iter().any(|s| matches!(s.3, HomeAction::Open)),
                "{}",
                module.name()
            );
            assert!(
                nodalia_theme::icons::get(module.icon()).is_some(),
                "{}",
                module.icon()
            );
        }
    }

    #[test]
    fn each_kind_of_file_belongs_to_one_module() {
        assert_eq!(module_of(FileKind::Script), Module::Script);
        assert_eq!(module_of(FileKind::Variables), Module::Script);
        assert_eq!(module_of(FileKind::Blocks), Module::Blocks);
        assert_eq!(module_of(FileKind::Notebook), Module::Notebook);
        assert_eq!(module_of(FileKind::Document), Module::Document);
    }
}
