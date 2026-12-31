// SPDX-License-Identifier: MIT OR Apache-2.0
//! What every workspace has around it: the mode island and the toolbar island over the page, and
//! the status island under it. A workspace only says which tools it has; they lose their words
//! and then go to a menu as the window gets narrow.

use abaco_app::commands::Cmd;
use abaco_app::formula;
use abaco_app::i18n::tr;
use egui::{pos2, vec2, Align2, Color32, FontFamily, FontId, Rect, Response, Sense, Ui};
use egui::{Stroke, UiBuilder};

use nodalia_theme::engineering::{self as eng, layout, menu, mode, Look};
use nodalia_theme::for_egui::color;

use crate::widgets::paint_icon;

/// How tall the mode island and the toolbar are.
pub const TOP: f32 = 48.0;
const BUTTON: f32 = 34.0;
const ICON: f32 = 22.0;
const PAD: f32 = 7.0;
const SPACE: f32 = 2.0;
const RULE: f32 = 13.0;

/// A tool of the bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tool {
    pub cmd: Cmd,
    /// The word beside its icon while there is room; `None` for a tool that is only an icon.
    pub label: Option<&'static str>,
    pub on: bool,
    pub enabled: bool,
}

impl Tool {
    pub fn new(cmd: Cmd) -> Tool {
        Tool {
            cmd,
            label: None,
            on: false,
            enabled: true,
        }
    }

    pub fn named(cmd: Cmd, label: &'static str) -> Tool {
        Tool {
            label: Some(label),
            ..Tool::new(cmd)
        }
    }

    pub fn on(self, on: bool) -> Tool {
        Tool { on, ..self }
    }

    pub fn enabled(self, enabled: bool) -> Tool {
        Tool { enabled, ..self }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Tool(Tool),
    Rule,
    /// The Greek letters, in a grid of their own.
    Greek {
        enabled: bool,
    },
}

/// How the workspace is doing, at the right of the bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mood {
    Good,
    Busy,
    Bad,
    Quiet,
}

/// What a workspace puts in the bar.
pub struct Bar<'a> {
    pub items: &'a [Item],
    pub state: Option<(Mood, String)>,
    /// What people do most here: the filled button at the end.
    pub primary: Option<(Cmd, &'static str)>,
}

/// What was asked for.
#[derive(Default)]
pub struct Asked {
    pub cmds: Vec<Cmd>,
    /// A letter to write in the formula, by its name.
    pub letter: Option<&'static str>,
}

/// The workspaces, in the order of the mode island.
const MODES: [Cmd; 4] = [
    Cmd::ShowDocument,
    Cmd::ShowScript,
    Cmd::ShowBlocks,
    Cmd::ShowNotebook,
];

/// The mode island and, at its right, the toolbar.
pub fn top(ui: &mut Ui, look: &Look, rect: Rect, current: usize, bar: &Bar, asked: &mut Asked) {
    let modes = [
        mode::Entry {
            icon: "module-document",
            name: tr("Document"),
            line: tr("Calculations on a page"),
        },
        mode::Entry {
            icon: "module-script",
            name: tr("Script"),
            line: tr("Programs with matrices"),
        },
        mode::Entry {
            icon: "module-blocks",
            name: tr("Blocks"),
            line: tr("Systems that change over time"),
        },
        mode::Entry {
            icon: "module-notebook",
            name: tr("Notebook"),
            line: tr("Symbolic mathematics"),
        },
    ];
    let name = modes.get(current).map_or("", |m| m.name);
    let width = mode::row_width(ui, name).max(160.0).min(rect.width() * 0.4);
    let island = Rect::from_min_size(rect.min, vec2(width, rect.height()));
    let selector = mode::Selector {
        label: tr("Workspace"),
        modes: &modes,
        selected: current,
    };
    if let Some(cmd) = mode::island(ui, look, island, &selector).and_then(|i| MODES.get(i)) {
        asked.cmds.push(*cmd);
    }
    let rest = Rect::from_min_max(pos2(island.right() + layout::GAP, rect.top()), rect.max);
    if rest.width() > 80.0 {
        toolbar(ui, look, rest, bar, asked);
    }
}

fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(eng::SEMIBOLD.into()))
}

fn text_width(ui: &Ui, text: &str, font: FontId) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER)
        .size()
        .x
}

fn item_width(ui: &Ui, item: &Item, words: bool) -> f32 {
    match item {
        Item::Rule => RULE,
        Item::Tool(Tool {
            label: Some(label), ..
        }) if words => 7.0 + ICON + 6.0 + text_width(ui, label, eng::label()) + 11.0,
        _ => BUTTON,
    }
}

/// How the bar is drawn in the room it has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Plan {
    words: bool,
    state: bool,
    /// How many items stay in the bar; the others are in the menu.
    shown: usize,
}

/// Fits the bar in `room`: first the state goes, then the words, then the last tools.
fn plan(widths: [&[f32]; 2], state: f32, room: f32) -> Plan {
    let sum = |w: &[f32]| w.iter().map(|w| w + SPACE).sum::<f32>();
    let [icons, words] = widths;
    for (named, state_shown, needs) in [
        (true, true, sum(words) + state),
        (true, false, sum(words)),
        (false, true, sum(icons) + state),
        (false, false, sum(icons)),
    ] {
        if needs <= room {
            return Plan {
                words: named,
                state: state_shown,
                shown: icons.len(),
            };
        }
    }
    let mut left = room - BUTTON - SPACE;
    let mut shown = 0;
    for w in icons {
        left -= w + SPACE;
        if left < 0.0 {
            break;
        }
        shown += 1;
    }
    Plan {
        words: false,
        state: false,
        shown,
    }
}

fn toolbar(ui: &mut Ui, look: &Look, rect: Rect, bar: &Bar, asked: &mut Asked) {
    let p = &look.palette;
    ui.painter()
        .rect_filled(rect, layout::ISLAND_RADIUS, color(p.surface_panel));
    let mut right = rect.right() - PAD - 1.0;
    let mid = rect.center().y;
    if let Some((cmd, label)) = bar.primary {
        let icon = cmd.icon().filter(|_| cmd != Cmd::ExportReport);
        let extra = icon.map_or(0.0, |_| 22.0);
        let w = text_width(ui, label, semibold(12.5)) + 28.0 + extra;
        let r = Rect::from_min_max(pos2(right - w, mid - 16.0), pos2(right, mid + 16.0));
        if primary(ui, look, r, cmd, label, icon).clicked() {
            asked.cmds.push(cmd);
        }
        right = r.left() - 12.0;
    }
    let state = bar
        .state
        .as_ref()
        .map_or(0.0, |(_, s)| text_width(ui, s, eng::label()) + 14.0 + 16.0);
    let widths =
        |words| -> Vec<f32> { bar.items.iter().map(|i| item_width(ui, i, words)).collect() };
    let (icons, words) = (widths(false), widths(true));
    let mut x = rect.left() + PAD;
    let plan = plan([&icons, &words], state, right - x);
    if let Some((mood, text)) = bar.state.as_ref().filter(|_| plan.state) {
        let galley =
            ui.painter()
                .layout_no_wrap(text.clone(), eng::label(), color(p.text_secondary));
        let at = pos2(right - galley.size().x, mid - galley.size().y / 2.0);
        let dot = match mood {
            Mood::Good => p.status_success_fg,
            Mood::Busy => p.accent_default,
            Mood::Bad => p.status_danger_fg,
            Mood::Quiet => p.text_tertiary,
        };
        ui.painter()
            .circle_filled(pos2(at.x - 10.0, mid), 3.5, color(dot));
        ui.painter().galley(at, galley, color(p.text_secondary));
    }
    for (item, (icon_w, word_w)) in bar
        .items
        .iter()
        .zip(icons.iter().zip(&words))
        .take(plan.shown)
    {
        let w = if plan.words { *word_w } else { *icon_w };
        let r = Rect::from_min_size(pos2(x, mid - BUTTON / 2.0), vec2(w, BUTTON));
        match item {
            Item::Rule => {
                let line = Stroke::new(1.0, color(p.border_subtle));
                let across = (mid - 11.0)..=(mid + 11.0);
                ui.painter().vline(r.center().x, across, line);
            }
            Item::Tool(tool) => {
                if button(ui, look, r, tool, plan.words).clicked() && tool.enabled {
                    asked.cmds.push(tool.cmd);
                }
            }
            Item::Greek { enabled } => greek(ui, look, r, *enabled, asked),
        }
        x += w + SPACE;
    }
    let rest = bar.items.get(plan.shown..).unwrap_or(&[]);
    if !rest.is_empty() {
        let r = Rect::from_min_size(pos2(x, mid - BUTTON / 2.0), vec2(BUTTON, BUTTON));
        more(ui, look, r, rest, asked);
    }
}

fn hint(cmd: Cmd) -> String {
    match cmd.shortcut_label(cfg!(target_os = "macos")) {
        Some(s) => format!("{}  {s}", cmd.translated()),
        None => cmd.translated().to_owned(),
    }
}

/// The fill of a tool, its focus ring and its icon's ink.
fn surface(ui: &Ui, look: &Look, rect: Rect, resp: &Response, on: bool, enabled: bool) -> Color32 {
    let p = &look.palette;
    let fill = if on {
        Some(p.accent_subtle)
    } else if enabled && resp.is_pointer_button_down_on() {
        Some(p.control_bg_pressed)
    } else if enabled && resp.hovered() {
        Some(p.control_bg_hover)
    } else {
        None
    };
    if let Some(fill) = fill {
        ui.painter().rect_filled(rect, 8.0, color(fill));
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect,
            8.0,
            Stroke::new(2.0, color(p.border_focus)),
            egui::StrokeKind::Inside,
        );
    }
    color(if !enabled {
        p.text_disabled
    } else if on {
        p.accent_text
    } else {
        p.text_primary
    })
}

/// Paints the icon called `name`, whether it is one of the system's or a tool only Ábaco has.
pub fn glyph(ui: &Ui, look: &Look, rect: Rect, name: &str, ink: Color32, enabled: bool) {
    let accent = if enabled {
        color(look.palette.accent_default)
    } else {
        ink
    };
    let mut painter = ui.painter().clone();
    if !enabled && name.starts_with("math-") {
        painter.multiply_opacity(0.45);
    }
    paint_icon(&painter, look, rect, name, ink, accent);
}

fn button(ui: &mut Ui, look: &Look, rect: Rect, tool: &Tool, words: bool) -> Response {
    let sense = if tool.enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let resp = ui.interact(rect, ui.scope_id().with(("tool", tool.cmd.id())), sense);
    resp.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::Button,
            tool.enabled,
            tool.on,
            tool.cmd.translated(),
        )
    });
    let ink = surface(ui, look, rect, &resp, tool.on, tool.enabled);
    let label = tool.label.filter(|_| words);
    let center = if label.is_some() {
        pos2(rect.left() + 7.0 + ICON / 2.0, rect.center().y)
    } else {
        rect.center()
    };
    let place = Rect::from_center_size(center, vec2(ICON, ICON));
    glyph(
        ui,
        look,
        place,
        tool.cmd.icon().unwrap_or("menu"),
        ink,
        tool.enabled,
    );
    if let Some(label) = label {
        ui.painter().text(
            pos2(place.right() + 6.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            eng::label(),
            ink,
        );
    }
    resp.on_hover_text(hint(tool.cmd))
}

fn primary(
    ui: &mut Ui,
    look: &Look,
    rect: Rect,
    cmd: Cmd,
    label: &str,
    icon: Option<&str>,
) -> Response {
    let p = &look.palette;
    let resp = ui.interact(rect, ui.scope_id().with("primary-tool"), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, cmd.translated()));
    let fill = if resp.is_pointer_button_down_on() {
        p.accent_pressed
    } else if resp.hovered() {
        p.accent_hover
    } else {
        p.accent_default
    };
    ui.painter().rect_filled(rect, 9.0, color(fill));
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(2.0),
            11.0,
            Stroke::new(2.0, color(p.border_focus)),
            egui::StrokeKind::Inside,
        );
    }
    let ink = color(p.text_on_accent);
    let mut x = rect.left() + 14.0;
    if let Some(name) = icon {
        let place = Rect::from_center_size(pos2(x + 8.0, rect.center().y), vec2(17.0, 17.0));
        paint_icon(ui.painter(), look, place, name, ink, ink);
        x += 22.0;
    }
    ui.painter().text(
        pos2(x, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        semibold(12.5),
        ink,
    );
    resp.on_hover_text(hint(cmd))
}

/// The Greek letters, each written in the formula by its name.
fn greek(ui: &mut Ui, look: &Look, rect: Rect, enabled: bool, asked: &mut Asked) {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let resp = ui.interact(rect, ui.scope_id().with("greek-tool"), sense);
    let name = tr("Greek letters");
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp));
    let ink = surface(ui, look, rect, &resp, open, enabled);
    let place = Rect::from_center_size(rect.center(), vec2(ICON, ICON));
    glyph(ui, look, place, "math-greek", ink, enabled);
    let resp = resp.on_hover_text(name);
    if !enabled {
        return;
    }
    menu::popup(egui::Popup::menu(&resp), look).show(|ui| {
        const SIDE: f32 = 32.0;
        const ROW: usize = 8;
        ui.set_width(SIDE * ROW as f32);
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        for row in formula::greek().chunks(ROW) {
            ui.horizontal(|ui| {
                for (name, letter) in row {
                    let (r, resp) = ui.allocate_exact_size(vec2(SIDE, SIDE), Sense::click());
                    resp.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::MenuItem, true, *name)
                    });
                    let ink = surface(ui, look, r, &resp, false, true);
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        letter,
                        FontId::proportional(16.0),
                        ink,
                    );
                    if resp.on_hover_text(*name).clicked() {
                        asked.letter = Some(name);
                        ui.close();
                    }
                }
            });
        }
    });
}

/// The tools that did not fit.
fn more(ui: &mut Ui, look: &Look, rect: Rect, items: &[Item], asked: &mut Asked) {
    let resp = ui.interact(rect, ui.scope_id().with("more-tools"), Sense::click());
    let name = tr("More tools");
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let ink = surface(ui, look, rect, &resp, false, true);
    let place = Rect::from_center_size(rect.center(), vec2(ICON - 2.0, ICON - 2.0));
    glyph(ui, look, place, "more-horizontal", ink, true);
    menu::popup(egui::Popup::menu(&resp.on_hover_text(name)), look).show(|ui| {
        ui.set_width(250.0);
        for (i, item) in items.iter().enumerate() {
            match item {
                Item::Rule if i > 0 => {
                    menu::separator(ui, look);
                }
                Item::Tool(tool) => {
                    let shortcut = tool.cmd.shortcut_label(cfg!(target_os = "macos"));
                    let mut row = menu::Item::new(tool.cmd.translated())
                        .gutter()
                        .enabled(tool.enabled);
                    if let Some(icon) = tool.cmd.icon() {
                        row = row.icon(icon);
                    }
                    if let Some(s) = &shortcut {
                        row = row.shortcut(s);
                    }
                    if menu::item(ui, look, &row).clicked() && tool.enabled {
                        asked.cmds.push(tool.cmd);
                        ui.close();
                    }
                }
                _ => {}
            }
        }
    });
}

/// The status island: what `add` draws, in one row.
pub fn status(ui: &mut Ui, look: &Look, rect: Rect, add: impl FnOnce(&mut Ui)) {
    ui.painter().rect_filled(
        rect,
        layout::ISLAND_RADIUS,
        color(look.palette.surface_panel),
    );
    let inner = rect.shrink2(vec2(6.0, 0.0));
    ui.scope_builder(UiBuilder::new().max_rect(inner).id_salt("status"), |ui| {
        ui.shrink_clip_rect(rect);
        add(ui);
    });
}

/// How big the page is, with a button at each side.
pub fn zoom(ui: &mut Ui, look: &Look, percent: u16, cmds: &mut Vec<Cmd>) {
    let p = &look.palette;
    // The status bar's right side is laid out from the right.
    for (cmd, sign) in [
        (Cmd::ZoomIn, "+"),
        (Cmd::ZoomReset, ""),
        (Cmd::ZoomOut, "−"),
    ] {
        let text = if sign.is_empty() {
            format!("{percent} %")
        } else {
            sign.to_owned()
        };
        let w = if sign.is_empty() { 52.0 } else { 22.0 };
        let (r, resp) = ui.allocate_exact_size(vec2(w, 22.0), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, cmd.translated()));
        let _ = surface(ui, look, r, &resp, false, true);
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            text,
            if sign.is_empty() {
                eng::value_font()
            } else {
                FontId::proportional(15.0)
            },
            color(p.text_secondary),
        );
        if resp.on_hover_text(hint(cmd)).clicked() {
            cmds.push(cmd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_loses_its_state_then_its_words_then_its_last_tools() {
        let icons = [34.0; 10];
        let words = [90.0; 10];
        let fit = |room| plan([&icons, &words], 80.0, room);
        let all = |words, state| Plan {
            words,
            state,
            shown: 10,
        };
        assert_eq!(fit(1100.0), all(true, true));
        assert_eq!(fit(930.0), all(true, false));
        assert_eq!(fit(500.0), all(false, true));
        assert_eq!(fit(365.0), all(false, false));
        let tight = fit(200.0);
        assert_eq!(tight.shown, 4, "{tight:?}");
        assert_eq!(fit(10.0).shown, 0);
    }
}
