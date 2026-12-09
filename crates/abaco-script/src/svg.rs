// SPDX-License-Identifier: MIT OR Apache-2.0
//! A figure as an SVG document, drawn from the same recorded data and the same arithmetic
//! (`plotmath`) as the window's figure panel, so `abaco script` can write a picture with no
//! display. Two-dimensional axes are drawn in full (lines, markers, stems, stairs, bars,
//! histograms, flat surfaces, grid, legend, logarithmic axes). A three-dimensional axes is not
//! drawn: its cell says so instead of showing something wrong.

use crate::plot::{Axes, Figure, Kind, Series};
use crate::plotmath::{
    cycle_slot, grid_cell, is_3d, log_ticks, nice_ticks, ranges, tick_text, unit, Dash, Hue,
    LineSpec, Marker, Range,
};
use std::fmt::Write as _;

/// Smallest and largest picture, in pixels, so a bad request cannot make a huge document.
pub const MIN_SIZE: u32 = 200;
pub const MAX_SIZE: u32 = 8_000;

/// The most points drawn for one series; longer ones are thinned evenly.
const MAX_POINTS: usize = 5_000;

const INK: &str = "#1f2430";
const MUTED: &str = "#6b7280";
const GRID: &str = "#e3e6ec";
const CYCLE: [&str; 6] = [
    "#a23b72", "#d1495b", "#2e8b57", "#d98e04", "#2f6fb0", "#6b7280",
];

fn hue_hex(h: Hue) -> &'static str {
    match h {
        Hue::Red => "#d1495b",
        Hue::Green => "#2e8b57",
        Hue::Blue => "#2f6fb0",
        Hue::Cyan => "#1a9bb0",
        Hue::Magenta => "#a23b72",
        Hue::Yellow => "#d98e04",
        Hue::Black => INK,
        Hue::White => "#9aa1ad",
    }
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c if c.is_control() && c != ' ' => {}
            c => out.push(c),
        }
    }
    out
}

/// Where a plot area sits in the picture.
#[derive(Clone, Copy)]
struct Area {
    left: f64,
    top: f64,
    width: f64,
    height: f64,
}

impl Area {
    fn x(&self, u: f64) -> f64 {
        self.left + u * self.width
    }
    fn y(&self, u: f64) -> f64 {
        self.top + (1.0 - u) * self.height
    }
    fn bottom(&self) -> f64 {
        self.top + self.height
    }
    fn right(&self) -> f64 {
        self.left + self.width
    }
}

struct Scale {
    x: Range,
    y: Range,
    xlog: bool,
    ylog: bool,
    area: Area,
}

impl Scale {
    fn point(&self, x: f64, y: f64) -> Option<(f64, f64)> {
        let (ux, uy) = (unit(x, self.x, self.xlog), unit(y, self.y, self.ylog));
        (ux.is_finite() && uy.is_finite()).then(|| (self.area.x(ux), self.area.y(uy)))
    }
}

/// Renders `figure` as an SVG document of `width` × `height` pixels (clamped to
/// [`MIN_SIZE`]..=[`MAX_SIZE`]).
pub fn figure_svg(figure: &Figure, width: u32, height: u32) -> String {
    let width = width.clamp(MIN_SIZE, MAX_SIZE);
    let height = height.clamp(MIN_SIZE, MAX_SIZE);
    let rows = figure.rows.max(1);
    let cols = figure.cols.max(1);
    let mut out = String::new();
    let _ = write!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" \
         viewBox=\"0 0 {width} {height}\" font-family=\"Inter, Helvetica, Arial, sans-serif\" \
         font-size=\"12\">\n<rect width=\"{width}\" height=\"{height}\" fill=\"#ffffff\"/>\n"
    );
    let cell_w = f64::from(width) / cols as f64;
    let cell_h = f64::from(height) / rows as f64;
    for (index, axes) in figure.axes.iter().enumerate() {
        let (row, col) = grid_cell(index, cols);
        if row >= rows {
            continue;
        }
        draw_axes(
            &mut out,
            axes,
            col as f64 * cell_w,
            row as f64 * cell_h,
            cell_w,
            cell_h,
        );
    }
    out.push_str("</svg>\n");
    out
}

fn text(out: &mut String, x: f64, y: f64, anchor: &str, fill: &str, size: u32, body: &str) {
    let _ = writeln!(
        out,
        "<text x=\"{x:.2}\" y=\"{y:.2}\" text-anchor=\"{anchor}\" fill=\"{fill}\" \
         font-size=\"{size}\">{}</text>",
        escape(body)
    );
}

fn draw_axes(out: &mut String, axes: &Axes, ox: f64, oy: f64, w: f64, h: f64) {
    let area = Area {
        left: ox + 58.0,
        top: oy + if axes.title.is_empty() { 14.0 } else { 34.0 },
        width: (w - 58.0 - 18.0).max(10.0),
        height: (h - 34.0 - 46.0).max(10.0),
    };
    if !axes.title.is_empty() {
        text(
            out,
            area.left + area.width / 2.0,
            oy + 22.0,
            "middle",
            INK,
            14,
            &axes.title,
        );
    }
    let _ = writeln!(
        out,
        "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"none\" \
         stroke=\"{MUTED}\"/>",
        area.left, area.top, area.width, area.height
    );
    if is_3d(axes) {
        text(
            out,
            area.left + area.width / 2.0,
            area.top + area.height / 2.0,
            "middle",
            MUTED,
            13,
            "3-D axes are not exported to SVG",
        );
        return;
    }
    let Some((rx, ry)) = ranges(axes) else {
        text(
            out,
            area.left + area.width / 2.0,
            area.top + area.height / 2.0,
            "middle",
            MUTED,
            13,
            "Nothing to draw",
        );
        return;
    };
    let (rx, ry) = if axes.equal && !axes.xlog && !axes.ylog {
        crate::plotmath::equalize(rx, ry, area.width, area.height)
    } else {
        (rx, ry)
    };
    let scale = Scale {
        x: rx,
        y: ry,
        xlog: axes.xlog,
        ylog: axes.ylog,
        area,
    };
    ticks(out, axes, &scale);
    let _ = writeln!(
        out,
        "<clipPath id=\"c{}\"><rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" \
         height=\"{:.2}\"/></clipPath>\n<g clip-path=\"url(#c{})\">",
        clip_id(ox, oy),
        area.left,
        area.top,
        area.width,
        area.height,
        clip_id(ox, oy)
    );
    for surface in &axes.surfaces {
        heat_map(out, &scale, surface);
    }
    let palette = colours(axes);
    for (series, colour) in axes.series.iter().zip(&palette) {
        draw_series(out, &scale, series, colour);
    }
    out.push_str("</g>\n");
    if !axes.xlabel.is_empty() {
        text(
            out,
            area.left + area.width / 2.0,
            area.bottom() + 38.0,
            "middle",
            INK,
            12,
            &axes.xlabel,
        );
    }
    if !axes.ylabel.is_empty() {
        let (cx, cy) = (ox + 14.0, area.top + area.height / 2.0);
        let _ = writeln!(
            out,
            "<text transform=\"translate({cx:.2} {cy:.2}) rotate(-90)\" text-anchor=\"middle\" \
             fill=\"{INK}\" font-size=\"12\">{}</text>",
            escape(&axes.ylabel)
        );
    }
    if axes.legend {
        legend(out, axes, &scale, &palette);
    }
}

/// A short id for a cell's clip path, unique per cell.
fn clip_id(ox: f64, oy: f64) -> String {
    format!("{}_{}", ox.round() as i64, oy.round() as i64)
}

fn ticks(out: &mut String, axes: &Axes, s: &Scale) {
    let xs = if axes.xlog {
        log_ticks(s.x.lo, s.x.hi)
    } else {
        nice_ticks(
            s.x.lo,
            s.x.hi,
            ((s.area.width / 90.0) as usize).clamp(2, 10),
        )
    };
    let ys = if axes.ylog {
        log_ticks(s.y.lo, s.y.hi)
    } else {
        nice_ticks(
            s.y.lo,
            s.y.hi,
            ((s.area.height / 55.0) as usize).clamp(2, 10),
        )
    };
    for v in xs {
        let u = unit(v, s.x, s.xlog);
        if !u.is_finite() || !(0.0..=1.0).contains(&u) {
            continue;
        }
        let x = s.area.x(u);
        if axes.grid {
            let _ = writeln!(
                out,
                "<line x1=\"{x:.2}\" y1=\"{:.2}\" x2=\"{x:.2}\" y2=\"{:.2}\" stroke=\"{GRID}\"/>",
                s.area.top,
                s.area.bottom()
            );
        }
        let _ = writeln!(
            out,
            "<line x1=\"{x:.2}\" y1=\"{:.2}\" x2=\"{x:.2}\" y2=\"{:.2}\" stroke=\"{MUTED}\"/>",
            s.area.bottom(),
            s.area.bottom() + 4.0
        );
        text(
            out,
            x,
            s.area.bottom() + 18.0,
            "middle",
            MUTED,
            11,
            &tick_text(v),
        );
    }
    for v in ys {
        let u = unit(v, s.y, s.ylog);
        if !u.is_finite() || !(0.0..=1.0).contains(&u) {
            continue;
        }
        let y = s.area.y(u);
        if axes.grid {
            let _ = writeln!(
                out,
                "<line x1=\"{:.2}\" y1=\"{y:.2}\" x2=\"{:.2}\" y2=\"{y:.2}\" stroke=\"{GRID}\"/>",
                s.area.left,
                s.area.right()
            );
        }
        let _ = writeln!(
            out,
            "<line x1=\"{:.2}\" y1=\"{y:.2}\" x2=\"{:.2}\" y2=\"{y:.2}\" stroke=\"{MUTED}\"/>",
            s.area.left - 4.0,
            s.area.left
        );
        text(
            out,
            s.area.left - 8.0,
            y + 4.0,
            "end",
            MUTED,
            11,
            &tick_text(v),
        );
    }
}

/// The colour of each series: the one its specification names, else its place in the cycle.
fn colours(axes: &Axes) -> Vec<&'static str> {
    axes.series
        .iter()
        .enumerate()
        .map(|(i, s)| {
            LineSpec::parse(&s.spec)
                .hue
                .map_or_else(|| CYCLE[cycle_slot(axes, i) % CYCLE.len()], hue_hex)
        })
        .collect()
}

fn dash_attr(d: Dash) -> &'static str {
    match d {
        Dash::Dashed => " stroke-dasharray=\"8 5\"",
        Dash::Dotted => " stroke-dasharray=\"2 4\"",
        Dash::DashDot => " stroke-dasharray=\"10 4 2 4\"",
        Dash::Solid | Dash::None => "",
    }
}

/// The points of a series that can be placed, `None` where one cannot (a gap in the line).
fn points(s: &Scale, series: &Series) -> Vec<Option<(f64, f64)>> {
    let n = series.x.len().min(series.y.len());
    let step = n.div_ceil(MAX_POINTS).max(1);
    (0..n)
        .step_by(step)
        .map(|i| s.point(series.x[i], series.y[i]))
        .collect()
}

fn polyline(out: &mut String, runs: &[Option<(f64, f64)>], colour: &str, dash: &str) {
    let mut run: Vec<(f64, f64)> = Vec::new();
    let flush = |out: &mut String, run: &mut Vec<(f64, f64)>| {
        if run.len() >= 2 {
            let pts: Vec<String> = run.iter().map(|(x, y)| format!("{x:.2},{y:.2}")).collect();
            let _ = writeln!(
                out,
                "<polyline points=\"{}\" fill=\"none\" stroke=\"{colour}\" stroke-width=\"1.8\" \
                 stroke-linejoin=\"round\"{dash}/>",
                pts.join(" ")
            );
        }
        run.clear();
    };
    for p in runs {
        match p {
            Some(p) => run.push(*p),
            None => flush(out, &mut run),
        }
    }
    flush(out, &mut run);
}

fn marker(out: &mut String, (x, y): (f64, f64), m: Marker, colour: &str) {
    let r = 3.6;
    match m {
        Marker::Circle => {
            let _ = writeln!(
                out,
                "<circle cx=\"{x:.2}\" cy=\"{y:.2}\" r=\"{r}\" fill=\"#ffffff\" stroke=\"{colour}\" \
                 stroke-width=\"1.5\"/>"
            );
        }
        Marker::Point => {
            let _ = writeln!(
                out,
                "<circle cx=\"{x:.2}\" cy=\"{y:.2}\" r=\"2\" fill=\"{colour}\"/>"
            );
        }
        Marker::Square => {
            let _ = writeln!(
                out,
                "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"#ffffff\" \
                 stroke=\"{colour}\" stroke-width=\"1.5\"/>",
                x - r,
                y - r,
                2.0 * r,
                2.0 * r
            );
        }
        Marker::Diamond => {
            let _ = writeln!(
                out,
                "<polygon points=\"{x:.2},{:.2} {:.2},{y:.2} {x:.2},{:.2} {:.2},{y:.2}\" \
                 fill=\"#ffffff\" stroke=\"{colour}\" stroke-width=\"1.5\"/>",
                y - r - 1.0,
                x + r + 1.0,
                y + r + 1.0,
                x - r - 1.0
            );
        }
        Marker::Up => {
            let _ = writeln!(
                out,
                "<polygon points=\"{x:.2},{:.2} {:.2},{:.2} {:.2},{:.2}\" fill=\"#ffffff\" \
                 stroke=\"{colour}\" stroke-width=\"1.5\"/>",
                y - r - 1.0,
                x + r + 1.0,
                y + r,
                x - r - 1.0,
                y + r
            );
        }
        Marker::Down => {
            let _ = writeln!(
                out,
                "<polygon points=\"{x:.2},{:.2} {:.2},{:.2} {:.2},{:.2}\" fill=\"#ffffff\" \
                 stroke=\"{colour}\" stroke-width=\"1.5\"/>",
                y + r + 1.0,
                x + r + 1.0,
                y - r,
                x - r - 1.0,
                y - r
            );
        }
        Marker::Plus | Marker::Cross | Marker::Star => {
            let mut path = String::new();
            if matches!(m, Marker::Plus | Marker::Star) {
                let _ = write!(
                    path,
                    "M{:.2} {y:.2}H{:.2}M{x:.2} {:.2}V{:.2}",
                    x - r,
                    x + r,
                    y - r,
                    y + r
                );
            }
            if matches!(m, Marker::Cross | Marker::Star) {
                let d = r * 0.75;
                let _ = write!(
                    path,
                    "M{:.2} {:.2}L{:.2} {:.2}M{:.2} {:.2}L{:.2} {:.2}",
                    x - d,
                    y - d,
                    x + d,
                    y + d,
                    x - d,
                    y + d,
                    x + d,
                    y - d
                );
            }
            let _ = writeln!(
                out,
                "<path d=\"{path}\" fill=\"none\" stroke=\"{colour}\" stroke-width=\"1.5\"/>"
            );
        }
    }
}

fn draw_series(out: &mut String, s: &Scale, series: &Series, colour: &str) {
    let spec = LineSpec::parse(&series.spec);
    let pts = points(s, series);
    let base = if s.ylog {
        s.area.bottom()
    } else {
        s.point(s.x.lo, 0.0).map_or(s.area.bottom(), |p| p.1)
    };
    match series.kind {
        Kind::Line | Kind::Line3 => {
            polyline(out, &pts, colour, dash_attr(spec.dash));
            if let Some(m) = spec.marker {
                for p in pts.iter().flatten() {
                    marker(out, *p, m, colour);
                }
            }
        }
        Kind::Scatter => {
            let m = spec.marker.unwrap_or(Marker::Circle);
            for p in pts.iter().flatten() {
                marker(out, *p, m, colour);
            }
        }
        Kind::Stairs => {
            let placed: Vec<(f64, f64)> = pts.iter().flatten().copied().collect();
            let mut steps: Vec<Option<(f64, f64)>> = Vec::new();
            for w in placed.windows(2) {
                steps.push(Some(w[0]));
                steps.push(Some((w[1].0, w[0].1)));
            }
            if let Some(last) = placed.last() {
                steps.push(Some(*last));
            }
            polyline(out, &steps, colour, "");
        }
        Kind::Stem => {
            for p in pts.iter().flatten() {
                let _ = writeln!(
                    out,
                    "<line x1=\"{:.2}\" y1=\"{base:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" \
                     stroke=\"{colour}\" stroke-width=\"1.5\"/>",
                    p.0, p.0, p.1
                );
                marker(out, *p, spec.marker.unwrap_or(Marker::Circle), colour);
            }
        }
        Kind::Bar | Kind::Hist => {
            let placed: Vec<(f64, f64)> = pts.iter().flatten().copied().collect();
            let gap = placed
                .windows(2)
                .map(|w| (w[1].0 - w[0].0).abs())
                .filter(|d| *d > 0.0)
                .fold(f64::INFINITY, f64::min);
            let full = if gap.is_finite() { gap } else { 24.0 };
            let width = if series.kind == Kind::Hist {
                full
            } else {
                full * 0.8
            };
            for (x, y) in placed {
                let _ = writeln!(
                    out,
                    "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{width:.2}\" height=\"{:.2}\" \
                     fill=\"{colour}\" fill-opacity=\"0.75\" stroke=\"{colour}\"/>",
                    x - width / 2.0,
                    y.min(base),
                    (y - base).abs()
                );
            }
        }
    }
}

/// A flat surface (a heat map): each cell takes a colour along a blue to yellow ramp.
fn heat_map(out: &mut String, s: &Scale, surface: &crate::plot::Surface) {
    let (nx, ny) = (surface.x.len(), surface.y.len());
    if nx == 0 || ny == 0 || surface.z.len() < nx.saturating_mul(ny) {
        return;
    }
    let finite = surface.z.iter().copied().filter(|z| z.is_finite());
    let lo = finite.clone().fold(f64::INFINITY, f64::min);
    let hi = finite.fold(f64::NEG_INFINITY, f64::max);
    let span = if hi > lo { hi - lo } else { 1.0 };
    let edge = |v: &[f64], i: usize, up: bool| -> f64 {
        let at = v.get(i).copied().unwrap_or(0.0);
        let other = if up { i + 1 } else { i.wrapping_sub(1) };
        v.get(other).map_or(at, |o| (at + o) / 2.0)
    };
    // Heat maps are cell-count bounded so the document stays small.
    if nx.saturating_mul(ny) > 40_000 {
        return;
    }
    for j in 0..ny {
        for i in 0..nx {
            let z = surface.z.get(j * nx + i).copied().unwrap_or(f64::NAN);
            if !z.is_finite() {
                continue;
            }
            let (x0, x1) = (
                (surface.x[i] + edge(&surface.x, i, false)) / 2.0,
                (surface.x[i] + edge(&surface.x, i, true)) / 2.0,
            );
            let (y0, y1) = (
                (surface.y[j] + edge(&surface.y, j, false)) / 2.0,
                (surface.y[j] + edge(&surface.y, j, true)) / 2.0,
            );
            let (Some(a), Some(b)) = (s.point(x0, y0), s.point(x1, y1)) else {
                continue;
            };
            let t = ((z - lo) / span).clamp(0.0, 1.0);
            let (r, g, bl) = (
                (47.0 + t * (217.0 - 47.0)) as u8,
                (111.0 + t * (142.0 - 111.0)) as u8,
                (176.0 + t * (4.0 - 176.0)) as u8,
            );
            let _ = writeln!(
                out,
                "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" \
                 fill=\"#{r:02x}{g:02x}{bl:02x}\"/>",
                a.0.min(b.0),
                a.1.min(b.1),
                (b.0 - a.0).abs() + 0.5,
                (b.1 - a.1).abs() + 0.5
            );
        }
    }
}

fn legend(out: &mut String, axes: &Axes, s: &Scale, palette: &[&str]) {
    let named: Vec<(usize, &Series)> = axes
        .series
        .iter()
        .enumerate()
        .filter(|(_, series)| !series.label.is_empty())
        .collect();
    if named.is_empty() {
        return;
    }
    let widest = named
        .iter()
        .map(|(_, series)| series.label.chars().count())
        .max()
        .unwrap_or(0) as f64;
    let (w, h) = (widest * 6.6 + 40.0, named.len() as f64 * 18.0 + 10.0);
    let (x0, y0) = (s.area.right() - w - 8.0, s.area.top + 8.0);
    let _ = writeln!(
        out,
        "<rect x=\"{x0:.2}\" y=\"{y0:.2}\" width=\"{w:.2}\" height=\"{h:.2}\" rx=\"6\" \
         fill=\"#ffffff\" fill-opacity=\"0.92\" stroke=\"{GRID}\"/>"
    );
    for (row, (index, series)) in named.iter().enumerate() {
        let spec = LineSpec::parse(&series.spec);
        let colour = palette.get(*index).copied().unwrap_or(INK);
        let y = y0 + 15.0 + row as f64 * 18.0;
        let _ = writeln!(
            out,
            "<line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" stroke=\"{colour}\" \
             stroke-width=\"2\"{}/>",
            x0 + 8.0,
            y - 4.0,
            x0 + 26.0,
            y - 4.0,
            dash_attr(spec.dash)
        );
        text(out, x0 + 32.0, y, "start", INK, 11, &series.label);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn figure_with(series: Vec<Series>) -> Figure {
        let mut f = Figure::default();
        f.ax().series = series;
        f
    }

    fn line(label: &str, spec: &str) -> Series {
        Series {
            kind: Kind::Line,
            x: vec![0.0, 1.0, 2.0, 3.0],
            y: vec![0.0, 1.0, 4.0, 9.0],
            z: Vec::new(),
            spec: spec.to_owned(),
            label: label.to_owned(),
        }
    }

    #[test]
    fn a_line_figure_is_a_well_formed_svg_with_ticks_and_a_curve() {
        let mut f = figure_with(vec![line("x squared", "r--")]);
        {
            let ax = f.ax();
            ax.title = "Growth".into();
            ax.xlabel = "x".into();
            ax.ylabel = "y".into();
            ax.grid = true;
            ax.legend = true;
        }
        let svg = figure_svg(&f, 640, 400);
        assert!(svg.starts_with("<svg "));
        assert!(svg.trim_end().ends_with("</svg>"));
        assert!(svg.contains("<polyline"));
        assert!(svg.contains("stroke-dasharray=\"8 5\""));
        assert!(svg.contains(">Growth<"));
        assert!(svg.contains(">x squared<"));
        assert!(svg.contains("#d1495b"), "r is the red of the palette");
        assert_eq!(svg.matches("<svg").count(), 1);
    }

    #[test]
    fn axis_equal_gives_a_circle_the_same_scale_on_both_axes() {
        let mut fig = figure_with(vec![]);
        let n = 64;
        let mut s = line("circle", "-");
        s.x = (0..=n)
            .map(|k| (2.0 * std::f64::consts::PI * f64::from(k) / f64::from(n)).cos())
            .collect();
        s.y = (0..=n)
            .map(|k| (2.0 * std::f64::consts::PI * f64::from(k) / f64::from(n)).sin())
            .collect();
        fig.axes[0].series = vec![s];
        let plain = figure_svg(&fig, 600, 300);
        fig.axes[0].equal = true;
        let equal = figure_svg(&fig, 600, 300);
        assert_ne!(plain, equal, "axis equal changed nothing");
        // With equal scaling the x range grows to the wide plot area, so the circle's
        // horizontal extent in pixels equals its vertical extent.
        let pts = |svg: &str| -> Vec<(f64, f64)> {
            let start = svg.find("<polyline").expect("a polyline");
            let tail = &svg[start..];
            let q = tail.find("points=\"").expect("points") + 8;
            let end = tail[q..].find('"').expect("end");
            tail[q..q + end]
                .split_whitespace()
                .filter_map(|p| {
                    let (a, b) = p.split_once(',')?;
                    Some((a.parse().ok()?, b.parse().ok()?))
                })
                .collect()
        };
        let extent = |v: &[(f64, f64)]| {
            let (x0, x1) = v
                .iter()
                .fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p.0), a.1.max(p.0)));
            let (y0, y1) = v
                .iter()
                .fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p.1), a.1.max(p.1)));
            (x1 - x0, y1 - y0)
        };
        let (w, h) = extent(&pts(&equal));
        assert!((w - h).abs() < 0.5, "{w} x {h}");
        let (w0, h0) = extent(&pts(&plain));
        assert!(
            (w0 - h0).abs() > 50.0,
            "the plain plot should be stretched: {w0} x {h0}"
        );
    }

    #[test]
    fn text_is_escaped_so_a_title_cannot_inject_markup() {
        let mut f = figure_with(vec![line("a<b & \"c\"", "")]);
        f.ax().title = "</text><script>x</script>".into();
        f.ax().legend = true;
        let svg = figure_svg(&f, 640, 400);
        assert!(!svg.contains("<script>"));
        assert!(svg.contains("&lt;script&gt;"));
        assert!(svg.contains("a&lt;b &amp; &quot;c&quot;"));
    }

    #[test]
    fn size_is_clamped_and_empty_axes_say_so() {
        let svg = figure_svg(&Figure::default(), 1, 10_000_000);
        assert!(svg.contains(&format!("width=\"{MIN_SIZE}\"")));
        assert!(svg.contains(&format!("height=\"{MAX_SIZE}\"")));
        assert!(svg.contains("Nothing to draw"));
    }

    #[test]
    fn three_d_axes_are_declared_unsupported_rather_than_drawn_wrong() {
        let mut s = line("", "");
        s.kind = Kind::Line3;
        s.z = vec![0.0, 1.0, 2.0, 3.0];
        let svg = figure_svg(&figure_with(vec![s]), 400, 300);
        assert!(svg.contains("3-D axes are not exported to SVG"));
        assert!(!svg.contains("<polyline"));
    }

    #[test]
    fn non_finite_points_break_the_line_instead_of_poisoning_the_document() {
        let mut s = line("", "");
        s.y = vec![0.0, f64::NAN, 4.0, f64::INFINITY];
        let svg = figure_svg(&figure_with(vec![s]), 400, 300);
        assert!(!svg.contains("NaN") && !svg.contains("inf"));
    }

    #[test]
    fn bars_histograms_stems_and_scatter_each_draw_their_mark() {
        for (kind, needle) in [
            (Kind::Bar, "fill-opacity"),
            (Kind::Hist, "fill-opacity"),
            (Kind::Stem, "<line"),
            (Kind::Scatter, "<circle"),
            (Kind::Stairs, "<polyline"),
        ] {
            let mut s = line("", "");
            s.kind = kind;
            let svg = figure_svg(&figure_with(vec![s]), 500, 320);
            assert!(svg.contains(needle), "{kind:?} should draw {needle}");
        }
    }

    #[test]
    fn subplots_each_get_a_cell_of_their_own() {
        let mut f = Figure {
            rows: 1,
            cols: 2,
            ..Figure::default()
        };
        f.axes = vec![Axes::default(), Axes::default()];
        f.axes[0].series = vec![line("", "")];
        f.axes[1].series = vec![line("", "g")];
        let svg = figure_svg(&f, 800, 300);
        assert_eq!(svg.matches("<polyline").count(), 2);
        assert!(svg.contains("#2e8b57"));
    }

    #[test]
    fn a_series_without_a_colour_never_takes_the_one_another_series_named() {
        let mut f = figure_with(vec![line("", "r--"), line("", "")]);
        f.ax().legend = false;
        let axes = &f.axes[0];
        let palette = colours(axes);
        assert_eq!(palette[0], "#d1495b");
        assert_eq!(
            palette[1], CYCLE[0],
            "the first uncoloured series starts the cycle"
        );
    }

    #[test]
    fn a_long_series_is_thinned() {
        let mut s = line("", "");
        s.x = (0..100_000).map(f64::from).collect();
        s.y = s.x.iter().map(|v| v.sin()).collect();
        let svg = figure_svg(&figure_with(vec![s]), 800, 400);
        assert!(svg.len() < 400_000, "document is {} bytes", svg.len());
    }

    #[test]
    fn log_axes_label_powers_of_ten() {
        let mut s = line("", "");
        s.x = vec![1.0, 10.0, 100.0, 1000.0];
        s.y = vec![1.0, 2.0, 3.0, 4.0];
        let mut f = figure_with(vec![s]);
        f.ax().xlog = true;
        let svg = figure_svg(&f, 640, 400);
        assert!(svg.contains(">100<") && svg.contains(">1000<"));
    }
}
