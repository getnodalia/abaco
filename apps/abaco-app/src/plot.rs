// SPDX-License-Identifier: MIT OR Apache-2.0
//! The chart and the table on the page of a document: what `plot` and `table` give.

use abaco_app::formula::{Node, Style};
use abaco_app::i18n::trf;
use abaco_app::reading::{Column, Data};
use abaco_app::region;
use egui::{pos2, vec2, Align2, Color32, FontFamily, FontId, Rect, Sense, Shape, Stroke, Ui};
use nodalia_theme::engineering::{self as eng, chart, Look};
use nodalia_theme::for_egui::color;
use nodalia_units::format_sig;

use crate::style;
use crate::typeset::{self, Pen};

/// The most rows a table shows on the page.
const MAX_ROWS: usize = 60;

/// Where a figure is drawn and what is said about it.
pub struct Room<'a> {
    pub look: &'a Look,
    pub zoom: f32,
    pub note: &'a str,
}

impl Room<'_> {
    fn font(&self, size: f32) -> FontId {
        FontId::new(size * self.zoom, FontFamily::Proportional)
    }

    fn faint(&self) -> Color32 {
        color(self.look.palette.text_tertiary)
    }

    /// The name of a column with its unit: `y (mm)`.
    fn head(&self, ui: &Ui, column: &Column, ink: Color32) -> typeset::Laid {
        let mut row = vec![column.head.clone()];
        if !column.unit.is_empty() {
            row.push(Node::Space(0.3));
            row.push(Node::Text(Style::Unit, format!("({})", column.unit)));
        }
        let pen = Pen {
            size: 13.0 * self.zoom,
            family: FontFamily::Proportional,
            ink,
            unit: self.faint(),
        };
        typeset::layout(ui.painter(), &Node::Row(row), &pen)
    }
}

fn number(v: f64, digits: usize) -> String {
    if v.is_finite() {
        region::shown(&format_sig(v, digits)).replace('-', "−")
    } else {
        "–".to_owned()
    }
}

/// The curves of a `plot`, with what is under the pointer.
pub fn chart(ui: &mut Ui, room: &Room, data: &Data) {
    let Some((x, curves)) = data.columns.split_first() else {
        return;
    };
    let z = room.zoom;
    let p = &room.look.palette;
    let (rect, resp) =
        ui.allocate_exact_size(vec2(ui.available_width(), 236.0 * z), Sense::hover());
    let painter = ui
        .painter()
        .with_clip_rect(rect.expand(4.0).intersect(ui.clip_rect()));
    let label = room.font(11.5);
    let faint = room.faint();
    // What each curve is, over the chart; the comment of the cell, at the right.
    let mut at = rect.left() + 46.0 * z;
    let set = style::get(ui.ctx()).line_colours;
    let ink = |i: usize| style::line_colour(room.look, set, i);
    let head_y = rect.top() + 12.0 * z;
    for (i, c) in curves.iter().enumerate() {
        if curves.len() > 1 {
            painter.line_segment(
                [
                    pos2(at, head_y - 4.0 * z),
                    pos2(at + 14.0 * z, head_y - 4.0 * z),
                ],
                Stroke::new(2.0, ink(i)),
            );
            at += 20.0 * z;
        }
        let laid = room.head(ui, c, color(p.text_secondary));
        laid.paint(&painter, pos2(at, head_y));
        at += laid.width + 18.0 * z;
    }
    if !room.note.is_empty() {
        let words = painter.layout(
            room.note.to_owned(),
            room.font(12.5),
            faint,
            (rect.right() - at).max(40.0),
        );
        if words.rows.len() == 1 {
            let at = pos2(rect.right() - 4.0 - words.size().x, rect.top());
            painter.galley(at, words, faint);
        }
    }
    let plot = Rect::from_min_max(
        pos2(rect.left() + 46.0 * z, rect.top() + 24.0 * z),
        pos2(rect.right() - 6.0, rect.bottom() - 38.0 * z),
    );
    let Some((x0, x1)) = chart::padded_range(x.values.iter().copied(), 0.0) else {
        return;
    };
    let all = curves.iter().flat_map(|c| c.values.iter().copied());
    let Some((y0, y1)) = chart::padded_range(all, 0.04) else {
        return;
    };
    let to = |x: f64, y: f64| {
        pos2(
            plot.left() + ((x - x0) / (x1 - x0)) as f32 * plot.width(),
            plot.bottom() - ((y - y0) / (y1 - y0)) as f32 * plot.height(),
        )
    };
    let grid = Stroke::new(1.0, color(p.border_subtle));
    for v in chart::linear_ticks(y0, y1, 4) {
        let y = to(x0, v).y;
        if !plot.y_range().expand(1.0).contains(y) {
            continue;
        }
        painter.hline(plot.x_range(), y, grid);
        painter.text(
            pos2(plot.left() - 8.0 * z, y),
            Align2::RIGHT_CENTER,
            number(v, 4),
            label.clone(),
            faint,
        );
    }
    for v in chart::linear_ticks(x0, x1, 6) {
        let x = to(v, y0).x;
        if !plot.x_range().expand(1.0).contains(x) {
            continue;
        }
        painter.text(
            pos2(x, plot.bottom() + 5.0 * z),
            Align2::CENTER_TOP,
            number(v, 4),
            label.clone(),
            faint,
        );
    }
    let laid = room.head(ui, x, color(p.text_secondary));
    laid.paint(
        &painter,
        pos2(plot.center().x - laid.width / 2.0, rect.bottom() - 6.0 * z),
    );
    let zero = to(x0, 0f64.clamp(y0, y1)).y;
    for (i, c) in curves.iter().enumerate() {
        let points: Vec<egui::Pos2> = x
            .values
            .iter()
            .zip(&c.values)
            .filter(|(x, y)| x.is_finite() && y.is_finite())
            .map(|(x, y)| to(*x, *y))
            .collect();
        if curves.len() == 1 {
            // One curve is filled down to zero, a strip for each step.
            let mut mesh = egui::Mesh::default();
            let fill = ink(i).gamma_multiply(0.09);
            for pair in points.windows(2) {
                let [a, b] = pair else { continue };
                let n = mesh.vertices.len() as u32;
                for q in [*a, *b, pos2(b.x, zero), pos2(a.x, zero)] {
                    mesh.colored_vertex(q, fill);
                }
                mesh.add_triangle(n, n + 1, n + 2);
                mesh.add_triangle(n, n + 2, n + 3);
            }
            painter.add(Shape::mesh(mesh));
        }
        painter.add(Shape::line(points, Stroke::new(2.0, ink(i))));
    }
    // What is under the pointer.
    let hover = resp.hover_pos().filter(|h| plot.expand(4.0).contains(*h));
    let Some(h) = hover else {
        return;
    };
    let want = x0 + f64::from((h.x - plot.left()) / plot.width()) * (x1 - x0);
    let Some(i) = (0..x.values.len()).min_by(|a, b| {
        let d = |i: &usize| x.values.get(*i).map_or(f64::INFINITY, |v| (v - want).abs());
        d(a).total_cmp(&d(b))
    }) else {
        return;
    };
    let Some(&vx) = x.values.get(i) else { return };
    let mut text = with_unit(vx, &x.unit);
    let px = to(vx, y0).x;
    painter.extend(Shape::dashed_line(
        &[pos2(px, plot.top()), pos2(px, plot.bottom())],
        Stroke::new(1.0, faint),
        4.0,
        3.0,
    ));
    for (k, c) in curves.iter().enumerate() {
        let Some(&vy) = c.values.get(i).filter(|v| v.is_finite()) else {
            continue;
        };
        painter.circle(
            to(vx, vy),
            4.5,
            color(p.surface_panel),
            Stroke::new(2.0, ink(k)),
        );
        text.push_str("   ");
        if curves.len() > 1 {
            text.push_str(&c.name);
            text.push(' ');
        }
        text.push_str(&with_unit(vy, &c.unit));
    }
    let words = painter.layout_no_wrap(text, eng::value_font(), color(p.text_primary));
    let size = words.size() + vec2(20.0, 12.0);
    let left = if px + 14.0 + size.x > plot.right() {
        px - 14.0 - size.x
    } else {
        px + 14.0
    };
    let bubble = Rect::from_min_size(
        pos2(left, (h.y - size.y - 8.0).clamp(plot.top(), plot.bottom())),
        size,
    );
    painter.rect(
        bubble,
        7.0,
        color(p.surface_raised),
        Stroke::new(1.0, color(p.border_default)),
        egui::StrokeKind::Inside,
    );
    painter.galley(bubble.min + vec2(10.0, 6.0), words, color(p.text_primary));
}

fn with_unit(v: f64, unit: &str) -> String {
    format!("{} {unit}", number(v, 4)).trim_end().to_owned()
}

/// The rows of a `table`.
pub fn table(ui: &mut Ui, room: &Room, data: &Data) {
    let z = room.zoom;
    let p = &room.look.palette;
    let columns = data.columns.len().max(1) as f32;
    let width = (ui.available_width() / columns).min(150.0 * z);
    let (row, head) = (25.0 * z, 28.0 * z);
    let count = data.columns.first().map_or(0, |c| c.values.len());
    let shown = count.min(MAX_ROWS);
    let size = vec2(width * columns, head + row * shown as f32);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter().clone();
    let line = Stroke::new(1.0, color(p.border_subtle));
    let font = FontId::monospace(13.0 * z);
    for (c, column) in data.columns.iter().enumerate() {
        let right = rect.left() + width * (c as f32 + 1.0) - 12.0 * z;
        let laid = room.head(ui, column, color(p.text_primary));
        laid.paint(&painter, pos2(right - laid.width, rect.top() + head * 0.64));
        for (r, v) in column.values.iter().take(shown).enumerate() {
            let y = rect.top() + head + row * (r as f32 + 0.5);
            if !ui.clip_rect().y_range().expand(row).contains(y) {
                continue;
            }
            let ink = if c == 0 {
                p.text_secondary
            } else {
                p.text_primary
            };
            painter.text(
                pos2(right, y),
                Align2::RIGHT_CENTER,
                number(*v, 5),
                font.clone(),
                color(ink),
            );
        }
    }
    painter.hline(
        rect.x_range(),
        rect.top() + head,
        Stroke::new(1.0, color(p.border_default)),
    );
    for r in 1..shown {
        painter.hline(rect.x_range(), rect.top() + head + row * r as f32, line);
    }
    let mut said = room.note.to_owned();
    if shown < count {
        said = format!(
            "{said} {}",
            trf("{} more rows", &[&(count - shown).to_string()])
        );
    }
    if !said.trim().is_empty() {
        ui.add_space(4.0 * z);
        ui.label(
            egui::RichText::new(said.trim())
                .font(room.font(12.5))
                .color(room.faint()),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_have_a_real_minus_and_no_infinities() {
        assert_eq!(number(-2.5, 4), "−2.5");
        assert_eq!(number(f64::NAN, 4), "–");
        assert_eq!(with_unit(3.0, ""), "3");
    }
}
