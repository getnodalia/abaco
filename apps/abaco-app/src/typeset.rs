// SPDX-License-Identifier: MIT OR Apache-2.0
//! Draws a [`Node`]: fractions with their bar on the axis, raised and lowered marks, roots,
//! brackets as tall as what they hold and big operators. Text is laid out by egui; every piece is
//! placed from its baseline by the ink of its letters, so a formula sits as close as in print.

use std::sync::Arc;

use abaco_app::formula::{Node, Style};
use egui::epaint::{CubicBezierShape, PathShape};
use egui::text::{LayoutJob, TextFormat};
use egui::{pos2, vec2, Color32, FontFamily, FontId, Galley, Painter, Pos2, Rect, Shape, Stroke};

/// The face and colours of a formula.
#[derive(Clone)]
pub struct Pen {
    pub size: f32,
    pub family: FontFamily,
    pub ink: Color32,
    /// Units, and nothing else.
    pub unit: Color32,
}

impl Pen {
    fn sized(&self, size: f32) -> Pen {
        Pen {
            size,
            ..self.clone()
        }
    }

    /// The stroke of a fraction bar, a root or a bracket.
    fn line(&self) -> Stroke {
        Stroke::new((self.size * 0.072).max(1.0), self.ink)
    }
}

enum Item {
    /// A text, from the place of its row's top left.
    Text(Pos2, Arc<Galley>),
    Line(Pos2, Pos2, Stroke),
    Path(Vec<Pos2>, Stroke),
    Curve([Pos2; 4], Stroke),
}

impl Item {
    fn shift(&mut self, by: egui::Vec2) {
        match self {
            Item::Text(p, _) => *p += by,
            Item::Line(a, b, _) => {
                *a += by;
                *b += by;
            }
            Item::Path(points, _) => points.iter_mut().for_each(|p| *p += by),
            Item::Curve(points, _) => points.iter_mut().for_each(|p| *p += by),
        }
    }
}

/// A formula laid out, around the start of its baseline.
#[derive(Default)]
pub struct Laid {
    pub width: f32,
    /// Over and under the baseline.
    pub up: f32,
    pub down: f32,
    items: Vec<Item>,
}

impl Laid {
    pub fn height(&self) -> f32 {
        self.up + self.down
    }

    fn add(&mut self, mut other: Laid, dx: f32, dy: f32) {
        for item in &mut other.items {
            item.shift(vec2(dx, dy));
        }
        self.items.append(&mut other.items);
        self.up = self.up.max(other.up - dy);
        self.down = self.down.max(other.down + dy);
        self.width = self.width.max(dx + other.width);
    }

    /// Paints it with the start of its baseline at `at`.
    pub fn paint(&self, painter: &Painter, at: Pos2) {
        let by = at.to_vec2();
        for item in &self.items {
            match item {
                Item::Text(p, galley) => {
                    painter.galley(*p + by, Arc::clone(galley), Color32::PLACEHOLDER);
                }
                Item::Line(a, b, stroke) => {
                    painter.line_segment([*a + by, *b + by], *stroke);
                }
                Item::Path(points, stroke) => {
                    let points = points.iter().map(|p| *p + by).collect();
                    painter.add(Shape::Path(PathShape::line(points, *stroke)));
                }
                Item::Curve(points, stroke) => {
                    painter.add(CubicBezierShape::from_points_stroke(
                        points.map(|p| p + by),
                        false,
                        Color32::TRANSPARENT,
                        *stroke,
                    ));
                }
            }
        }
    }

    /// Paints it in `rect`: at its left and centred in its height.
    pub fn paint_in(&self, painter: &Painter, rect: Rect) {
        let y = rect.center().y + (self.up - self.down) / 2.0;
        self.paint(painter, pos2(rect.left(), y));
    }
}

/// Where the bar of a fraction is, over the baseline, as a part of the letter size.
const AXIS: f32 = 0.27;
/// How deep a formula is drawn before the rest is left out.
const MAX_DEPTH: usize = 60;

/// Lays `node` out.
pub fn layout(painter: &Painter, node: &Node, pen: &Pen) -> Laid {
    place(painter, node, pen, 0)
}

/// Lays `node` out to fit in `width`: smaller, down to two thirds, and then in several lines, each
/// starting at an operator.
pub fn fit(painter: &Painter, node: &Node, pen: &Pen, width: f32) -> Laid {
    let whole = layout(painter, node, pen);
    if whole.width <= width || width <= 0.0 {
        return whole;
    }
    let scale = (width / whole.width).max(0.72);
    let pen = pen.sized(pen.size * scale);
    let smaller = layout(painter, node, &pen);
    let Node::Row(items) = node else {
        return smaller;
    };
    if smaller.width <= width + 0.5 {
        return smaller;
    }
    let mut lines: Vec<Vec<Node>> = vec![Vec::new()];
    for item in items {
        let breaks = matches!(item, Node::Text(Style::Op, _));
        let current = lines.last().cloned().unwrap_or_default();
        if breaks && !current.is_empty() {
            let mut ahead = current.clone();
            // The piece that follows the operator has to fit too.
            let rest = items
                .iter()
                .skip_while(|n| !std::ptr::eq(*n, item))
                .skip(1)
                .take_while(|n| !matches!(n, Node::Text(Style::Op, _)));
            ahead.push(item.clone());
            ahead.extend(rest.cloned());
            let room = layout(painter, &Node::Row(ahead), &pen).width;
            if room > width && lines.len() < 12 {
                lines.push(Vec::new());
            }
        }
        if let Some(line) = lines.last_mut() {
            line.push(item.clone());
        }
    }
    let mut out = Laid::default();
    let mut y = 0.0;
    for (i, line) in lines.into_iter().enumerate() {
        let laid = layout(painter, &Node::Row(line), &pen);
        if i > 0 {
            y += laid.up + pen.size * 0.45;
        }
        let down = laid.down;
        out.add(laid, if i > 0 { pen.size * 1.4 } else { 0.0 }, y);
        y += down;
    }
    out
}

fn place(painter: &Painter, node: &Node, pen: &Pen, depth: usize) -> Laid {
    if depth > MAX_DEPTH {
        return letters(painter, "…", pen, false, pen.ink);
    }
    let next = depth + 1;
    let s = pen.size;
    match node {
        Node::Row(items) => {
            let mut out = Laid::default();
            let mut x = 0.0;
            for item in items {
                let laid = place(painter, item, pen, next);
                let width = laid.width;
                out.add(laid, x, 0.0);
                x += width;
            }
            out.width = x;
            out
        }
        Node::Text(style, text) => match style {
            Style::Var => letters(painter, text, pen, true, pen.ink),
            Style::Unit => letters(painter, text, pen, false, pen.unit),
            Style::Op => {
                let mut out = Laid::default();
                let laid = letters(painter, text, pen, false, pen.ink);
                let room = s * 0.24;
                let width = laid.width;
                out.add(laid, room, 0.0);
                out.width = width + room * 2.0;
                out
            }
            Style::Num | Style::Name | Style::Word => letters(painter, text, pen, false, pen.ink),
        },
        Node::Space(em) => Laid {
            width: em * s,
            ..Laid::default()
        },
        Node::Frac(top, bottom) => {
            let small = pen.sized((s * 0.9).max(9.0));
            let (a, b) = (
                place(painter, top, &small, next),
                place(painter, bottom, &small, next),
            );
            let width = a.width.max(b.width) + s * 0.24;
            let axis = -s * AXIS;
            let gap = s * 0.2;
            let mut out = Laid::default();
            let side = s * 0.1;
            let (ax, bx) = ((width - a.width) / 2.0, (width - b.width) / 2.0);
            let (ay, by) = (axis - gap - a.down, axis + gap + b.up);
            out.add(a, side + ax, ay);
            out.add(b, side + bx, by);
            out.items.push(Item::Line(
                pos2(side, axis),
                pos2(side + width, axis),
                pen.line(),
            ));
            out.width = width + side * 2.0;
            out
        }
        Node::Script { base, sub, sup } => {
            let small = pen.sized((s * 0.68).max(8.0));
            let base = place(painter, base, pen, next);
            let (up, down, x) = (base.up, base.down, base.width);
            let mut out = Laid::default();
            out.add(base, 0.0, 0.0);
            let x = x + s * 0.04;
            let mut width = x;
            let raised = sup.as_ref().map(|n| place(painter, n, &small, next));
            let lowered = sub.as_ref().map(|n| place(painter, n, &small, next));
            if let Some(laid) = raised {
                let y = -(up - laid.up * 0.42).max(s * 0.36 + laid.down);
                width = width.max(x + laid.width);
                out.add(laid, x, y);
            }
            if let Some(laid) = lowered {
                let y = (down + laid.up * 0.35).max(s * 0.2);
                width = width.max(x + laid.width);
                out.add(laid, x - s * 0.02, y);
            }
            out.width = width + s * 0.04;
            out
        }
        Node::Root { index, body } => {
            let body = place(painter, body, pen, next);
            let gap = s * 0.14;
            let (up, down) = (body.up.max(s * 0.55) + gap, body.down.max(s * 0.06));
            let index = index
                .as_ref()
                .map(|n| place(painter, n, &pen.sized((s * 0.55).max(8.0)), next));
            let lead = index
                .as_ref()
                .map_or(0.0, |i| (i.width - s * 0.18).max(0.0));
            let tick = s * 0.52;
            let mut out = Laid::default();
            let end = lead + tick + body.width + s * 0.1;
            let foot = down;
            out.items.push(Item::Path(
                vec![
                    pos2(lead, -s * 0.2),
                    pos2(lead + s * 0.12, -s * 0.27),
                    pos2(lead + s * 0.26, foot),
                    pos2(lead + tick - s * 0.08, -up),
                    pos2(end, -up),
                ],
                pen.line(),
            ));
            if let Some(i) = index {
                let y = -s * 0.42;
                out.add(i, 0.0, y);
            }
            out.add(body, lead + tick, 0.0);
            out.up = out.up.max(up + s * 0.05);
            out.down = out.down.max(foot);
            out.width = end + s * 0.06;
            out
        }
        Node::Fence { open, close, body } => {
            let body = place(painter, body, pen, next);
            // As far over the axis as under it, so that the marks look level.
            let axis = s * AXIS;
            let half = (body.up - axis).max(body.down + axis).max(s * 0.42) + s * 0.06;
            let (top, bottom) = (-axis - half, -axis + half);
            let mut out = Laid::default();
            let mut x = 0.0;
            x += mark(&mut out, open, x, top, bottom, pen, true);
            let width = body.width;
            out.add(body, x, 0.0);
            x += width;
            x += mark(&mut out, close, x, top, bottom, pen, false);
            out.up = out.up.max(-top);
            out.down = out.down.max(bottom);
            out.width = x;
            out
        }
        Node::Grid { rows, left } => {
            let small = pen.sized(if rows.len() > 1 { s * 0.92 } else { s });
            let cells: Vec<Vec<Laid>> = rows
                .iter()
                .map(|r| r.iter().map(|n| place(painter, n, &small, next)).collect())
                .collect();
            let columns = cells.iter().map(Vec::len).max().unwrap_or(0);
            let widths: Vec<f32> = (0..columns)
                .map(|c| {
                    cells
                        .iter()
                        .filter_map(|r| r.get(c))
                        .map(|l| l.width)
                        .fold(0.0, f32::max)
                })
                .collect();
            let (across, down) = (s * 0.75, s * 0.42);
            let sizes: Vec<(f32, f32)> = cells
                .iter()
                .map(|r| {
                    r.iter().fold((s * 0.5, s * 0.08), |(u, d), l| {
                        (u.max(l.up), d.max(l.down))
                    })
                })
                .collect();
            let height: f32 = sizes.iter().map(|(u, d)| u + d).sum::<f32>()
                + down * sizes.len().saturating_sub(1) as f32;
            let mut y = -s * AXIS - height / 2.0;
            let mut out = Laid::default();
            for (row, (u, d)) in cells.into_iter().zip(sizes) {
                let mut x = 0.0;
                for (laid, width) in row.into_iter().zip(&widths) {
                    let inset = if *left {
                        0.0
                    } else {
                        (width - laid.width) / 2.0
                    };
                    out.add(laid, x + inset, y + u);
                    x += width + across;
                }
                y += u + d + down;
            }
            out.width = widths.iter().sum::<f32>() + across * columns.saturating_sub(1) as f32;
            out
        }
        Node::Big { op, under, over } => {
            let small = pen.sized((s * 0.66).max(8.0));
            let under = under.as_ref().map(|n| place(painter, n, &small, next));
            let over = over.as_ref().map(|n| place(painter, n, &small, next));
            let mut out = Laid::default();
            if *op == "∫" {
                let sign = letters(painter, op, &pen.sized(s * 1.75), false, pen.ink);
                // The sign is centred on the axis.
                let dy = (sign.up - sign.down) / 2.0 - s * AXIS;
                let (up, down, width) = (sign.up - dy, sign.down + dy, sign.width);
                out.add(sign, 0.0, dy);
                let mut end = width;
                if let Some(l) = over {
                    let y = -up + l.up * 0.7;
                    end = end.max(width + l.width);
                    out.add(l, width + s * 0.02, y);
                }
                if let Some(l) = under {
                    let y = down + l.down * 0.3;
                    end = end.max(width - s * 0.12 + l.width);
                    out.add(l, width - s * 0.12, y);
                }
                out.width = end + s * 0.04;
                return out;
            }
            let word = *op == "lim";
            let sign = if word {
                letters(painter, op, pen, false, pen.ink)
            } else {
                letters(painter, op, &pen.sized(s * 1.45), false, pen.ink)
            };
            let width = [Some(&sign), under.as_ref(), over.as_ref()]
                .into_iter()
                .flatten()
                .map(|l| l.width)
                .fold(0.0, f32::max);
            let dy = if word {
                0.0
            } else {
                (sign.up - sign.down) / 2.0 - s * AXIS
            };
            let (up, down) = (sign.up - dy, sign.down + dy);
            let x = (width - sign.width) / 2.0;
            out.add(sign, x, dy);
            if let Some(l) = over {
                let (x, y) = ((width - l.width) / 2.0, -up - s * 0.14 - l.down);
                out.add(l, x, y);
            }
            if let Some(l) = under {
                let (x, y) = ((width - l.width) / 2.0, down + s * 0.16 + l.up);
                out.add(l, x, y);
            }
            out.width = width;
            out
        }
    }
}

/// A bracket from `top` to `bottom`. Returns the room it takes.
fn mark(out: &mut Laid, mark: &str, x: f32, top: f32, bottom: f32, pen: &Pen, open: bool) -> f32 {
    let s = pen.size;
    let line = pen.line();
    let height = bottom - top;
    let (width, side) = (s * 0.2 + height * 0.035, s * 0.09);
    // From the outer edge to the inner one.
    let (outer, inner) = if open {
        (x + side, x + side + width)
    } else {
        (x + side + width, x + side)
    };
    let mid = (top + bottom) / 2.0;
    match mark {
        "" => return 0.0,
        "(" | ")" => {
            let bend = outer + (outer - inner) * 0.28;
            out.items.push(Item::Curve(
                [
                    pos2(inner, top),
                    pos2(bend, top + height * 0.27),
                    pos2(bend, bottom - height * 0.27),
                    pos2(inner, bottom),
                ],
                line,
            ));
        }
        "[" | "]" | "⌊" | "⌋" | "⌈" | "⌉" => {
            let mut points = Vec::with_capacity(4);
            if !matches!(mark, "⌊" | "⌋") {
                points.push(pos2(inner, top));
            }
            points.push(pos2(outer, top));
            points.push(pos2(outer, bottom));
            if !matches!(mark, "⌈" | "⌉") {
                points.push(pos2(inner, bottom));
            }
            out.items.push(Item::Path(points, line));
        }
        "{" | "}" => {
            let waist = (outer + inner) / 2.0;
            for (end, sign) in [(top, 1.0), (bottom, -1.0)] {
                let half = height / 2.0;
                out.items.push(Item::Curve(
                    [
                        pos2(inner, end),
                        pos2(waist, end),
                        pos2(waist, end + sign * half * 0.25),
                        pos2(waist, end + sign * half * 0.5),
                    ],
                    line,
                ));
                out.items.push(Item::Curve(
                    [
                        pos2(waist, end + sign * half * 0.5),
                        pos2(waist, mid - sign * half * 0.18),
                        pos2(waist, mid),
                        pos2(outer, mid),
                    ],
                    line,
                ));
            }
        }
        _ => {
            let at = x + side + line.width;
            out.items
                .push(Item::Line(pos2(at, top), pos2(at, bottom), line));
            if mark == "‖" {
                let at = at + s * 0.16;
                out.items
                    .push(Item::Line(pos2(at, top), pos2(at, bottom), line));
                return side * 2.0 + s * 0.16 + line.width * 2.0;
            }
            return side * 2.0 + line.width * 2.0;
        }
    }
    width + side * 1.6
}

/// A run of letters, from its baseline.
fn letters(painter: &Painter, text: &str, pen: &Pen, italics: bool, ink: Color32) -> Laid {
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    job.append(
        text,
        0.0,
        TextFormat {
            font_id: FontId::new(pen.size, pen.family.clone()),
            color: ink,
            italics,
            ..TextFormat::default()
        },
    );
    let galley = painter.layout_job(job);
    let Some(row) = galley.rows.first() else {
        return Laid::default();
    };
    let (mut up, mut down) = (pen.size * 0.5, pen.size * 0.02);
    let mut baseline = 0.0;
    for glyph in &row.glyphs {
        baseline = glyph.pos.y;
        if !glyph.uv_rect.is_nothing() {
            let top = glyph.uv_rect.offset.y;
            up = up.max(-top);
            down = down.max(top + glyph.uv_rect.size.y);
        }
    }
    let baseline = baseline + row.pos.y;
    // Slanted letters lean over what follows them.
    let lean = if italics { pen.size * 0.05 } else { 0.0 };
    Laid {
        width: galley.size().x + lean,
        up,
        down,
        items: vec![Item::Text(pos2(0.0, -baseline), galley)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_painter(test: impl Fn(&Painter)) {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| test(ui.painter()));
        out.textures_delta.clear();
    }

    fn pen() -> Pen {
        Pen {
            size: 18.0,
            family: FontFamily::Proportional,
            ink: Color32::BLACK,
            unit: Color32::RED,
        }
    }

    fn num(s: &str) -> Node {
        Node::Text(Style::Num, s.to_owned())
    }

    #[test]
    fn a_fraction_is_taller_than_its_parts_and_as_wide_as_the_widest() {
        with_painter(|p| {
            let one = layout(p, &num("12"), &pen());
            let long = layout(p, &num("123456"), &pen());
            let f = Node::Frac(Box::new(num("12")), Box::new(num("123456")));
            let f = layout(p, &f, &pen());
            assert!(f.height() > one.height() * 1.8, "{}", f.height());
            assert!(f.width > long.width * 0.85 && f.width < long.width * 1.5);
        });
    }

    #[test]
    fn a_power_goes_up_and_a_subscript_down() {
        with_painter(|p| {
            let base = layout(p, &num("x"), &pen());
            let script = |sub: bool| {
                let part = Some(Box::new(num("2")));
                let node = Node::Script {
                    base: Box::new(num("x")),
                    sub: part.clone().filter(|_| sub),
                    sup: part.filter(|_| !sub),
                };
                layout(p, &node, &pen())
            };
            assert!(script(false).up > base.up && script(false).down <= base.down + 0.01);
            assert!(script(true).down > base.down && script(true).up <= base.up + 0.01);
        });
    }

    #[test]
    fn a_long_sum_shrinks_and_then_takes_more_lines() {
        with_painter(|p| {
            let mut row = Vec::new();
            for i in 0..30 {
                if i > 0 {
                    row.push(Node::Text(Style::Op, "+".into()));
                }
                row.push(num("1234"));
            }
            let node = Node::Row(row);
            let whole = layout(p, &node, &pen());
            let laid = fit(p, &node, &pen(), 300.0);
            assert!(laid.width <= 300.0 + 30.0, "{}", laid.width);
            assert!(laid.height() > whole.height() * 3.0);
        });
    }

    #[test]
    fn a_formula_too_deep_ends_instead_of_overflowing() {
        with_painter(|p| {
            let mut node = num("1");
            for _ in 0..500 {
                node = Node::Root {
                    index: None,
                    body: Box::new(node),
                };
            }
            assert!(layout(p, &node, &pen()).width.is_finite());
        });
    }
}
