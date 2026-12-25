// SPDX-License-Identifier: MIT OR Apache-2.0
//! Two-dimensional graphics: `Plot`, `ListPlot`, `ListLinePlot` and `ParametricPlot` build a
//! `Graphics[primitives, options]` expression; [`graphics_data`] reads such an expression (typed
//! by hand or built by a plot) into drawable shapes, and [`to_svg`] draws them as SVG text.
//!
//! The sampling and the automatic plot range are this crate's own: curves are sampled on a grid
//! and refined where they bend; points far outside the bulk of the curve are left out of the
//! automatic range, so a pole does not squash the rest of the plot.

use crate::error::Res;
use crate::expr::Expr;
use crate::kernel::Kernel;

/// Samples on the first pass of a curve.
const INITIAL_SAMPLES: usize = 121;
/// Most points one curve may have after refinement.
const MAX_POINTS: usize = 4_000;
/// Deepest bisection of one interval.
const MAX_REFINE: u32 = 7;
/// Most curves one plot draws.
const MAX_CURVES: usize = 64;
/// Most points one data series may have.
const MAX_SERIES_POINTS: usize = 200_000;

/// Distinguishable curve colours (the Okabe-Ito palette, which is public and colour-blind safe).
pub const PALETTE: [[f64; 3]; 7] = [
    [0.0, 0.447, 0.698],
    [0.902, 0.624, 0.0],
    [0.0, 0.620, 0.451],
    [0.835, 0.369, 0.0],
    [0.800, 0.475, 0.655],
    [0.337, 0.706, 0.914],
    [0.941, 0.894, 0.259],
];

// ---- drawable form --------------------------------------------------------------------------

/// One thing to draw.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Line(Vec<(f64, f64)>),
    Points(Vec<(f64, f64)>),
    Polygon(Vec<(f64, f64)>),
    /// A polygon filled opaquely with the item's colour (the faces of a 3D surface).
    Face(Vec<(f64, f64)>),
    Circle {
        c: (f64, f64),
        r: f64,
        filled: bool,
    },
    Rect {
        a: (f64, f64),
        b: (f64, f64),
    },
    Text {
        s: String,
        at: (f64, f64),
        /// Where `at` sits in the text, as Wolfram's offset: `{-1, 0}` puts it at the left edge,
        /// `{0, -1}` at the bottom (the text is drawn above the point).
        align: (f64, f64),
    },
    /// A straight arrow; each head is `Some(size)` as a fraction of the plot's width.
    Arrow {
        from: (f64, f64),
        to: (f64, f64),
        heads: (Option<f64>, Option<f64>),
    },
    /// The area between a curve and the horizontal line `base` (the `Filling` option).
    Fill {
        top: Vec<(f64, f64)>,
        base: f64,
    },
    /// A grid of coloured cells filling the box from `a` to `b` (`Raster`); the first row is
    /// the bottom one.
    Image {
        w: usize,
        h: usize,
        rgb: std::sync::Arc<Vec<[u8; 3]>>,
        a: (f64, f64),
        b: (f64, f64),
    },
}

/// The colour scale drawn beside a picture (`BarLegend`).
#[derive(Clone, Debug, PartialEq)]
pub struct ColorBar {
    /// Colours from the lowest value to the highest, evenly spaced.
    pub colors: Vec<[f64; 3]>,
    pub lo: f64,
    pub hi: f64,
}

/// A shape with the colour and weight in force where it was written.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub shape: Shape,
    /// Red, green, blue in `0..=1`.
    pub color: [f64; 3],
    /// Line weight as a fraction of the plot's width.
    pub thickness: f64,
    /// Drawn dashed (`Dashed`, `Dotted`, `Dashing`).
    pub dash: bool,
    /// An explicit `Opacity[a]`, if one is in force.
    pub opacity: Option<f64>,
    /// The `PointSize` in force: the radius as a fraction of the plot's width.
    pub point: Option<f64>,
}

/// One row of a legend (`PlotLegends`).
#[derive(Clone, Debug, PartialEq)]
pub struct LegendEntry {
    pub label: String,
    pub color: [f64; 3],
    pub dash: bool,
    pub thickness: f64,
}

/// A picture, ready to draw.
#[derive(Clone, Debug, PartialEq)]
pub struct GraphicsData {
    pub items: Vec<Item>,
    pub x_range: (f64, f64),
    pub y_range: (f64, f64),
    pub axes: bool,
    /// Draw tick labels and the grid lines behind them (`Ticks -> None` turns them off).
    pub ticks: bool,
    pub title: String,
    pub x_label: String,
    pub y_label: String,
    /// Height over width, when the picture asks for one.
    pub aspect: Option<f64>,
    /// The legend, when the picture has `PlotLegends`.
    pub legend: Vec<LegendEntry>,
    pub bar: Option<ColorBar>,
}

/// A closed interval of the plane's axis.
type Range = (f64, f64);

pub(crate) fn color_of(e: &Expr) -> Option<[f64; 3]> {
    match e.head_name() {
        Some("RGBColor") => {
            let a = e.args();
            let c = |i: usize| a.get(i).and_then(|x| x.as_f64());
            Some([c(0)?, c(1)?, c(2)?])
        }
        Some("GrayLevel") => {
            let g = e.args().first()?.as_f64()?;
            Some([g, g, g])
        }
        Some("Hue") => {
            let h = e.args().first()?.as_f64()?;
            Some(hsv(h, 1.0, 1.0))
        }
        _ => match e.as_sym()? {
            "Black" => Some([0.0, 0.0, 0.0]),
            "White" => Some([1.0, 1.0, 1.0]),
            "Gray" => Some([0.5, 0.5, 0.5]),
            "Red" => Some([1.0, 0.0, 0.0]),
            "Green" => Some([0.0, 1.0, 0.0]),
            "Blue" => Some([0.0, 0.0, 1.0]),
            "Cyan" => Some([0.0, 1.0, 1.0]),
            "Magenta" => Some([1.0, 0.0, 1.0]),
            "Yellow" => Some([1.0, 1.0, 0.0]),
            "Orange" => Some([1.0, 0.5, 0.0]),
            "Purple" => Some([0.5, 0.0, 0.5]),
            "Brown" => Some([0.6, 0.4, 0.2]),
            "Pink" => Some([1.0, 0.5, 0.5]),
            _ => None,
        },
    }
}

fn hsv(h: f64, s: f64, v: f64) -> [f64; 3] {
    let h = (h.rem_euclid(1.0)) * 6.0;
    let i = h.floor();
    let f = h - i;
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    match i as i64 {
        0 => [v, t, p],
        1 => [q, v, p],
        2 => [p, v, t],
        3 => [p, q, v],
        4 => [t, p, v],
        _ => [v, p, q],
    }
}

fn point_of(e: &Expr) -> Option<(f64, f64)> {
    match e.args() {
        [x, y] if e.is_list() => {
            let (x, y) = (x.as_f64()?, y.as_f64()?);
            (x.is_finite() && y.is_finite()).then_some((x, y))
        }
        _ => None,
    }
}

fn points_of(e: &Expr) -> Option<Vec<(f64, f64)>> {
    if !e.is_list() || e.args().len() > MAX_SERIES_POINTS {
        return None;
    }
    e.args().iter().map(point_of).collect()
}

/// Read the primitives of a `Graphics[...]` expression. `None` for anything else.
pub fn graphics_data(e: &Expr) -> Option<GraphicsData> {
    if e.is_head("Graphics3D") {
        return crate::graphics3d::graphics3d_data(e);
    }
    if !e.is_head("Graphics") {
        return None;
    }
    let args = e.args();
    let body = args.first()?;
    let mut items = Vec::new();
    let mut state = State::default();
    // The options that need the picture's curves: a legend and fillings.
    let mut legend_labels: Vec<String> = Vec::new();
    let mut bar = None;
    let mut fillings: Vec<(Option<usize>, Fill)> = Vec::new();
    let mut epilog: Option<&Expr> = None;
    let mut prolog: Option<&Expr> = None;
    for o in &args[1..] {
        if !o.is_head("Rule") || o.args().len() != 2 {
            continue;
        }
        let v = &o.args()[1];
        match o.args()[0].as_sym() {
            Some("PlotLegends") if v.is_head("BarLegend") => bar = color_bar(v),
            Some("PlotLegends") => {
                legend_labels = v.args().iter().map(text_of).collect();
            }
            Some("Filling") => fillings = filling_specs(v),
            Some("Epilog") => epilog = Some(v),
            Some("Prolog") => prolog = Some(v),
            _ => {}
        }
    }
    if let Some(pr) = prolog {
        let mut st = State::default();
        walk(pr, &mut st, &mut items, 1);
    }
    // Per-curve bookkeeping: which items each element of the body produced.
    let mut spans: Vec<(usize, usize)> = Vec::new();
    if (!legend_labels.is_empty() || !fillings.is_empty()) && body.is_list() {
        for x in body.args() {
            let from = items.len();
            walk(x, &mut state.clone(), &mut items, 1);
            spans.push((from, items.len()));
        }
    } else {
        walk(body, &mut state, &mut items, 0);
    }
    let body_len = items.len();
    if let Some(ep) = epilog {
        let mut st = State::default();
        walk(ep, &mut st, &mut items, 1);
    }
    let mut data = GraphicsData {
        items,
        x_range: (0.0, 1.0),
        y_range: (0.0, 1.0),
        axes: false,
        ticks: true,
        title: String::new(),
        x_label: String::new(),
        y_label: String::new(),
        aspect: None,
        legend: Vec::new(),
        bar,
    };
    let mut explicit: (Option<Range>, Option<Range>) = (None, None);
    for o in &args[1..] {
        if !o.is_head("Rule") || o.args().len() != 2 {
            continue;
        }
        let (Some(name), v) = (o.args()[0].as_sym(), &o.args()[1]) else {
            continue;
        };
        match name {
            "Axes" => data.axes = v.is_true() || matches!(v.head_name(), Some("List")),
            "Ticks" => data.ticks = v.as_sym() != Some("None"),
            "PlotLabel" => data.title = text_of(v),
            "AxesLabel" => {
                if let [a, b] = v.args() {
                    data.x_label = text_of(a);
                    data.y_label = text_of(b);
                }
            }
            "AspectRatio" => data.aspect = v.as_f64().filter(|r| *r > 0.0 && r.is_finite()),
            // A frame is drawn with the same axes and ticks.
            "Frame" => data.axes = data.axes || v.is_true(),
            // One number is the half-width of a square box around the origin.
            "PlotRange" if v.as_f64().is_some_and(|n| n > 0.0 && n.is_finite()) => {
                let n = v.as_f64().unwrap_or(1.0);
                explicit = (Some((-n, n)), Some((-n, n)));
            }
            "PlotRange" => match v.args() {
                [x, y] if x.is_list() && y.is_list() => {
                    explicit = (pair(x), pair(y));
                }
                [a, b] if a.as_f64().is_some() && b.as_f64().is_some() => {
                    explicit.1 = pair(v);
                }
                _ => {}
            },
            _ => {}
        }
    }
    let fit = if body_len == 0 {
        bounds(&data.items)
    } else {
        bounds(data.items.get(..body_len).unwrap_or(&[]))
    };
    data.x_range = explicit.0.unwrap_or(fit.0);
    data.y_range = explicit.1.unwrap_or(fit.1);
    if data.aspect.is_none() {
        // `Automatic`: the picture keeps the shape of what it shows.
        let (w, h) = (
            data.x_range.1 - data.x_range.0,
            data.y_range.1 - data.y_range.0,
        );
        if w > 0.0 && h > 0.0 {
            data.aspect = Some((h / w).clamp(0.2, 2.0));
        }
    }
    // Legend entries take the look of the first thing each curve drew.
    for (label, (a, b)) in legend_labels.iter().zip(&spans) {
        if let Some(it) = data.items.get(*a..*b).and_then(|s| s.first()) {
            data.legend.push(LegendEntry {
                label: label.clone(),
                color: it.color,
                dash: it.dash,
                thickness: it.thickness,
            });
        }
    }
    // Fillings go under the curves.
    if !fillings.is_empty() {
        let (lo, hi) = data.y_range;
        let mut fills: Vec<Item> = Vec::new();
        for (curve, how) in &fillings {
            let base = match how {
                Fill::Axis => 0.0,
                Fill::Bottom => lo,
                Fill::Top => hi,
                Fill::Level(v) => *v,
            };
            for (i, (a, b)) in spans.iter().enumerate() {
                if curve.is_some_and(|c| c != i + 1) {
                    continue;
                }
                for it in data.items.get(*a..*b).unwrap_or(&[]) {
                    if let Shape::Line(pts) = &it.shape {
                        fills.push(Item {
                            shape: Shape::Fill {
                                top: pts.clone(),
                                base,
                            },
                            color: it.color,
                            thickness: it.thickness,
                            dash: false,
                            opacity: Some(0.25),
                            point: None,
                        });
                    }
                }
            }
        }
        fills.append(&mut data.items);
        data.items = fills;
    }
    Some(data)
}

/// Most cells one `Raster` may have.
const MAX_CELLS: usize = 1_000_000;

fn color_bar(v: &Expr) -> Option<ColorBar> {
    let [colors, range] = v.args() else {
        return None;
    };
    let colors: Vec<[f64; 3]> = colors.args().iter().take(256).filter_map(cell).collect();
    let (lo, hi) = (
        range.args().first()?.as_f64()?,
        range.args().get(1)?.as_f64()?,
    );
    (colors.len() > 1 && lo.is_finite() && hi.is_finite()).then_some(ColorBar { colors, lo, hi })
}

/// The colour of one `Raster` cell: a grey level, `{r, g, b}` (a fourth value is ignored) or a
/// colour.
fn cell(e: &Expr) -> Option<[f64; 3]> {
    if let Some(g) = e.as_f64() {
        return Some([g, g, g]);
    }
    if e.is_list() {
        let v = |i: usize| e.args().get(i).and_then(Expr::as_f64);
        return Some([v(0)?, v(1)?, v(2)?]);
    }
    color_of(e)
}

/// `Raster[rows]` and `Raster[rows, {{x0, y0}, {x1, y1}}]`.
pub(crate) fn raster(e: &Expr) -> Option<Shape> {
    let rows = e.args().first()?;
    if !rows.is_list() {
        return None;
    }
    let h = rows.args().len();
    let w = rows.args().first()?.args().len();
    if h == 0 || w == 0 || w.checked_mul(h)? > MAX_CELLS {
        return None;
    }
    let mut rgb = Vec::with_capacity(w * h);
    for row in rows.args() {
        if !row.is_list() || row.args().len() != w {
            return None;
        }
        for c in row.args() {
            let c = cell(c)?;
            rgb.push(c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8));
        }
    }
    let (a, b) = match e.args().get(1) {
        Some(r) => (point_of(r.args().first()?)?, point_of(r.args().get(1)?)?),
        None => ((0.0, 0.0), (w as f64, h as f64)),
    };
    Some(Shape::Image {
        w,
        h,
        rgb: std::sync::Arc::new(rgb),
        a,
        b,
    })
}

/// Where a `Filling` goes.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Fill {
    Axis,
    Bottom,
    Top,
    Level(f64),
}

fn fill_target(e: &Expr) -> Option<Fill> {
    match e.as_sym() {
        Some("Axis") => Some(Fill::Axis),
        Some("Bottom") => Some(Fill::Bottom),
        Some("Top") => Some(Fill::Top),
        _ => e.as_f64().filter(|v| v.is_finite()).map(Fill::Level),
    }
}

/// `Filling -> Bottom` (every curve) or `Filling -> {1 -> Axis, 2 -> Bottom}`.
fn filling_specs(v: &Expr) -> Vec<(Option<usize>, Fill)> {
    if let Some(f) = fill_target(v) {
        return vec![(None, f)];
    }
    let rule_of = |r: &Expr| -> Option<(Option<usize>, Fill)> {
        if r.is_head("Rule") && r.args().len() == 2 {
            let i = usize::try_from(r.args()[0].as_i64()?).ok()?;
            Some((Some(i), fill_target(&r.args()[1])?))
        } else {
            None
        }
    };
    if v.is_list() {
        v.args().iter().filter_map(rule_of).collect()
    } else {
        rule_of(v).into_iter().collect()
    }
}

fn pair(e: &Expr) -> Option<(f64, f64)> {
    match e.args() {
        [a, b] => {
            let (a, b) = (a.as_f64()?, b.as_f64()?);
            (a.is_finite() && b.is_finite() && a < b).then_some((a, b))
        }
        _ => None,
    }
}

pub(crate) fn text_of(e: &Expr) -> String {
    match e {
        Expr::Str(s) => unbox(s),
        _ if e.is_head("Style") && !e.args().is_empty() => text_of(&e.args()[0]),
        _ if e.is_head("Subscript") && e.args().len() == 2 => {
            format!("{}_{}", text_of(&e.args()[0]), text_of(&e.args()[1]))
        }
        _ if (e.is_head("Row") || e.is_head("Tooltip")) && !e.args().is_empty() => {
            let first = &e.args()[0];
            if first.is_list() && e.is_head("Row") {
                first.args().iter().map(text_of).collect::<String>()
            } else {
                text_of(first)
            }
        }
        other => other.input_form(),
    }
}

/// Typeset boxes that arrive as plain text (`"SubscriptBox[v, z]"`) become `v_z`, the form the
/// drawing code sets with a lowered subscript.
fn unbox(s: &str) -> String {
    let styled;
    let s = match unstyle(s) {
        Some(text) => {
            styled = text;
            styled.as_str()
        }
        None => s,
    };
    let t = s.trim();
    if let Some(inner) = t
        .strip_prefix("SubscriptBox[")
        .and_then(|r| r.strip_suffix(']'))
    {
        if let Some((a, b)) = inner.split_once(',') {
            return format!(
                "{}_{}",
                a.trim().trim_matches('"'),
                b.trim().trim_matches('"')
            );
        }
    }
    s.to_string()
}

/// The words of the `StyleBox["…", options]` pieces a label typed with its own fonts arrives
/// as; `None` when there is no such piece.
fn unstyle(s: &str) -> Option<String> {
    const OPEN: &str = "StyleBox[\"";
    if !s.contains(OPEN) {
        return None;
    }
    let mut out = String::new();
    let mut rest = s;
    while let Some(at) = rest.find(OPEN) {
        out.push_str(rest.get(..at)?);
        let inside = rest.get(at + OPEN.len()..)?;
        let end = inside.find('"')?;
        out.push_str(inside.get(..end)?);
        // Skip the options up to the closing bracket.
        let after = inside.get(end + 1..)?;
        let mut depth = 0usize;
        let close = after.char_indices().find_map(|(i, c)| match c {
            '[' => {
                depth += 1;
                None
            }
            ']' if depth == 0 => Some(i),
            ']' => {
                depth -= 1;
                None
            }
            _ => None,
        })?;
        rest = after.get(close + 1..)?;
    }
    out.push_str(rest);
    Some(out.split_whitespace().collect::<Vec<_>>().join(" "))
}

#[derive(Clone)]
struct State {
    color: [f64; 3],
    thickness: f64,
    dash: bool,
    opacity: Option<f64>,
    point: Option<f64>,
    heads: (Option<f64>, Option<f64>),
}

impl Default for State {
    fn default() -> Self {
        State {
            color: [0.0, 0.0, 0.0],
            thickness: 0.004,
            dash: false,
            opacity: None,
            point: None,
            heads: (None, Some(0.03)),
        }
    }
}

/// The size `Arrowheads` and `PointSize` give a named size.
fn named_size(e: &Expr) -> Option<f64> {
    match e.as_sym() {
        Some("Tiny") => Some(0.005),
        Some("Small") => Some(0.01),
        Some("Medium") => Some(0.02),
        Some("Large") => Some(0.035),
        _ => e.as_f64().filter(|v| v.is_finite()),
    }
}

fn walk(e: &Expr, st: &mut State, out: &mut Vec<Item>, depth: usize) {
    if depth > 50 || out.len() > MAX_SERIES_POINTS {
        return;
    }
    if let Some(c) = color_of(e) {
        st.color = c;
        return;
    }
    let push = |shape: Shape, st: &State, out: &mut Vec<Item>| {
        out.push(Item {
            shape,
            color: st.color,
            thickness: st.thickness,
            dash: st.dash,
            opacity: st.opacity,
            point: st.point,
        });
    };
    match e.head_name().or_else(|| e.as_sym()) {
        Some("List") => {
            // Directives inside a list apply to the rest of that list only.
            let mut inner = st.clone();
            for x in e.args() {
                walk(x, &mut inner, out, depth + 1);
            }
        }
        Some("Directive") => {
            for x in e.args() {
                walk(x, st, out, depth + 1);
            }
        }
        // A hover label draws what it labels.
        Some("Tooltip" | "Annotation" | "Mouseover") if !e.args().is_empty() => {
            walk(&e.args()[0], st, out, depth + 1);
        }
        Some("Thickness") => {
            if let Some(t) = e.args().first().and_then(|t| t.as_f64()) {
                st.thickness = t.clamp(0.0005, 0.05);
            }
        }
        Some("Thick") => st.thickness = 0.008,
        Some("Thin") => st.thickness = 0.002,
        Some("Dashed" | "Dotted" | "DotDashed" | "Dashing") => st.dash = true,
        Some("Opacity") => {
            st.opacity = e
                .args()
                .first()
                .and_then(|a| a.as_f64())
                .filter(|a| a.is_finite())
                .map(|a| a.clamp(0.0, 1.0));
        }
        Some("PointSize") => {
            st.point = e
                .args()
                .first()
                .and_then(named_size)
                .map(|r| r.clamp(0.001, 0.1));
        }
        Some("Arrowheads") => {
            if let Some(a) = e.args().first() {
                st.heads = match a.args() {
                    [x, y] if a.is_list() => {
                        let at = |v: &Expr| named_size(v).filter(|s| *s != 0.0).map(f64::abs);
                        (at(x), at(y))
                    }
                    _ => (None, named_size(a).map(f64::abs)),
                };
            }
        }
        Some("Line") => {
            if let Some(a) = e.args().first() {
                match points_of(a) {
                    Some(p) => push(Shape::Line(p), st, out),
                    None => {
                        // A list of lines.
                        for l in a.args() {
                            if let Some(p) = points_of(l) {
                                push(Shape::Line(p), st, out);
                            }
                        }
                    }
                }
            }
        }
        Some("Arrow") => {
            if let Some(p) = e.args().first().and_then(points_of) {
                if let [a, .., b] = p.as_slice() {
                    if p.len() > 2 {
                        push(Shape::Line(p.clone()), st, out);
                    }
                    let (from, to) = if p.len() > 2 {
                        (p[p.len() - 2], *b)
                    } else {
                        (*a, *b)
                    };
                    push(
                        Shape::Arrow {
                            from,
                            to,
                            heads: if p.len() > 2 {
                                (None, st.heads.1)
                            } else {
                                st.heads
                            },
                        },
                        st,
                        out,
                    );
                }
            }
        }
        Some("Point") => {
            if let Some(a) = e.args().first() {
                if let Some(p) = point_of(a) {
                    push(Shape::Points(vec![p]), st, out);
                } else if let Some(p) = points_of(a) {
                    push(Shape::Points(p), st, out);
                }
            }
        }
        Some("Polygon") => {
            if let Some(p) = e.args().first().and_then(points_of) {
                push(Shape::Polygon(p), st, out);
            }
        }
        Some(name @ ("Circle" | "Disk")) => {
            if let Some(c) = e.args().first().and_then(point_of) {
                let r = e.args().get(1).and_then(|r| r.as_f64()).unwrap_or(1.0);
                if r.is_finite() && r > 0.0 {
                    push(
                        Shape::Circle {
                            c,
                            r,
                            filled: name == "Disk",
                        },
                        st,
                        out,
                    );
                }
            }
        }
        Some("Rectangle") => {
            let a = e.args().first().and_then(point_of);
            let b = e
                .args()
                .get(1)
                .and_then(point_of)
                .or(a.map(|a| (a.0 + 1.0, a.1 + 1.0)));
            if let (Some(a), Some(b)) = (a, b) {
                push(Shape::Rect { a, b }, st, out);
            }
        }
        Some("Raster") => {
            if let Some(shape) = raster(e) {
                push(shape, st, out);
            }
        }
        Some("Text") => {
            if let (Some(s), Some(at)) = (e.args().first(), e.args().get(1).and_then(point_of)) {
                let align = e.args().get(2).and_then(point_of).unwrap_or((0.0, 0.0));
                push(
                    Shape::Text {
                        s: text_of(s),
                        at,
                        align,
                    },
                    st,
                    out,
                );
            }
        }
        _ => {}
    }
}

fn bounds(items: &[Item]) -> ((f64, f64), (f64, f64)) {
    let (mut x0, mut x1, mut y0, mut y1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    let mut see = |p: (f64, f64)| {
        x0 = x0.min(p.0);
        x1 = x1.max(p.0);
        y0 = y0.min(p.1);
        y1 = y1.max(p.1);
    };
    for it in items {
        match &it.shape {
            Shape::Line(p) | Shape::Points(p) | Shape::Polygon(p) | Shape::Face(p) => {
                p.iter().for_each(|q| see(*q));
            }
            Shape::Circle { c, r, .. } => {
                see((c.0 - r, c.1 - r));
                see((c.0 + r, c.1 + r));
            }
            Shape::Rect { a, b } | Shape::Image { a, b, .. } => {
                see(*a);
                see(*b);
            }
            Shape::Text { at, .. } => see(*at),
            Shape::Arrow { from, to, .. } => {
                see(*from);
                see(*to);
            }
            Shape::Fill { top, .. } => top.iter().for_each(|q| see(*q)),
        }
    }
    if x0 > x1 {
        return ((0.0, 1.0), (0.0, 1.0));
    }
    (widen(x0, x1), widen(y0, y1))
}

fn widen(a: f64, b: f64) -> (f64, f64) {
    if b - a < 1e-12 {
        (a - 1.0, b + 1.0)
    } else {
        (a, b)
    }
}

// ---- SVG ------------------------------------------------------------------------------------

fn svg_color(c: [f64; 3]) -> String {
    let b = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", b(c[0]), b(c[1]), b(c[2]))
}

/// A label as SVG text, a `base_sub` pair with its subscript lowered.
pub fn svg_label(label: &str) -> String {
    match split_subscript(label) {
        Some((base, sub)) => format!(
            "{}<tspan baseline-shift=\"sub\" font-size=\"70%\">{}</tspan>",
            escape(base),
            escape(sub)
        ),
        None => escape(label),
    }
}

/// `v_z` as (`v`, `z`) when it is a single word with a subscript.
pub fn split_subscript(label: &str) -> Option<(&str, &str)> {
    let (a, b) = label.split_once('_')?;
    let ok = |t: &str| !t.is_empty() && !t.contains(char::is_whitespace);
    (ok(a) && ok(b) && !b.contains('_')).then_some((a, b))
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// "Nice" tick values covering `[lo, hi]`.
pub fn ticks(lo: f64, hi: f64, want: usize) -> Vec<f64> {
    let span = hi - lo;
    if !(span.is_finite() && span > 0.0) {
        return Vec::new();
    }
    let raw = span / want.max(1) as f64;
    let mag = 10f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 5.0, 10.0]
        .iter()
        .map(|m| m * mag)
        .find(|s| *s >= raw)
        .unwrap_or(10.0 * mag);
    let mut out = Vec::new();
    let mut v = (lo / step).ceil() * step;
    while v <= hi + step * 1e-9 && out.len() < 100 {
        out.push(if v.abs() < step * 1e-9 { 0.0 } else { v });
        v += step;
    }
    out
}

pub(crate) fn tick_text(v: f64) -> String {
    let s = format!("{v:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" {
        "0".into()
    } else {
        s.to_string()
    }
}

/// Draw a picture as SVG text of the given width in pixels.
pub fn to_svg(g: &GraphicsData, width: f64) -> String {
    let width = width.clamp(100.0, 4000.0);
    let aspect = g.aspect.unwrap_or(1.0 / 1.618_034).clamp(0.1, 10.0);
    let (ml, mr, mt, mb) = (
        46.0,
        if g.bar.is_some() { 70.0 } else { 14.0 },
        if g.title.is_empty() { 12.0 } else { 28.0 },
        34.0,
    );
    // `AspectRatio` is the shape of the plot box itself, not of the picture around it.
    let pw = width - ml - mr;
    let ph = pw * aspect;
    let height = ph + mt + mb;
    let (x0, x1) = g.x_range;
    let (y0, y1) = g.y_range;
    let sx = |x: f64| ml + (x - x0) / (x1 - x0) * pw;
    let sy = |y: f64| mt + ph - (y - y0) / (y1 - y0) * ph;
    let mut s = String::new();
    s.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width:.0}\" height=\"{height:.0}\" viewBox=\"0 0 {width:.0} {height:.0}\" font-family=\"sans-serif\" font-size=\"11\">\n"
    ));
    s.push_str(&format!(
        "<rect width=\"{width:.0}\" height=\"{height:.0}\" fill=\"#ffffff\"/>\n<clipPath id=\"plot\"><rect x=\"{ml}\" y=\"{mt}\" width=\"{pw}\" height=\"{ph}\"/></clipPath>\n"
    ));
    if g.axes && g.ticks {
        for t in ticks(x0, x1, 6) {
            let x = sx(t);
            s.push_str(&format!(
                "<line x1=\"{x:.2}\" y1=\"{:.2}\" x2=\"{x:.2}\" y2=\"{:.2}\" stroke=\"#dddddd\"/><text x=\"{x:.2}\" y=\"{:.2}\" text-anchor=\"middle\" fill=\"#444444\">{}</text>\n",
                mt, mt + ph, mt + ph + 14.0, escape(&tick_text(t))
            ));
        }
        for t in ticks(y0, y1, 5) {
            let y = sy(t);
            s.push_str(&format!(
                "<line x1=\"{ml}\" y1=\"{y:.2}\" x2=\"{:.2}\" y2=\"{y:.2}\" stroke=\"#dddddd\"/><text x=\"{:.2}\" y=\"{:.2}\" text-anchor=\"end\" fill=\"#444444\">{}</text>\n",
                ml + pw, ml - 5.0, y + 4.0, escape(&tick_text(t))
            ));
        }
    }
    if g.axes {
        s.push_str(&format!(
            "<rect x=\"{ml}\" y=\"{mt}\" width=\"{pw}\" height=\"{ph}\" fill=\"none\" stroke=\"#888888\"/>\n"
        ));
        if x0 < 0.0 && x1 > 0.0 {
            s.push_str(&format!("<line x1=\"{0:.2}\" y1=\"{mt}\" x2=\"{0:.2}\" y2=\"{1:.2}\" stroke=\"#666666\"/>\n", sx(0.0), mt + ph));
        }
        if y0 < 0.0 && y1 > 0.0 {
            s.push_str(&format!("<line x1=\"{ml}\" y1=\"{0:.2}\" x2=\"{1:.2}\" y2=\"{0:.2}\" stroke=\"#666666\"/>\n", sy(0.0), ml + pw));
        }
    }
    if !g.title.is_empty() {
        s.push_str(&format!(
            "<text x=\"{:.2}\" y=\"18\" text-anchor=\"middle\" font-size=\"13\">{}</text>\n",
            width / 2.0,
            escape(&g.title)
        ));
    }
    if !g.x_label.is_empty() {
        s.push_str(&format!(
            "<text x=\"{:.2}\" y=\"{:.2}\" text-anchor=\"middle\">{}</text>\n",
            ml + pw / 2.0,
            height - 4.0,
            svg_label(&g.x_label)
        ));
    }
    if !g.y_label.is_empty() {
        s.push_str(&format!(
            "<text transform=\"translate(12 {:.2}) rotate(-90)\" text-anchor=\"middle\">{}</text>\n",
            mt + ph / 2.0,
            svg_label(&g.y_label)
        ));
    }
    s.push_str("<g clip-path=\"url(#plot)\">\n");
    for it in &g.items {
        let col = svg_color(it.color);
        let sw = (it.thickness * pw).max(0.5);
        let dash = if it.dash {
            format!(
                " stroke-dasharray=\"{:.1} {:.1}\"",
                sw * 3.0 + 3.0,
                sw * 2.0 + 3.0
            )
        } else {
            String::new()
        };
        let op = it
            .opacity
            .map(|o| format!(" stroke-opacity=\"{o:.2}\""))
            .unwrap_or_default();
        let fill_op = it.opacity.unwrap_or(0.5);
        let path = |p: &[(f64, f64)]| {
            p.iter()
                .map(|q| format!("{:.2},{:.2}", sx(q.0), sy(q.1)))
                .collect::<Vec<_>>()
                .join(" ")
        };
        match &it.shape {
            Shape::Line(p) => s.push_str(&format!(
                "<polyline points=\"{}\" fill=\"none\" stroke=\"{col}\" stroke-width=\"{sw:.2}\" stroke-linejoin=\"round\"{dash}{op}/>\n",
                path(p)
            )),
            Shape::Points(p) => {
                let r = it.point.map_or((sw * 1.6).max(2.0), |r| (r * pw).max(1.5));
                for q in p {
                    s.push_str(&format!(
                        "<circle cx=\"{:.2}\" cy=\"{:.2}\" r=\"{r:.2}\" fill=\"{col}\"{}/>\n",
                        sx(q.0),
                        sy(q.1),
                        it.opacity.map(|o| format!(" fill-opacity=\"{o:.2}\"")).unwrap_or_default()
                    ));
                }
            }
            Shape::Polygon(p) => s.push_str(&format!(
                "<polygon points=\"{}\" fill=\"{col}\" fill-opacity=\"{fill_op:.2}\" stroke=\"{col}\"/>\n",
                path(p)
            )),
            Shape::Fill { top, base } => {
                let mut poly: Vec<(f64, f64)> = Vec::with_capacity(top.len() + 2);
                if let (Some(f), Some(l)) = (top.first(), top.last()) {
                    poly.push((f.0, *base));
                    poly.extend(top.iter().copied());
                    poly.push((l.0, *base));
                }
                s.push_str(&format!(
                    "<polygon points=\"{}\" fill=\"{col}\" fill-opacity=\"{fill_op:.2}\"/>\n",
                    path(&poly)
                ));
            }
            Shape::Image { w, h, rgb, a, b } => svg_image(&mut s, (*w, *h), rgb, (sx(a.0), sy(a.1)), (sx(b.0), sy(b.1))),
            Shape::Face(p) => s.push_str(&format!(
                "<polygon points=\"{}\" fill=\"{col}\" stroke=\"{col}\" stroke-width=\"0.5\" stroke-linejoin=\"round\"/>\n",
                path(p)
            )),
            Shape::Circle { c, r, filled } => s.push_str(&format!(
                "<ellipse cx=\"{:.2}\" cy=\"{:.2}\" rx=\"{:.2}\" ry=\"{:.2}\" fill=\"{}\" stroke=\"{col}\" stroke-width=\"{sw:.2}\"{dash}{op}/>\n",
                sx(c.0),
                sy(c.1),
                r / (x1 - x0) * pw,
                r / (y1 - y0) * ph,
                if *filled { col.as_str() } else { "none" }
            )),
            Shape::Rect { a, b } => s.push_str(&format!(
                "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"{col}\" fill-opacity=\"{fill_op:.2}\" stroke=\"{col}\"/>\n",
                sx(a.0.min(b.0)),
                sy(a.1.max(b.1)),
                (a.0 - b.0).abs() / (x1 - x0) * pw,
                (a.1 - b.1).abs() / (y1 - y0) * ph
            )),
            Shape::Arrow { from, to, heads } => {
                let (p, q) = ((sx(from.0), sy(from.1)), (sx(to.0), sy(to.1)));
                s.push_str(&format!(
                    "<line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" stroke=\"{col}\" stroke-width=\"{sw:.2}\"{op}/>\n",
                    p.0, p.1, q.0, q.1
                ));
                for (tip, tail, size) in [(q, p, heads.1), (p, q, heads.0)] {
                    if let Some(size) = size {
                        if let Some(h) = arrow_head(tip, tail, size * pw) {
                            s.push_str(&format!(
                                "<polygon points=\"{:.2},{:.2} {:.2},{:.2} {:.2},{:.2}\" fill=\"{col}\"{}/>\n",
                                h[0].0, h[0].1, h[1].0, h[1].1, h[2].0, h[2].1,
                                it.opacity.map(|o| format!(" fill-opacity=\"{o:.2}\"")).unwrap_or_default()
                            ));
                        }
                    }
                }
            }
            Shape::Text { s: t, at, align } => {
                let anchor = if align.0 < -0.5 {
                    "start"
                } else if align.0 > 0.5 {
                    "end"
                } else {
                    "middle"
                };
                let dy = if align.1 < -0.5 {
                    -4.0
                } else if align.1 > 0.5 {
                    12.0
                } else {
                    4.0
                };
                s.push_str(&format!(
                    "<text x=\"{:.2}\" y=\"{:.2}\" text-anchor=\"{anchor}\" fill=\"{col}\">{}</text>\n",
                    sx(at.0),
                    sy(at.1) + dy,
                    escape(t)
                ));
            }
        }
    }
    s.push_str("</g>\n");
    if let Some(bar) = &g.bar {
        let (bx, bw) = (ml + pw + 12.0, 14.0);
        let n = bar.colors.len();
        for (i, c) in bar.colors.iter().enumerate() {
            let step = ph / n as f64;
            s.push_str(&format!(
                "<rect x=\"{bx:.2}\" y=\"{:.2}\" width=\"{bw}\" height=\"{:.2}\" fill=\"{}\"/>\n",
                mt + ph - step * (i + 1) as f64,
                step + 0.5,
                svg_color(*c)
            ));
        }
        for t in ticks(bar.lo, bar.hi, 5) {
            let y = mt + ph - (t - bar.lo) / (bar.hi - bar.lo) * ph;
            s.push_str(&format!(
                "<text x=\"{:.2}\" y=\"{:.2}\" fill=\"#444444\">{}</text>\n",
                bx + bw + 4.0,
                y + 4.0,
                escape(&tick_text(t))
            ));
        }
    }
    if !g.legend.is_empty() {
        let row = 16.0;
        let chars = g
            .legend
            .iter()
            .map(|l| l.label.chars().count())
            .max()
            .unwrap_or(0) as f64;
        let w = (40.0 + chars * 6.5).min(pw * 0.9);
        let h = row * g.legend.len() as f64 + 8.0;
        let (lx, ly) = (ml + pw - w - 8.0, mt + 8.0);
        s.push_str(&format!(
            "<rect x=\"{lx:.2}\" y=\"{ly:.2}\" width=\"{w:.2}\" height=\"{h:.2}\" rx=\"4\" fill=\"#ffffff\" fill-opacity=\"0.85\" stroke=\"#cccccc\"/>\n"
        ));
        for (i, l) in g.legend.iter().enumerate() {
            let y = ly + 4.0 + row * (i as f64 + 0.5);
            let col = svg_color(l.color);
            let dash = if l.dash {
                " stroke-dasharray=\"6 3\""
            } else {
                ""
            };
            s.push_str(&format!(
                "<line x1=\"{:.2}\" y1=\"{y:.2}\" x2=\"{:.2}\" y2=\"{y:.2}\" stroke=\"{col}\" stroke-width=\"2\"{dash}/><text x=\"{:.2}\" y=\"{:.2}\" fill=\"#333333\">{}</text>\n",
                lx + 6.0,
                lx + 24.0,
                lx + 30.0,
                y + 4.0,
                escape(&l.label)
            ));
        }
    }
    s.push_str("</svg>\n");
    s
}

/// A raster as rows of rectangles, thinned to at most 200 cells a side.
fn svg_image(
    s: &mut String,
    (w, h): (usize, usize),
    rgb: &[[u8; 3]],
    from: (f64, f64),
    to: (f64, f64),
) {
    let (nx, ny) = (w.min(200), h.min(200));
    let (cw, ch) = ((to.0 - from.0) / nx as f64, (to.1 - from.1) / ny as f64);
    for j in 0..ny {
        let row = (j * h + h / 2) / ny;
        let at = |i: usize| rgb.get(row.min(h - 1) * w + (i * w + w / 2) / nx).copied();
        let mut i = 0;
        while i < nx {
            let Some(c) = at(i) else {
                break;
            };
            // Cells of one colour in a row make one rectangle.
            let mut end = i + 1;
            while end < nx && at(end) == Some(c) {
                end += 1;
            }
            let y = from.1 + ch * j as f64;
            s.push_str(&format!(
                "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"#{:02x}{:02x}{:02x}\"/>\n",
                from.0 + cw * i as f64,
                y.min(y + ch),
                cw.abs() * (end - i) as f64 + 0.3,
                ch.abs() + 0.3,
                c[0],
                c[1],
                c[2]
            ));
            i = end;
        }
    }
}

/// The three corners of an arrow head at `tip`, pointing away from `tail`; `None` for a
/// zero-length arrow.
pub fn arrow_head(tip: (f64, f64), tail: (f64, f64), size: f64) -> Option<[(f64, f64); 3]> {
    let (dx, dy) = (tip.0 - tail.0, tip.1 - tail.1);
    let len = dx.hypot(dy);
    if len.partial_cmp(&1e-9) != Some(std::cmp::Ordering::Greater)
        || !size.is_finite()
        || size <= 0.0
    {
        return None;
    }
    let (ux, uy) = (dx / len, dy / len);
    let size = size.min(len);
    let base = (tip.0 - ux * size, tip.1 - uy * size);
    let half = size * 0.4;
    Some([
        tip,
        (base.0 - uy * half, base.1 + ux * half),
        (base.0 + uy * half, base.1 - ux * half),
    ])
}

// ---- building plots -------------------------------------------------------------------------

pub(crate) fn rule(name: &str, v: Expr) -> Expr {
    Expr::app("Rule", vec![Expr::sym(name), v])
}

fn rgb(c: [f64; 3]) -> Expr {
    Expr::app("RGBColor", c.iter().map(|v| Expr::Real(*v)).collect())
}

pub(crate) fn pt(p: (f64, f64)) -> Expr {
    Expr::list(vec![Expr::Real(p.0), Expr::Real(p.1)])
}

/// The y values that set the automatic range: a trimmed span of the finite samples.
pub(crate) fn auto_range(ys: &mut Vec<f64>) -> (f64, f64) {
    ys.retain(|y| y.is_finite());
    if ys.is_empty() {
        return (-1.0, 1.0);
    }
    ys.sort_by(|a, b| a.total_cmp(b));
    let n = ys.len();
    let q = |f: f64| ys[((n - 1) as f64 * f).round() as usize];
    let (lo_q, hi_q) = (q(0.02), q(0.98));
    let span = hi_q - lo_q;
    let (mut lo, mut hi) = (ys[0], ys[n - 1]);
    if span > 0.0 {
        lo = lo.max(lo_q - 2.0 * span);
        hi = hi.min(hi_q + 2.0 * span);
    }
    if hi - lo < 1e-12 {
        return (lo - 1.0, hi + 1.0);
    }
    let pad = 0.04 * (hi - lo);
    (lo - pad, hi + pad)
}

impl Kernel {
    /// The value of `f` with `x` set to `t`, as a real number when it is one.
    fn plot_value(&mut self, f: &Expr, x: &str, t: f64) -> Option<f64> {
        let e = f.subst(x, &Expr::Real(t));
        let v = self.eval(&e).ok()?;
        match v.as_f64() {
            Some(y) if y.is_finite() => Some(y),
            Some(_) => None,
            None => {
                let n = self.eval(&Expr::app("N", vec![v])).ok()?;
                match crate::solve::complex_value(&n) {
                    Some((re, im)) if im.abs() < 1e-9 * (1.0 + re.abs()) && re.is_finite() => {
                        Some(re)
                    }
                    _ => None,
                }
            }
        }
    }

    /// The point `f` gives at `x = t` when `f` is an expression whose value is a pair of reals
    /// (`r[t]` for an interpolated vector solution).
    fn plot_pair(&mut self, f: &Expr, x: &str, t: f64) -> Option<(f64, f64)> {
        let v = self.eval(&f.subst(x, &Expr::Real(t))).ok()?;
        let v = self.eval(&Expr::app("N", vec![v])).ok()?;
        match v.args() {
            [a, b] if v.is_list() => {
                let (a, b) = (a.as_f64()?, b.as_f64()?);
                (a.is_finite() && b.is_finite()).then_some((a, b))
            }
            _ => None,
        }
    }

    /// Sample `f` over `[a, b]`, refining where the curve bends; non-real values break the curve.
    fn sample_curve(
        &mut self,
        f: &Expr,
        x: &str,
        a: f64,
        b: f64,
    ) -> (Vec<Option<(f64, f64)>>, Vec<f64>) {
        let n = INITIAL_SAMPLES;
        let mut pts: Vec<(f64, Option<f64>)> = (0..n)
            .map(|i| {
                let t = a + (b - a) * i as f64 / (n - 1) as f64;
                (t, self.plot_value(f, x, t))
            })
            .collect();
        let mut ys: Vec<f64> = pts.iter().filter_map(|p| p.1).collect();
        let first_pass = ys.clone();
        let (lo, hi) = auto_range(&mut ys);
        let tol = 0.002 * (hi - lo);
        let mut out: Vec<(f64, Option<f64>)> = Vec::with_capacity(n * 2);
        let first = pts.remove(0);
        out.push(first);
        let mut prev = first;
        for p in pts {
            self.refine(f, x, prev, p, tol, 0, &mut out);
            out.push(p);
            prev = p;
            if out.len() > MAX_POINTS {
                break;
            }
        }
        // A jump from far above the range to far below it is a pole: do not join the two sides.
        let jump = 8.0 * (hi - lo);
        let mut curve: Vec<Option<(f64, f64)>> = Vec::with_capacity(out.len());
        let mut last: Option<f64> = None;
        for (t, y) in out {
            if let (Some(p), Some(q)) = (last, y) {
                if p * q < 0.0 && (p - q).abs() > jump {
                    curve.push(None);
                }
            }
            last = y;
            curve.push(y.map(|y| (t, y)));
        }
        (curve, first_pass)
    }

    #[allow(clippy::too_many_arguments)]
    fn refine(
        &mut self,
        f: &Expr,
        x: &str,
        p: (f64, Option<f64>),
        q: (f64, Option<f64>),
        tol: f64,
        depth: u32,
        out: &mut Vec<(f64, Option<f64>)>,
    ) {
        if depth >= MAX_REFINE || out.len() > MAX_POINTS {
            return;
        }
        let tm = 0.5 * (p.0 + q.0);
        let m = (tm, self.plot_value(f, x, tm));
        let needs = match (p.1, q.1, m.1) {
            (Some(a), Some(b), Some(c)) => (c - 0.5 * (a + b)).abs() > tol,
            (None, None, None) => false,
            _ => true,
        };
        if !needs {
            return;
        }
        self.refine(f, x, p, m, tol, depth + 1, out);
        out.push(m);
        self.refine(f, x, m, q, tol, depth + 1, out);
    }

    /// `Plot[f, {x, a, b}, options]` and `Plot[{f, g}, {x, a, b}]`.
    pub(crate) fn graphics_fn(&mut self, name: &str, a: &[Expr]) -> Res<Option<Expr>> {
        if name == "SetOptions" {
            return Ok(self.set_options(a));
        }
        if !self.plot_defaults.is_empty() && is_plot_head(name) {
            if let Some(defaults) = self.plot_defaults.get(name) {
                let given = |n: &str| {
                    a.iter().any(|o| {
                        o.is_head_n("Rule", 2)
                            && o.args().first().and_then(|k| k.as_sym()) == Some(n)
                    })
                };
                let extra: Vec<Expr> = defaults
                    .iter()
                    .filter(|r| {
                        r.args()
                            .first()
                            .and_then(|k| k.as_sym())
                            .is_some_and(|n| !given(n))
                    })
                    .cloned()
                    .collect();
                if !extra.is_empty() {
                    let mut all = a.to_vec();
                    all.extend(extra);
                    return self.plot_with_options(name, &all);
                }
            }
        }
        self.plot_with_options(name, a)
    }

    /// `SetOptions[f, name -> value, ...]` for a plotting function: remembered for later calls.
    fn set_options(&mut self, a: &[Expr]) -> Option<Expr> {
        /// Plotting functions a notebook sets options on; a bound keeps the table small.
        const MAX_HEADS: usize = 64;
        let (head, rules) = a.split_first()?;
        let name = head.as_sym().filter(|n| is_plot_head(n))?;
        if rules.is_empty() || !rules.iter().all(|r| r.is_head_n("Rule", 2)) {
            return None;
        }
        if self.plot_defaults.len() >= MAX_HEADS && !self.plot_defaults.contains_key(name) {
            return None;
        }
        let entry = self.plot_defaults.entry(name.to_owned()).or_default();
        for r in rules {
            let key = r.args().first();
            entry.retain(|old| old.args().first() != key);
            entry.push(r.clone());
        }
        Some(Expr::list(entry.clone()))
    }

    fn plot_with_options(&mut self, name: &str, a: &[Expr]) -> Res<Option<Expr>> {
        match name {
            "Plot" => self.plot(a),
            "ParametricPlot" => self.parametric_plot(a),
            "ListPlot" | "ListLinePlot" => self.list_plot(a, name == "ListLinePlot"),
            "Plot3D" | "ParametricPlot3D" => self.graphics3d_fn(name, a),
            "RevolutionPlot3D" => self.revolution_plot(a),
            "StreamPlot" => self.stream_plot(a),
            "DensityPlot"
            | "ContourPlot"
            | "VectorPlot"
            | "VectorDensityPlot"
            | "ReliefPlot"
            | "ListDensityPlot"
            | "ListContourPlot"
            | "ListPlot3D"
            | "VectorDisplacementPlot"
            | "VectorDisplacementPlot3D" => self.field_plot(name, a),
            "Lighter" | "Darker" if (1..=2).contains(&a.len()) => {
                let Some(c) = color_of(&a[0]) else {
                    return Ok(None);
                };
                let f = match a.get(1) {
                    Some(f) => match f.as_f64() {
                        Some(f) if (0.0..=1.0).contains(&f) => f,
                        _ => return Ok(None),
                    },
                    None => 1.0 / 3.0,
                };
                let out = if name == "Lighter" {
                    c.map(|v| v + (1.0 - v) * f)
                } else {
                    c.map(|v| v * (1.0 - f))
                };
                Ok(Some(rgb(out)))
            }
            "Show" => self.show_fn(a),
            _ => Ok(None),
        }
    }

    /// `Show[g1, g2, ..., options]`: the pictures drawn on top of one another.
    fn show_fn(&mut self, a: &[Expr]) -> Res<Option<Expr>> {
        let pics: Vec<&Expr> = a
            .iter()
            .take_while(|g| g.is_head("Graphics") || g.is_head("Graphics3D"))
            .collect();
        if pics.is_empty() {
            return Ok(None);
        }
        let mut opts = Vec::new();
        for o in &a[pics.len()..] {
            let o = self.eval(o)?;
            if o.is_head("Rule") && o.args().len() == 2 {
                opts.push(o);
            } else {
                return Ok(None);
            }
        }
        if pics.iter().all(|g| g.is_head("Graphics3D")) {
            return Ok(crate::graphics3d::show3d(&pics, &opts));
        }
        if !pics.iter().all(|g| g.is_head("Graphics")) {
            return Ok(None);
        }
        Ok(show2d(&pics, &opts))
    }

    pub(crate) fn range_spec(&mut self, spec: &Expr) -> Res<Option<(String, f64, f64)>> {
        let [v, lo, hi] = spec.args() else {
            return Ok(None);
        };
        let Some(var) = v.as_sym() else {
            return Ok(None);
        };
        let lo = self.eval(lo)?;
        let lo = self.eval(&Expr::app("N", vec![lo]))?;
        let hi = self.eval(hi)?;
        let hi = self.eval(&Expr::app("N", vec![hi]))?;
        match (lo.as_f64(), hi.as_f64()) {
            (Some(lo), Some(hi)) if lo.is_finite() && hi.is_finite() && lo < hi => {
                Ok(Some((var.to_string(), lo, hi)))
            }
            (Some(_), Some(_)) => Ok(None),
            _ => Err(crate::error::Error::msg(format!(
                "the limits of {} must be numbers, but they are {} and {}",
                spec.input_form(),
                lo.display(),
                hi.display()
            ))),
        }
    }

    pub(crate) fn plot_options(&mut self, opts: &[Expr]) -> Res<Vec<Expr>> {
        let mut out = Vec::new();
        for o in opts {
            let o = self.eval(o)?;
            if o.is_head("Rule") && o.args().len() == 2 {
                out.push(o);
            }
        }
        Ok(out)
    }

    fn assemble(
        &mut self,
        prims: Vec<Expr>,
        ymax_hint: Option<(f64, f64)>,
        xr: (f64, f64),
        opts: &[Expr],
        ys: &mut Vec<f64>,
    ) -> Expr {
        let auto = ymax_hint.unwrap_or_else(|| auto_range(ys));
        let mut range = Expr::list(vec![pt(xr), pt(auto)]);
        let mut extra = Vec::new();
        for o in opts {
            match o.args()[0].as_sym() {
                Some("PlotRange") => {
                    let v = &o.args()[1];
                    if let Some(n) = v.as_f64().filter(|n| *n > 0.0 && n.is_finite()) {
                        range = Expr::list(vec![pt((-n, n)), pt((-n, n))]);
                    } else if let [lo, hi] = v.args() {
                        // A bound may be left to the automatic range with `All` or `Automatic`.
                        let bound = |b: &Expr, auto: f64| match b.as_sym() {
                            Some("All" | "Automatic") => Some(auto),
                            _ => b.as_f64().filter(|v| v.is_finite()),
                        };
                        if let (Some(l), Some(h)) = (bound(lo, auto.0), bound(hi, auto.1)) {
                            if l < h {
                                range = Expr::list(vec![pt(xr), pt((l, h))]);
                            }
                        } else if lo.is_list() && hi.is_list() {
                            range = v.clone();
                        }
                    }
                }
                Some(
                    "PlotLabel" | "AxesLabel" | "AspectRatio" | "Epilog" | "Filling" | "Ticks"
                    | "PlotLegends",
                ) => extra.push(o.clone()),
                _ => {}
            }
        }
        let mut args = vec![
            Expr::list(prims),
            rule("Axes", Expr::boolean(true)),
            rule("PlotRange", range),
        ];
        args.extend(extra);
        Expr::app("Graphics", args)
    }

    fn plot(&mut self, a: &[Expr]) -> Res<Option<Expr>> {
        let [f, spec, rest @ ..] = a else {
            return Ok(None);
        };
        let Some((x, lo, hi)) = self.range_spec(spec)? else {
            return Ok(None);
        };
        let mut opts = self.plot_options(rest)?;
        // A name that stands for a list of curves (`Plot[tabsol, ...]`) is read for its value.
        let held;
        let f = if matches!(f, Expr::Sym(_)) {
            held = self.eval(f)?;
            if held.is_list() && !held.args().is_empty() {
                &held
            } else {
                f
            }
        } else {
            f
        };
        let funcs: Vec<Expr> = if f.is_list() {
            f.args().to_vec()
        } else {
            vec![f.clone()]
        };
        if funcs.is_empty() || funcs.len() > MAX_CURVES {
            return Ok(None);
        }
        let styles = plot_styles(&opts, funcs.len());
        // `PlotLegends -> Automatic` names each curve by its formula.
        for o in &mut opts {
            if o.args()[0].as_sym() == Some("PlotLegends") {
                let auto = o.args()[1].as_sym() == Some("Automatic")
                    || matches!(&o.args()[1], Expr::Str(t) if t == "Expressions");
                if auto {
                    let names = funcs.iter().map(|f| Expr::Str(f.input_form())).collect();
                    *o = rule("PlotLegends", Expr::list(names));
                }
            }
        }
        let mut prims = Vec::new();
        let mut all_y = Vec::new();
        for (i, fun) in funcs.iter().enumerate() {
            let (samples, first_pass) = self.sample_curve(fun, &x, lo, hi);
            if samples.iter().flatten().count() < 2 {
                return Ok(None);
            }
            all_y.extend(first_pass);
            let mut curve = vec![rgb(PALETTE[i % PALETTE.len()])];
            if let Some(st) = styles.get(i) {
                curve.push(st.clone());
            }
            curve.push(Expr::app("Line", vec![Expr::list(break_at_gaps(&samples))]));
            prims.push(Expr::list(curve));
        }
        let mut ys = all_y;
        let g = self.assemble(prims, None, (lo, hi), &opts, &mut ys);
        Ok(Some(with_default_aspect(g)))
    }

    fn parametric_plot(&mut self, a: &[Expr]) -> Res<Option<Expr>> {
        let [f, spec, rest @ ..] = a else {
            return Ok(None);
        };
        let Some((t, lo, hi)) = self.range_spec(spec)? else {
            return Ok(None);
        };
        let opts = self.plot_options(rest)?;
        let f = &strip_tooltip(f);
        let curves: Vec<Expr> = match f.args() {
            [first, ..] if first.is_list() => f.args().to_vec(),
            _ => vec![f.clone()],
        };
        let styles = plot_styles(&opts, curves.len().min(MAX_CURVES));
        let mut prims = Vec::new();
        let (mut xs, mut ys) = (Vec::new(), Vec::new());
        for (i, c) in curves.iter().enumerate().take(MAX_CURVES) {
            // A pair of expressions, or one expression (`r[t]`) that gives the pair.
            let pair_of = (c.is_list() && c.args().len() == 2).then(|| {
                (
                    c.args().first().cloned().unwrap_or_else(Expr::null),
                    c.args().get(1).cloned().unwrap_or_else(Expr::null),
                )
            });
            if pair_of.is_none() && (c.is_list() || c.as_f64().is_some()) {
                return Ok(None);
            }
            let n = 400;
            let mut segs: Vec<Vec<(f64, f64)>> = vec![Vec::new()];
            for k in 0..n {
                let tv = lo + (hi - lo) * k as f64 / (n - 1) as f64;
                let point = match &pair_of {
                    Some((fx, fy)) => self.plot_value(fx, &t, tv).zip(self.plot_value(fy, &t, tv)),
                    None => self.plot_pair(c, &t, tv),
                };
                match point {
                    Some((x, y)) => {
                        xs.push(x);
                        ys.push(y);
                        if let Some(last) = segs.last_mut() {
                            last.push((x, y));
                        }
                    }
                    _ => segs.push(Vec::new()),
                }
            }
            segs.retain(|s| s.len() > 1);
            if segs.is_empty() {
                return Ok(None);
            }
            let lines: Vec<Expr> = segs
                .iter()
                .map(|s| Expr::list(s.iter().map(|p| pt(*p)).collect()))
                .collect();
            // `{Blue, Thick}` is a directive for the curve, not a list that keeps it to itself.
            let style = match styles.get(i) {
                Some(l) if l.is_list() => Expr::app("Directive", l.args().to_vec()),
                Some(d) => d.clone(),
                None => rgb(PALETTE[i % PALETTE.len()]),
            };
            prims.push(Expr::list(vec![
                style,
                Expr::app("Line", vec![Expr::list(lines)]),
            ]));
        }
        let xr = auto_range(&mut xs);
        let yr = auto_range(&mut ys);
        let mut none = Vec::new();
        let mut g = self.assemble(prims, Some(yr), xr, &opts, &mut none);
        // The aspect of a parametric curve follows its data.
        if let Expr::App(_, args) = &mut g {
            if !args
                .iter()
                .any(|o| o.args().first().and_then(|n| n.as_sym()) == Some("AspectRatio"))
            {
                args.push(rule(
                    "AspectRatio",
                    Expr::Real(((yr.1 - yr.0) / (xr.1 - xr.0)).clamp(0.2, 5.0)),
                ));
            }
        }
        Ok(Some(g))
    }

    fn list_plot(&mut self, a: &[Expr], lines: bool) -> Res<Option<Expr>> {
        let [data, rest @ ..] = a else {
            return Ok(None);
        };
        let opts = self.plot_options(rest)?;
        if !data.is_list() || data.args().is_empty() {
            return Ok(None);
        }
        // One series of y values, one series of pairs, or several series.
        let is_num = |e: &Expr| e.as_f64().is_some();
        let series: Vec<Vec<(f64, f64)>> = if data.args().iter().all(is_num) {
            vec![data
                .args()
                .iter()
                .enumerate()
                .filter_map(|(i, y)| Some(((i + 1) as f64, y.as_f64()?)))
                .collect()]
        } else if data.args().iter().all(|p| point_of(p).is_some()) {
            vec![data.args().iter().filter_map(point_of).collect()]
        } else {
            let mut v = Vec::new();
            for s in data.args() {
                if !s.is_list() {
                    return Ok(None);
                }
                if s.args().iter().all(is_num) {
                    v.push(
                        s.args()
                            .iter()
                            .enumerate()
                            .filter_map(|(i, y)| Some(((i + 1) as f64, y.as_f64()?)))
                            .collect(),
                    );
                } else if let Some(p) = points_of(s) {
                    v.push(p);
                } else {
                    return Ok(None);
                }
            }
            v
        };
        if series.is_empty() || series.len() > MAX_CURVES || series.iter().any(|s| s.is_empty()) {
            return Ok(None);
        }
        let mut prims = Vec::new();
        let (mut xs, mut ys) = (Vec::new(), Vec::new());
        for (i, s) in series.iter().enumerate() {
            xs.extend(s.iter().map(|p| p.0));
            ys.extend(s.iter().map(|p| p.1));
            let pts = Expr::list(s.iter().map(|p| pt(*p)).collect());
            prims.push(Expr::list(vec![
                rgb(PALETTE[i % PALETTE.len()]),
                Expr::app(if lines { "Line" } else { "Point" }, vec![pts]),
            ]));
        }
        let xr = widen_range(&xs);
        let yr = widen_range(&ys);
        let mut none = Vec::new();
        let g = self.assemble(prims, Some(yr), xr, &opts, &mut none);
        Ok(Some(with_default_aspect(g)))
    }
}

/// The `PlotStyle` of each of `n` curves: a list gives one style per curve, used in turn; a
/// lone directive (or a list of plain directives, for a single curve) applies to all of them.
/// Several `Graphics` drawn in one: the curves of each in turn (so a `Filling` or a legend of the
/// first still counts its own), the options of the first, and the ranges that hold them all.
fn show2d(pics: &[&Expr], opts: &[Expr]) -> Option<Expr> {
    let mut body = Vec::new();
    let mut xr: Option<(f64, f64)> = None;
    let mut yr: Option<(f64, f64)> = None;
    let mut have_range = true;
    for g in pics {
        let b = g.args().first()?;
        if b.is_list() {
            body.extend(b.args().iter().cloned());
        } else {
            body.push(b.clone());
        }
        let range = g
            .args()
            .iter()
            .skip(1)
            .find(|o| {
                o.is_head("Rule") && o.args().first().and_then(|n| n.as_sym()) == Some("PlotRange")
            })
            .and_then(|o| o.args().get(1));
        match range.map(|r| r.args()) {
            Some([x, y]) if x.is_list() && y.is_list() => {
                let (x, y) = (pair(x)?, pair(y)?);
                xr = Some(xr.map_or(x, |u| (u.0.min(x.0), u.1.max(x.1))));
                yr = Some(yr.map_or(y, |u| (u.0.min(y.0), u.1.max(y.1))));
            }
            _ => have_range = false,
        }
    }
    let mut args = vec![Expr::list(body)];
    for o in pics.first()?.args().iter().skip(1) {
        let name = o.args().first().and_then(|n| n.as_sym());
        if o.is_head("Rule") && name != Some("PlotRange") {
            args.push(o.clone());
        }
    }
    if let (true, Some(x), Some(y)) = (have_range, xr, yr) {
        args.push(rule("PlotRange", Expr::list(vec![pt(x), pt(y)])));
    }
    for o in opts {
        let name = o.args().first().and_then(|n| n.as_sym());
        let v = o.args().get(1)?;
        // A range with `Automatic` in it keeps the one worked out.
        if name == Some("PlotRange") {
            let keep = |args: &mut Vec<Expr>| {
                args.retain(|a| a.args().first().and_then(|n| n.as_sym()) != Some("PlotRange"));
            };
            match v.args() {
                [x, y] if x.is_list() && y.is_list() && pair(x).is_some() && pair(y).is_some() => {
                    keep(&mut args);
                    args.push(o.clone());
                }
                [lo, hi] if lo.as_f64().is_some() && hi.as_f64().is_some() => {
                    keep(&mut args);
                    let x = xr.unwrap_or((0.0, 1.0));
                    let y = (lo.as_f64()?, hi.as_f64()?);
                    args.push(rule("PlotRange", Expr::list(vec![pt(x), pt(y)])));
                }
                _ => {}
            }
            continue;
        }
        args.retain(|a| a.args().first().and_then(|n| n.as_sym()) != name || !a.is_head("Rule"));
        args.push(o.clone());
    }
    Some(Expr::app("Graphics", args))
}

fn plot_styles(opts: &[Expr], n: usize) -> Vec<Expr> {
    let Some(v) = opts
        .iter()
        .find(|o| o.args()[0].as_sym() == Some("PlotStyle"))
        .map(|o| &o.args()[1])
    else {
        return Vec::new();
    };
    let per_curve = v.is_list() && (n > 1 || v.args().iter().any(Expr::is_list));
    (0..n)
        .map(|i| {
            if per_curve && !v.args().is_empty() {
                v.args()[i % v.args().len()].clone()
            } else {
                v.clone()
            }
        })
        .collect()
}

/// A function plot is a landscape picture unless it says otherwise (`AspectRatio`): the
/// golden ratio, as Wolfram's plots are.
fn with_default_aspect(mut g: Expr) -> Expr {
    if let Expr::App(_, args) = &mut g {
        let has = args
            .iter()
            .any(|o| o.args().first().and_then(|n| n.as_sym()) == Some("AspectRatio"));
        if !has {
            args.push(rule("AspectRatio", Expr::Real(1.0 / 1.618_033_988_749_895)));
        }
    }
    g
}

fn widen_range(v: &[f64]) -> (f64, f64) {
    let lo = v.iter().cloned().fold(f64::MAX, f64::min);
    let hi = v.iter().cloned().fold(f64::MIN, f64::max);
    let (lo, hi) = widen(lo, hi);
    let pad = 0.05 * (hi - lo);
    (lo - pad, hi + pad)
}

/// The points of a curve as one list; `Line[{{...}, {...}}]` lists of lists are not used, so
/// the curve is split into pieces wherever the function had no real value.
fn break_at_gaps(samples: &[Option<(f64, f64)>]) -> Vec<Expr> {
    let mut pieces: Vec<Vec<(f64, f64)>> = vec![Vec::new()];
    for s in samples {
        match s {
            Some(p) => {
                if let Some(last) = pieces.last_mut() {
                    last.push(*p);
                }
            }
            None => pieces.push(Vec::new()),
        }
    }
    pieces.retain(|p| p.len() > 1);
    pieces
        .into_iter()
        .map(|p| Expr::list(p.into_iter().map(pt).collect()))
        .collect()
}

/// The plotting functions whose options `SetOptions` can change.
fn is_plot_head(name: &str) -> bool {
    matches!(
        name,
        "Plot"
            | "ParametricPlot"
            | "ListPlot"
            | "ListLinePlot"
            | "Plot3D"
            | "ParametricPlot3D"
            | "RevolutionPlot3D"
            | "StreamPlot"
            | "DensityPlot"
            | "ContourPlot"
            | "VectorPlot"
            | "VectorDensityPlot"
            | "ReliefPlot"
            | "ListPlot3D"
    )
}

/// `e` with every `Tooltip[x, label]` (and `Annotation`) replaced by `x`.
pub(crate) fn strip_tooltip(e: &Expr) -> Expr {
    match e {
        Expr::App(h, a)
            if matches!(h.as_sym(), Some("Tooltip" | "Annotation")) && !a.is_empty() =>
        {
            strip_tooltip(&a[0])
        }
        Expr::App(h, a) => Expr::App(
            Box::new(strip_tooltip(h)),
            a.iter().map(strip_tooltip).collect(),
        ),
        _ => e.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plot(src: &str) -> GraphicsData {
        let mut k = Kernel::new();
        let e = k.eval_str(src).expect("evaluates");
        graphics_data(&e).unwrap_or_else(|| panic!("not graphics: {}", e.input_form()))
    }

    #[test]
    fn sine_plot_has_the_right_shape() {
        let g = plot("Plot[Sin[x], {x, 0, 2 Pi}]");
        assert_eq!(g.items.len(), 1);
        assert!(
            (g.x_range.0).abs() < 1e-12 && (g.x_range.1 - 2.0 * std::f64::consts::PI).abs() < 1e-9
        );
        assert!(g.y_range.0 < -1.0 && g.y_range.0 > -1.2);
        let Shape::Line(p) = &g.items[0].shape else {
            panic!("a line")
        };
        assert!(p.len() >= INITIAL_SAMPLES);
        for (x, y) in p {
            assert!((y - x.sin()).abs() < 1e-12);
        }
    }

    #[test]
    fn poles_break_the_curve_and_keep_the_range_sensible() {
        let g = plot("Plot[Tan[x], {x, -Pi, Pi}]");
        assert!(
            g.y_range.1 < 100.0 && g.y_range.0 > -100.0,
            "{:?}",
            g.y_range
        );
        // Values with no real part (a square root of a negative number) leave a gap.
        let g = plot("Plot[Sqrt[x], {x, -1, 4}]");
        let Shape::Line(p) = &g.items[0].shape else {
            panic!("a line")
        };
        assert!(p.iter().all(|q| q.0 >= -1e-9));
    }

    #[test]
    fn several_functions_and_options() {
        let g = plot("Plot[{x, x^2}, {x, 0, 1}, PlotRange -> {0, 2}, PlotLabel -> \"two\"]");
        assert_eq!(g.items.len(), 2);
        assert_ne!(g.items[0].color, g.items[1].color);
        assert_eq!(g.y_range, (0.0, 2.0));
        assert_eq!(g.title, "two");
    }

    #[test]
    fn list_and_parametric_plots() {
        let g = plot("ListPlot[{1, 4, 9, 16}]");
        assert!(matches!(&g.items[0].shape, Shape::Points(p) if p.len() == 4));
        let g = plot("ListLinePlot[{{0, 0}, {1, 2}, {2, 1}}]");
        assert!(matches!(&g.items[0].shape, Shape::Line(p) if p.len() == 3));
        let g = plot("ParametricPlot[{Cos[t], Sin[t]}, {t, 0, 2 Pi}]");
        assert!(g.x_range.0 < -0.99 && g.x_range.1 > 0.99);
        let g = plot("Graphics[{Red, Circle[{0, 0}, 1], Blue, Line[{{0, 0}, {1, 1}}]}]");
        assert_eq!(g.items.len(), 2);
        assert_eq!(g.items[0].color, [1.0, 0.0, 0.0]);
    }

    #[test]
    fn bad_plots_stay_unevaluated() {
        let mut k = Kernel::new();
        for src in [
            "Plot[Sin[x], {x, 1, 0}]",
            "Plot[Sin[x], x]",
            "Plot[I x, {x, 0, 1}]",
            "ListPlot[3]",
            "ListPlot[{}]",
        ] {
            let e = k.eval_str(src).expect("evaluates");
            assert!(graphics_data(&e).is_none(), "{src}");
        }
    }

    #[test]
    fn svg_is_well_formed() {
        let g = plot("Plot[Sin[x], {x, 0, 2 Pi}, PlotLabel -> \"a < b\"]");
        let svg = to_svg(&g, 400.0);
        assert!(svg.starts_with("<svg"));
        assert!(svg.trim_end().ends_with("</svg>"));
        assert!(svg.contains("a &lt; b"));
        assert_eq!(ticks(0.0, 10.0, 5), vec![0.0, 2.0, 4.0, 6.0, 8.0, 10.0]);
    }
}
