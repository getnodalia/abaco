// SPDX-License-Identifier: MIT OR Apache-2.0
//! The variable browser on Nodui's own core: the first panel of Ábaco that does not use egui's
//! widgets. Only the rows in view exist, and a pass in which nothing changed lays out and paints none.
//!
//! With `ABACO_OWN_PANELS=0` the one drawn with egui is used instead. The tests hold the two together.

use std::rc::Rc;
use std::sync::{Arc, OnceLock};

use abaco_app::i18n::tr;
use abaco_app::script::engine::VarRow;
use egui::Ui;
use nodalia_theme::engineering::{self as eng, size, Look};
use nodalia_theme::Palette;
use nodui_kit_core::access::{Role, Semantics};
use nodui_kit_core::geometry::{Constraints, Point, Rect, Size};
use nodui_kit_core::reactive::{Memo, Signal};
use nodui_kit_core::scene::{Color, Family, Painter, TextStyle};
use nodui_kit_core::tree::{LayoutCx, Widget};
use nodui_kit_core::view::{
    button, dynamic, frame, list_with, scroll_bar, stack, styled_text, Align, FrameStyle,
    PressState, Scroll, ScrollBarStyle, View,
};
use nodui_kit_egui::Host;

pub const ROW: f32 = 40.0;

const NAME: TextStyle = TextStyle::new(size::VALUE)
    .family(Family::Monospace)
    .one_line();
const CLASS: TextStyle = TextStyle::new(size::BODY)
    .family(Family::Named(eng::MEDIUM))
    .one_line();
const SUMMARY: TextStyle = TextStyle::new(size::BODY).one_line();

/// Whether to use this panel, or the one drawn with egui.
pub fn chosen() -> bool {
    static CHOSEN: OnceLock<bool> = OnceLock::new();
    *CHOSEN.get_or_init(|| std::env::var_os("ABACO_OWN_PANELS").is_none_or(|v| v != "0"))
}

/// What the panel shows. It is set in every frame, and only what is different has consequences.
#[derive(Clone)]
struct Shown {
    vars: Signal<Arc<[VarRow]>>,
    selected: Signal<Option<String>>,
    palette: Signal<Palette>,
    /// What stands for the rows when there are none, in the language of the app.
    nothing: Signal<Rc<str>>,
    picked: Signal<Option<String>>,
    /// The height of the list.
    height: Signal<f32>,
}

/// The measures the panels drawn with egui take from the style.
#[derive(Clone, PartialEq)]
struct Measures {
    /// Between two rows: the same as between any two things.
    gap: f32,
    bar: egui::style::ScrollStyle,
    /// How long the bar takes to open.
    time: f32,
}

impl Measures {
    fn of(ui: &Ui) -> Measures {
        let spacing = ui.spacing();
        Measures {
            gap: spacing.item_spacing.y,
            bar: spacing.scroll,
            time: ui.style().animation_time,
        }
    }
}

pub struct VarsView {
    host: Host,
    shown: Shown,
    measures: Measures,
}

impl VarsView {
    pub fn new(ui: &Ui, look: &Look) -> VarsView {
        let measures = Measures::of(ui);
        let shown = Shown {
            vars: Signal::new(Arc::default()),
            selected: Signal::new(None),
            palette: Signal::new(look.palette),
            nothing: Signal::new(tr("No variables yet.").into()),
            picked: Signal::new(None),
            height: Signal::new(0.0),
        };
        VarsView {
            host: Host::new(panel(&shown, &measures)),
            shown,
            measures,
        }
    }

    /// Shows `vars` in `size` points and returns the one that was clicked.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        look: &Look,
        size: egui::Vec2,
        vars: &Arc<[VarRow]>,
        selected: Option<&str>,
    ) -> Option<String> {
        let measures = Measures::of(ui);
        if measures != self.measures {
            self.host = Host::new(panel(&self.shown, &measures));
            self.measures = measures;
        }
        let shown = &self.shown;
        if !shown.vars.with(|v| Arc::ptr_eq(v, vars)) {
            shown.vars.replace(Arc::clone(vars));
        }
        if shown.selected.with(|s| s.as_deref() != selected) {
            shown.selected.set(selected.map(str::to_owned));
        }
        shown.palette.set(look.palette);
        shown.height.set(size.y);
        let nothing = tr("No variables yet.");
        if shown.nothing.with(|n| **n != *nothing) {
            shown.nothing.set(nothing.into());
        }
        self.host.show(ui, size);
        let picked = shown.picked.get();
        shown.picked.set(None);
        picked
    }
}

fn ink(c: nodalia_theme::Rgba) -> Color {
    Color::rgba(c.r, c.g, c.b, c.a)
}

fn faint(c: nodalia_theme::Rgba, opacity: f32) -> Color {
    let a = (f32::from(c.a) * opacity).round() as u8;
    Color::rgba(c.r, c.g, c.b, a)
}

fn panel(shown: &Shown, measures: &Measures) -> View {
    let (shown, Measures { gap, bar, time }) = (shown.clone(), measures.clone());
    let count = Memo::new({
        let vars = shown.vars.clone();
        move || vars.with(|v| v.len())
    });
    let empty = Memo::new({
        let count = count.clone();
        move || count.get() == 0
    });
    // The bar has a place of its own beside the rows, while there is something to scroll.
    let gutter = Memo::new({
        let (count, height) = (count.clone(), shown.height.clone());
        move || {
            let rows = count.get() as f32 * (ROW + gap) - gap;
            if rows > height.get() {
                bar.allocated_width()
            } else {
                0.0
            }
        }
    });
    let scroll = Scroll::default();
    dynamic(move || {
        if empty.get() {
            let palette = shown.palette.clone();
            let color = move || palette.with(|p| ink(p.text_secondary));
            let words = styled_text(shown.nothing.clone(), TextStyle::new(size::BODY), color);
            // Where `panels::quiet` puts the words of an empty panel.
            return frame(Point::new(4.0, 2.0), FrameStyle::default(), words);
        }
        let rows = shown.clone();
        let palette = shown.palette.clone();
        let look = move || {
            let ink = palette.with(|p| p.text_primary);
            ScrollBarStyle {
                width: bar.bar_width,
                resting: bar.floating_width,
                margin: bar.bar_outer_margin,
                track: Color::TRANSPARENT,
                thumb: faint(ink, bar.dormant_handle_opacity),
                near: faint(ink, bar.active_handle_opacity),
                active: faint(ink, bar.interact_handle_opacity),
                radius: bar.bar_width / 2.0,
                shortest: bar.handle_min_length,
                time,
            }
        };
        let gutter = gutter.clone();
        stack(
            Align::End,
            [
                list_with(gap, count.clone(), ROW, scroll.clone(), move |i| {
                    row(i, &rows, &gutter)
                }),
                scroll_bar(scroll.clone(), look),
            ],
        )
    })
}

fn row(index: usize, shown: &Shown, gutter: &Memo<f32>) -> View {
    let name = Memo::new({
        let vars = shown.vars.clone();
        move || vars.with(|v| v.get(index).map(|v| v.name.clone()).unwrap_or_default())
    });
    let selected = Memo::new({
        let (name, selected) = (name.clone(), shown.selected.clone());
        move || name.with(|n| selected.with(|s| s.as_deref() == Some(n.as_str())))
    });
    let pick = {
        let (name, picked) = (name.clone(), shown.picked.clone());
        move || picked.set(Some(name.get()))
    };
    let (shown, gutter) = (shown.clone(), gutter.clone());
    let label = move || name.get();
    button(label, pick, move |state| {
        let row = Row {
            index,
            shown,
            gutter,
            selected,
            state,
            class_width: 0.0,
        };
        View::new(row, Vec::new())
    })
}

/// The name and the class of a variable, and what it holds under them.
struct Row {
    index: usize,
    shown: Shown,
    /// What it leaves free at its right.
    gutter: Memo<f32>,
    selected: Memo<bool>,
    state: PressState,
    class_width: f32,
}

impl Widget for Row {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let index = self.index;
        self.class_width = self.shown.vars.with(|vars| {
            vars.get(index).map_or(0.0, |v| {
                cx.measure_text(&v.class, CLASS, f32::INFINITY).width
            })
        });
        constraints.max
    }

    fn paint(&self, painter: &mut Painter, size: Size) {
        let p = self.shown.palette.get();
        let size = Size::new(size.width - self.gutter.get(), size.height);
        let all = Rect::from_size(Point::ZERO, size);
        if self.selected.get() {
            painter.fill(all, 7.0, ink(p.accent_subtle));
        } else if self.state.hovered.get() {
            painter.fill(all, 7.0, ink(p.control_bg_hover));
        }
        self.shown.vars.with(|vars| {
            let Some(v) = vars.get(self.index) else {
                return;
            };
            let right = size.width - 8.0;
            let class = right - self.class_width;
            let line = |x0, y, x1| Rect::new(x0, y, x1, y + 16.0);
            painter.text(
                line(8.0, 5.0, class - 8.0),
                v.name.as_str(),
                NAME,
                ink(p.accent_text),
            );
            painter.text(
                line(class, 6.0, right),
                v.class.as_str(),
                CLASS,
                ink(p.text_tertiary),
            );
            painter.text(
                line(8.0, 22.0, right),
                v.summary.as_str(),
                SUMMARY,
                ink(p.text_secondary),
            );
        });
    }

    fn semantics(&self) -> Option<Semantics> {
        let says = self.shown.vars.with(|vars| {
            let v = vars.get(self.index)?;
            Some(format!("{}, {}", v.class, v.summary))
        });
        says.map(|s| Semantics::new(Role::Label).label(s))
    }
}

#[cfg(test)]
mod tests {
    use abaco_app::script::session::Session;
    use egui::{pos2, vec2, Context, Event, Modifiers, PointerButton, Pos2, RawInput, Shape};
    use nodalia_theme::{Accent, Mode};
    use nodui_kit_core::tree::Work;

    use super::*;

    const LIST: egui::Vec2 = vec2(320.0, 200.0);

    fn var(name: &str, class: &str, summary: &str) -> VarRow {
        VarRow {
            name: name.into(),
            class: class.into(),
            size: String::new(),
            summary: summary.into(),
        }
    }

    fn session(rows: usize) -> Session {
        let mut s = Session::new();
        s.vars = (0..rows)
            .map(|i| match i % 3 {
                0 => var(&format!("speed{i}"), "double", "12.5"),
                1 => var(&format!("matriz_{i}"), "double", "3x3 double"),
                _ => var(&format!("título{i}"), "char", "'años'"),
            })
            .collect();
        s
    }

    /// One of the two panels, in a window of its own.
    struct Stage {
        ctx: Context,
        look: Look,
        own: bool,
        view: Option<VarsView>,
        time: f64,
    }

    /// What is seen of a frame: each text with its place and colour, and each filled rectangle.
    #[derive(Debug, PartialEq)]
    struct Seen {
        texts: Vec<(String, [i32; 2], [u8; 4])>,
        fills: Vec<([i32; 4], [u8; 4])>,
        picked: Option<String>,
    }

    impl Stage {
        fn new(own: bool, mode: Mode) -> Stage {
            let ctx = Context::default();
            eng::install_fonts(&ctx);
            let look = Look::new(eng::palette(mode, Accent::Abaco));
            eng::apply(
                &ctx,
                &nodalia_theme::for_egui::Appearance {
                    mode,
                    ..Default::default()
                },
                false,
            );
            let mut stage = Stage {
                ctx,
                look,
                own,
                view: None,
                time: 0.0,
            };
            // The faces arrive with the first frame.
            stage.frame(&Session::new(), Vec::new());
            stage
        }

        fn frame(&mut self, s: &Session, events: Vec<Event>) -> Seen {
            self.time += 0.5;
            let input = RawInput {
                screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, LIST)),
                time: Some(self.time),
                events,
                ..RawInput::default()
            };
            let (look, own, view) = (&self.look, self.own, &mut self.view);
            let mut picked = None;
            let mut output = self.ctx.run_ui(input, |ui| {
                let one = if own {
                    let view = view.get_or_insert_with(|| VarsView::new(ui, look));
                    view.show(ui, look, LIST, &s.vars, s.selected_var.as_deref())
                } else {
                    crate::script_ui::variables(ui, look, s, LIST.y)
                };
                picked = picked.take().or(one);
            });
            output.textures_delta.clear();
            let mut seen = Seen {
                texts: Vec::new(),
                fills: Vec::new(),
                picked,
            };
            for clipped in &output.shapes {
                collect(&clipped.shape, clipped.clip_rect, &mut seen);
            }
            seen
        }

        fn settled(&mut self, s: &Session) -> Seen {
            for _ in 0..3 {
                self.frame(s, Vec::new());
            }
            self.frame(s, Vec::new())
        }
    }

    fn near(v: f32) -> i32 {
        v.round() as i32
    }

    fn collect(shape: &Shape, clip: egui::Rect, seen: &mut Seen) {
        match shape {
            Shape::Vec(all) => all.iter().for_each(|s| collect(s, clip, seen)),
            Shape::Text(t) if clip.intersects(t.visual_bounding_rect()) => {
                let ink = t.override_text_color.unwrap_or_else(|| {
                    let sections = &t.galley.job.sections;
                    match sections.first().map(|s| s.format.color) {
                        Some(c) if c != egui::Color32::PLACEHOLDER => c,
                        _ => t.fallback_color,
                    }
                });
                let at = t.pos + t.galley.rect.min.to_vec2();
                let text = t.galley.job.text.to_string();
                seen.texts
                    .push((text, [near(at.x), near(at.y)], ink.to_array()));
            }
            Shape::Rect(r) if r.fill.a() > 0 => {
                let b = r.rect;
                let at = [near(b.min.x), near(b.min.y), near(b.max.x), near(b.max.y)];
                seen.fills.push((at, r.fill.to_array()));
            }
            _ => {}
        }
    }

    fn click(at: Pos2) -> [Vec<Event>; 3] {
        let press = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        [
            vec![Event::PointerMoved(at)],
            vec![press(true)],
            vec![press(false)],
        ]
    }

    fn both(mode: Mode) -> (Stage, Stage) {
        (Stage::new(false, mode), Stage::new(true, mode))
    }

    #[test]
    fn it_looks_as_the_panel_drawn_with_egui() {
        for mode in [Mode::Light, Mode::Dark] {
            let (mut old, mut own) = both(mode);
            for rows in [0, 1, 4, 5, 30] {
                let mut s = session(rows);
                assert_eq!(old.settled(&s), own.settled(&s), "{rows} rows");
                s.selected_var = s.vars.first().map(|v| v.name.clone());
                assert_eq!(
                    old.settled(&s),
                    own.settled(&s),
                    "{rows} rows, one selected"
                );
            }
        }
    }

    #[test]
    fn updating_one_value_with_the_same_row_count_repaints_its_summary() {
        for mode in [Mode::Light, Mode::Dark] {
            let (mut old, mut own) = both(mode);
            let mut s = session(1);
            let before = own.settled(&s);
            assert_eq!(before, old.settled(&s));
            s.vars = vec![var("speed0", "double", "42.5")].into();
            let after = own.settled(&s);
            assert_eq!(after, old.settled(&s));
            assert_ne!(before.texts, after.texts);
            assert!(after.texts.iter().any(|(t, ..)| t == "42.5"));
            assert!(!after.texts.iter().any(|(t, ..)| t == "12.5"));
        }
    }

    #[test]
    fn hovering_and_clicking_do_the_same() {
        let (mut old, mut own) = both(Mode::Dark);
        let s = session(4);
        old.settled(&s);
        own.settled(&s);
        let [over, down, up] = click(pos2(60.0, 60.0));
        assert_eq!(old.frame(&s, over.clone()).picked, None);
        assert_eq!(own.frame(&s, over).picked, None);
        assert_eq!(old.settled(&s), own.settled(&s), "hovered");
        old.frame(&s, down.clone());
        own.frame(&s, down);
        let (a, b) = (old.frame(&s, up.clone()).picked, own.frame(&s, up).picked);
        assert!(a.is_some());
        assert_eq!(a, b);
    }

    #[test]
    fn scrolling_ends_in_the_same_place_with_the_same_bar() {
        let wheel = |source, y| Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, y),
            phase: egui::TouchPhase::Move,
            source,
            modifiers: Modifiers::NONE,
        };
        use egui::MouseWheelSource::{Trackpad, Wheel};
        for mode in [Mode::Light, Mode::Dark] {
            let (mut old, mut own) = both(mode);
            let s = session(30);
            // Never between two rows, where egui takes the closest one.
            let steps = [
                ("over the rows", Event::PointerMoved(pos2(60.0, 30.0))),
                ("a mouse wheel", wheel(Wheel, -130.0)),
                ("fingers", wheel(Trackpad, -200.0)),
                ("past the start and back", wheel(Trackpad, 5_000.0)),
                ("past the end and back", wheel(Trackpad, -5_000.0)),
                (
                    "over the bar",
                    Event::PointerMoved(pos2(LIST.x - 5.0, 60.0)),
                ),
                ("away", Event::PointerGone),
            ];
            for (what, event) in steps {
                old.frame(&s, vec![event.clone()]);
                own.frame(&s, vec![event]);
                for _ in 0..4 {
                    old.settled(&s);
                    own.settled(&s);
                }
                let (mut a, b) = (old.settled(&s), own.settled(&s));
                assert_eq!(a.fills.len(), b.fills.len(), "{mode:?}, {what}");
                for ((_, a), (_, b)) in a.fills.iter_mut().zip(&b.fills) {
                    // They fade the bar in another order, and round once more or once less.
                    if a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= 1) {
                        *a = *b;
                    }
                }
                assert_eq!(a, b, "{mode:?}, {what}");
            }
        }
    }

    #[test]
    fn only_what_changes_costs_something() {
        let mut own = Stage::new(true, Mode::Light);
        let mut s = session(10_000);
        own.settled(&s);
        let work = |stage: &Stage| stage.view.as_ref().map(|v| v.host.work());
        own.frame(&s, Vec::new());
        assert_eq!(work(&own), Some(Work::default()));
        s.selected_var = Some(s.vars[1].name.clone());
        own.frame(&s, Vec::new());
        let painted = Work {
            painted: 1,
            ..Work::default()
        };
        assert_eq!(work(&own), Some(painted));
    }

    #[test]
    fn a_long_name_leaves_the_class_alone() {
        let mut s = Session::new();
        s.vars = vec![var(&"nombre_largo".repeat(9), "double", "1")].into();
        let mut own = Stage::new(true, Mode::Light);
        let seen = own.settled(&s);
        assert!(seen.texts.iter().any(|(t, ..)| t == "double"), "{seen:?}");
    }
}
