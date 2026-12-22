// SPDX-License-Identifier: MIT OR Apache-2.0
//! Everything that opens over the document: command search, Preferences, Keyboard shortcuts,
//! About and the question about unsaved changes. Each is a modal, closed with Escape, its close
//! button or a click outside it.

use abaco_app::commands::{Category, Cmd};
use abaco_app::i18n::{self, tr, trf, Lang};
use abaco_app::settings::Appearance;
use egui::{vec2, Align, Align2, Id, Key, Layout, RichText, Sense, Ui};
use nodalia_theme::about::{self, Info, Link};
use nodalia_theme::engineering::{self as eng, Look};
use nodalia_theme::for_egui::color;

use crate::app::{App, Overlay, Pending};
use crate::widgets::{creator, primary_button, secondary_button};

type Shown = (Overlay, bool);

fn modal(
    ctx: &egui::Context,
    look: &Look,
    id: &'static str,
    width: f32,
    top: Option<f32>,
    add: impl FnOnce(&mut Ui),
) -> bool {
    let frame = eng::island(look).inner_margin(16);
    let mut modal = egui::Modal::new(Id::unique(id)).frame(frame);
    if let Some(offset) = top {
        modal = modal.area(
            egui::Area::new(Id::unique(id))
                .kind(egui::UiKind::Modal)
                .anchor(Align2::CENTER_TOP, vec2(0.0, offset))
                .order(egui::Order::Foreground),
        );
    }
    let response = modal.show(ctx, |ui| {
        ui.set_width(width.min(ctx.content_rect().width() - 40.0));
        add(ui);
    });
    response.should_close()
}

/// Where a tall dialog starts: an area centred on the screen is only offered half of it, so a long
/// list would scroll inside a dialog that has room to grow.
fn tall_top(ctx: &egui::Context) -> f32 {
    (ctx.content_rect().height() * 0.1).max(24.0)
}

pub fn show(ctx: &egui::Context, app: &mut App, look: &Look) {
    let overlay = std::mem::replace(&mut app.overlay, Overlay::None);
    let (next, close) = match overlay {
        Overlay::None => return,
        Overlay::Search(query) => search(ctx, app, look, query),
        Overlay::Preferences => preferences(ctx, app, look),
        Overlay::Shortcuts(filter) => shortcuts(ctx, look, filter),
        Overlay::About => about_window(ctx, app, look),
        Overlay::Confirm(pending) => confirm(ctx, app, look, pending),
    };
    // A command run from inside an overlay may have opened another one: keep that.
    if matches!(app.overlay, Overlay::None) && !close {
        app.overlay = next;
    }
}

fn heading(ui: &mut Ui, look: &Look, title: &str, id: &'static str) -> bool {
    about::heading(ui, &creator(look), title, Id::unique((id, "close"))).closed
}

fn section(ui: &mut Ui, look: &Look, title: &str) {
    ui.add_space(14.0);
    ui.label(
        RichText::new(title)
            .font(eng::panel_title())
            .color(color(look.palette.text_secondary)),
    );
    ui.add_space(4.0);
}

// --- Command search -----------------------------------------------------------------------------

fn search(ctx: &egui::Context, app: &mut App, look: &Look, mut query: String) -> Shown {
    let mac = cfg!(target_os = "macos");
    let p = look.palette;
    let sel_id = Id::unique("abaco-search-selection");
    let mut sel: usize = ctx.data(|d| d.get_temp(sel_id)).unwrap_or(0);
    let needle = query.to_lowercase();
    let matches: Vec<Cmd> = Cmd::ALL
        .iter()
        .copied()
        .filter(|c| needle.is_empty() || c.translated().to_lowercase().contains(&needle))
        .collect();
    sel = sel.min(matches.len().saturating_sub(1));
    let (down, up, enter) = ctx.input(|i| {
        (
            i.key_pressed(Key::ArrowDown),
            i.key_pressed(Key::ArrowUp),
            i.key_pressed(Key::Enter),
        )
    });
    if down && sel + 1 < matches.len() {
        sel += 1;
    }
    if up {
        sel = sel.saturating_sub(1);
    }
    let mut chosen = if enter {
        matches.get(sel).copied()
    } else {
        None
    };
    let dismissed = modal(ctx, look, "abaco-search", 560.0, Some(96.0), |ui| {
        crate::widgets::field(look).show(ui, |ui| {
            let response = ui.add(
                egui::TextEdit::singleline(&mut query)
                    .frame(egui::Frame::NONE)
                    .font(eng::body())
                    .hint_text(tr("Type a command"))
                    .align(Align2::LEFT_CENTER)
                    .desired_width(f32::INFINITY),
            );
            if !response.has_focus() && !response.lost_focus() {
                response.request_focus();
            }
        });
        ui.add_space(8.0);
        if matches.is_empty() {
            ui.label(
                RichText::new(tr("No command matches."))
                    .font(eng::body())
                    .color(color(p.text_secondary)),
            );
        }
        egui::ScrollArea::vertical()
            .max_height(360.0)
            .id_salt("search-scroll")
            .show(ui, |ui| {
                for (i, cmd) in matches.iter().enumerate() {
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
                    if i == sel || response.hovered() {
                        ui.painter().rect_filled(rect, 7.0, color(p.accent_subtle));
                    }
                    let ink = if i == sel {
                        color(p.accent_text)
                    } else {
                        color(p.text_primary)
                    };
                    ui.painter().text(
                        rect.left_center() + vec2(10.0, 0.0),
                        Align2::LEFT_CENTER,
                        cmd.translated(),
                        eng::body(),
                        ink,
                    );
                    if let Some(s) = cmd.shortcut_label(mac) {
                        ui.painter().text(
                            rect.right_center() - vec2(10.0, 0.0),
                            Align2::RIGHT_CENTER,
                            s,
                            eng::value_font(),
                            color(p.text_secondary),
                        );
                    }
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, cmd.translated())
                    });
                    if response.clicked() {
                        chosen = Some(*cmd);
                    }
                }
            });
    });
    ctx.data_mut(|d| d.insert_temp(sel_id, sel));
    if let Some(cmd) = chosen {
        app.run(cmd);
        return (Overlay::None, true);
    }
    if dismissed {
        (Overlay::None, true)
    } else {
        (Overlay::Search(query), false)
    }
}

// --- Preferences --------------------------------------------------------------------------------

fn preferences(ctx: &egui::Context, app: &mut App, look: &Look) -> Shown {
    use nodalia_theme::engineering::preferences as prefs;
    let mut changed = false;
    let mut closed = false;
    let width = (ctx.content_rect().width() - 80.0).clamp(560.0, 860.0);
    let height = (ctx.content_rect().height() - 2.0 * tall_top(ctx) - 90.0).clamp(280.0, 520.0);
    let dismissed = modal(
        ctx,
        look,
        "abaco-preferences",
        width,
        Some(tall_top(ctx)),
        |ui| {
            closed = heading(ui, look, tr("Preferences"), "prefs");
            ui.add_space(6.0);
            let pages = [
                prefs::Page::new("appearance", tr("Appearance"), tr("Interface")),
                prefs::Page::new("startup", tr("Startup"), tr("Interface")),
                prefs::Page::new("language", tr("Language"), tr("Interface")),
                prefs::Page::new("numbers", tr("Numbers"), tr("Documents")),
                prefs::Page::new("panels", tr("Panels"), tr("Documents")),
                prefs::Page::new("files", tr("Files"), tr("Documents")),
            ];
            let id = Id::NULL.with("abaco-preferences-state");
            let mut state: prefs::State = ui.data(|d| d.get_temp(id)).unwrap_or_default();
            let labels = prefs::Labels {
                search: tr("Search settings"),
                no_match: tr("No setting matches"),
            };
            let s = &mut app.settings;
            let thumbs = &mut app.thumbs;
            ui.allocate_ui(vec2(width - 40.0, height), |ui| {
                prefs::show(ui, look, &pages, &mut state, &labels, |ui, cx, page| {
                    match page {
                        "appearance" => {
                            cx.section(ui, tr("Theme"), |ui| {
                                cx.row(
                                    ui,
                                    tr("Appearance"),
                                    tr("Light, dark or the desktop's own"),
                                    |ui| {
                                        for (a, label) in [
                                            (Appearance::Dark, tr("Dark")),
                                            (Appearance::Light, tr("Light")),
                                            (Appearance::System, tr("System")),
                                        ] {
                                            if ui.selectable_label(s.appearance == a, label).clicked()
                                            {
                                                s.appearance = a;
                                                changed = true;
                                            }
                                        }
                                    },
                                );
                                cx.row(
                                    ui,
                                    tr("Interface size"),
                                    tr("Scales text and controls of the whole window"),
                                    |ui| {
                                        for percent in [150_u16, 125, 110, 100, 90, 80] {
                                            if ui
                                                .selectable_label(
                                                    s.ui_scale == percent,
                                                    format!("{percent}%"),
                                                )
                                                .clicked()
                                            {
                                                s.ui_scale = percent;
                                                changed = true;
                                            }
                                        }
                                    },
                                );
                                changed |= cx
                                    .row(
                                        ui,
                                        tr("High contrast"),
                                        tr("Stronger borders and text for low vision"),
                                        |ui| ui.checkbox(&mut s.high_contrast, "").changed(),
                                    )
                                    .unwrap_or(false);
                                changed |= cx
                                    .row(
                                        ui,
                                        tr("Reduce motion"),
                                        tr("Turns off animations and the scroll bounce"),
                                        |ui| ui.checkbox(&mut s.reduced_motion, "").changed(),
                                    )
                                    .unwrap_or(false);
                                if crate::chrome::NDL_CONTROLS_POSSIBLE {
                                    changed |= cx
                                        .row(
                                            ui,
                                            tr("Use the desktop's own window buttons"),
                                            tr("The window buttons of your desktop instead of Nodalia's"),
                                            |ui| {
                                                ui.checkbox(&mut s.native_window_controls, "")
                                                    .changed()
                                            },
                                        )
                                        .unwrap_or(false);
                                }
                            });
                        }
                        "startup" => cx.section(ui, tr("Startup"), |ui| {
                            changed |= cx
                                .row(
                                    ui,
                                    tr("Open on Home"),
                                    tr("Off, Ábaco goes straight to your last document"),
                                    |ui| ui.checkbox(&mut s.start_on_home, "").changed(),
                                )
                                .unwrap_or(false);
                            changed |= cx
                                .row(
                                    ui,
                                    tr("Show the loading banner"),
                                    tr("Ábaco's banner while the window gets ready"),
                                    |ui| ui.checkbox(&mut s.loading_banner, "").changed(),
                                )
                                .unwrap_or(false);
                        }),
                        "language" => cx.section(ui, tr("Language"), |ui| {
                            cx.row(ui, tr("Language"), tr("The language of the interface"), |ui| {
                                for (code, label) in
                                    [("en", "English"), ("es", "Español"), ("auto", tr("System"))]
                                {
                                    if ui.selectable_label(s.language == code, label).clicked() {
                                        s.language = code.to_owned();
                                        i18n::set(Lang::from_setting(code));
                                        changed = true;
                                    }
                                }
                            });
                        }),
                        "numbers" => cx.section(ui, tr("Numbers"), |ui| {
                            changed |= cx
                                .row(
                                    ui,
                                    tr("Significant digits in a new document"),
                                    tr("A document keeps the number of digits it was saved with."),
                                    |ui| {
                                        ui.add(
                                            egui::DragValue::new(&mut s.significant_digits)
                                                .range(1..=17)
                                                .speed(0.1),
                                        )
                                        .changed()
                                    },
                                )
                                .unwrap_or(false);
                        }),
                        "files" => cx.section(ui, tr("Recent files"), |ui| {
                            changed |= cx
                                .row(
                                    ui,
                                    tr("Recent files kept"),
                                    tr("How many documents Home and File > Open recent list"),
                                    |ui| {
                                        let mut n = s.recent_limit;
                                        let hit = ui
                                            .add(egui::DragValue::new(&mut n).range(
                                                abaco_app::settings::MIN_RECENT_LIMIT
                                                    ..=abaco_app::settings::MAX_RECENT_LIMIT,
                                            ))
                                            .changed();
                                        if hit {
                                            s.recent_limit = n;
                                            s.recent.truncate(n);
                                        }
                                        hit
                                    },
                                )
                                .unwrap_or(false);
                            changed |= cx
                                .row(
                                    ui,
                                    tr("Forget the recent files"),
                                    tr("Empties the list; the files stay where they are"),
                                    |ui| {
                                        let hit = ui.button(tr("Clear")).clicked();
                                        if hit {
                                            s.recent.clear();
                                        }
                                        hit
                                    },
                                )
                                .unwrap_or(false);
                            changed |= cx
                                .row(
                                    ui,
                                    tr("Pictures of the recent files"),
                                    tr("Home shows the start of each file; made in the background and kept on disk"),
                                    |ui| ui.checkbox(&mut s.recent_thumbnails, "").changed(),
                                )
                                .unwrap_or(false);
                            let on_disk = trf("{} on disk; they are made again when needed", &[
                                &nodalia_theme::thumbs::size_text(thumbs.cache_bytes()),
                            ]);
                            cx.row(ui, tr("Delete the saved pictures"), &on_disk, |ui| {
                                if ui.button(tr("Delete")).clicked() {
                                    thumbs.clear();
                                }
                            });
                        }),
                        _ => cx.section(ui, tr("Panels"), |ui| {
                            for (label, hint, flag) in [
                                (
                                    tr("Outline"),
                                    tr("The outline of the document on the left"),
                                    &mut s.show_navigator,
                                ),
                                (
                                    tr("Side panel"),
                                    tr("Units and constants, or the document's own panel"),
                                    &mut s.show_side_panel,
                                ),
                                (
                                    tr("Variables panel"),
                                    tr("The variables of the script workspace"),
                                    &mut s.show_workspace_panel,
                                ),
                                (
                                    tr("Figures panel"),
                                    tr("The figures of the script workspace"),
                                    &mut s.show_figures_panel,
                                ),
                            ] {
                                changed |= cx
                                    .row(ui, label, hint, |ui| ui.checkbox(flag, "").changed())
                                    .unwrap_or(false);
                            }
                        }),
                    }
                });
            });
            ui.data_mut(|d| d.insert_temp(id, state));
        },
    );
    if changed {
        app.save_settings();
    }
    if closed || dismissed {
        (Overlay::None, true)
    } else {
        (Overlay::Preferences, false)
    }
}

// --- Keyboard shortcuts -------------------------------------------------------------------------

fn shortcuts(ctx: &egui::Context, look: &Look, mut filter: String) -> Shown {
    let mac = cfg!(target_os = "macos");
    let p = look.palette;
    let mut closed = false;
    let dismissed = modal(
        ctx,
        look,
        "abaco-shortcuts",
        560.0,
        Some(tall_top(ctx)),
        |ui| {
            ui.set_max_height(
                (ui.ctx().content_rect().height() - 2.0 * tall_top(ui.ctx()) - 40.0).max(240.0),
            );
            closed = heading(ui, look, tr("Keyboard shortcuts"), "keys");
            ui.add_space(8.0);
            crate::widgets::field(look).show(ui, |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut filter)
                        .frame(egui::Frame::NONE)
                        .font(eng::body())
                        .hint_text(tr("Filter commands…"))
                        .align(Align2::LEFT_CENTER)
                        .desired_width(f32::INFINITY),
                );
            });
            ui.add_space(8.0);
            let needle = filter.to_lowercase();
            egui::ScrollArea::vertical()
                .id_salt("keys-scroll")
                .max_height((ui.ctx().content_rect().height() - 220.0).max(200.0))
                .show(ui, |ui| {
                    for category in Category::ALL {
                        let rows: Vec<Cmd> = Cmd::ALL
                            .iter()
                            .copied()
                            .filter(|c| c.category() == category)
                            .filter(|c| {
                                needle.is_empty() || c.translated().to_lowercase().contains(&needle)
                            })
                            .collect();
                        if rows.is_empty() {
                            continue;
                        }
                        section(ui, look, tr(category.label()));
                        for cmd in rows {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(cmd.translated())
                                        .font(eng::body())
                                        .color(color(p.text_primary)),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if let Some(s) = cmd.shortcut_label(mac) {
                                        ui.label(
                                            RichText::new(s)
                                                .font(eng::value_font())
                                                .color(color(p.text_secondary)),
                                        );
                                    }
                                });
                            });
                        }
                    }
                });
        },
    );
    if closed || dismissed {
        (Overlay::None, true)
    } else {
        (Overlay::Shortcuts(filter), false)
    }
}

// --- About --------------------------------------------------------------------------------------

fn about_window(ctx: &egui::Context, app: &mut App, look: &Look) -> Shown {
    let version = trf("Version {}", &[env!("CARGO_PKG_VERSION")]);
    let links = [
        Link {
            label: tr("Website"),
            url: "https://getnodalia.com/abaco",
        },
        Link {
            label: tr("Source code"),
            url: "https://github.com/getnodalia/abaco",
        },
        Link {
            label: tr("Report a problem"),
            url: "https://github.com/getnodalia/abaco/issues",
        },
    ];
    let footer = format!(
        "MIT OR Apache-2.0 · © Nodalia · {}",
        tr("Icon: original work.")
    );
    let info = Info {
        name: abaco_app::NAME,
        version: &version,
        tagline: tr(
            "Maths documents with units, matrices and functions that recompute as you write.",
        ),
        suite: tr("Part of Nodalia · Engineering"),
        links: &links,
        footer: &footer,
    };
    let texture = app.icon(ctx);
    let mut closed = false;
    let dismissed = modal(
        ctx,
        look,
        "abaco-about",
        about::measures::WIDTH,
        None,
        |ui| {
            closed = heading(ui, look, tr("About Ábaco"), "about");
            let page = about::page(ui, &creator(look), &info, |ui, rect| {
                ui.painter().image(
                    texture,
                    rect,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    egui::Color32::WHITE,
                );
            });
            if let Some(link) = page.picked.and_then(|i| links.get(i)) {
                ui.ctx().open_url(egui::OpenUrl::new_tab(link.url));
            }
        },
    );
    if closed || dismissed {
        (Overlay::None, true)
    } else {
        (Overlay::About, false)
    }
}

// --- Unsaved changes ----------------------------------------------------------------------------

fn confirm(ctx: &egui::Context, app: &mut App, look: &Look, pending: Pending) -> Shown {
    let name = app.unsaved_name(&pending);
    let mut answer: Option<u8> = None;
    let dismissed = modal(ctx, look, "abaco-confirm", 440.0, None, |ui| {
        if heading(ui, look, tr("Save your changes?"), "confirm") {
            answer = Some(2);
        }
        ui.add_space(8.0);
        ui.label(
            RichText::new(trf("{} has changes that are not saved.", &[&name]))
                .font(eng::body())
                .color(color(look.palette.text_primary)),
        );
        ui.add_space(16.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if primary_button(ui, look, tr("Save")).clicked() {
                answer = Some(0);
            }
            if secondary_button(ui, look, tr("Don't save")).clicked() {
                answer = Some(1);
            }
            if secondary_button(ui, look, tr("Cancel")).clicked() {
                answer = Some(2);
            }
        });
    });
    match answer {
        Some(0) => {
            app.save_then(pending);
            (Overlay::None, true)
        }
        Some(1) => {
            app.proceed(pending);
            (Overlay::None, true)
        }
        Some(_) => (Overlay::None, true),
        None if dismissed => (Overlay::None, true),
        None => (Overlay::Confirm(pending), false),
    }
}
