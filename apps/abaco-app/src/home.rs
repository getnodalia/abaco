// SPDX-License-Identifier: MIT OR Apache-2.0
//! Home: what Ábaco shows on launch. A first page starts any of the modules (document, script,
//! blocks, notebook) and lists what was opened last, here and in the rest of the suite; each module
//! then has a page of its own with its examples and its files. It is the Engineering suite's Home,
//! as Torno, Forja and Vortia draw it: a navigation island and the page beside it.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use abaco_app::commands::Cmd;
use abaco_app::files::{self, FileKind};
use abaco_app::i18n::{tr, trf};
use abaco_app::sample::Example;
use abaco_app::settings::Settings;
use chrono::{DateTime, Local, Timelike};
use egui::{Context, Ui};
use nodalia_suite::others::Others;
use nodalia_theme::engineering::home::{self as page, Document, File, Nav, Start};
use nodalia_theme::engineering::Look;
use nodalia_theme::for_egui::color;
use nodalia_theme::thumbs::Thumbs;

use crate::panels::HomeAction;

/// The ids of the navigation rows that are not a module.
const BACK: &str = "back";
const HOME: &str = "home";
const OPEN: &str = "open";
const PREFERENCES: &str = "preferences";
const SHORTCUTS: &str = "shortcuts";
const ABOUT: &str = "about";

/// The most recent files a page lists.
const RECENT_SHOWN: usize = 8;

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

/// A card that starts something: its drawing, its name, what it is and what it does.
struct Card {
    icon: &'static str,
    name: &'static str,
    detail: &'static str,
    action: HomeAction,
}

fn card(icon: &'static str, name: &'static str, detail: &'static str, action: HomeAction) -> Card {
    Card {
        icon,
        name,
        detail,
        action,
    }
}

impl Module {
    fn icon(self) -> &'static str {
        match self {
            Module::Document => "module-document",
            Module::Script => "module-script",
            Module::Blocks => "module-blocks",
            Module::Notebook => "module-notebook",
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

    fn blank(self) -> HomeAction {
        match self {
            Module::Document => HomeAction::New,
            Module::Script => HomeAction::NewScript,
            Module::Blocks => HomeAction::NewBlocks,
            Module::Notebook => HomeAction::NewNotebook,
        }
    }

    /// What a module's page offers to start with.
    fn starts(self) -> Vec<Card> {
        let blank = |name, detail| card(self.icon(), name, detail, self.blank());
        match self {
            Module::Document => vec![
                blank(tr("New document"), tr("A blank page")),
                card(
                    "module-structures",
                    tr("A cantilever beam"),
                    tr("Deflection and stress"),
                    HomeAction::Example(Example::Beam),
                ),
                card(
                    "module-schematic",
                    tr("Mesh currents"),
                    tr("A circuit as a matrix"),
                    HomeAction::Example(Example::Circuit),
                ),
                card(
                    "signal-sine",
                    tr("A pendulum"),
                    tr("Its period and a clock"),
                    HomeAction::Example(Example::Pendulum),
                ),
            ],
            Module::Script => vec![blank(tr("New script"), tr("An empty editor"))],
            Module::Blocks => vec![
                blank(tr("New diagram"), tr("An empty canvas")),
                card(
                    "signal-scope",
                    tr("Example diagram"),
                    tr("A model ready to run"),
                    HomeAction::Show(Cmd::BlocksExample),
                ),
            ],
            Module::Notebook => vec![blank(tr("New notebook"), tr("Symbolic maths"))],
        }
    }
}

/// Every example, the one of the diagrams last.
fn examples() -> Vec<Card> {
    let of = |module: Module| module.starts().into_iter().skip(1);
    of(Module::Document).chain(of(Module::Blocks)).collect()
}

/// What Home keeps between frames.
#[derive(Default)]
pub struct State {
    /// The module whose page is showing; `None` is Home itself.
    page: Option<Module>,
    /// The other apps of the suite. `None` keeps Home to Ábaco, as in tests.
    suite: Option<Others>,
    /// The frame Home was last shown in: one that does not follow it is Home opening again.
    shown: Option<u64>,
    /// The kind of each recent file, read again only when the list changes.
    kinds: (Vec<PathBuf>, Vec<FileKind>),
}

impl State {
    pub fn new() -> State {
        State {
            suite: Some(Others::new("abaco")),
            ..State::default()
        }
    }

    /// Once each frame Home is on screen.
    fn begin(&mut self, ctx: &Context, recent: &[PathBuf]) {
        let frame = ctx.cumulative_frame_nr();
        if let Some(suite) = &mut self.suite {
            if self.shown.is_some_and(|last| last + 1 < frame) {
                suite.ask_again();
            }
            let wake = ctx.clone();
            suite.poll(move || wake.request_repaint());
        }
        self.shown = Some(frame);
        if self.kinds.0 != recent {
            let kinds = recent.iter().map(|p| files::kind_of(p)).collect();
            self.kinds = (recent.to_vec(), kinds);
        }
    }
}

/// Tells the rest of the suite that `path` was opened.
pub fn note(path: &Path) {
    let now = std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    Others::note("abaco", path, now);
}

/// A time a file has, as people say it, by the clock of this computer.
fn when(secs: u64, now: DateTime<Local>) -> String {
    let at = i64::try_from(secs)
        .ok()
        .and_then(|s| DateTime::from_timestamp(s, 0));
    let Some(at) = at.map(|at| at.with_timezone(&now.timezone())) else {
        return String::new();
    };
    let time = at.format("%H:%M").to_string();
    match (now.date_naive() - at.date_naive()).num_days() {
        0 => trf("Today, {}", &[&time]),
        1 => trf("Yesterday, {}", &[&time]),
        _ => at.format("%Y-%m-%d").to_string(),
    }
}

/// When a file last changed (empty when that can't be read).
fn modified(path: &Path, now: DateTime<Local>) -> String {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| when(d.as_secs(), now))
        .unwrap_or_default()
}

/// The folder of `path`, short: the person's own folder is `~`.
fn folder(path: &Path) -> String {
    let Some(dir) = path.parent() else {
        return String::new();
    };
    let own = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    let own = std::env::var_os(own)
        .filter(|own| !own.is_empty())
        .map(PathBuf::from);
    match own.and_then(|own| dir.strip_prefix(own).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display()),
        None => dir.display().to_string(),
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

fn greeting(hour: u32) -> &'static str {
    match hour {
        5..12 => tr("Good morning"),
        12..20 => tr("Good afternoon"),
        _ => tr("Good evening"),
    }
}

/// The icon of another app of the suite.
fn app_icon(ctx: &Context, id: &str) -> Option<egui::TextureId> {
    use nodalia_app_icon::{apps, Style};
    let art = match id {
        "torno" => &apps::TORNO,
        "forja" => &apps::FORJA,
        "vortia" => &apps::VORTIA,
        "circuito" => &apps::CIRCUITO,
        "codigo" => &apps::CODIGO,
        _ => return None,
    };
    nodalia_app_icon::texture(ctx, art, Style::Face, 20.0).map(|icon| icon.id())
}

fn module_of(kind: FileKind) -> Module {
    match kind {
        FileKind::Script | FileKind::Variables => Module::Script,
        FileKind::Blocks => Module::Blocks,
        FileKind::Notebook => Module::Notebook,
        FileKind::Document | FileKind::Unsupported => Module::Document,
    }
}

/// Draws Home over all of `ui`. `back` is whether there is work open to go back to.
pub fn home(
    ui: &mut Ui,
    look: &Look,
    state: &mut State,
    settings: &mut Settings,
    thumbs: &mut Thumbs,
    back: bool,
) -> Option<HomeAction> {
    state.begin(ui.ctx(), &settings.recent);
    thumbs.set_enabled(settings.recent_thumbnails);
    let item = |id, label, icon| Nav::Item {
        id,
        label,
        icon,
        count: "",
    };
    let mut nav = Vec::new();
    if back {
        nav.push(item(BACK, tr("Back"), "arrow-left"));
    }
    nav.push(item(HOME, tr("Home"), "home"));
    nav.push(Nav::Rule);
    nav.extend(MODULES.map(|m| item(m.id(), m.name(), m.icon())));
    let foot = [
        item(OPEN, tr("Open…"), "folder"),
        item(PREFERENCES, tr("Preferences"), "settings"),
        item(SHORTCUTS, tr("Keyboard shortcuts"), "keyboard"),
        item(ABOUT, tr("About Ábaco"), "info"),
    ];
    let selected = state.page.map_or(HOME, Module::id);
    let mut action = None;
    let picked = page::show(
        ui,
        look,
        &nav,
        &foot,
        Some(selected),
        |_, _| {},
        |ui| {
            let cards = match state.page {
                Some(module) => {
                    page::greeting(ui, look, module.name(), module.about());
                    module.starts()
                }
                None => {
                    let line = tr("Start a calculation or pick up where you left off.");
                    page::greeting(ui, look, greeting(Local::now().hour()), line);
                    MODULES
                        .map(|m| card(m.icon(), m.name(), m.detail(), m.blank()))
                        .into()
                }
            };
            action = starts(ui, look, tr("New"), cards);
            // Before there is anything to go back to, Home offers something to look at.
            if state.page.is_none() && state.kinds.0.is_empty() {
                action = starts(ui, look, tr("Examples"), examples()).or(action.take());
            }
            action = recents(ui, look, state, settings, thumbs).or(action.take());
            if state.page.is_none() {
                action = suite_files(ui, look, state.suite.as_ref()).or(action.take());
            }
        },
    );
    match picked.as_deref() {
        None => action,
        Some(BACK) => Some(HomeAction::Back),
        Some(OPEN) => Some(HomeAction::Open),
        Some(PREFERENCES) => Some(HomeAction::Show(Cmd::Preferences)),
        Some(SHORTCUTS) => Some(HomeAction::Show(Cmd::KeyboardShortcuts)),
        Some(ABOUT) => Some(HomeAction::Show(Cmd::About)),
        Some(id) => {
            state.page = MODULES.into_iter().find(|m| m.id() == id);
            None
        }
    }
}

/// The cards of a page; returns what the one clicked does.
fn starts(ui: &mut Ui, look: &Look, title: &str, cards: Vec<Card>) -> Option<HomeAction> {
    let p = &look.palette;
    let (ink, accent) = (color(p.text_primary), color(p.accent_default));
    let art = |name: &'static str| {
        move |painter: &egui::Painter, at: egui::Rect| {
            crate::widgets::paint_icon(painter, look, at, name, ink, accent);
        }
    };
    let arts: Vec<_> = cards.iter().map(|c| art(c.icon)).collect();
    let list: Vec<Start> = cards
        .iter()
        .zip(&arts)
        .map(|(c, art)| Start {
            art,
            name: c.name,
            detail: c.detail,
        })
        .collect();
    let picked = page::section(
        ui,
        look,
        title,
        |_| {},
        |ui| page::starts(ui, look, &list, |_, _| {}),
    )?;
    cards.into_iter().nth(picked).map(|c| c.action)
}

/// The recent files, as pictures or as rows; on a module's page, only that module's. Nothing at all
/// before there is one: a page starts with what can be done, not with an empty place.
fn recents(
    ui: &mut Ui,
    look: &Look,
    state: &State,
    settings: &mut Settings,
    thumbs: &mut Thumbs,
) -> Option<HomeAction> {
    let (paths, kinds) = &state.kinds;
    let shown: Vec<(&PathBuf, Module)> = paths
        .iter()
        .zip(kinds)
        .map(|(path, kind)| (path, module_of(*kind)))
        .filter(|(_, m)| state.page.is_none_or(|only| only == *m))
        .take(RECENT_SHOWN)
        .collect();
    if shown.is_empty() {
        return None;
    }
    let now = Local::now();
    let faces: Vec<(String, String, String)> = shown
        .iter()
        .map(|(path, _)| (file_name(path), folder(path), modified(path, now)))
        .collect();
    let rows = settings.recent_rows;
    let mut view = None;
    let picked = page::section(
        ui,
        look,
        tr("Recent"),
        |ui| {
            let choices = [("grid", tr("Grid")), ("list", tr("List"))];
            let current = if rows { "list" } else { "grid" };
            view = page::switch(ui, look, current, &choices, |_, _| {});
        },
        |ui| {
            if rows {
                let list: Vec<File> = faces
                    .iter()
                    .zip(&shown)
                    .map(|((name, place, when), (_, module))| File {
                        app: None,
                        name,
                        place,
                        when,
                        note: module.name(),
                    })
                    .collect();
                return page::files(ui, look, &list, |_, _| {});
            }
            let details: Vec<String> = faces
                .iter()
                .map(|(_, place, when)| match when.is_empty() {
                    true => place.clone(),
                    false => format!("{when} · {place}"),
                })
                .collect();
            let list: Vec<Document> = shown
                .iter()
                .zip(&faces)
                .zip(&details)
                .map(|(((path, module), (name, ..)), detail)| Document {
                    name,
                    detail,
                    picture: path
                        .to_str()
                        .and_then(|p| thumbs.get(ui.ctx(), p))
                        .map(|(texture, _)| texture),
                    icon: module.icon(),
                    app: None,
                })
                .collect();
            page::documents(ui, look, &list, |_, _| {})
        },
    );
    if let Some(view) = view {
        settings.recent_rows = view == "list";
    }
    let (path, _) = picked.and_then(|i| shown.get(i))?;
    Some(HomeAction::Recent((*path).clone()))
}

/// What the other apps of the suite opened last. A click opens the file in its app; what could not
/// be opened comes back as a message.
fn suite_files(ui: &mut Ui, look: &Look, suite: Option<&Others>) -> Option<HomeAction> {
    let suite = suite?;
    let files = &suite.found().files;
    if files.is_empty() {
        return None;
    }
    let (ctx, now) = (ui.ctx().clone(), Local::now());
    let faces: Vec<(String, String, String)> = files
        .iter()
        .map(|f| (file_name(&f.path), folder(&f.path), when(f.at, now)))
        .collect();
    let list: Vec<File> = files
        .iter()
        .zip(&faces)
        .map(|(f, (name, place, when))| File {
            app: app_icon(&ctx, f.app.id),
            name,
            place,
            when,
            note: f.app.name,
        })
        .collect();
    let picked = page::section(
        ui,
        look,
        tr("From the Engineering suite"),
        |_| {},
        |ui| page::files(ui, look, &list, |_, _| {}),
    )?;
    suite.open_file(picked).err().map(HomeAction::Failed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn every_module_starts_with_a_blank_file_and_every_card_has_its_drawing() {
        for module in MODULES {
            let starts = module.starts();
            assert!(starts[0].action == module.blank(), "{}", module.name());
            for icon in starts.iter().map(|c| c.icon).chain([module.icon()]) {
                assert!(crate::widgets::has_icon(icon), "{icon}");
            }
        }
    }

    #[test]
    fn every_example_can_be_started_from_the_page_of_documents() {
        for example in Example::ALL {
            let wanted = HomeAction::Example(example);
            let starts = Module::Document.starts();
            assert!(starts.iter().any(|c| c.action == wanted), "{example:?}");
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

    #[test]
    fn times_are_said_as_people_say_them() {
        abaco_app::i18n::set(abaco_app::i18n::Lang::En);
        let now = Local.with_ymd_and_hms(2026, 12, 31, 0, 30, 0).unwrap();
        let ago = |minutes: i64| when(u64::try_from(now.timestamp() - minutes * 60).unwrap(), now);
        assert_eq!(ago(20), "Today, 00:10");
        assert_eq!(ago(40), "Yesterday, 23:50");
        assert_eq!(ago(60 * 24 * 3), "2026-12-28");
        assert_eq!(when(u64::MAX, now), "");
    }

    #[test]
    fn the_other_apps_have_their_icons() {
        let ctx = Context::default();
        for other in nodalia_suite::ENGINEERING
            .iter()
            .filter(|a| a.id != "abaco")
        {
            assert!(app_icon(&ctx, other.id).is_some(), "{}", other.name);
        }
    }
}
