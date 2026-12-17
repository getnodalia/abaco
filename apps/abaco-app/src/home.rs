// SPDX-License-Identifier: MIT OR Apache-2.0
//! Home: what Ábaco shows on launch. A first page picks the module (document, script, blocks,
//! notebook), because each one is a different kind of file; each module then has a start page of
//! its own with what is new, open or recent for that kind only.

use std::path::{Path, PathBuf};

use abaco_app::commands::Cmd;
use abaco_app::files::{self, FileKind};
use abaco_app::i18n::tr;
use abaco_app::settings::Settings;
use egui::{pos2, vec2, CornerRadius, Id, Rect, RichText, Sense, Ui};
use nodalia_theme::engineering::{self as eng, layout, Look};
use nodalia_theme::for_egui::color;
use nodalia_theme::icons;

use crate::panels::HomeAction;

/// The module cards' size, and the start actions' on a module page.
const MODULE_HEIGHT: f32 = 132.0;
const ACTION_CARD: egui::Vec2 = vec2(232.0, 108.0);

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

    /// The file types, as written on the card.
    fn formats(self) -> &'static str {
        match self {
            Module::Document => ".abaco",
            Module::Script => ".m  ·  .mat",
            Module::Blocks => ".slx  ·  .mdl",
            Module::Notebook => ".nb  ·  .wl",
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
                    tr("A blank page with one cell"),
                    HomeAction::New,
                ),
                (
                    "book",
                    tr("Open the example"),
                    tr("A beam, a circuit, a function"),
                    HomeAction::Sample,
                ),
                open,
            ],
            Module::Script => vec![
                (
                    "new",
                    tr("New script"),
                    tr("An empty editor and command window"),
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
                    tr("A model that runs as it is"),
                    HomeAction::Show(Cmd::BlocksExample),
                ),
                open,
            ],
            Module::Notebook => vec![
                (
                    "new",
                    tr("New notebook"),
                    tr("Cells for symbolic maths"),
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

pub fn home(
    ui: &mut Ui,
    look: &Look,
    icon: egui::TextureId,
    settings: &Settings,
) -> Option<HomeAction> {
    let page: Option<Module> = ui.ctx().data(|d| d.get_temp(page_id()));
    let kinds = recent_kinds(ui, &settings.recent);
    let mut go = None;
    let action = egui::ScrollArea::vertical()
        .id_salt("home-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let mut action = None;
            ui.add_space(10.0);
            match page {
                None => {
                    eng::home_header(
                        ui,
                        look,
                        Some(icon),
                        abaco_app::NAME,
                        tr("Compute, simulate and work out maths."),
                    );
                    section(ui, look, tr("Modules"));
                    if let Some(i) = modules(ui, look) {
                        go = Some(MODULES.get(i).copied());
                    }
                    ui.add_space(26.0);
                    section(ui, look, tr("Recent"));
                    action = recent(ui, look, settings, &kinds, None);
                }
                Some(module) => {
                    if back(ui, look) {
                        go = Some(None);
                    }
                    ui.add_space(6.0);
                    module_header(ui, look, module);
                    section(ui, look, tr("Start"));
                    let starts = module.starts();
                    if let Some(i) = actions(ui, look, &starts) {
                        action = starts.into_iter().nth(i).map(|s| s.3);
                    }
                    ui.add_space(26.0);
                    section(ui, look, tr("Recent"));
                    action = action.or_else(|| recent(ui, look, settings, &kinds, Some(module)));
                }
            }
            action
        })
        .inner;
    if let Some(next) = go {
        ui.ctx().data_mut(|d| {
            if let Some(m) = next {
                d.insert_temp(page_id(), m);
            } else {
                d.remove::<Module>(page_id());
            }
        });
    }
    action
}

fn section(ui: &mut Ui, look: &Look, text: &str) {
    ui.label(
        RichText::new(text)
            .font(eng::panel_title())
            .color(color(look.palette.text_primary)),
    );
    ui.add_space(10.0);
}

/// The way back to the module picker.
fn back(ui: &mut Ui, look: &Look) -> bool {
    let p = &look.palette;
    let text = format!("‹  {}", tr("Home"));
    let galley = ui
        .painter()
        .layout_no_wrap(text, eng::label(), color(p.text_secondary));
    let (rect, resp) = ui.allocate_exact_size(galley.size() + vec2(20.0, 12.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Home")));
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(7), color(p.control_bg_hover));
    }
    let ink = if resp.hovered() {
        color(p.text_primary)
    } else {
        color(p.text_secondary)
    };
    ui.painter().galley(
        pos2(rect.left() + 10.0, rect.center().y - galley.size().y / 2.0),
        galley,
        ink,
    );
    resp.clicked()
}

fn module_header(ui: &mut Ui, look: &Look, module: Module) {
    let p = &look.palette;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        badge(ui, look, module.icon(), 56.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(
                RichText::new(module.name())
                    .font(eng::page_title())
                    .color(color(p.text_primary)),
            );
            ui.label(
                RichText::new(module.about())
                    .font(eng::body())
                    .color(color(p.text_secondary)),
            );
        });
    });
    ui.add_space(26.0);
}

/// An accent square with an icon in it.
fn badge(ui: &mut Ui, look: &Look, name: &str, side: f32) {
    let p = &look.palette;
    let (rect, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
    ui.painter().rect_filled(
        rect,
        CornerRadius::same((side * 0.26) as u8),
        color(p.accent_subtle),
    );
    paint_icon(ui, look, rect.shrink(side * 0.24), name);
}

fn paint_icon(ui: &Ui, look: &Look, rect: Rect, name: &str) {
    let p = &look.palette;
    if let Some(glyph) = icons::get(name) {
        icons::paint(
            ui.painter(),
            rect,
            glyph,
            icons::Style {
                accent: Some(color(p.accent_default)),
                ..icons::Style::regular(color(p.text_primary))
            },
        );
    }
}

/// A card: a flat raised surface that lifts on hover, with no outline.
fn card(ui: &mut Ui, look: &Look, size: egui::Vec2, label: &str) -> (Rect, egui::Response) {
    let p = &look.palette;
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let fill = if resp.hovered() {
        p.control_bg_hover
    } else {
        p.control_bg
    };
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(layout::ISLAND_RADIUS as u8),
        color(fill),
    );
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(layout::ISLAND_RADIUS as u8),
            egui::Stroke::new(2.0, color(p.border_focus)),
            egui::StrokeKind::Inside,
        );
    }
    (rect, resp)
}

fn text_at(
    ui: &Ui,
    pos: egui::Pos2,
    text: &str,
    font: egui::FontId,
    ink: egui::Color32,
    wrap: f32,
) -> f32 {
    let galley = ui.painter().layout(text.to_owned(), font, ink, wrap);
    let height = galley.size().y;
    ui.painter().galley(pos, galley, ink);
    height
}

/// The four module cards. Returns the one clicked.
fn modules(ui: &mut Ui, look: &Look) -> Option<usize> {
    let p = &look.palette;
    let mut picked = None;
    // Four across when the window is wide, else two by two; the cards share the width.
    let gap = 14.0;
    let width = ui.available_width();
    let columns = if width >= 1280.0 { 4.0 } else { 2.0 };
    let side = ((width - gap * (columns - 1.0)) / columns)
        .floor()
        .min(520.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(gap, gap);
        for (i, module) in MODULES.iter().enumerate() {
            let (rect, resp) = card(ui, look, vec2(side, MODULE_HEIGHT), module.name());
            let badge_rect = Rect::from_min_size(rect.min + vec2(18.0, 18.0), vec2(48.0, 48.0));
            ui.painter()
                .rect_filled(badge_rect, CornerRadius::same(13), color(p.accent_subtle));
            paint_icon(ui, look, badge_rect.shrink(11.0), module.icon());
            let x = rect.left() + 82.0;
            let wrap = rect.right() - 18.0 - x;
            text_at(
                ui,
                pos2(x, rect.top() + 20.0),
                module.name(),
                eng::panel_title(),
                color(p.text_primary),
                wrap,
            );
            text_at(
                ui,
                pos2(x, rect.top() + 46.0),
                module.about(),
                eng::body(),
                color(p.text_secondary),
                wrap,
            );
            text_at(
                ui,
                pos2(x, rect.bottom() - 30.0),
                module.formats(),
                eng::caption(),
                color(p.accent_text),
                wrap,
            );
            if resp.clicked() {
                picked = Some(i);
            }
        }
    });
    picked
}

/// The start actions of a module page.
fn actions(
    ui: &mut Ui,
    look: &Look,
    starts: &[(&'static str, &'static str, &'static str, HomeAction)],
) -> Option<usize> {
    let p = &look.palette;
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
        for (i, (icon, name, detail, _)) in starts.iter().enumerate() {
            let (rect, resp) = card(ui, look, ACTION_CARD, name);
            let badge_rect = Rect::from_min_size(rect.min + vec2(16.0, 16.0), vec2(40.0, 40.0));
            ui.painter()
                .rect_filled(badge_rect, CornerRadius::same(11), color(p.accent_subtle));
            paint_icon(ui, look, badge_rect.shrink(9.0), icon);
            let wrap = rect.width() - 32.0;
            text_at(
                ui,
                pos2(rect.left() + 16.0, rect.top() + 62.0),
                name,
                eng::label(),
                color(p.text_primary),
                wrap,
            );
            text_at(
                ui,
                pos2(rect.left() + 16.0, rect.top() + 80.0),
                detail,
                eng::caption(),
                color(p.text_secondary),
                wrap,
            );
            if resp.clicked() {
                picked = Some(i);
            }
        }
    });
    picked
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
    kinds: &[FileKind],
    only: Option<Module>,
) -> Option<HomeAction> {
    let p = &look.palette;
    let rows: Vec<(&PathBuf, Module)> = settings
        .recent
        .iter()
        .zip(kinds)
        .map(|(path, kind)| (path, module_of(*kind)))
        .filter(|(_, m)| only.is_none_or(|o| o == *m))
        .collect();
    if rows.is_empty() {
        ui.label(
            RichText::new(tr("Files you open or save appear here."))
                .font(eng::body())
                .color(color(p.text_secondary)),
        );
        return None;
    }
    let width = ui.available_width();
    let mut picked = None;
    for (path, module) in rows {
        let (rect, resp) = ui.allocate_exact_size(vec2(width, 52.0), Sense::click());
        let name = path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        if resp.hovered() {
            ui.painter().rect_filled(
                rect,
                CornerRadius::same(layout::ROW_RADIUS as u8 + 2),
                color(p.control_bg_hover),
            );
        }
        let badge_rect = Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(36.0, 36.0));
        ui.painter()
            .rect_filled(badge_rect, CornerRadius::same(10), color(p.accent_subtle));
        paint_icon(ui, look, badge_rect.shrink(8.0), module.icon());
        let x = rect.left() + 58.0;
        let wrap = rect.right() - 12.0 - x;
        text_at(
            ui,
            pos2(x, rect.top() + 9.0),
            &name,
            eng::label(),
            color(p.text_primary),
            wrap,
        );
        text_at(
            ui,
            pos2(x, rect.top() + 28.0),
            &parent_text(path),
            eng::caption(),
            color(p.text_secondary),
            wrap,
        );
        if resp.clicked() {
            picked = Some(HomeAction::Recent(path.clone()));
        }
    }
    picked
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
            assert!(icons::get(module.icon()).is_some(), "{}", module.icon());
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
