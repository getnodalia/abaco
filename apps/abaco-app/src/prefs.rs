// SPDX-License-Identifier: MIT OR Apache-2.0
//! The pages of Preferences. What changes how something looks is picked from drawings of it, and
//! the document, the code and the figures show the result as it is changed: the previews are drawn
//! by the same code as the real thing.

use abaco_app::highlight::Token;
use abaco_app::i18n::{self, tr, trf, Lang};
use abaco_app::settings::{
    Appearance, CanvasGrid, CellSpacing, Corner, Drawing, HeightColours, LineColours, ResultPlace,
    Settings, Weight, WireShape, MAX_RECENT_LIMIT, MAX_TEXT, MIN_RECENT_LIMIT, MIN_TEXT,
};
use abaco_script::plot::{Axes, Kind, Series, Surface};
use egui::{pos2, vec2, Align2, DragValue, FontId, Id, Painter, Rect, Ui};
use nodalia_splash::preference::STAYS;
use nodalia_theme::engineering::preferences::pictures::{self as pics, Sheet as Paint, Side};
use nodalia_theme::engineering::preferences::{self as prefs, Card, Cx, Page};
use nodalia_theme::engineering::{self as eng, Look};
use nodalia_theme::for_egui::color;
use nodalia_theme::thumbs::{size_text, Thumbs};
use nodalia_theme::{Accent, Mode};

use crate::{cells, figure, style};

const ACCENT: Accent = Accent::Abaco;
const SCALES: [u16; 6] = [80, 90, 100, 110, 125, 150];

fn state_id() -> Id {
    Id::unique("abaco-preferences-state")
}

/// Open Preferences on `page` the next time they are drawn.
pub fn go_to(ctx: &egui::Context, page: &str) {
    let state = prefs::State {
        page: page.to_owned(),
        ..prefs::State::default()
    };
    ctx.data_mut(|d| d.insert_temp(state_id(), state));
}

/// What came of drawing Preferences.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    pub changed: bool,
    pub closed: bool,
}

/// The whole window: one size for every page, smaller only when the app's own window is.
fn size(room: egui::Vec2) -> egui::Vec2 {
    vec2(
        (room.x - 60.0).clamp(520.0, 1020.0),
        (room.y - 60.0).clamp(280.0, 720.0),
    )
}

/// Whether the page has choices to put back as they came.
fn resets(page: &str) -> bool {
    !matches!(page, "language" | "assistant" | "updates" | "")
}

/// Puts the choices of a page back as they came. What they are about, such as the recent files,
/// stays.
fn reset(page: &str, s: &mut Settings) {
    let new = Settings::default();
    let (d, as_new) = (&mut s.drawing, new.drawing);
    match page {
        "appearance" => {
            s.appearance = new.appearance;
            s.high_contrast = new.high_contrast;
            s.ui_scale = new.ui_scale;
            s.reduced_motion = new.reduced_motion;
            s.native_window_controls = new.native_window_controls;
        }
        "startup" => {
            s.start_on_home = new.start_on_home;
            s.loading_banner = new.loading_banner;
            s.banner_stay = new.banner_stay;
        }
        "panels" => {
            s.show_navigator = new.show_navigator;
            s.show_side_panel = new.show_side_panel;
            s.show_workspace_panel = new.show_workspace_panel;
            s.show_figures_panel = new.show_figures_panel;
        }
        "document" => {
            d.formula_size = as_new.formula_size;
            d.result_place = as_new.result_place;
            d.cell_spacing = as_new.cell_spacing;
            s.significant_digits = new.significant_digits;
        }
        "code" => {
            d.code_size = as_new.code_size;
            d.line_numbers = as_new.line_numbers;
            d.coloured_code = as_new.coloured_code;
        }
        "figures" => {
            d.line_colours = as_new.line_colours;
            d.height_colours = as_new.height_colours;
            d.trace_weight = as_new.trace_weight;
            d.marker_size = as_new.marker_size;
            d.always_grid = as_new.always_grid;
            d.legend = as_new.legend;
        }
        "blocks" => {
            d.wires = as_new.wires;
            d.canvas_grid = as_new.canvas_grid;
        }
        "files" => {
            s.recent_limit = new.recent_limit;
            s.recent.truncate(s.recent_limit);
            s.recent_thumbnails = new.recent_thumbnails;
        }
        _ => {}
    }
}

/// Draw the Preferences window's inside; the overlay opens it with the suite's frame.
pub fn show(
    ui: &mut Ui,
    look: &Look,
    s: &mut Settings,
    thumbs: &mut Thumbs,
    assistant: &mut Option<nodalia_assistant::Assistant>,
) -> Answer {
    let interface = tr("Interface");
    let work = tr("Workspaces");
    let program = tr("Program");
    let page = |id, icon, label, group, about| Page::new(id, label, group).icon(icon).about(about);
    let pages = [
        page(
            "appearance",
            "appearance",
            tr("Appearance"),
            interface,
            tr("The colours, the size and the movement of the whole window."),
        ),
        page(
            "startup",
            "home",
            tr("Startup"),
            interface,
            tr("What Ábaco does while it opens."),
        ),
        page(
            "panels",
            "panel-right",
            tr("Panels"),
            interface,
            tr("What is beside your work in each workspace."),
        ),
        page(
            "language",
            "globe",
            tr("Language"),
            interface,
            tr("The language of menus, messages and errors."),
        ),
        page(
            "document",
            "module-document",
            tr("Document"),
            work,
            tr("How formulas and their results are shown. The sample follows the settings."),
        ),
        page(
            "code",
            "module-script",
            tr("Code"),
            work,
            tr("Scripts, the command window and the code of notebooks."),
        ),
        page(
            "figures",
            "math-plot",
            tr("Figures"),
            work,
            tr("How plots are drawn when a script does not say otherwise."),
        ),
        page(
            "blocks",
            "module-blocks",
            tr("Block diagrams"),
            work,
            tr("The canvas where blocks are placed and joined."),
        ),
        page(
            "assistant",
            "sparkle",
            tr("AI assistant"),
            program,
            tr("The assistant that calculates, programs and simulates with you."),
        ),
        page(
            "files",
            "folder",
            tr("Files"),
            program,
            tr("The files Ábaco remembers."),
        ),
        page(
            "updates",
            "refresh",
            tr("Updates"),
            program,
            tr("New versions of Ábaco."),
        ),
    ];
    let id = state_id();
    let mut state: prefs::State = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let labels = prefs::Labels {
        search: tr("Search settings"),
        no_match: tr("No setting matches"),
    };
    if state.page.is_empty() {
        state.page = "appearance".to_owned();
    }
    let open = state.page.clone();
    let restore = match state.query.is_empty() && resets(&open) {
        true => tr("Restore this page"),
        false => "",
    };
    let words = prefs::Window {
        title: tr("Preferences"),
        note: tr("Changes apply at once and are kept for next time."),
        reset: restore,
        close_id: Id::unique(("prefs", "close")),
        size: size(ui.ctx().content_rect().size()),
    };
    let mut changed = false;
    let draw = |ui: &mut Ui, cx: &Cx, page: &str| {
        changed |= match page {
            "appearance" => appearance(ui, cx, s),
            "startup" => startup(ui, cx, s),
            "panels" => panels(ui, cx, s),
            "language" => language(ui, cx, s),
            "document" => document(ui, cx, s),
            "code" => code(ui, cx, &mut s.drawing),
            "figures" => figures(ui, cx, &mut s.drawing),
            "blocks" => blocks(ui, cx, &mut s.drawing),
            "files" => files(ui, cx, s, thumbs),
            "assistant" => {
                crate::assistant::preferences(ui, cx, look, assistant);
                false
            }
            _ => cx.switch(
                ui,
                tr("Check for updates when Ábaco starts"),
                tr("Looks for a new release in the background"),
                &mut s.check_updates,
            ),
        };
    };
    let answer = prefs::window(ui, look, &words, &pages, &mut state, &labels, draw);
    if answer.reset {
        reset(&open, s);
        changed = true;
    }
    ui.data_mut(|d| d.insert_temp(id, state));
    Answer {
        changed,
        closed: answer.closed,
    }
}

/// Put the chosen one of `values` in `slot`. True when there was a choice.
fn choose<T: Copy>(picked: Option<usize>, values: &[T], slot: &mut T) -> bool {
    let Some(value) = picked.and_then(|i| values.get(i)) else {
        return false;
    };
    *slot = *value;
    true
}

fn position<T: PartialEq>(values: &[T], value: &T) -> usize {
    values.iter().position(|v| v == value).unwrap_or(0)
}

/// The size of a text, dragged or typed.
fn text_size(ui: &mut Ui, cx: &Cx, label: &str, hint: &str, value: &mut u16) -> bool {
    let field = |ui: &mut Ui| {
        ui.add(
            DragValue::new(value)
                .range(MIN_TEXT..=MAX_TEXT)
                .speed(1)
                .suffix(" %"),
        )
        .changed()
    };
    cx.row(ui, label, hint, field).unwrap_or(false)
}

// --- Interface ----------------------------------------------------------------------------------

fn appearance(ui: &mut Ui, cx: &Cx, s: &mut Settings) -> bool {
    let mut changed = false;
    cx.section(ui, tr("Theme"), |ui| {
        let values = [Appearance::Light, Appearance::Dark, Appearance::System];
        let light = pics::theme(Mode::Light, ACCENT);
        let dark = pics::theme(Mode::Dark, ACCENT);
        let system = pics::theme_system(ACCENT);
        let cards = [
            Card::new(tr("Light"), &light),
            Card::new(tr("Dark"), &dark),
            Card::new(tr("System"), &system),
        ];
        let picked = cx.cards(
            ui,
            tr("Appearance"),
            tr("Light, dark or the desktop's own"),
            &cards,
            position(&values, &s.appearance),
        );
        changed |= choose(picked, &values, &mut s.appearance);

        let (normal, high) = (pics::contrast(false), pics::contrast(true));
        let cards = [
            Card::new(tr("Standard"), &normal),
            Card::new(tr("High contrast"), &high),
        ];
        let picked = cx.cards(
            ui,
            tr("Contrast"),
            tr("Stronger borders and text for low vision"),
            &cards,
            usize::from(s.high_contrast),
        );
        changed |= choose(picked, &[false, true], &mut s.high_contrast);
    });
    if nodalia_app_icon::installed(ui.ctx()) {
        let code = i18n::code();
        let title = nodalia_app_icon::texts(code).title;
        cx.block(ui, title, |ui| {
            let ink = nodalia_theme::for_egui::color(cx.look().palette.text_primary);
            let font = nodalia_theme::engineering::panel_title();
            ui.add_space(18.0);
            ui.label(egui::RichText::new(title).font(font).color(ink));
            ui.add_space(6.0);
            nodalia_app_icon::preferences(ui, code);
        });
    }
    cx.section(ui, tr("Window"), |ui| {
        let drawn = SCALES.map(|p| pics::interface_size(f32::from(p) / 100.0));
        let names = SCALES.map(|p| format!("{p} %"));
        let cards: Vec<Card> = names
            .iter()
            .zip(&drawn)
            .map(|(name, picture)| Card::new(name, picture))
            .collect();
        let picked = cx.cards(
            ui,
            tr("Interface size"),
            tr("Scales text and controls of the whole window"),
            &cards,
            position(&SCALES, &s.ui_scale),
        );
        changed |= choose(picked, &SCALES, &mut s.ui_scale);

        let (moves, still) = (pics::motion(true), pics::motion(false));
        let cards = [
            Card::new(tr("Animated"), &moves),
            Card::new(tr("Still"), &still),
        ];
        let picked = cx.cards(
            ui,
            tr("Movement"),
            tr("Still turns off animations and the scroll bounce"),
            &cards,
            usize::from(s.reduced_motion),
        );
        changed |= choose(picked, &[false, true], &mut s.reduced_motion);

        if crate::chrome::NDL_CONTROLS_POSSIBLE {
            let (ndl, native) = (pics::window_buttons(true), pics::window_buttons(false));
            let cards = [
                Card::new("Nodalia", &ndl),
                Card::new(tr("The desktop's"), &native),
            ];
            let picked = cx.cards(
                ui,
                tr("Window buttons"),
                tr("Close, minimise and maximise"),
                &cards,
                usize::from(s.native_window_controls),
            );
            changed |= choose(picked, &[false, true], &mut s.native_window_controls);
        }
    });
    changed
}

fn panels(ui: &mut Ui, cx: &Cx, s: &mut Settings) -> bool {
    let mut changed = false;
    let (left, right) = (pics::panel(Side::Left), pics::panel(Side::Right));
    let hint = tr("Click one to show it or hide it");
    cx.section(ui, tr("Document"), |ui| {
        let tiles = [
            (
                Card::new(tr("Outline"), &left).note(tr("Its headings")),
                s.show_navigator,
            ),
            (
                Card::new(tr("Side panel"), &right).note(tr("Variables and steps")),
                s.show_side_panel,
            ),
        ];
        let flag = match cx.tiles(ui, tr("Beside the document"), hint, &tiles) {
            Some(0) => &mut s.show_navigator,
            Some(_) => &mut s.show_side_panel,
            None => return,
        };
        *flag = !*flag;
        changed = true;
    });
    cx.section(ui, tr("Script and blocks"), |ui| {
        let tiles = [
            (
                Card::new(tr("Left panel"), &left).note(tr("Variables or blocks")),
                s.show_workspace_panel,
            ),
            (
                Card::new(tr("Right panel"), &right).note(tr("Figures and settings")),
                s.show_figures_panel,
            ),
        ];
        let flag = match cx.tiles(ui, tr("Beside the editor"), hint, &tiles) {
            Some(0) => &mut s.show_workspace_panel,
            Some(_) => &mut s.show_figures_panel,
            None => return,
        };
        *flag = !*flag;
        changed = true;
    });
    changed
}

fn startup(ui: &mut Ui, cx: &Cx, s: &mut Settings) -> bool {
    let home = cx.switch(
        ui,
        tr("Open on Home"),
        tr("Off, Ábaco goes straight to your last document"),
        &mut s.start_on_home,
    );
    let mut banner = cx.switch(
        ui,
        tr("Show the loading banner"),
        tr("Ábaco's banner while the window gets ready"),
        &mut s.loading_banner,
    );
    if s.loading_banner {
        // The banner's crate carries its own texts in every Nodalia language.
        let texts = nodalia_splash::texts(i18n::code());
        let names = STAYS.map(|seconds| texts.stay_option(seconds));
        let names = names.each_ref().map(String::as_str);
        let picked = cx.choice(ui, texts.stay, "", &names, position(&STAYS, &s.banner_stay));
        banner |= choose(picked, &STAYS, &mut s.banner_stay);
    }
    home | banner
}

fn language(ui: &mut Ui, cx: &Cx, s: &mut Settings) -> bool {
    let shown = match s.language.as_str() {
        "auto" => tr("System"),
        code => Lang::from_setting(code).name(),
    };
    let mut picked = None;
    cx.row(
        ui,
        tr("Language"),
        tr("The language of the interface"),
        |ui| {
            egui::ComboBox::from_id_salt("language")
                .selected_text(shown)
                .height(320.0)
                .show_ui(ui, |ui| {
                    let languages = std::iter::once(("auto", tr("System")))
                        .chain(Lang::ALL.iter().map(|l| (l.code(), l.name())));
                    for (code, name) in languages {
                        let selected = s.language == code;
                        if ui.selectable_label(selected, name).clicked() && !selected {
                            picked = Some(code);
                        }
                    }
                });
        },
    );
    let Some(code) = picked else {
        return false;
    };
    s.language = code.to_owned();
    i18n::set(Lang::from_setting(code));
    true
}

// --- Workspaces ---------------------------------------------------------------------------------

fn document(ui: &mut Ui, cx: &Cx, s: &mut Settings) -> bool {
    let mut changed = false;
    let digits = s.significant_digits;
    cx.preview(ui, 172.0, |painter, rect| {
        document_preview(painter, rect, cx.look(), &s.drawing, digits);
    });
    let d = &mut s.drawing;
    cx.section(ui, tr("Formulas"), |ui| {
        let values = ResultPlace::ALL;
        let drawn = values.map(result_place);
        let cards = [
            Card::new(tr("Beside"), &drawn[0]).note(tr("If there is room")),
            Card::new(tr("Below"), &drawn[1]).note(tr("Room for long ones")),
        ];
        let picked = cx.cards(
            ui,
            tr("Results"),
            tr("Where the value of a formula goes"),
            &cards,
            position(&values, &d.result_place),
        );
        changed |= choose(picked, &values, &mut d.result_place);

        let values = CellSpacing::ALL;
        let drawn = values.map(spacing);
        let cards = [
            Card::new(tr("Tight"), &drawn[0]),
            Card::new(tr("Normal"), &drawn[1]),
            Card::new(tr("Airy"), &drawn[2]),
        ];
        let picked = cx.cards(
            ui,
            tr("Spacing"),
            tr("The room between one cell and the next"),
            &cards,
            position(&values, &d.cell_spacing),
        );
        changed |= choose(picked, &values, &mut d.cell_spacing);
        changed |= text_size(
            ui,
            cx,
            tr("Text size"),
            tr("Of formulas and their results"),
            &mut d.formula_size,
        );
    });
    cx.section(ui, tr("Numbers"), |ui| {
        let digits = &mut s.significant_digits;
        changed |= cx
            .row(
                ui,
                tr("Significant digits in a new document"),
                tr("A document keeps the number of digits it was saved with."),
                |ui| {
                    ui.add(DragValue::new(digits).range(1..=17).speed(0.1))
                        .changed()
                },
            )
            .unwrap_or(false);
    });
    changed
}

fn code(ui: &mut Ui, cx: &Cx, d: &mut Drawing) -> bool {
    let mut changed = false;
    cx.preview(ui, 172.0, |painter, rect| {
        code_preview(painter, rect, cx.look(), d);
    });
    cx.section(ui, tr("Editor"), |ui| {
        let (coloured, plain) = (code_picture(true), code_picture(false));
        let cards = [
            Card::new(tr("In colour"), &coloured),
            Card::new(tr("Plain"), &plain),
        ];
        let picked = cx.cards(
            ui,
            tr("Syntax"),
            tr("Tells keywords, functions, texts and comments apart"),
            &cards,
            usize::from(!d.coloured_code),
        );
        changed |= choose(picked, &[true, false], &mut d.coloured_code);

        changed |= cx.switch(
            ui,
            tr("Line numbers"),
            tr("Beside the script; the line of an error is marked"),
            &mut d.line_numbers,
        );
        changed |= text_size(
            ui,
            cx,
            tr("Text size"),
            tr("Of scripts, the command window and notebook code"),
            &mut d.code_size,
        );
    });
    changed
}

fn figures(ui: &mut Ui, cx: &Cx, d: &mut Drawing) -> bool {
    let mut changed = false;
    cx.preview(ui, 212.0, |painter, rect| {
        let look = cx.look();
        painter.rect_filled(rect, 6.0, color(look.palette.surface_panel));
        let (a, b) = rect.shrink(6.0).split_left_right_at_fraction(0.6);
        figure::preview(painter, look, a, &curves_sample());
        figure::preview(painter, look, b, &surface_sample());
    });
    cx.section(ui, tr("Colours"), |ui| {
        let values = LineColours::ALL;
        let drawn = values.map(line_colours);
        let cards = [
            Card::new("Ábaco", &drawn[0]).note(tr("Those of the theme")),
            Card::new(tr("For everyone"), &drawn[1]).note(tr("Colour-blind safe")),
            Card::new(tr("Greys"), &drawn[2]).note(tr("To print")),
        ];
        let picked = cx.cards(
            ui,
            tr("Curves"),
            tr("Used in turn when the script gives no colour"),
            &cards,
            position(&values, &d.line_colours),
        );
        changed |= choose(picked, &values, &mut d.line_colours);

        let values = HeightColours::ALL;
        let drawn = values.map(height_colours);
        let cards = [
            Card::new("Ábaco", &drawn[0]),
            Card::new("Viridis", &drawn[1]),
            Card::new(tr("Blue to red"), &drawn[2]),
            Card::new(tr("Greys"), &drawn[3]),
        ];
        let picked = cx.cards(
            ui,
            tr("Surfaces and heat maps"),
            tr("From the lowest value to the highest"),
            &cards,
            position(&values, &d.height_colours),
        );
        changed |= choose(picked, &values, &mut d.height_colours);
    });
    cx.section(ui, tr("Lines"), |ui| {
        let drawn = Weight::ALL.map(curve_weight);
        let cards = [
            Card::new(tr("Fine"), &drawn[0]),
            Card::new(tr("Normal"), &drawn[1]),
            Card::new(tr("Bold"), &drawn[2]),
        ];
        let picked = cx.cards(
            ui,
            tr("Line weight"),
            tr("Of the curves of every figure"),
            &cards,
            position(&Weight::ALL, &d.trace_weight),
        );
        changed |= choose(picked, &Weight::ALL, &mut d.trace_weight);

        let drawn = Weight::ALL.map(markers);
        let cards = [
            Card::new(tr("Small"), &drawn[0]),
            Card::new(tr("Medium"), &drawn[1]),
            Card::new(tr("Large"), &drawn[2]),
        ];
        let picked = cx.cards(
            ui,
            tr("Markers"),
            tr("The size of the points of a series"),
            &cards,
            position(&Weight::ALL, &d.marker_size),
        );
        changed |= choose(picked, &Weight::ALL, &mut d.marker_size);
    });
    cx.section(ui, tr("Axes"), |ui| {
        changed |= cx.switch(
            ui,
            tr("Always draw the grid"),
            tr("Even when the script does not ask for it with grid on"),
            &mut d.always_grid,
        );
        let drawn = Corner::ALL.map(legend_corner);
        let cards = [
            Card::new(tr("Top right"), &drawn[0]),
            Card::new(tr("Top left"), &drawn[1]),
            Card::new(tr("Bottom right"), &drawn[2]),
            Card::new(tr("Bottom left"), &drawn[3]),
        ];
        let picked = cx.cards(
            ui,
            tr("Legend"),
            tr("The corner it takes when a figure has one"),
            &cards,
            position(&Corner::ALL, &d.legend),
        );
        changed |= choose(picked, &Corner::ALL, &mut d.legend);
    });
    changed
}

fn blocks(ui: &mut Ui, cx: &Cx, d: &mut Drawing) -> bool {
    let mut changed = false;
    let drawn = WireShape::ALL.map(wires);
    let cards = [
        Card::new(tr("Curved"), &drawn[0]),
        Card::new(tr("Angled"), &drawn[1]),
    ];
    let picked = cx.cards(
        ui,
        tr("Connections"),
        tr("The lines from an output to an input"),
        &cards,
        position(&WireShape::ALL, &d.wires),
    );
    changed |= choose(picked, &WireShape::ALL, &mut d.wires);

    let drawn = CanvasGrid::ALL.map(canvas_grid);
    let cards = [
        Card::new(tr("Dots"), &drawn[0]),
        Card::new(tr("Lines"), &drawn[1]),
        Card::new(tr("Nothing"), &drawn[2]),
    ];
    let picked = cx.cards(
        ui,
        tr("Background"),
        tr("What is behind the blocks. They snap to the grid either way"),
        &cards,
        position(&CanvasGrid::ALL, &d.canvas_grid),
    );
    changed |= choose(picked, &CanvasGrid::ALL, &mut d.canvas_grid);
    changed
}

fn files(ui: &mut Ui, cx: &Cx, s: &mut Settings, thumbs: &mut Thumbs) -> bool {
    let mut changed = false;
    cx.section(ui, tr("Recent files"), |ui| {
        let mut limit = s.recent_limit;
        let dragged = cx.row(
            ui,
            tr("Recent files kept"),
            tr("How many documents Home and File > Open recent list"),
            |ui| {
                ui.add(DragValue::new(&mut limit).range(MIN_RECENT_LIMIT..=MAX_RECENT_LIMIT))
                    .changed()
            },
        );
        if dragged == Some(true) {
            s.recent_limit = limit;
            s.recent.truncate(limit);
            changed = true;
        }
        let count = trf("{} in the list", &[&s.recent.len().to_string()]);
        let hint = format!(
            "{} · {count}",
            tr("Empties the list; the files stay where they are")
        );
        let cleared = cx.row(ui, tr("Forget the recent files"), &hint, |ui| {
            ui.add_enabled(!s.recent.is_empty(), egui::Button::new(tr("Clear")))
                .clicked()
        });
        if cleared == Some(true) {
            s.recent.clear();
            changed = true;
        }
        changed |= cx.switch(
            ui,
            tr("Pictures of the recent files"),
            tr("Home shows the start of each file; made in the background and kept on disk"),
            &mut s.recent_thumbnails,
        );
        let on_disk = trf(
            "{} on disk; they are made again when needed",
            &[&size_text(thumbs.cache_bytes())],
        );
        let deleted = cx.row(ui, tr("Delete the saved pictures"), &on_disk, |ui| {
            ui.button(tr("Delete")).clicked()
        });
        if deleted == Some(true) {
            thumbs.clear();
        }
    });
    changed
}

// --- Previews -----------------------------------------------------------------------------------

fn scaled(size: f32, percent: u16) -> FontId {
    FontId::monospace(size * f32::from(percent) / 100.0)
}

/// Two cells as the document draws them.
fn document_preview(painter: &Painter, rect: Rect, look: &Look, d: &Drawing, digits: usize) {
    let p = &look.palette;
    painter.rect_filled(rect, 6.0, color(p.surface_panel));
    let font = scaled(eng::value_font().size, d.formula_size);
    let big = scaled(15.0, d.formula_size);
    let beside = d.result_place == ResultPlace::Beside;
    let area = rect.shrink(8.0);
    let mut y = area.top();
    let rows = [
        ("F = 9.81 m/s^2 * 80 kg", 784.8, "N"),
        ("d = 5 km / 3 h", 5000.0 / 10800.0, "m/s"),
    ];
    for (formula, value, unit) in rows {
        let height = if beside { 0.0 } else { big.size + 10.0 } + font.size + 30.0;
        let card = Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), height));
        painter.rect_filled(card, 10.0, color(p.surface_raised));
        let share = if beside { 0.54 } else { 1.0 };
        let field = Rect::from_min_size(
            card.min + vec2(8.0, 7.0),
            vec2((card.width() - 16.0) * share, font.size + 16.0),
        );
        painter.rect_filled(field, 7.0, color(p.surface_sunken));
        let job = cells::highlight_job(look, formula, &font, None, f32::INFINITY);
        let galley = painter.layout_job(job);
        let at = field.left_center() + vec2(8.0, -galley.size().y / 2.0);
        painter.galley(at, galley, color(p.text_primary));
        let mut at = if beside {
            field.right_center() + vec2(14.0, 0.0)
        } else {
            field.left_bottom() + vec2(4.0, big.size / 2.0 + 7.0)
        };
        for (text, ink) in [
            ("=", p.text_tertiary),
            (
                abaco_app::region::shown(&nodalia_units::format_sig(value, digits)).as_str(),
                p.text_primary,
            ),
            (unit, p.accent_text),
        ] {
            let used = painter.text(at, Align2::LEFT_CENTER, text, big.clone(), color(ink));
            at.x = used.right() + 6.0;
        }
        y = card.bottom() + d.cell_spacing.points();
    }
}

/// The sample under its translated comment.
const SCRIPT: &str =
    "L = 1; g = 9.81;\nT = 2*pi*sqrt(L/g);\nfor k = 1:3\n    fprintf('%d: %.3f s\\n', k, k*T)\nend";

/// A few lines of a script as the editor draws them.
fn code_preview(painter: &Painter, rect: Rect, look: &Look, d: &Drawing) {
    let p = &look.palette;
    painter.rect_filled(rect, 6.0, color(p.surface_panel));
    let font = scaled(eng::value_font().size, d.code_size);
    let gutter = if d.line_numbers {
        font.size * 1.3 + 18.0
    } else {
        0.0
    };
    let script = format!("% {}\n{SCRIPT}", tr("a one metre pendulum"));
    let job = style::script_job(look, &script, &font, d.coloured_code, f32::INFINITY);
    let galley = painter.layout_job(job);
    let at = rect.min + vec2(12.0 + gutter, 10.0);
    if d.line_numbers {
        for (i, row) in galley.rows.iter().enumerate() {
            painter.text(
                pos2(at.x - 10.0, at.y + row.rect().center().y),
                Align2::RIGHT_CENTER,
                i + 1,
                font.clone(),
                color(p.text_tertiary),
            );
        }
    }
    painter.galley(at, galley, color(p.text_primary));
}

fn curves_sample() -> Axes {
    let xs: Vec<f64> = (0..=120).map(|i| f64::from(i) / 12.0).collect();
    let line = |spec: &str, label: &str, every: usize, f: fn(f64) -> f64| {
        let x: Vec<f64> = xs.iter().copied().step_by(every).collect();
        Series {
            kind: Kind::Line,
            y: x.iter().map(|x| f(*x)).collect(),
            x,
            z: Vec::new(),
            spec: spec.to_owned(),
            label: label.to_owned(),
        }
    };
    Axes {
        series: vec![
            line("", "a", 1, |x| (-x / 6.0).exp() * (2.0 * x).cos()),
            line("", "b", 1, |x| 0.6 * (x - 0.6).sin()),
            line("o", "c", 12, |x| 0.09 * x - 0.6),
        ],
        legend: true,
        ..Axes::default()
    }
}

fn surface_sample() -> Axes {
    let at: Vec<f64> = (0..=20).map(|i| f64::from(i) * 0.6 - 6.0).collect();
    let mut z = Vec::with_capacity(at.len() * at.len());
    for y in &at {
        for x in &at {
            let r = x.hypot(*y);
            z.push(if r < 1e-9 { 1.0 } else { r.sin() / r });
        }
    }
    Axes {
        surfaces: vec![Surface {
            x: at.clone(),
            y: at,
            z,
            flat: false,
            xg: Vec::new(),
            yg: Vec::new(),
        }],
        ..Axes::default()
    }
}

// --- Drawings -----------------------------------------------------------------------------------

fn result_place(place: ResultPlace) -> impl Fn(&Paint) {
    move |p| match place {
        ResultPlace::Beside => {
            p.rect(14.0, 22.0, 54.0, 20.0, 3.0, p.soft());
            p.code(19.0, 32.0, 9.5, "x^2 + 1", p.ink());
            p.code(74.0, 32.0, 11.0, "= 10", p.accent());
        }
        ResultPlace::Below => {
            p.rect(14.0, 11.0, 92.0, 20.0, 3.0, p.soft());
            p.code(19.0, 21.0, 9.5, "x^2 + 1", p.ink());
            p.code(18.0, 44.0, 11.0, "= 10", p.accent());
        }
    }
}

fn spacing(room: CellSpacing) -> impl Fn(&Paint) {
    move |p| {
        let gap = 1.5 + room.points() * 0.45;
        let top = 32.0 - (3.0 * 13.0 + 2.0 * gap) / 2.0;
        for i in 0..3 {
            let y = top + i as f32 * (13.0 + gap);
            p.rect(22.0, y, 76.0, 13.0, 3.0, p.soft());
            p.rect(27.0, y + 5.0, [40.0, 28.0, 46.0][i], 3.0, 1.5, p.accent());
        }
    }
}

fn code_picture(coloured: bool) -> impl Fn(&Paint) {
    move |p| {
        let rows = [
            (0.0, &[(Token::Keyword, 18.0), (Token::Name, 34.0)][..]),
            (10.0, &[(Token::Function, 26.0), (Token::String, 36.0)][..]),
            (10.0, &[(Token::Name, 14.0), (Token::Comment, 44.0)][..]),
            (0.0, &[(Token::Keyword, 18.0)][..]),
        ];
        for (i, (indent, words)) in rows.into_iter().enumerate() {
            let mut x = 20.0 + indent;
            for (token, wide) in words {
                let ink = if coloured {
                    style::token_ink(p.look(), *token)
                } else {
                    p.ink()
                };
                p.rect(x, 12.0 + i as f32 * 11.0, *wide, 4.5, 2.0, ink);
                x += wide + 5.0;
            }
        }
    }
}

fn line_colours(set: LineColours) -> impl Fn(&Paint) {
    move |p| {
        for i in 0..4 {
            let y = 32.0 + (i as f32 - 1.5) * 12.0;
            let ink = style::line_colour(p.look(), set, i);
            p.curve(16.0, 104.0, 3.0, ink, move |x| {
                y + 4.0 * ((x - 16.0) / 11.0 + i as f32 * 0.8).sin()
            });
        }
    }
}

fn height_colours(map: HeightColours) -> impl Fn(&Paint) {
    move |p| {
        // A hill seen from above, with its scale beside it.
        let (cols, rows) = (15, 9);
        for r in 0..rows {
            for c in 0..cols {
                let (x, y) = (c as f32 - 6.0, (r as f32 - 4.0) * 1.3);
                let t = (-(x * x + y * y) / 22.0).exp();
                let ink = style::height_colour(p.look(), map, f64::from(t));
                p.rect(
                    12.0 + c as f32 * 5.2,
                    9.0 + r as f32 * 5.2,
                    5.4,
                    5.4,
                    0.0,
                    ink,
                );
            }
        }
        for i in 0..18 {
            let ink = style::height_colour(p.look(), map, 1.0 - i as f64 / 17.0);
            p.rect(98.0, 9.0 + i as f32 * 2.6, 9.0, 2.8, 0.0, ink);
        }
    }
}

fn axes(p: &Paint) {
    p.path(&[(16.0, 8.0), (16.0, 55.0), (106.0, 55.0)], 1.2, p.faint());
}

fn curve_weight(weight: Weight) -> impl Fn(&Paint) {
    move |p| {
        axes(p);
        let w = 2.4 * weight.factor();
        p.curve(18.0, 104.0, w, p.accent(), |x| {
            31.0 - 17.0 * ((x - 18.0) / 13.5).sin()
        });
    }
}

fn markers(size: Weight) -> impl Fn(&Paint) {
    move |p| {
        axes(p);
        for i in 0..6 {
            let x = 26.0 + i as f32 * 14.0;
            let y = 46.0 - 30.0 * (i as f32 / 5.0).powf(1.6);
            p.dot(x, y, 3.6 * size.factor(), p.accent());
        }
    }
}

fn legend_corner(corner: Corner) -> impl Fn(&Paint) {
    move |p| {
        p.rect(14.0, 7.0, 92.0, 50.0, 3.0, p.soft());
        p.curve(18.0, 102.0, 1.8, p.faint(), |x| {
            32.0 - 9.0 * ((x - 18.0) / 13.5).sin()
        });
        let x = match corner {
            Corner::TopRight | Corner::BottomRight => 72.0,
            _ => 18.0,
        };
        let y = match corner {
            Corner::TopRight | Corner::TopLeft => 11.0,
            _ => 37.0,
        };
        p.rect(x, y, 30.0, 16.0, 2.5, p.accent());
        let ink = color(p.look().palette.text_on_accent);
        for (dy, w) in [(4.5, 14.0), (9.5, 10.0)] {
            p.rect(x + 4.0, y + dy, 5.0, 2.0, 1.0, ink);
            p.rect(x + 12.0, y + dy, w, 2.0, 1.0, ink);
        }
    }
}

fn wires(shape: WireShape) -> impl Fn(&Paint) {
    move |p| {
        let (a, b) = ((40.0, 20.0), (80.0, 44.0));
        match shape {
            WireShape::Curved => p.curve(a.0, b.0, 2.4, p.accent(), |x| {
                let t = (x - a.0) / (b.0 - a.0);
                a.1 + (b.1 - a.1) * t * t * (3.0 - 2.0 * t)
            }),
            WireShape::Angled => {
                p.path(&[a, (60.0, a.1), (60.0, b.1), b], 2.4, p.accent());
            }
        }
        p.rect(14.0, 10.0, 26.0, 20.0, 3.0, p.faint());
        p.rect(80.0, 34.0, 26.0, 20.0, 3.0, p.faint());
    }
}

fn canvas_grid(grid: CanvasGrid) -> impl Fn(&Paint) {
    move |p| {
        let ink = p.ink();
        match grid {
            CanvasGrid::Dots => {
                for x in 0..11 {
                    for y in 0..5 {
                        p.dot(5.0 + x as f32 * 11.0, 10.0 + y as f32 * 11.0, 0.8, ink);
                    }
                }
            }
            CanvasGrid::Lines => {
                for x in 0..11 {
                    let x = 5.0 + x as f32 * 11.0;
                    p.line((x, 0.0), (x, 64.0), 0.7, ink);
                }
                for y in 0..5 {
                    let y = 10.0 + y as f32 * 11.0;
                    p.line((0.0, y), (120.0, y), 0.7, ink);
                }
            }
            CanvasGrid::Plain => {}
        }
        p.rect(43.0, 20.0, 34.0, 24.0, 3.0, p.accent());
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn every_page_draws_and_opening_it_changes_nothing() {
        let ctx = egui::Context::default();
        eng::install_fonts(&ctx);
        let look = Look::new(eng::palette(Mode::Light, ACCENT));
        let mut assistant = Some(nodalia_assistant::Assistant::with_settings(
            nodalia_assistant::Settings::default(),
            std::sync::Arc::new(|| {}),
        ));
        for id in [
            "appearance",
            "startup",
            "panels",
            "language",
            "document",
            "code",
            "figures",
            "blocks",
            "assistant",
            "files",
            "updates",
        ] {
            let mut s = Settings::default();
            let dir = std::env::temp_dir().join("abaco-prefs-test-no-pictures");
            let mut thumbs = Thumbs::in_dir(Some(dir), std::sync::Arc::new(|_: &Path| None));
            for _ in 0..2 {
                let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                    let state = prefs::State {
                        page: id.to_owned(),
                        ..prefs::State::default()
                    };
                    ui.data_mut(|d| d.insert_temp(state_id(), state));
                    let answer = show(ui, &look, &mut s, &mut thumbs, &mut assistant);
                    assert_eq!(answer, Answer::default(), "{id}");
                });
                assert!(out.shapes.len() > 20, "{id}");
                out.textures_delta.clear();
            }
            assert_eq!(s, Settings::default(), "{id}");
        }
    }

    #[test]
    fn a_page_goes_back_to_how_it_came_and_leaves_the_others_and_the_files() {
        let new = Settings::default();
        let mut s = Settings {
            high_contrast: true,
            significant_digits: 9,
            recent: vec!["a.aba".into(), "b.aba".into()],
            ..Settings::default()
        };
        s.drawing.canvas_grid = CanvasGrid::Plain;
        reset("document", &mut s);
        assert_eq!(s.significant_digits, new.significant_digits);
        assert!(s.high_contrast && s.drawing.canvas_grid == CanvasGrid::Plain);
        for page in [
            "appearance",
            "startup",
            "panels",
            "code",
            "figures",
            "blocks",
            "files",
        ] {
            assert!(resets(page), "{page}");
            reset(page, &mut s);
        }
        assert_eq!(s.recent.len(), 2);
        s.recent.clear();
        assert_eq!(s, new);
    }

    #[test]
    fn the_window_is_one_size_and_fits_a_small_screen() {
        assert_eq!(size(vec2(1440.0, 900.0)), vec2(1020.0, 720.0));
        assert_eq!(size(vec2(800.0, 600.0)), vec2(740.0, 540.0));
    }
}
